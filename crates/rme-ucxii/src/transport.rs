//! MIDI transport trait, fake device for tests, and device identity.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::error::{Error, Result};
use crate::map::{port_name_matches, DEVICE_NAME, REFRESH_REG, REFRESH_VALUE};
use crate::sysex::{
    decode_register_word, decode_rme_packet, encode_register_packet, encode_register_word,
    pack_7bit, SysExAssembler,
};

/// Identity of a discovered UCX II MIDI port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceId {
    pub name: String,
    pub serial: Option<String>,
    pub card: i32,
    pub device: i32,
    pub subdevice: i32,
    pub hw_name: String,
}

impl std::fmt::Display for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.name, self.hw_name)
    }
}

impl DeviceId {
    pub fn fake() -> Self {
        Self {
            name: DEVICE_NAME.to_string(),
            serial: Some("fake".into()),
            card: -1,
            device: 0,
            subdevice: 1,
            hw_name: "fake:ucxii".into(),
        }
    }
}

/// Bidirectional MIDI byte transport.
pub trait MidiTransport: Send {
    fn write_midi(&mut self, bytes: &[u8]) -> Result<()>;
    fn read_midi(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize>;
    fn identity(&self) -> &DeviceId;
    fn is_connected(&self) -> bool;
    fn close(&mut self);
}

/// Shared handle so tests can script a fake UCX II.
#[derive(Clone)]
pub struct FakeHandle {
    inner: Arc<Mutex<FakeInner>>,
}

struct FakeInner {
    connected: bool,
    incoming: VecDeque<u8>,
    outgoing: Vec<u8>,
    registers: HashMap<u16, u16>,
    assembler: SysExAssembler,
    echo_writes: bool,
    dump_on_refresh: bool,
}

impl FakeHandle {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(FakeInner {
                connected: true,
                incoming: VecDeque::new(),
                outgoing: Vec::new(),
                registers: HashMap::new(),
                assembler: SysExAssembler::new(),
                echo_writes: true,
                dump_on_refresh: true,
            })),
        }
    }

    pub fn disconnect(&self) {
        self.inner.lock().unwrap().connected = false;
    }

    pub fn reconnect(&self) {
        self.inner.lock().unwrap().connected = true;
    }

    pub fn set_dump_on_refresh(&self, dump: bool) {
        self.inner.lock().unwrap().dump_on_refresh = dump;
    }

    pub fn set_echo_writes(&self, echo: bool) {
        self.inner.lock().unwrap().echo_writes = echo;
    }

    pub fn inject(&self, bytes: &[u8]) {
        self.inner
            .lock()
            .unwrap()
            .incoming
            .extend(bytes.iter().copied());
    }

    pub fn inject_register(&self, reg: u16, val: u16) {
        let pkt = encode_register_packet(reg, val);
        self.inject(&pkt);
    }

    pub fn set_register(&self, reg: u16, val: u16) {
        self.inner.lock().unwrap().registers.insert(reg, val);
    }

    pub fn take_outgoing(&self) -> Vec<u8> {
        let mut g = self.inner.lock().unwrap();
        std::mem::take(&mut g.outgoing)
    }

    pub fn outgoing_packets(&self) -> Vec<Vec<u8>> {
        let bytes = self.inner.lock().unwrap().outgoing.clone();
        let mut a = SysExAssembler::new();
        a.push(&bytes)
    }

    pub fn written_registers(&self) -> Vec<(u16, u16)> {
        let mut out = Vec::new();
        for pkt in self.outgoing_packets() {
            if let Ok((0, words)) = decode_rme_packet(&pkt) {
                for w in words {
                    if let Ok((reg, val)) = decode_register_word(w) {
                        out.push((reg, val as u16));
                    }
                }
            }
        }
        out
    }

    pub fn meter_requests(&self) -> usize {
        self.outgoing_packets()
            .iter()
            .filter(|p| p.len() >= 7 && p[5] == 2)
            .count()
    }

    pub fn heartbeat_writes(&self) -> usize {
        self.written_registers()
            .iter()
            .filter(|(r, _)| *r == 0x3f00)
            .count()
    }
}

/// Fake transport that optionally echoes writes and dumps on refresh.
pub struct FakeDevice {
    id: DeviceId,
    handle: FakeHandle,
    closed: bool,
}

impl FakeDevice {
    pub fn new(handle: FakeHandle) -> Self {
        Self {
            id: DeviceId::fake(),
            handle,
            closed: false,
        }
    }

    fn process_host_writes(&self, bytes: &[u8]) {
        let mut g = self.handle.inner.lock().unwrap();
        g.outgoing.extend_from_slice(bytes);
        let frames = g.assembler.push(bytes);
        for frame in frames {
            let Ok((sub, words)) = decode_rme_packet(&frame) else {
                continue;
            };
            if sub != 0 {
                continue;
            }
            for w in words {
                let Ok((reg, val)) = decode_register_word(w) else {
                    continue;
                };
                let uval = val as u16;
                g.registers.insert(reg, uval);
                if reg == REFRESH_REG && uval == REFRESH_VALUE && g.dump_on_refresh {
                    let dump: Vec<(u16, u16)> = g.registers.iter().map(|(&r, &v)| (r, v)).collect();
                    for (r, v) in dump {
                        let pkt = encode_register_packet(r, v);
                        g.incoming.extend(pkt);
                    }
                } else if g.echo_writes && reg != REFRESH_REG {
                    let pkt = encode_register_packet(reg, uval);
                    g.incoming.extend(pkt);
                }
            }
        }
    }
}

impl MidiTransport for FakeDevice {
    fn write_midi(&mut self, bytes: &[u8]) -> Result<()> {
        if self.closed || !self.handle.inner.lock().unwrap().connected {
            return Err(Error::Disconnected);
        }
        self.process_host_writes(bytes);
        Ok(())
    }

    fn read_midi(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            {
                if self.closed {
                    return Err(Error::Disconnected);
                }
                let mut g = self.handle.inner.lock().unwrap();
                if !g.connected {
                    return Err(Error::Disconnected);
                }
                if !g.incoming.is_empty() {
                    let n = buf.len().min(g.incoming.len());
                    for i in 0..n {
                        buf[i] = g.incoming.pop_front().unwrap();
                    }
                    return Ok(n);
                }
            }
            if std::time::Instant::now() >= deadline {
                return Ok(0);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn identity(&self) -> &DeviceId {
        &self.id
    }

    fn is_connected(&self) -> bool {
        !self.closed && self.handle.inner.lock().unwrap().connected
    }

    fn close(&mut self) {
        self.closed = true;
    }
}

/// Encode a meter payload of `n` channels (rms lo, rms hi, peak) for tests.
pub fn encode_meter_packet(subid: u8, channels: &[(u64, u32)]) -> Vec<u8> {
    let mut payload = Vec::new();
    for &(rms, peak) in channels {
        payload.extend_from_slice(&pack_7bit(rms as u32));
        payload.extend_from_slice(&pack_7bit((rms >> 32) as u32));
        payload.extend_from_slice(&pack_7bit(peak));
    }
    crate::sysex::encode_packet(subid, &payload)
}

/// Build a dump packet containing many registers.
pub fn encode_register_dump(regs: &[(u16, u16)]) -> Vec<u8> {
    let mut payload = Vec::new();
    for &(reg, val) in regs {
        payload.extend_from_slice(&pack_7bit(encode_register_word(reg, val)));
    }
    crate::sysex::encode_packet(0, &payload)
}

pub fn name_matches_id(id: &DeviceId) -> bool {
    port_name_matches(&id.name)
}
