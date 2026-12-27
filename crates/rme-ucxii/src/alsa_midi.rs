//! Linux ALSA raw MIDI discovery and open for Fireface UCX II.

use std::ffi::CString;
use std::io::{Read, Write};
use std::time::Duration;

use alsa::card::Iter as CardIter;
use alsa::ctl::Ctl;
use alsa::rawmidi::{Iter as MidiIter, Rawmidi};
use alsa::Direction;

use crate::error::{Error, Result};
use crate::map::port_name_matches;
use crate::transport::{DeviceId, MidiTransport};

/// List class-compliant UCX II MIDI ports (raw subdevice 1).
pub fn list_devices() -> Result<Vec<DeviceId>> {
    let mut out = Vec::new();
    for card in CardIter::new() {
        let Ok(card) = card else { continue };
        let idx = card.get_index();
        let ctl_name = format!("hw:{idx}");
        let Ok(ctl) = Ctl::new(&ctl_name, false) else {
            continue;
        };
        for info in MidiIter::new(&ctl) {
            let Ok(info) = info else { continue };
            if info.get_subdevice() != 1 {
                continue;
            }
            let sub_name = info.get_subdevice_name().unwrap_or_default();
            let card_name = ctl
                .card_info()
                .ok()
                .and_then(|c| c.get_name().ok().map(|s| s.to_string()))
                .unwrap_or_default();
            let name = if port_name_matches(&sub_name) {
                sub_name.clone()
            } else if port_name_matches(&card_name) {
                card_name.clone()
            } else {
                continue;
            };
            let serial = parse_serial(&name).or_else(|| parse_serial(&card_name));
            out.push(DeviceId {
                name,
                serial,
                card: idx,
                device: info.get_device(),
                subdevice: info.get_subdevice(),
                hw_name: format!("hw:{idx},{},{}", info.get_device(), info.get_subdevice()),
            });
        }
    }
    Ok(out)
}

fn parse_serial(name: &str) -> Option<String> {
    let start = name.find('(')? + 1;
    let end = name[start..].find(')')? + start;
    Some(name[start..end].to_string())
}

/// True when a nonblocking ALSA read has no data yet.
///
/// `alsa` 0.9 maps `snd_rawmidi_read` failures with `from_raw_os_error(r as i32)`
/// where `r` is negative, so an idle read arrives as raw errno `-11` rather than
/// `WouldBlock`. Treat both that value and `+EAGAIN` as idle, not disconnect.
pub fn is_idle_midi_read(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    ) || matches!(err.raw_os_error(), Some(11) | Some(-11))
}

/// Open the raw MIDI node for `id`.
pub fn open_device(id: &DeviceId) -> Result<AlsaMidi> {
    AlsaMidi::open(id)
}

/// ALSA raw MIDI transport.
pub struct AlsaMidi {
    id: DeviceId,
    input: Option<Rawmidi>,
    output: Option<Rawmidi>,
    connected: bool,
}

impl AlsaMidi {
    pub fn open(id: &DeviceId) -> Result<Self> {
        let cname = CString::new(id.hw_name.as_str()).map_err(|_| Error::OpenFailed {
            path: id.hw_name.clone(),
            reason: "invalid device name".into(),
        })?;
        let input =
            Rawmidi::open(&cname, Direction::Capture, true).map_err(|e| Error::OpenFailed {
                path: format!("/dev/snd/midiC{}D{}", id.card, id.device),
                reason: e.to_string(),
            })?;
        let output =
            Rawmidi::open(&cname, Direction::Playback, true).map_err(|e| Error::OpenFailed {
                path: format!("/dev/snd/midiC{}D{}", id.card, id.device),
                reason: e.to_string(),
            })?;
        Ok(Self {
            id: id.clone(),
            input: Some(input),
            output: Some(output),
            connected: true,
        })
    }

    fn close_ports(&mut self) {
        self.connected = false;
        if let Some(input) = self.input.take() {
            let _ = input.drop();
        }
        if let Some(output) = self.output.take() {
            let _ = output.drop();
        }
    }
}

impl Drop for AlsaMidi {
    fn drop(&mut self) {
        self.close_ports();
    }
}

impl MidiTransport for AlsaMidi {
    fn write_midi(&mut self, bytes: &[u8]) -> Result<()> {
        if !self.connected {
            return Err(Error::Disconnected);
        }
        let Some(output) = self.output.as_ref() else {
            self.connected = false;
            return Err(Error::Disconnected);
        };
        let mut off = 0;
        while off < bytes.len() {
            match output.io().write(&bytes[off..]) {
                Ok(0) => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Ok(n) => off += n,
                Err(e) => {
                    self.close_ports();
                    return Err(Error::Io {
                        path: self.id.hw_name.clone(),
                        source: std::io::Error::new(std::io::ErrorKind::Other, e.to_string()),
                    });
                }
            }
        }
        Ok(())
    }

    fn read_midi(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        if !self.connected {
            return Err(Error::Disconnected);
        }
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let Some(input) = self.input.as_ref() else {
                self.connected = false;
                return Err(Error::Disconnected);
            };
            match input.io().read(buf) {
                Ok(n) => return Ok(n),
                Err(e) => {
                    if is_idle_midi_read(&e) {
                        if std::time::Instant::now() >= deadline {
                            return Ok(0);
                        }
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    self.close_ports();
                    return Err(Error::Io {
                        path: format!("/dev/snd/midiC{}D{}", self.id.card, self.id.device),
                        source: e,
                    });
                }
            }
        }
    }

    fn identity(&self) -> &DeviceId {
        &self.id
    }

    fn is_connected(&self) -> bool {
        self.connected
    }

    fn close(&mut self) {
        self.close_ports();
    }
}

/// True when `found` is the same UCX II port as `id`, possibly at a new card index.
pub fn same_port(found: &DeviceId, id: &DeviceId) -> bool {
    found.subdevice == id.subdevice
        && (found.hw_name == id.hw_name
            || (found.serial.is_some() && found.serial == id.serial)
            || (found.serial.is_none() && id.serial.is_none() && found.name == id.name))
}

/// Pick the live discovery entry for `id`. Absent cards are not opened by stale `hw:` name.
pub fn find_present_device(list: Vec<DeviceId>, id: &DeviceId) -> Option<DeviceId> {
    list.into_iter().find(|found| same_port(found, id))
}

/// Re-open the same port identity after unplug.
///
/// Discovery must list the card again. A remembered `hw:X,Y,Z` name is not opened
/// while that card is gone, because ALSA then prints `Cannot get card index`.
pub fn reopen(id: &DeviceId) -> Result<AlsaMidi> {
    let list = list_devices()?;
    let Some(found) = find_present_device(list, id) else {
        return Err(Error::NoMatchingPort);
    };
    AlsaMidi::open(&found)
}

#[cfg(test)]
mod tests {
    use super::{find_present_device, is_idle_midi_read};
    use crate::transport::DeviceId;
    use std::io::{Error, ErrorKind};

    fn port(card: i32, serial: Option<&str>, hw_name: &str) -> DeviceId {
        DeviceId {
            name: format!("Fireface UCX II ({})", serial.unwrap_or("unknown")),
            serial: serial.map(str::to_string),
            card,
            device: 0,
            subdevice: 1,
            hw_name: hw_name.into(),
        }
    }

    #[test]
    fn alsa_negative_eagain_is_idle_not_disconnect() {
        let alsa_idle = Error::from_raw_os_error(-11);
        assert_eq!(alsa_idle.raw_os_error(), Some(-11));
        assert_ne!(alsa_idle.kind(), ErrorKind::WouldBlock);
        assert!(is_idle_midi_read(&alsa_idle));
    }

    #[test]
    fn posix_eagain_and_wouldblock_are_idle() {
        assert!(is_idle_midi_read(&Error::from_raw_os_error(11)));
        assert!(is_idle_midi_read(&Error::from(ErrorKind::WouldBlock)));
        assert!(is_idle_midi_read(&Error::from(ErrorKind::TimedOut)));
    }

    #[test]
    fn real_io_errors_are_not_idle() {
        assert!(!is_idle_midi_read(&Error::from_raw_os_error(19))); // ENODEV
        assert!(!is_idle_midi_read(&Error::from_raw_os_error(5))); // EIO
        assert!(!is_idle_midi_read(&Error::from_raw_os_error(-19)));
        assert!(!is_idle_midi_read(&Error::from(ErrorKind::BrokenPipe)));
    }

    #[test]
    fn absent_card_is_not_reopened_by_stale_hw_name() {
        let remembered = port(3, Some("24215988"), "hw:3,0,1");
        assert!(find_present_device(Vec::new(), &remembered).is_none());
        let other = port(2, Some("webcam"), "hw:2,0,1");
        assert!(find_present_device(vec![other], &remembered).is_none());
    }

    #[test]
    fn present_card_is_found_after_index_change() {
        let remembered = port(3, Some("24215988"), "hw:3,0,1");
        let moved = port(4, Some("24215988"), "hw:4,0,1");
        let found = find_present_device(vec![moved.clone()], &remembered).expect("serial match");
        assert_eq!(found, moved);
    }
}
