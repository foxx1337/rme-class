//! In-memory UCX II model filled by refresh dumps and later register events.

use std::collections::HashMap;

use crate::convert::{
    ctlroom_mainout_name, decode_ui_value, dsp_load, dsp_vers, durec_position, durec_space_gb,
    enum_name, from_fixed, gain_db, meter_pair, sample_rate_from_index, scale_for, Value, CC_MIX,
    CLOCK_SOURCES, LOCK_KEYS, OPTICAL_OUT, SPDIF_OUT, STANDALONE_ARC,
};
use crate::map::{
    ctl_to_reg, input_info, output_info, reg_to_ctl, Control, InputFlags, Mapped, OutputFlags,
    Target, INPUTS, OUTPUTS, SOURCES,
};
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

/// Optional restore after refresh for fields the dump does not recover.
#[derive(Clone, Debug, Default)]
pub struct RestoreHint {
    pub playback_stereo: Option<[bool; OUTPUTS]>,
    pub playback_mute: Option<[bool; OUTPUTS]>,
    pub playback_phase: Option<[bool; OUTPUTS]>,
    pub playback_ms_proc: Option<[bool; OUTPUTS]>,
    pub playback_fx_send_db: Option<[f32; OUTPUTS]>,
    pub widths: Option<[i16; SOURCES]>,
    pub input_names: Option<[String; INPUTS]>,
    pub output_names: Option<[String; OUTPUTS]>,
}

/// EQ / dynamics / autolevel / lowcut block with UI units.
#[derive(Clone, Debug, Default)]
pub struct ChannelFx {
    pub lowcut: bool,
    pub lowcut_freq: i16,
    pub lowcut_slope: i16,
    pub eq: bool,
    pub eq_band1_type: i16,
    pub eq_band1_gain_db: f32,
    pub eq_band1_freq: i16,
    pub eq_band1_q: f32,
    pub eq_band2_gain_db: f32,
    pub eq_band2_freq: i16,
    pub eq_band2_q: f32,
    pub eq_band3_type: i16,
    pub eq_band3_gain_db: f32,
    pub eq_band3_freq: i16,
    pub eq_band3_q: f32,
    pub dynamics: bool,
    pub dynamics_gain_db: f32,
    pub dynamics_attack: i16,
    pub dynamics_release: i16,
    pub dynamics_comp_thres_db: f32,
    pub dynamics_comp_ratio: f32,
    pub dynamics_exp_thres_db: f32,
    pub dynamics_exp_ratio: f32,
    pub autolevel: bool,
    pub autolevel_max_gain_db: f32,
    pub autolevel_headroom_db: f32,
    pub autolevel_rise_time: f32,
}

/// Typed hardware input strip in UI units.
#[derive(Clone, Debug)]
pub struct InputStrip {
    pub index: u8,
    pub name: String,
    pub mute: bool,
    pub stereo: bool,
    pub width: i16,
    pub phase: bool,
    pub record: bool,
    pub playchan: i16,
    pub ms_proc: bool,
    pub fx_send_db: f32,
    pub gain_db: Option<f32>,
    pub phantom_48v: Option<bool>,
    pub reflevel: Option<i16>,
    pub reflevel_name: Option<&'static str>,
    pub autoset: Option<bool>,
    pub hi_z: Option<bool>,
    pub fx: ChannelFx,
}

impl Default for InputStrip {
    fn default() -> Self {
        Self {
            index: 0,
            name: String::new(),
            mute: false,
            stereo: false,
            width: 100,
            phase: false,
            record: false,
            playchan: 0,
            ms_proc: false,
            fx_send_db: 0.0,
            gain_db: None,
            phantom_48v: None,
            reflevel: None,
            reflevel_name: None,
            autoset: None,
            hi_z: None,
            fx: ChannelFx::default(),
        }
    }
}

/// Typed hardware output strip in UI units.
#[derive(Clone, Debug)]
pub struct OutputStrip {
    pub index: u8,
    pub name: String,
    pub volume_db: f32,
    pub pan: i16,
    pub mute: bool,
    pub stereo: bool,
    pub phase: bool,
    pub record: bool,
    pub playchan: i16,
    pub fx_return_db: f32,
    pub reflevel: Option<i16>,
    pub reflevel_name: Option<&'static str>,
    pub crossfeed: i16,
    pub volume_cal_db: f32,
    pub fx: ChannelFx,
}

impl Default for OutputStrip {
    fn default() -> Self {
        Self {
            index: 0,
            name: String::new(),
            volume_db: 0.0,
            pan: 0,
            mute: false,
            stereo: false,
            phase: false,
            record: false,
            playchan: 0,
            fx_return_db: 0.0,
            reflevel: None,
            reflevel_name: None,
            crossfeed: 0,
            volume_cal_db: 0.0,
            fx: ChannelFx::default(),
        }
    }
}

/// Playback strip. Stereo, mute, width, FX send, phase, and M/S are local-only.
/// The card does not return playback mix, FX send, phase, or M/S.
#[derive(Clone, Debug)]
pub struct PlaybackStrip {
    pub index: u8,
    pub mute: bool,
    pub stereo: bool,
    pub width: i16,
    pub phase: bool,
    pub ms_proc: bool,
    pub fx_send_db: f32,
}

impl Default for PlaybackStrip {
    fn default() -> Self {
        Self {
            index: 0,
            mute: false,
            stereo: true,
            width: 100,
            phase: false,
            ms_proc: false,
            fx_send_db: f32::NEG_INFINITY,
        }
    }
}

/// Converted global mixer blocks.
#[derive(Clone, Debug, Default)]
pub struct Globals {
    pub reverb: bool,
    pub reverb_type: i16,
    pub reverb_predelay: i16,
    pub reverb_lowcut: i16,
    pub reverb_roomscale: f32,
    pub reverb_attack: i16,
    pub reverb_hold: i16,
    pub reverb_release: i16,
    pub reverb_highcut: i16,
    pub reverb_time: f32,
    pub reverb_highdamp: i16,
    pub reverb_smooth: i16,
    pub reverb_volume_db: f32,
    pub reverb_width: f32,
    pub echo: bool,
    pub echo_type: i16,
    pub echo_delay: f32,
    pub echo_feedback: i16,
    pub echo_highcut: i16,
    pub echo_volume_db: f32,
    pub echo_width: f32,
    pub clock_source: i16,
    pub clock_source_name: Option<&'static str>,
    pub sample_rate: u32,
    pub clock_wck_out: bool,
    pub clock_wck_single: bool,
    pub clock_wck_term: bool,
    pub optical_out: i16,
    pub optical_out_name: Option<&'static str>,
    pub spdif_out: i16,
    pub spdif_out_name: Option<&'static str>,
    /// Class-compliant mode. Read-only on the card.
    pub cc_mode: bool,
    pub cc_mix: i16,
    pub cc_mix_name: Option<&'static str>,
    pub standalone_midi: bool,
    pub standalone_arc: i16,
    pub standalone_arc_name: Option<&'static str>,
    pub lock_keys: i16,
    pub lock_keys_name: Option<&'static str>,
    pub remap_keys: bool,
    pub control_room_main_out: i16,
    pub control_room_main_out_name: Option<&'static str>,
    pub control_room_main_mono: bool,
    pub control_room_mute_enable: bool,
    pub control_room_dim_reduction_db: f32,
    pub control_room_dim: bool,
    pub control_room_recall_volume_db: f32,
}

/// Complete mixer snapshot.
#[derive(Clone, Debug)]
pub struct UcxiiState {
    pub connected: bool,
    pub connection: ConnectionState,
    pub registers: HashMap<u16, i16>,
    pub inputs: [InputStrip; INPUTS],
    pub outputs: [OutputStrip; OUTPUTS],
    pub playbacks: [PlaybackStrip; OUTPUTS],
    pub mix_sends: [[MixSend; SOURCES]; OUTPUTS],
    pub globals: Globals,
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
        let mut state = Self {
            connected: false,
            connection: ConnectionState::Disconnected,
            registers: HashMap::new(),
            inputs: std::array::from_fn(|i| InputStrip {
                index: i as u8,
                name: input_names[i].clone(),
                ..InputStrip::default()
            }),
            outputs: std::array::from_fn(|i| OutputStrip {
                index: i as u8,
                name: output_names[i].clone(),
                ..OutputStrip::default()
            }),
            playbacks: std::array::from_fn(|i| PlaybackStrip {
                index: i as u8,
                ..PlaybackStrip::default()
            }),
            mix_sends: [[MixSend::default(); SOURCES]; OUTPUTS],
            globals: Globals::default(),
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
        };
        state.rebuild_ui();
        state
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
            self.rebuild_ui();
            return events;
        };
        if mapped.control == Control::Unknown {
            self.rebuild_ui();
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
        self.rebuild_ui();
        events
    }

    /// Overlay local-only restore fields the hardware dump does not recover.
    pub fn apply_restore(&mut self, hint: &RestoreHint) {
        if let Some(stereo) = hint.playback_stereo {
            for i in 0..OUTPUTS {
                self.sources.stereo[INPUTS + i] = stereo[i];
            }
        }
        if let Some(mute) = hint.playback_mute {
            for i in 0..OUTPUTS {
                self.sources.mute[INPUTS + i] = mute[i];
            }
        }
        if let Some(phase) = hint.playback_phase {
            for i in 0..OUTPUTS {
                self.sources.phase[INPUTS + i] = phase[i];
            }
        }
        if let Some(ms_proc) = hint.playback_ms_proc {
            for i in 0..OUTPUTS {
                self.sources.ms_proc[INPUTS + i] = ms_proc[i];
            }
        }
        if let Some(fx) = hint.playback_fx_send_db {
            for i in 0..OUTPUTS {
                self.playbacks[i].fx_send_db = fx[i];
            }
        }
        if let Some(widths) = hint.widths {
            self.sources.width = widths;
        }
        if let Some(names) = &hint.input_names {
            self.input_names = names.clone();
        }
        if let Some(names) = &hint.output_names {
            self.output_names = names.clone();
        }
        self.rebuild_ui();
    }

    fn ctl_raw(&self, ctl: Control, target: Target) -> Option<i16> {
        ctl_to_reg(ctl, target).ok().and_then(|reg| self.raw(reg))
    }

    fn ctl_bool(&self, ctl: Control, target: Target) -> bool {
        self.ctl_raw(ctl, target).unwrap_or(0) != 0
    }

    fn ctl_i16(&self, ctl: Control, target: Target) -> i16 {
        self.ctl_raw(ctl, target).unwrap_or(0)
    }

    fn ctl_scaled(&self, ctl: Control, target: Target) -> f32 {
        let raw = self.ctl_i16(ctl, target);
        if let Some(scale) = scale_for(ctl) {
            from_fixed(raw, scale)
        } else {
            raw as f32
        }
    }

    fn read_fx(&self, target: Target) -> ChannelFx {
        ChannelFx {
            lowcut: self.ctl_bool(Control::Lowcut, target),
            lowcut_freq: self.ctl_i16(Control::LowcutFreq, target),
            lowcut_slope: self.ctl_i16(Control::LowcutSlope, target),
            eq: self.ctl_bool(Control::Eq, target),
            eq_band1_type: self.ctl_i16(Control::EqBand1Type, target),
            eq_band1_gain_db: self.ctl_scaled(Control::EqBand1Gain, target),
            eq_band1_freq: self.ctl_i16(Control::EqBand1Freq, target),
            eq_band1_q: self.ctl_scaled(Control::EqBand1Q, target),
            eq_band2_gain_db: self.ctl_scaled(Control::EqBand2Gain, target),
            eq_band2_freq: self.ctl_i16(Control::EqBand2Freq, target),
            eq_band2_q: self.ctl_scaled(Control::EqBand2Q, target),
            eq_band3_type: self.ctl_i16(Control::EqBand3Type, target),
            eq_band3_gain_db: self.ctl_scaled(Control::EqBand3Gain, target),
            eq_band3_freq: self.ctl_i16(Control::EqBand3Freq, target),
            eq_band3_q: self.ctl_scaled(Control::EqBand3Q, target),
            dynamics: self.ctl_bool(Control::Dynamics, target),
            dynamics_gain_db: self.ctl_scaled(Control::DynamicsGain, target),
            dynamics_attack: self.ctl_i16(Control::DynamicsAttack, target),
            dynamics_release: self.ctl_i16(Control::DynamicsRelease, target),
            dynamics_comp_thres_db: self.ctl_scaled(Control::DynamicsCompThres, target),
            dynamics_comp_ratio: self.ctl_scaled(Control::DynamicsCompRatio, target),
            dynamics_exp_thres_db: self.ctl_scaled(Control::DynamicsExpThres, target),
            dynamics_exp_ratio: self.ctl_scaled(Control::DynamicsExpRatio, target),
            autolevel: self.ctl_bool(Control::Autolevel, target),
            autolevel_max_gain_db: self.ctl_scaled(Control::AutolevelMaxGain, target),
            autolevel_headroom_db: self.ctl_scaled(Control::AutolevelHeadroom, target),
            autolevel_rise_time: self.ctl_scaled(Control::AutolevelRiseTime, target),
        }
    }

    /// Rebuild typed strips, mix sends, and converted globals from registers and local state.
    pub fn rebuild_ui(&mut self) {
        for i in 0..INPUTS {
            let info = input_info(i).unwrap();
            let flags = InputFlags(info.flags);
            let target = Target::Input(i as u8);
            let reflevel = if flags.has(InputFlags::REFLEVEL) {
                self.ctl_raw(Control::InputReflevel, target)
                    .map(|v| v & 0xf)
            } else {
                None
            };
            self.inputs[i] = InputStrip {
                index: i as u8,
                name: self.input_names[i].clone(),
                mute: self.sources.mute[i] || self.ctl_bool(Control::InputMute, target),
                stereo: self.sources.stereo[i],
                width: self.sources.width[i],
                phase: self.ctl_bool(Control::InputPhase, target),
                record: self.ctl_bool(Control::InputRecord, target),
                playchan: self.ctl_i16(Control::InputPlaychan, target),
                ms_proc: self.ctl_bool(Control::InputMsProc, target),
                fx_send_db: self.ctl_scaled(Control::InputFxSend, target),
                gain_db: if flags.has(InputFlags::GAIN) {
                    self.ctl_raw(Control::InputGain, target).map(gain_db)
                } else {
                    None
                },
                phantom_48v: if flags.has(InputFlags::P48V) {
                    Some(self.ctl_bool(Control::Input48v, target))
                } else {
                    None
                },
                reflevel,
                reflevel_name: reflevel.and_then(|v| info.reflevel_names.get(v as usize).copied()),
                autoset: if flags.has(InputFlags::AUTOSET) {
                    Some(self.ctl_bool(Control::InputAutoset, target))
                } else {
                    None
                },
                hi_z: if flags.has(InputFlags::HIZ) {
                    Some(self.ctl_bool(Control::InputHiz, target))
                } else {
                    None
                },
                fx: self.read_fx(target),
            };
        }
        for o in 0..OUTPUTS {
            let info = output_info(o).unwrap();
            let flags = OutputFlags(info.flags);
            let target = Target::Output(o as u8);
            let reflevel = if flags.has(OutputFlags::REFLEVEL) {
                self.ctl_raw(Control::OutputReflevel, target)
            } else {
                None
            };
            self.outputs[o] = OutputStrip {
                index: o as u8,
                name: self.output_names[o].clone(),
                volume_db: self.ctl_scaled(Control::OutputVolume, target),
                pan: self.ctl_i16(Control::OutputPan, target),
                mute: self.ctl_bool(Control::OutputMute, target),
                stereo: self.mix.output_stereo[o],
                phase: self.ctl_bool(Control::OutputPhase, target),
                record: self.ctl_bool(Control::OutputRecord, target),
                playchan: self.ctl_i16(Control::OutputPlaychan, target),
                fx_return_db: self.ctl_scaled(Control::OutputFxReturn, target),
                reflevel,
                reflevel_name: reflevel.and_then(|v| {
                    if v >= 0 {
                        info.reflevel_names.get(v as usize).copied()
                    } else {
                        None
                    }
                }),
                crossfeed: self.ctl_i16(Control::OutputCrossfeed, target),
                volume_cal_db: self.ctl_scaled(Control::OutputVolumeCal, target),
                fx: self.read_fx(target),
            };
            let fx_send_db = self.playbacks[o].fx_send_db;
            self.playbacks[o] = PlaybackStrip {
                index: o as u8,
                mute: self.sources.mute[INPUTS + o],
                stereo: self.sources.stereo[INPUTS + o],
                width: self.sources.width[INPUTS + o],
                phase: self.sources.phase[INPUTS + o],
                ms_proc: self.sources.ms_proc[INPUTS + o],
                fx_send_db,
            };
            for s in 0..SOURCES {
                let source = if s < INPUTS {
                    MixSource::Input(s as u8)
                } else {
                    MixSource::Playback((s - INPUTS) as u8)
                };
                self.mix_sends[o][s] = self.mix_send(o as u8, source);
            }
        }
        let clock_source = self.ctl_i16(Control::ClockSource, Target::Global);
        let optical_out = self.ctl_i16(Control::HardwareOpticalOut, Target::Global);
        let spdif_out = self.ctl_i16(Control::HardwareSpdifOut, Target::Global);
        let cc_mix = self.ctl_i16(Control::HardwareCcMix, Target::Global);
        let standalone_arc = self.ctl_i16(Control::HardwareStandaloneArc, Target::Global);
        let lock_keys = self.ctl_i16(Control::HardwareLockKeys, Target::Global);
        let main_out = self.ctl_i16(Control::CtlroomMainOut, Target::Global);
        self.globals = Globals {
            reverb: self.ctl_bool(Control::Reverb, Target::Global),
            reverb_type: self.ctl_i16(Control::ReverbType, Target::Global),
            reverb_predelay: self.ctl_i16(Control::ReverbPredelay, Target::Global),
            reverb_lowcut: self.ctl_i16(Control::ReverbLowcut, Target::Global),
            reverb_roomscale: self.ctl_scaled(Control::ReverbRoomscale, Target::Global),
            reverb_attack: self.ctl_i16(Control::ReverbAttack, Target::Global),
            reverb_hold: self.ctl_i16(Control::ReverbHold, Target::Global),
            reverb_release: self.ctl_i16(Control::ReverbRelease, Target::Global),
            reverb_highcut: self.ctl_i16(Control::ReverbHighcut, Target::Global),
            reverb_time: self.ctl_scaled(Control::ReverbTime, Target::Global),
            reverb_highdamp: self.ctl_i16(Control::ReverbHighdamp, Target::Global),
            reverb_smooth: self.ctl_i16(Control::ReverbSmooth, Target::Global),
            reverb_volume_db: self.ctl_scaled(Control::ReverbVolume, Target::Global),
            reverb_width: self.ctl_scaled(Control::ReverbWidth, Target::Global),
            echo: self.ctl_bool(Control::Echo, Target::Global),
            echo_type: self.ctl_i16(Control::EchoType, Target::Global),
            echo_delay: self.ctl_scaled(Control::EchoDelay, Target::Global),
            echo_feedback: self.ctl_i16(Control::EchoFeedback, Target::Global),
            echo_highcut: self.ctl_i16(Control::EchoHighcut, Target::Global),
            echo_volume_db: self.ctl_scaled(Control::EchoVolume, Target::Global),
            echo_width: self.ctl_scaled(Control::EchoWidth, Target::Global),
            clock_source,
            clock_source_name: enum_name(CLOCK_SOURCES, clock_source),
            sample_rate: self.sample_rate,
            clock_wck_out: self.ctl_bool(Control::ClockWckOut, Target::Global),
            clock_wck_single: self.ctl_bool(Control::ClockWckSingle, Target::Global),
            clock_wck_term: self.ctl_bool(Control::ClockWckTerm, Target::Global),
            optical_out,
            optical_out_name: enum_name(OPTICAL_OUT, optical_out),
            spdif_out,
            spdif_out_name: enum_name(SPDIF_OUT, spdif_out),
            cc_mode: self.ctl_bool(Control::HardwareCcMode, Target::Global),
            cc_mix,
            cc_mix_name: enum_name(CC_MIX, cc_mix),
            standalone_midi: self.ctl_bool(Control::HardwareStandaloneMidi, Target::Global),
            standalone_arc,
            standalone_arc_name: enum_name(STANDALONE_ARC, standalone_arc),
            lock_keys,
            lock_keys_name: enum_name(LOCK_KEYS, lock_keys),
            remap_keys: self.ctl_bool(Control::HardwareRemapKeys, Target::Global),
            control_room_main_out: main_out,
            control_room_main_out_name: ctlroom_mainout_name(main_out),
            control_room_main_mono: self.ctl_bool(Control::CtlroomMainMono, Target::Global),
            control_room_mute_enable: self.ctl_bool(Control::CtlroomMuteEnable, Target::Global),
            control_room_dim_reduction_db: self
                .ctl_scaled(Control::CtlroomDimReduction, Target::Global),
            control_room_dim: self.ctl_bool(Control::CtlroomDim, Target::Global),
            control_room_recall_volume_db: self
                .ctl_scaled(Control::CtlroomRecallVolume, Target::Global),
        };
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
        assert_eq!(s.inputs[0].gain_db, Some(12.0));
        let sreg = ctl_to_reg(Control::InputStereo, Target::Input(0)).unwrap();
        s.apply_register(sreg, 1);
        assert!(s.sources.stereo[0] && s.sources.stereo[1]);
        assert!(s.inputs[0].stereo && s.inputs[1].stereo);
    }

    #[test]
    fn restore_hint_overlays_local_only_fields() {
        let mut s = UcxiiState::new();
        let mut names: [String; INPUTS] = Default::default();
        names[0] = "Vocal".into();
        let mut stereo = [true; OUTPUTS];
        stereo[0] = false;
        stereo[1] = false;
        s.apply_restore(&RestoreHint {
            playback_stereo: Some(stereo),
            input_names: Some(names),
            ..RestoreHint::default()
        });
        assert!(!s.playbacks[0].stereo);
        assert_eq!(s.inputs[0].name, "Vocal");
        assert_eq!(s.input_names[0], "Vocal");
    }

    #[test]
    fn playback_stereo_defaults_true() {
        let s = UcxiiState::new();
        assert!(s.sources.stereo[INPUTS]);
        assert!(!s.sources.stereo[0]);
    }

    #[test]
    fn rebuild_ui_converts_reverb_and_echo() {
        let mut s = UcxiiState::new();
        s.apply_register(ctl_to_reg(Control::Reverb, Target::Global).unwrap(), 1);
        s.apply_register(ctl_to_reg(Control::ReverbType, Target::Global).unwrap(), 14);
        s.apply_register(
            ctl_to_reg(Control::ReverbRoomscale, Target::Global).unwrap(),
            150,
        );
        s.apply_register(ctl_to_reg(Control::ReverbTime, Target::Global).unwrap(), 25);
        s.apply_register(
            ctl_to_reg(Control::ReverbVolume, Target::Global).unwrap(),
            (-120i16) as u16 as i16,
        );
        s.apply_register(
            ctl_to_reg(Control::ReverbWidth, Target::Global).unwrap(),
            80,
        );
        s.apply_register(ctl_to_reg(Control::Echo, Target::Global).unwrap(), 1);
        s.apply_register(ctl_to_reg(Control::EchoType, Target::Global).unwrap(), 2);
        s.apply_register(ctl_to_reg(Control::EchoDelay, Target::Global).unwrap(), 250);
        s.apply_register(ctl_to_reg(Control::EchoHighcut, Target::Global).unwrap(), 3);
        s.apply_register(
            ctl_to_reg(Control::EchoVolume, Target::Global).unwrap(),
            (-65i16) as u16 as i16,
        );
        s.apply_register(ctl_to_reg(Control::EchoWidth, Target::Global).unwrap(), 100);
        assert!(s.globals.reverb);
        assert_eq!(s.globals.reverb_type, 14);
        assert!((s.globals.reverb_roomscale - 1.50).abs() < 1e-5);
        assert!((s.globals.reverb_time - 2.5).abs() < 1e-5);
        assert!((s.globals.reverb_volume_db + 12.0).abs() < 1e-5);
        assert!((s.globals.reverb_width - 0.80).abs() < 1e-5);
        assert!(s.globals.echo);
        assert_eq!(s.globals.echo_type, 2);
        assert!((s.globals.echo_delay - 0.250).abs() < 1e-5);
        assert_eq!(s.globals.echo_highcut, 3);
        assert!((s.globals.echo_volume_db + 6.5).abs() < 1e-5);
        assert!((s.globals.echo_width - 1.00).abs() < 1e-5);
    }

    #[test]
    fn rebuild_ui_converts_control_room() {
        let mut s = UcxiiState::new();
        s.apply_register(
            ctl_to_reg(Control::CtlroomMainOut, Target::Global).unwrap(),
            -1,
        );
        s.apply_register(
            ctl_to_reg(Control::CtlroomMainMono, Target::Global).unwrap(),
            1,
        );
        s.apply_register(
            ctl_to_reg(Control::CtlroomMuteEnable, Target::Global).unwrap(),
            1,
        );
        s.apply_register(
            ctl_to_reg(Control::CtlroomDimReduction, Target::Global).unwrap(),
            (-200i16) as u16 as i16,
        );
        s.apply_register(ctl_to_reg(Control::CtlroomDim, Target::Global).unwrap(), 1);
        s.apply_register(
            ctl_to_reg(Control::CtlroomRecallVolume, Target::Global).unwrap(),
            (-65i16) as u16 as i16,
        );
        assert_eq!(s.globals.control_room_main_out, -1);
        assert_eq!(s.globals.control_room_main_out_name, Some("None"));
        assert!(s.globals.control_room_main_mono);
        assert!(s.globals.control_room_mute_enable);
        assert!((s.globals.control_room_dim_reduction_db + 20.0).abs() < 1e-5);
        assert!(s.globals.control_room_dim);
        assert!((s.globals.control_room_recall_volume_db + 6.5).abs() < 1e-5);
    }
}
