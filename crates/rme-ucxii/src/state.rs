//! In-memory UCX II model filled by refresh dumps and later register events.

use std::collections::HashMap;

use crate::convert::{
    decode_ui_value, dsp_load, dsp_vers, durec_position, durec_space_gb, meter_pair,
    sample_rate_from_index, Value,
};
use crate::map::{input_info, output_info, reg_to_ctl, Control, Mapped, INPUTS, OUTPUTS, SOURCES};
use crate::mix::{apply_newmix, mix_send_for, MixMatrix, MixSend, SourceFlags};

/// Connection status reported to the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Connected,
    Disconnected,
    Reconnecting,
}

/// Which meter streams the UI currently needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeterDemand {
    pub channel_meters: bool,
    pub dynamics_meters: bool,
    pub autolevel_meters: bool,
    pub durec_status: bool,
}

impl MeterDemand {
    pub fn any_channel(self) -> bool {
        self.channel_meters
    }

    pub fn is_empty(self) -> bool {
        !self.channel_meters
            && !self.dynamics_meters
            && !self.autolevel_meters
            && !self.durec_status
    }
}

/// Mix source: hardware input or playback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixSource {
    Input(u8),
    Playback(u8),
}

impl MixSource {
    pub fn index(self) -> usize {
        match self {
            MixSource::Input(i) => i as usize,
            MixSource::Playback(i) => INPUTS + i as usize,
        }
    }
}

/// Peak/RMS meters for one channel.
#[derive(Clone, Copy, Debug)]
pub struct ChannelMeters {
    pub peak_db: f32,
    pub rms_db: f32,
    pub peak_fx_db: f32,
    pub rms_fx_db: f32,
    pub clip: bool,
}

impl Default for ChannelMeters {
    fn default() -> Self {
        Self {
            peak_db: f32::NEG_INFINITY,
            rms_db: f32::NEG_INFINITY,
            peak_fx_db: f32::NEG_INFINITY,
            rms_fx_db: f32::NEG_INFINITY,
            clip: false,
        }
    }
}

/// One DURec file assembled from index/name/info/length registers.
#[derive(Clone, Debug, Default)]
pub struct DurecFile {
    pub name: String,
    pub samplerate: u32,
    pub channels: u8,
    pub length: u16,
}

/// DURec panel state.
#[derive(Clone, Debug)]
pub struct DurecState {
    pub status: i16,
    pub position: i32,
    pub time: i16,
    pub usb_load: u8,
    pub usb_errors: u8,
    pub total_space_gb: f32,
    pub free_space_gb: f32,
    pub files: Vec<DurecFile>,
    pub file: i16,
    pub record_time: u16,
    pub index: i16,
    pub next: i16,
    pub playmode: i16,
}

impl Default for DurecState {
    fn default() -> Self {
        Self {
            status: 0,
            position: 0,
            time: 0,
            usb_load: 0,
            usb_errors: 0,
            total_space_gb: 0.0,
            free_space_gb: 0.0,
            files: Vec::new(),
            file: 0,
            record_time: 0,
            index: -1,
            next: 0,
            playmode: 0,
        }
    }
}

/// DURec transport commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DurecCommand {
    Play,
    Stop,
    Record,
    Delete(u16),
    Select(u16),
    Seek(u16),
    PlayMode(u16),
}

/// Events delivered to UI subscribers.
#[derive(Clone, Debug)]
pub enum Event {
    Register {
        control: Control,
        mapped: Mapped,
        raw: i16,
        value: Value,
    },
    Mix {
        output: u8,
        source: MixSource,
        send: MixSend,
    },
    Meters,
    Durec,
    Connection(ConnectionState),
    StaleWrite {
        reg: u16,
    },
    Refreshed,
}

/// Complete mixer snapshot.
#[derive(Clone, Debug)]
pub struct UcxiiState {
    pub connected: bool,
    pub connection: ConnectionState,
    pub registers: HashMap<u16, i16>,
    pub input_names: [String; INPUTS],
    pub output_names: [String; OUTPUTS],
    pub sources: SourceFlags,
    pub mix: MixMatrix,
    pub durec: DurecState,
    pub dsp_vers: i32,
    pub dsp_load: i32,
    pub dsp_avail: i16,
    pub dsp_status: i16,
    pub arc_delta: i16,
    pub input_meters: [ChannelMeters; INPUTS],
    pub playback_meters: [ChannelMeters; OUTPUTS],
    pub output_meters: [ChannelMeters; OUTPUTS],
    pub input_peak_pre: [u32; 22],
    pub input_rms_pre: [u64; 22],
    pub output_peak_pre: [u32; 22],
    pub output_rms_pre: [u64; 22],
    pub dynamics_meters: [u8; SOURCES],
    pub autolevel_meters: [u8; SOURCES],
    pub meter_demand: MeterDemand,
    pub sample_rate: u32,
}

impl Default for UcxiiState {
    fn default() -> Self {
        let mut input_names: [String; INPUTS] = Default::default();
        let mut output_names: [String; OUTPUTS] = Default::default();
        for i in 0..INPUTS {
            input_names[i] = input_info(i).unwrap().name.to_string();
        }
        for i in 0..OUTPUTS {
            output_names[i] = output_info(i).unwrap().name.to_string();
        }
        Self {
            connected: false,
            connection: ConnectionState::Disconnected,
            registers: HashMap::new(),
            input_names,
            output_names,
            sources: SourceFlags::default(),
            mix: MixMatrix::default(),
            durec: DurecState::default(),
            dsp_vers: -1,
            dsp_load: -1,
            dsp_avail: 0,
            dsp_status: 0,
            arc_delta: 0,
            input_meters: [ChannelMeters::default(); INPUTS],
            playback_meters: [ChannelMeters::default(); OUTPUTS],
            output_meters: [ChannelMeters::default(); OUTPUTS],
            input_peak_pre: [0; 22],
            input_rms_pre: [0; 22],
            output_peak_pre: [0; 22],
            output_rms_pre: [0; 22],
            dynamics_meters: [0; SOURCES],
            autolevel_meters: [0; SOURCES],
            meter_demand: MeterDemand::default(),
            sample_rate: 0,
        }
    }
}

impl UcxiiState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply one hardware register. Returns events to emit.
    pub fn apply_register(&mut self, reg: u16, val: i16) -> Vec<Event> {
        self.registers.insert(reg, val);
        let mut events = Vec::new();

        if (reg.wrapping_sub(0x3200) as u32) < (SOURCES as u32 * 8) {
            self.apply_name_reg(reg, val);
        }

        let Some(mapped) = reg_to_ctl(reg) else {
            return events;
        };
        if mapped.control == Control::Unknown {
            return events;
        }

        match mapped.control {
            Control::InputStereo => {
                if let Some(i) = mapped.input {
                    let pair = (i as usize) & !1;
                    if pair + 1 < INPUTS {
                        self.sources.stereo[pair] = val != 0;
                        self.sources.stereo[pair + 1] = val != 0;
                    }
                }
            }
            Control::OutputStereo => {
                if let Some(o) = mapped.output {
                    let pair = (o as usize) & !1;
                    if pair + 1 < OUTPUTS {
                        self.mix.output_stereo[pair] = val != 0;
                        self.mix.output_stereo[pair + 1] = val != 0;
                    }
                }
            }
            Control::InputMute => {
                if let Some(i) = mapped.input {
                    self.apply_input_mute(i as usize, val != 0);
                }
            }
            Control::Mix => {
                if let (Some(out), Some(inn)) = (mapped.output, mapped.input) {
                    if let Some(send) = apply_newmix(
                        &mut self.mix,
                        &mut self.sources,
                        out as usize,
                        inn as usize,
                        val,
                    ) {
                        events.push(Event::Mix {
                            output: out,
                            source: MixSource::Input(inn),
                            send,
                        });
                    }
                }
            }
            Control::ClockSamplerate => {
                self.sample_rate = sample_rate_from_index(val);
            }
            Control::HardwareDspVerLoad => {
                self.dsp_load = dsp_load(val) as i32;
                self.dsp_vers = dsp_vers(val) as i32;
            }
            Control::HardwareDspAvail => self.dsp_avail = val,
            Control::HardwareDspStatus => self.dsp_status = val,
            Control::HardwareArcDelta => self.arc_delta = val,
            Control::DynamicsMeter => {
                let (a, b) = meter_pair(val);
                if let Some(i) = mapped.input {
                    let i = i as usize;
                    if i < SOURCES {
                        self.dynamics_meters[i] = a;
                    }
                    if i + 1 < SOURCES {
                        self.dynamics_meters[i + 1] = b;
                    }
                } else if let Some(o) = mapped.output {
                    let i = INPUTS + o as usize;
                    if i < SOURCES {
                        self.dynamics_meters[i] = a;
                    }
                    if i + 1 < SOURCES {
                        self.dynamics_meters[i + 1] = b;
                    }
                }
            }
            Control::AutolevelMeter => {
                let (a, b) = meter_pair(val);
                if let Some(i) = mapped.input {
                    let i = i as usize;
                    if i < SOURCES {
                        self.autolevel_meters[i] = a;
                    }
                    if i + 1 < SOURCES {
                        self.autolevel_meters[i + 1] = b;
                    }
                } else if let Some(o) = mapped.output {
                    let i = INPUTS + o as usize;
                    if i < SOURCES {
                        self.autolevel_meters[i] = a;
                    }
                    if i + 1 < SOURCES {
                        self.autolevel_meters[i + 1] = b;
                    }
                }
            }
            Control::DurecStatus => {
                self.durec.status = val & 0xf;
                self.durec.position = durec_position(val);
                events.push(Event::Durec);
            }
            Control::DurecTime => {
                self.durec.time = val;
                events.push(Event::Durec);
            }
            Control::DurecUsbLoad => {
                self.durec.usb_load = ((val as u16) >> 8) as u8;
                self.durec.usb_errors = (val as u16 & 0xff) as u8;
                events.push(Event::Durec);
            }
            Control::DurecTotalSpace => {
                self.durec.total_space_gb = durec_space_gb(val);
                events.push(Event::Durec);
            }
            Control::DurecFreeSpace => {
                self.durec.free_space_gb = durec_space_gb(val);
                events.push(Event::Durec);
            }
            Control::DurecNumFiles => {
                let n = val.max(0) as usize;
                self.durec.files.resize(n, DurecFile::default());
                events.push(Event::Durec);
            }
            Control::DurecFile => self.durec.file = val,
            Control::DurecNext => {
                let next = (((val as u16) & 0xfff) ^ 0x800) as i32 - 0x800;
                self.durec.next = next as i16;
                self.durec.playmode = ((val as u16) >> 12) as i16;
                events.push(Event::Durec);
            }
            Control::DurecRecordTime => {
                self.durec.record_time = val as u16;
                events.push(Event::Durec);
            }
            Control::DurecIndex => {
                if val >= 0 {
                    let idx = val as usize;
                    if idx + 1 > self.durec.files.len() {
                        self.durec.files.resize(idx + 1, DurecFile::default());
                    }
                    self.durec.index = val;
                }
            }
            Control::DurecName0
            | Control::DurecName1
            | Control::DurecName2
            | Control::DurecName3 => {
                self.apply_durec_name(mapped.control, val);
                events.push(Event::Durec);
            }
            Control::DurecInfo => {
                if self.durec.index >= 0 {
                    let idx = self.durec.index as usize;
                    if idx < self.durec.files.len() {
                        self.durec.files[idx].samplerate = sample_rate_from_index(val & 0xff);
                        self.durec.files[idx].channels = ((val as u16) >> 8) as u8;
                    }
                }
                events.push(Event::Durec);
            }
            Control::DurecLength => {
                if self.durec.index >= 0 {
                    let idx = self.durec.index as usize;
                    if idx < self.durec.files.len() {
                        self.durec.files[idx].length = val as u16;
                    }
                }
                events.push(Event::Durec);
            }
            _ => {}
        }

        events.push(Event::Register {
            control: mapped.control,
            mapped,
            raw: val,
            value: decode_ui_value(mapped.control, val),
        });
        events
    }

    fn apply_name_reg(&mut self, reg: u16, val: i16) {
        let rel = reg - 0x3200;
        let ch = (rel >> 3) as usize;
        let off = ((rel & 7) * 2) as usize;
        if off >= 12 {
            return;
        }
        let bytes = (val as u16).to_le_bytes();
        let slot = if ch < INPUTS {
            &mut self.input_names[ch]
        } else if ch < SOURCES {
            &mut self.output_names[ch - INPUTS]
        } else {
            return;
        };
        let mut buf = [0u8; 12];
        let cur = slot.as_bytes();
        let n = cur.len().min(12);
        buf[..n].copy_from_slice(&cur[..n]);
        if off < 12 {
            buf[off] = bytes[0];
        }
        if off + 1 < 12 {
            buf[off + 1] = bytes[1];
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(12);
        *slot = String::from_utf8_lossy(&buf[..end]).into_owned();
    }

    fn apply_durec_name(&mut self, ctl: Control, val: i16) {
        if self.durec.index < 0 {
            return;
        }
        let idx = self.durec.index as usize;
        if idx >= self.durec.files.len() {
            return;
        }
        let off = match ctl {
            Control::DurecName0 => 0,
            Control::DurecName1 => 2,
            Control::DurecName2 => 4,
            Control::DurecName3 => 6,
            _ => return,
        };
        let mut buf = [0u8; 8];
        let cur = self.durec.files[idx].name.as_bytes();
        let n = cur.len().min(8);
        buf[..n].copy_from_slice(&cur[..n]);
        let b = (val as u16).to_le_bytes();
        buf[off] = b[0];
        buf[off + 1] = b[1];
        let end = buf.iter().position(|&x| x == 0).unwrap_or(8);
        self.durec.files[idx].name = String::from_utf8_lossy(&buf[..end]).into_owned();
    }

    fn apply_input_mute(&mut self, mut i: usize, mute: bool) {
        if i >= INPUTS {
            return;
        }
        if self.sources.stereo[i] && i & 1 == 1 {
            i -= 1;
        }
        self.sources.mute[i] = mute;
        if self.sources.stereo[i] && i + 1 < SOURCES {
            self.sources.mute[i + 1] = mute;
        }
    }

    /// Mix send from the linear matrix.
    pub fn mix_send(&self, output: u8, source: MixSource) -> MixSend {
        mix_send_for(&self.mix, &self.sources, output as usize, source.index())
    }

    pub fn raw(&self, reg: u16) -> Option<i16> {
        self.registers.get(&reg).copied()
    }
}

/// Pack a channel name into six little-endian 16-bit register values.
pub fn pack_name(name: &str) -> [u16; 6] {
    let mut buf = [0u8; 12];
    let bytes = name.as_bytes();
    let n = bytes.len().min(11);
    buf[..n].copy_from_slice(&bytes[..n]);
    let mut out = [0u16; 6];
    for i in 0..6 {
        out[i] = u16::from_le_bytes([buf[i * 2], buf[i * 2 + 1]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::ctl_to_reg;
    use crate::map::Target;

    #[test]
    fn name_packing() {
        let words = pack_name("Mic 1");
        let mut bytes = [0u8; 12];
        for i in 0..6 {
            let b = words[i].to_le_bytes();
            bytes[i * 2] = b[0];
            bytes[i * 2 + 1] = b[1];
        }
        assert_eq!(&bytes[..5], b"Mic 1");
        assert_eq!(bytes[5], 0);
    }

    #[test]
    fn apply_gain_and_stereo() {
        let mut s = UcxiiState::new();
        let reg = ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap();
        let ev = s.apply_register(reg, 120);
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Register {
                control: Control::InputGain,
                raw: 120,
                ..
            }
        )));
        let sreg = ctl_to_reg(Control::InputStereo, Target::Input(0)).unwrap();
        s.apply_register(sreg, 1);
        assert!(s.sources.stereo[0] && s.sources.stereo[1]);
    }

    #[test]
    fn playback_stereo_defaults_true() {
        let s = UcxiiState::new();
        assert!(s.sources.stereo[INPUTS]);
        assert!(!s.sources.stereo[0]);
    }
}
