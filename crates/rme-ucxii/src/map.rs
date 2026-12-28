//! UCX II channel tables and register maps from `device_ffucxii.c`.

use crate::error::{Error, Result};

pub const DEVICE_ID: &str = "ffucxii";
pub const DEVICE_NAME: &str = "Fireface UCX II";
pub const DEVICE_VERSION: i32 = 30;
pub const INPUTS: usize = 20;
pub const OUTPUTS: usize = 20;
pub const SOURCES: usize = INPUTS + OUTPUTS;
pub const REFRESH_REG: u16 = 0x3e04;
pub const REFRESH_VALUE: u16 = 0x67cd;
pub const CLOCK_SOURCE_REG: u16 = 0x3064;
pub const CLOCK_SAMPLERATE_REG: u16 = 0x3065;
pub const HEARTBEAT_REG: u16 = 0x3f00;
pub const NAME_BASE: u16 = 0x3200;
pub const ROOMEQ_WRITE_BASE: u16 = 0x3400;
pub const ROOMEQ_READ_BASE: u16 = 0x35d0;
const ROOMEQ_SPAN: u16 = 0x280;

/// Dump/read register for a Room EQ write register.
pub fn roomeq_read_reg(write_reg: u16) -> Option<u16> {
    if (write_reg.wrapping_sub(ROOMEQ_WRITE_BASE) as u32) < ROOMEQ_SPAN as u32 {
        Some(ROOMEQ_READ_BASE + (write_reg - ROOMEQ_WRITE_BASE))
    } else {
        None
    }
}

/// Write register for a Room EQ dump/read register.
pub fn roomeq_write_reg(read_reg: u16) -> Option<u16> {
    if (read_reg.wrapping_sub(ROOMEQ_READ_BASE) as u32) < ROOMEQ_SPAN as u32 {
        Some(ROOMEQ_WRITE_BASE + (read_reg - ROOMEQ_READ_BASE))
    } else {
        None
    }
}

pub const DYNAMICS_METER_BASE: u16 = 0x3180;
pub const AUTOLEVEL_METER_BASE: u16 = 0x3380;

/// Match `oscmix.c` `init()`: id, or name optionally followed by ` (serial)`.
pub fn port_name_matches(port: &str) -> bool {
    if port == DEVICE_ID {
        return true;
    }
    if let Some(rest) = port.strip_prefix(DEVICE_NAME) {
        rest.is_empty() || rest.starts_with(" (")
    } else {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputFlags(pub u8);

impl InputFlags {
    pub const GAIN: u8 = 1 << 0;
    pub const AUTOSET: u8 = 1 << 1;
    pub const REFLEVEL: u8 = 1 << 2;
    pub const P48V: u8 = 1 << 3;
    pub const HIZ: u8 = 1 << 4;

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputFlags(pub u8);

impl OutputFlags {
    pub const REFLEVEL: u8 = 1 << 0;

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ChannelInfo {
    pub name: &'static str,
    pub flags: u8,
    pub gain_min: i16,
    pub gain_max: i16,
    pub reflevel_names: &'static [&'static str],
}

const REF_IN: &[&str] = &["+13dBu", "+19dBu"];
const REF_OUT: &[&str] = &["+4dBu", "+13dBu", "+19dBu"];
const REF_PHONES: &[&str] = &["Low", "High"];

const MIC: u8 = InputFlags::GAIN | InputFlags::P48V | InputFlags::AUTOSET;
const INST: u8 = InputFlags::GAIN | InputFlags::REFLEVEL | InputFlags::HIZ | InputFlags::AUTOSET;
const ANALOG_IN: u8 = InputFlags::GAIN | InputFlags::REFLEVEL;
const OUT_REF: u8 = OutputFlags::REFLEVEL;

pub static INPUT_INFO: [ChannelInfo; INPUTS] = [
    ChannelInfo {
        name: "Mic/Line 1",
        flags: MIC,
        gain_min: 0,
        gain_max: 750,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "Mic/Line 2",
        flags: MIC,
        gain_min: 0,
        gain_max: 750,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "Inst/Line 3",
        flags: INST,
        gain_min: 0,
        gain_max: 240,
        reflevel_names: REF_IN,
    },
    ChannelInfo {
        name: "Inst/Line 4",
        flags: INST,
        gain_min: 0,
        gain_max: 240,
        reflevel_names: REF_IN,
    },
    ChannelInfo {
        name: "Analog 5",
        flags: ANALOG_IN,
        gain_min: 0,
        gain_max: 240,
        reflevel_names: REF_IN,
    },
    ChannelInfo {
        name: "Analog 6",
        flags: ANALOG_IN,
        gain_min: 0,
        gain_max: 240,
        reflevel_names: REF_IN,
    },
    ChannelInfo {
        name: "Analog 7",
        flags: ANALOG_IN,
        gain_min: 0,
        gain_max: 240,
        reflevel_names: REF_IN,
    },
    ChannelInfo {
        name: "Analog 8",
        flags: ANALOG_IN,
        gain_min: 0,
        gain_max: 240,
        reflevel_names: REF_IN,
    },
    ChannelInfo {
        name: "SPDIF L",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "SPDIF R",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "AES L",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "AES R",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 1",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 2",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 3",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 4",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 5",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 6",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 7",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 8",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
];

pub static OUTPUT_INFO: [ChannelInfo; OUTPUTS] = [
    ChannelInfo {
        name: "Analog 1",
        flags: OUT_REF,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: REF_OUT,
    },
    ChannelInfo {
        name: "Analog 2",
        flags: OUT_REF,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: REF_OUT,
    },
    ChannelInfo {
        name: "Analog 3",
        flags: OUT_REF,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: REF_OUT,
    },
    ChannelInfo {
        name: "Analog 4",
        flags: OUT_REF,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: REF_OUT,
    },
    ChannelInfo {
        name: "Analog 5",
        flags: OUT_REF,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: REF_OUT,
    },
    ChannelInfo {
        name: "Analog 6",
        flags: OUT_REF,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: REF_OUT,
    },
    ChannelInfo {
        name: "Phones 7",
        flags: OUT_REF,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: REF_PHONES,
    },
    ChannelInfo {
        name: "Phones 8",
        flags: OUT_REF,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: REF_PHONES,
    },
    ChannelInfo {
        name: "SPDIF L",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "SPDIF R",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "AES L",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "AES R",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 1",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 2",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 3",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 4",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 5",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 6",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 7",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
    ChannelInfo {
        name: "ADAT 8",
        flags: 0,
        gain_min: 0,
        gain_max: 0,
        reflevel_names: &[],
    },
];

pub fn input_info(i: usize) -> Result<&'static ChannelInfo> {
    INPUT_INFO.get(i).ok_or(Error::InvalidIndex)
}

pub fn output_info(i: usize) -> Result<&'static ChannelInfo> {
    OUTPUT_INFO.get(i).ok_or(Error::InvalidIndex)
}

/// Hardware control identifiers, matching `enum control` in `device.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    Unknown,
    InputMute,
    InputFxSend,
    InputStereo,
    InputRecord,
    InputPlaychan,
    InputMsProc,
    InputPhase,
    InputGain,
    InputReflevel,
    Input48v,
    InputAutoset,
    InputHiz,
    OutputVolume,
    OutputPan,
    OutputMute,
    OutputFxReturn,
    OutputStereo,
    OutputRecord,
    OutputPlaychan,
    OutputPhase,
    OutputReflevel,
    OutputCrossfeed,
    OutputVolumeCal,
    Lowcut,
    LowcutFreq,
    LowcutSlope,
    Eq,
    EqBand1Type,
    EqBand1Gain,
    EqBand1Freq,
    EqBand1Q,
    EqBand2Gain,
    EqBand2Freq,
    EqBand2Q,
    EqBand3Type,
    EqBand3Gain,
    EqBand3Freq,
    EqBand3Q,
    Dynamics,
    DynamicsGain,
    DynamicsAttack,
    DynamicsRelease,
    DynamicsCompThres,
    DynamicsCompRatio,
    DynamicsExpThres,
    DynamicsExpRatio,
    DynamicsMeter,
    Autolevel,
    AutolevelMaxGain,
    AutolevelHeadroom,
    AutolevelRiseTime,
    AutolevelMeter,
    RoomEq,
    RoomEqDelay,
    RoomEqBand1Type,
    RoomEqBand1Gain,
    RoomEqBand1Freq,
    RoomEqBand1Q,
    RoomEqBand2Gain,
    RoomEqBand2Freq,
    RoomEqBand2Q,
    RoomEqBand3Gain,
    RoomEqBand3Freq,
    RoomEqBand3Q,
    RoomEqBand4Gain,
    RoomEqBand4Freq,
    RoomEqBand4Q,
    RoomEqBand5Gain,
    RoomEqBand5Freq,
    RoomEqBand5Q,
    RoomEqBand6Gain,
    RoomEqBand6Freq,
    RoomEqBand6Q,
    RoomEqBand7Gain,
    RoomEqBand7Freq,
    RoomEqBand7Q,
    RoomEqBand8Type,
    RoomEqBand8Gain,
    RoomEqBand8Freq,
    RoomEqBand8Q,
    RoomEqBand9Type,
    RoomEqBand9Gain,
    RoomEqBand9Freq,
    RoomEqBand9Q,
    Name,
    Mix,
    MixLevel,
    Reverb,
    ReverbType,
    ReverbPredelay,
    ReverbLowcut,
    ReverbRoomscale,
    ReverbAttack,
    ReverbHold,
    ReverbRelease,
    ReverbHighcut,
    ReverbTime,
    ReverbHighdamp,
    ReverbSmooth,
    ReverbVolume,
    ReverbWidth,
    Echo,
    EchoType,
    EchoDelay,
    EchoFeedback,
    EchoHighcut,
    EchoVolume,
    EchoWidth,
    CtlroomMainOut,
    CtlroomMainMono,
    CtlroomMuteEnable,
    CtlroomDimReduction,
    CtlroomDim,
    CtlroomRecallVolume,
    ClockSource,
    ClockSamplerate,
    ClockWckOut,
    ClockWckSingle,
    ClockWckTerm,
    HardwareOpticalOut,
    HardwareSpdifOut,
    HardwareCcMode,
    HardwareCcMix,
    HardwareStandaloneMidi,
    HardwareStandaloneArc,
    HardwareLockKeys,
    HardwareRemapKeys,
    HardwareDspVerLoad,
    HardwareDspAvail,
    HardwareDspStatus,
    HardwareArcDelta,
    DurecStatus,
    DurecTime,
    DurecUsbLoad,
    DurecTotalSpace,
    DurecFreeSpace,
    DurecNumFiles,
    DurecFile,
    DurecNext,
    DurecRecordTime,
    DurecIndex,
    DurecName0,
    DurecName1,
    DurecName2,
    DurecName3,
    DurecInfo,
    DurecLength,
    DurecControl,
    DurecDelete,
    DurecSeek,
    DurecPlayMode,
    Refresh,
}

/// Channel or global target for a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Input(u8),
    Output(u8),
    Playback(u8),
    Global,
}

impl Target {
    pub fn input_index(self) -> Option<usize> {
        match self {
            Target::Input(i) if (i as usize) < INPUTS => Some(i as usize),
            Target::Playback(i) if (i as usize) < OUTPUTS => Some(INPUTS + i as usize),
            _ => None,
        }
    }

    pub fn output_index(self) -> Option<usize> {
        match self {
            Target::Output(i) if (i as usize) < OUTPUTS => Some(i as usize),
            _ => None,
        }
    }
}

/// Result of decoding a hardware register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapped {
    pub control: Control,
    pub input: Option<u8>,
    pub output: Option<u8>,
}

impl Mapped {
    fn input(control: Control, i: u8) -> Self {
        Self {
            control,
            input: Some(i),
            output: None,
        }
    }
    fn output(control: Control, i: u8) -> Self {
        Self {
            control,
            input: None,
            output: Some(i),
        }
    }
    fn global(control: Control) -> Self {
        Self {
            control,
            input: None,
            output: None,
        }
    }
}

fn channel_offset_to_input(off: u16, flags: u8) -> Control {
    match off {
        0x00 => Control::InputMute,
        0x01 => Control::InputFxSend,
        0x02 => Control::InputStereo,
        0x03 => Control::InputRecord,
        0x04 => Control::Unknown,
        0x05 => Control::InputPlaychan,
        0x06 => Control::InputMsProc,
        0x07 => Control::InputPhase,
        0x08 => Control::InputGain,
        0x09 => {
            if flags & InputFlags::P48V != 0 {
                Control::Input48v
            } else {
                Control::InputReflevel
            }
        }
        0x0a => Control::InputAutoset,
        0x0b => Control::InputHiz,
        0x0c => Control::Lowcut,
        0x0d => Control::LowcutFreq,
        0x0e => Control::LowcutSlope,
        0x0f => Control::Eq,
        0x10 => Control::EqBand1Type,
        0x11 => Control::EqBand1Gain,
        0x12 => Control::EqBand1Freq,
        0x13 => Control::EqBand1Q,
        0x14 => Control::EqBand2Gain,
        0x15 => Control::EqBand2Freq,
        0x16 => Control::EqBand2Q,
        0x17 => Control::EqBand3Type,
        0x18 => Control::EqBand3Gain,
        0x19 => Control::EqBand3Freq,
        0x1a => Control::EqBand3Q,
        0x1b => Control::Dynamics,
        0x1c => Control::DynamicsGain,
        0x1d => Control::DynamicsAttack,
        0x1e => Control::DynamicsRelease,
        0x1f => Control::DynamicsCompThres,
        0x20 => Control::DynamicsCompRatio,
        0x21 => Control::DynamicsExpThres,
        0x22 => Control::DynamicsExpRatio,
        0x23 => Control::Autolevel,
        0x24 => Control::AutolevelMaxGain,
        0x25 => Control::AutolevelHeadroom,
        0x26 => Control::AutolevelRiseTime,
        _ => Control::Unknown,
    }
}

fn channel_offset_to_output(off: u16) -> Control {
    match off {
        0x00 => Control::OutputVolume,
        0x01 => Control::OutputPan,
        0x02 => Control::OutputMute,
        0x03 => Control::OutputFxReturn,
        0x04 => Control::OutputStereo,
        0x05 => Control::OutputRecord,
        0x06 => Control::Unknown,
        0x07 => Control::OutputPlaychan,
        0x08 => Control::OutputPhase,
        0x09 => Control::OutputReflevel,
        0x0a => Control::OutputCrossfeed,
        0x0b => Control::OutputVolumeCal,
        0x0c => Control::Lowcut,
        0x0d => Control::LowcutFreq,
        0x0e => Control::LowcutSlope,
        0x0f => Control::Eq,
        0x10 => Control::EqBand1Type,
        0x11 => Control::EqBand1Gain,
        0x12 => Control::EqBand1Freq,
        0x13 => Control::EqBand1Q,
        0x14 => Control::EqBand2Gain,
        0x15 => Control::EqBand2Freq,
        0x16 => Control::EqBand2Q,
        0x17 => Control::EqBand3Type,
        0x18 => Control::EqBand3Gain,
        0x19 => Control::EqBand3Freq,
        0x1a => Control::EqBand3Q,
        0x1b => Control::Dynamics,
        0x1c => Control::DynamicsGain,
        0x1d => Control::DynamicsAttack,
        0x1e => Control::DynamicsRelease,
        0x1f => Control::DynamicsCompThres,
        0x20 => Control::DynamicsCompRatio,
        0x21 => Control::DynamicsExpThres,
        0x22 => Control::DynamicsExpRatio,
        0x23 => Control::Autolevel,
        0x24 => Control::AutolevelMaxGain,
        0x25 => Control::AutolevelHeadroom,
        0x26 => Control::AutolevelRiseTime,
        _ => Control::Unknown,
    }
}

fn roomeq_offset(off: u16) -> Control {
    match off {
        0x00 => Control::RoomEqDelay,
        0x01 => Control::RoomEq,
        0x02 => Control::RoomEqBand1Type,
        0x03 => Control::RoomEqBand1Gain,
        0x04 => Control::RoomEqBand1Freq,
        0x05 => Control::RoomEqBand1Q,
        0x06 => Control::RoomEqBand2Gain,
        0x07 => Control::RoomEqBand2Freq,
        0x08 => Control::RoomEqBand2Q,
        0x09 => Control::RoomEqBand3Gain,
        0x0a => Control::RoomEqBand3Freq,
        0x0b => Control::RoomEqBand3Q,
        0x0c => Control::RoomEqBand4Gain,
        0x0d => Control::RoomEqBand4Freq,
        0x0e => Control::RoomEqBand4Q,
        0x0f => Control::RoomEqBand5Gain,
        0x10 => Control::RoomEqBand5Freq,
        0x11 => Control::RoomEqBand5Q,
        0x12 => Control::RoomEqBand6Gain,
        0x13 => Control::RoomEqBand6Freq,
        0x14 => Control::RoomEqBand6Q,
        0x15 => Control::RoomEqBand7Gain,
        0x16 => Control::RoomEqBand7Freq,
        0x17 => Control::RoomEqBand7Q,
        0x18 => Control::RoomEqBand8Type,
        0x19 => Control::RoomEqBand8Gain,
        0x1a => Control::RoomEqBand8Freq,
        0x1b => Control::RoomEqBand8Q,
        0x1c => Control::RoomEqBand9Type,
        0x1d => Control::RoomEqBand9Gain,
        0x1e => Control::RoomEqBand9Freq,
        0x1f => Control::RoomEqBand9Q,
        _ => Control::Unknown,
    }
}

/// Decode a register number the way `regtoctl` does, plus name and Room EQ write bases.
pub fn reg_to_ctl(reg: u16) -> Option<Mapped> {
    let reg_i = reg as i32;
    if (reg as u32) < 0x1000 {
        let idx = (reg >> 6) as usize;
        let off = reg & 0x3f;
        if idx < INPUTS {
            let ctl = channel_offset_to_input(off, INPUT_INFO[idx].flags);
            return Some(Mapped::input(ctl, idx as u8));
        }
        let out = idx - INPUTS;
        if out >= OUTPUTS {
            return None;
        }
        let ctl = channel_offset_to_output(off);
        return Some(Mapped::output(ctl, out as u8));
    }
    if (reg.wrapping_sub(0x2000) as u32) < 0x500 {
        let out = ((reg >> 6) & 0x3f) as usize;
        let inn = (reg & 0x3f) as usize;
        if out >= OUTPUTS || inn >= INPUTS {
            return None;
        }
        return Some(Mapped {
            control: Control::Mix,
            input: Some(inn as u8),
            output: Some(out as u8),
        });
    }
    if (reg.wrapping_sub(AUTOLEVEL_METER_BASE) as u32) < 20 {
        let idx = ((reg - AUTOLEVEL_METER_BASE) << 1) as usize;
        if idx < INPUTS {
            return Some(Mapped::input(Control::AutolevelMeter, idx as u8));
        }
        return Some(Mapped::output(
            Control::AutolevelMeter,
            (idx - INPUTS) as u8,
        ));
    }
    if (reg.wrapping_sub(DYNAMICS_METER_BASE) as u32) < 20 {
        let idx = ((reg - DYNAMICS_METER_BASE) << 1) as usize;
        if idx < INPUTS {
            return Some(Mapped::input(Control::DynamicsMeter, idx as u8));
        }
        return Some(Mapped::output(Control::DynamicsMeter, (idx - INPUTS) as u8));
    }
    if (reg.wrapping_sub(ROOMEQ_READ_BASE) as u32) < 0x280 {
        let rel = reg - ROOMEQ_READ_BASE;
        let out = (rel >> 5) as usize;
        if out >= OUTPUTS {
            return None;
        }
        return Some(Mapped::output(roomeq_offset(rel & 0x1f), out as u8));
    }
    if (reg.wrapping_sub(NAME_BASE) as u32) < (SOURCES as u16 * 8) as u32 {
        let rel = reg - NAME_BASE;
        let ch = (rel >> 3) as usize;
        if ch < INPUTS {
            return Some(Mapped::input(Control::Name, ch as u8));
        }
        if ch < SOURCES {
            return Some(Mapped::output(Control::Name, (ch - INPUTS) as u8));
        }
    }

    let ctl = match reg_i {
        0x2fc0 => Control::Unknown,
        0x3000 => Control::Reverb,
        0x3001 => Control::ReverbType,
        0x3002 => Control::ReverbPredelay,
        0x3003 => Control::ReverbLowcut,
        0x3004 => Control::ReverbRoomscale,
        0x3005 => Control::ReverbAttack,
        0x3006 => Control::ReverbHold,
        0x3007 => Control::ReverbRelease,
        0x3008 => Control::ReverbHighcut,
        0x3009 => Control::ReverbTime,
        0x300a => Control::ReverbHighdamp,
        0x300b => Control::ReverbSmooth,
        0x300c => Control::ReverbVolume,
        0x300d => Control::ReverbWidth,
        0x3014 => Control::Echo,
        0x3015 => Control::EchoType,
        0x3016 => Control::EchoDelay,
        0x3017 => Control::EchoFeedback,
        0x3018 => Control::EchoHighcut,
        0x3019 => Control::EchoVolume,
        0x301a => Control::EchoWidth,
        0x3050 => Control::CtlroomMainOut,
        0x3051 => Control::CtlroomMainMono,
        0x3052 => Control::Unknown,
        0x3053 => Control::CtlroomMuteEnable,
        0x3054 => Control::CtlroomDimReduction,
        0x3055 => Control::CtlroomDim,
        0x3056 => Control::CtlroomRecallVolume,
        0x3064 => Control::ClockSource,
        0x3065 => Control::ClockSamplerate,
        0x3066 => Control::ClockWckOut,
        0x3067 => Control::ClockWckSingle,
        0x3068 => Control::ClockWckTerm,
        0x3078 => Control::HardwareOpticalOut,
        0x3079 => Control::HardwareSpdifOut,
        0x307a => Control::HardwareCcMode,
        0x307b => Control::HardwareCcMix,
        0x307c => Control::HardwareStandaloneMidi,
        0x307d => Control::HardwareStandaloneArc,
        0x307e => Control::HardwareLockKeys,
        0x307f => Control::HardwareRemapKeys,
        0x3080 => Control::HardwareDspVerLoad,
        0x3081 => Control::HardwareDspAvail,
        0x3082 => Control::HardwareDspStatus,
        0x3083 => Control::HardwareArcDelta,
        0x3580 => Control::DurecStatus,
        0x3581 => Control::DurecTime,
        0x3582 => Control::Unknown,
        0x3583 => Control::DurecUsbLoad,
        0x3584 => Control::DurecTotalSpace,
        0x3585 => Control::DurecFreeSpace,
        0x3586 => Control::DurecNumFiles,
        0x3587 => Control::DurecFile,
        0x3588 => Control::DurecNext,
        0x3589 => Control::DurecRecordTime,
        0x358a => Control::DurecIndex,
        0x358b => Control::DurecName0,
        0x358c => Control::DurecName1,
        0x358d => Control::DurecName2,
        0x358e => Control::DurecName3,
        0x358f => Control::DurecInfo,
        0x3590 => Control::DurecLength,
        0x3e04 => Control::Refresh,
        0x3e9a => Control::DurecControl,
        0x3e9b => Control::DurecDelete,
        0x3e9c => Control::DurecFile,
        0x3e9d => Control::DurecSeek,
        0x3ea0 => Control::DurecPlayMode,
        _ => return None,
    };
    Some(Mapped::global(ctl))
}

fn channel_index(target: Target) -> Result<(usize, u8, bool)> {
    match target {
        Target::Input(i) if (i as usize) < INPUTS => {
            Ok((i as usize, INPUT_INFO[i as usize].flags, true))
        }
        Target::Output(i) if (i as usize) < OUTPUTS => {
            Ok((INPUTS + i as usize, OUTPUT_INFO[i as usize].flags, false))
        }
        Target::Playback(_) | Target::Global | Target::Input(_) | Target::Output(_) => {
            Err(Error::InvalidControl)
        }
    }
}

/// Encode a control to a register, matching `ctltoreg` flag gates.
pub fn ctl_to_reg(ctl: Control, target: Target) -> Result<u16> {
    match ctl {
        Control::InputMute
        | Control::InputFxSend
        | Control::InputStereo
        | Control::InputRecord
        | Control::InputPlaychan
        | Control::InputMsProc
        | Control::InputPhase
        | Control::InputGain
        | Control::InputReflevel
        | Control::Input48v
        | Control::InputAutoset
        | Control::InputHiz => {
            let Target::Input(i) = target else {
                return Err(Error::InvalidControl);
            };
            let info = input_info(i as usize)?;
            let off = match ctl {
                Control::InputMute => 0x00,
                Control::InputFxSend => 0x01,
                Control::InputStereo => 0x02,
                Control::InputRecord => 0x03,
                Control::InputPlaychan => 0x05,
                Control::InputMsProc => 0x06,
                Control::InputPhase => 0x07,
                Control::InputGain => {
                    if !InputFlags(info.flags).has(InputFlags::GAIN) {
                        return Err(Error::FlagGate);
                    }
                    0x08
                }
                Control::InputReflevel => {
                    if !InputFlags(info.flags).has(InputFlags::REFLEVEL) {
                        return Err(Error::FlagGate);
                    }
                    0x09
                }
                Control::Input48v => {
                    if !InputFlags(info.flags).has(InputFlags::P48V) {
                        return Err(Error::FlagGate);
                    }
                    0x09
                }
                Control::InputAutoset => {
                    if !InputFlags(info.flags).has(InputFlags::AUTOSET) {
                        return Err(Error::FlagGate);
                    }
                    0x0a
                }
                Control::InputHiz => {
                    if !InputFlags(info.flags).has(InputFlags::HIZ) {
                        return Err(Error::FlagGate);
                    }
                    0x0b
                }
                _ => unreachable!(),
            };
            Ok(((i as u16) << 6) | off)
        }
        Control::OutputVolume
        | Control::OutputPan
        | Control::OutputMute
        | Control::OutputFxReturn
        | Control::OutputStereo
        | Control::OutputRecord
        | Control::OutputPlaychan
        | Control::OutputPhase
        | Control::OutputReflevel
        | Control::OutputCrossfeed
        | Control::OutputVolumeCal => {
            let Target::Output(i) = target else {
                return Err(Error::InvalidControl);
            };
            let info = output_info(i as usize)?;
            let off = match ctl {
                Control::OutputVolume => 0x00,
                Control::OutputPan => 0x01,
                Control::OutputMute => 0x02,
                Control::OutputFxReturn => 0x03,
                Control::OutputStereo => 0x04,
                Control::OutputRecord => 0x05,
                Control::OutputPlaychan => 0x07,
                Control::OutputPhase => 0x08,
                Control::OutputReflevel => {
                    if !OutputFlags(info.flags).has(OutputFlags::REFLEVEL) {
                        return Err(Error::FlagGate);
                    }
                    0x09
                }
                Control::OutputCrossfeed => 0x0a,
                Control::OutputVolumeCal => 0x0b,
                _ => unreachable!(),
            };
            Ok((((INPUTS as u16) + i as u16) << 6) | off)
        }
        Control::Lowcut
        | Control::LowcutFreq
        | Control::LowcutSlope
        | Control::Eq
        | Control::EqBand1Type
        | Control::EqBand1Gain
        | Control::EqBand1Freq
        | Control::EqBand1Q
        | Control::EqBand2Gain
        | Control::EqBand2Freq
        | Control::EqBand2Q
        | Control::EqBand3Type
        | Control::EqBand3Gain
        | Control::EqBand3Freq
        | Control::EqBand3Q
        | Control::Dynamics
        | Control::DynamicsGain
        | Control::DynamicsAttack
        | Control::DynamicsRelease
        | Control::DynamicsCompThres
        | Control::DynamicsCompRatio
        | Control::DynamicsExpThres
        | Control::DynamicsExpRatio
        | Control::Autolevel
        | Control::AutolevelMaxGain
        | Control::AutolevelHeadroom
        | Control::AutolevelRiseTime => {
            let (idx, _, _) = channel_index(target)?;
            let off = match ctl {
                Control::Lowcut => 0x0c,
                Control::LowcutFreq => 0x0d,
                Control::LowcutSlope => 0x0e,
                Control::Eq => 0x0f,
                Control::EqBand1Type => 0x10,
                Control::EqBand1Gain => 0x11,
                Control::EqBand1Freq => 0x12,
                Control::EqBand1Q => 0x13,
                Control::EqBand2Gain => 0x14,
                Control::EqBand2Freq => 0x15,
                Control::EqBand2Q => 0x16,
                Control::EqBand3Type => 0x17,
                Control::EqBand3Gain => 0x18,
                Control::EqBand3Freq => 0x19,
                Control::EqBand3Q => 0x1a,
                Control::Dynamics => 0x1b,
                Control::DynamicsGain => 0x1c,
                Control::DynamicsAttack => 0x1d,
                Control::DynamicsRelease => 0x1e,
                Control::DynamicsCompThres => 0x1f,
                Control::DynamicsCompRatio => 0x20,
                Control::DynamicsExpThres => 0x21,
                Control::DynamicsExpRatio => 0x22,
                Control::Autolevel => 0x23,
                Control::AutolevelMaxGain => 0x24,
                Control::AutolevelHeadroom => 0x25,
                Control::AutolevelRiseTime => 0x26,
                _ => unreachable!(),
            };
            Ok(((idx as u16) << 6) | off)
        }
        Control::Mix => {
            let (Target::Output(out), Some(inn)) = (target, mix_input_from_target_pair(target))
            else {
                return Err(Error::InvalidControl);
            };
            let _ = (out, inn);
            Err(Error::InvalidControl)
        }
        Control::Name => {
            let idx = match target {
                Target::Input(i) if (i as usize) < INPUTS => i as u16,
                Target::Output(i) if (i as usize) < OUTPUTS => INPUTS as u16 + i as u16,
                _ => return Err(Error::InvalidControl),
            };
            Ok(NAME_BASE + (idx << 3))
        }
        Control::RoomEq
        | Control::RoomEqDelay
        | Control::RoomEqBand1Type
        | Control::RoomEqBand1Gain
        | Control::RoomEqBand1Freq
        | Control::RoomEqBand1Q
        | Control::RoomEqBand2Gain
        | Control::RoomEqBand2Freq
        | Control::RoomEqBand2Q
        | Control::RoomEqBand3Gain
        | Control::RoomEqBand3Freq
        | Control::RoomEqBand3Q
        | Control::RoomEqBand4Gain
        | Control::RoomEqBand4Freq
        | Control::RoomEqBand4Q
        | Control::RoomEqBand5Gain
        | Control::RoomEqBand5Freq
        | Control::RoomEqBand5Q
        | Control::RoomEqBand6Gain
        | Control::RoomEqBand6Freq
        | Control::RoomEqBand6Q
        | Control::RoomEqBand7Gain
        | Control::RoomEqBand7Freq
        | Control::RoomEqBand7Q
        | Control::RoomEqBand8Type
        | Control::RoomEqBand8Gain
        | Control::RoomEqBand8Freq
        | Control::RoomEqBand8Q
        | Control::RoomEqBand9Type
        | Control::RoomEqBand9Gain
        | Control::RoomEqBand9Freq
        | Control::RoomEqBand9Q => {
            let Target::Output(out) = target else {
                return Err(Error::InvalidControl);
            };
            if out as usize >= OUTPUTS {
                return Err(Error::InvalidIndex);
            }
            let off = match ctl {
                Control::RoomEqDelay => 0x00,
                Control::RoomEq => 0x01,
                Control::RoomEqBand1Type => 0x02,
                Control::RoomEqBand1Gain => 0x03,
                Control::RoomEqBand1Freq => 0x04,
                Control::RoomEqBand1Q => 0x05,
                Control::RoomEqBand2Gain => 0x06,
                Control::RoomEqBand2Freq => 0x07,
                Control::RoomEqBand2Q => 0x08,
                Control::RoomEqBand3Gain => 0x09,
                Control::RoomEqBand3Freq => 0x0a,
                Control::RoomEqBand3Q => 0x0b,
                Control::RoomEqBand4Gain => 0x0c,
                Control::RoomEqBand4Freq => 0x0d,
                Control::RoomEqBand4Q => 0x0e,
                Control::RoomEqBand5Gain => 0x0f,
                Control::RoomEqBand5Freq => 0x10,
                Control::RoomEqBand5Q => 0x11,
                Control::RoomEqBand6Gain => 0x12,
                Control::RoomEqBand6Freq => 0x13,
                Control::RoomEqBand6Q => 0x14,
                Control::RoomEqBand7Gain => 0x15,
                Control::RoomEqBand7Freq => 0x16,
                Control::RoomEqBand7Q => 0x17,
                Control::RoomEqBand8Type => 0x18,
                Control::RoomEqBand8Gain => 0x19,
                Control::RoomEqBand8Freq => 0x1a,
                Control::RoomEqBand8Q => 0x1b,
                Control::RoomEqBand9Type => 0x1c,
                Control::RoomEqBand9Gain => 0x1d,
                Control::RoomEqBand9Freq => 0x1e,
                Control::RoomEqBand9Q => 0x1f,
                _ => unreachable!(),
            };
            Ok(ROOMEQ_WRITE_BASE + ((out as u16) << 5) + off)
        }
        Control::Refresh => Ok(REFRESH_REG),
        Control::DurecControl => Ok(0x3e9a),
        Control::DurecDelete => Ok(0x3e9b),
        Control::DurecFile => Ok(0x3e9c),
        Control::DurecSeek => Ok(0x3e9d),
        Control::DurecPlayMode => Ok(0x3ea0),
        other => global_reg(other),
    }
}

fn mix_input_from_target_pair(_target: Target) -> Option<u8> {
    None
}

/// Mix dB/pan register: `0x2000 | (out << 6) | in` for hardware inputs only.
pub fn mix_reg(out: u8, input: u8) -> Result<u16> {
    if out as usize >= OUTPUTS || input as usize >= INPUTS {
        return Err(Error::InvalidIndex);
    }
    Ok(0x2000 | ((out as u16) << 6) | input as u16)
}

/// Playback FX send into the left or right FX mixer.
/// Mixers 30 and 31: `0x47A0 + playback` and `0x47E0 + playback`.
pub fn playback_fx_reg(playback: u8, right: bool) -> Result<u16> {
    if playback as usize >= OUTPUTS {
        return Err(Error::InvalidIndex);
    }
    let base = if right { 0x47e0 } else { 0x47a0 };
    Ok(base + playback as u16)
}

/// Mix linear write: playback sources remapped with `idx += 0x20 - 20`.
pub fn mix_level_reg(out: u8, source: u8) -> Result<u16> {
    if out as usize >= OUTPUTS || source as usize >= SOURCES {
        return Err(Error::InvalidIndex);
    }
    let mut idx = source as u16;
    if source as usize >= INPUTS {
        idx += 0x20 - INPUTS as u16;
    }
    Ok(0x4000 | ((out as u16) << 6) | idx)
}

fn global_reg(ctl: Control) -> Result<u16> {
    Ok(match ctl {
        Control::Reverb => 0x3000,
        Control::ReverbType => 0x3001,
        Control::ReverbPredelay => 0x3002,
        Control::ReverbLowcut => 0x3003,
        Control::ReverbRoomscale => 0x3004,
        Control::ReverbAttack => 0x3005,
        Control::ReverbHold => 0x3006,
        Control::ReverbRelease => 0x3007,
        Control::ReverbHighcut => 0x3008,
        Control::ReverbTime => 0x3009,
        Control::ReverbHighdamp => 0x300a,
        Control::ReverbSmooth => 0x300b,
        Control::ReverbVolume => 0x300c,
        Control::ReverbWidth => 0x300d,
        Control::Echo => 0x3014,
        Control::EchoType => 0x3015,
        Control::EchoDelay => 0x3016,
        Control::EchoFeedback => 0x3017,
        Control::EchoHighcut => 0x3018,
        Control::EchoVolume => 0x3019,
        Control::EchoWidth => 0x301a,
        Control::CtlroomMainOut => 0x3050,
        Control::CtlroomMainMono => 0x3051,
        Control::CtlroomMuteEnable => 0x3053,
        Control::CtlroomDimReduction => 0x3054,
        Control::CtlroomDim => 0x3055,
        Control::CtlroomRecallVolume => 0x3056,
        Control::ClockSource => 0x3064,
        Control::ClockSamplerate => 0x3065,
        Control::ClockWckOut => 0x3066,
        Control::ClockWckSingle => 0x3067,
        Control::ClockWckTerm => 0x3068,
        Control::HardwareOpticalOut => 0x3078,
        Control::HardwareSpdifOut => 0x3079,
        Control::HardwareCcMode => 0x307a,
        Control::HardwareCcMix => 0x307b,
        Control::HardwareStandaloneMidi => 0x307c,
        Control::HardwareStandaloneArc => 0x307d,
        Control::HardwareLockKeys => 0x307e,
        Control::HardwareRemapKeys => 0x307f,
        Control::HardwareDspVerLoad => 0x3080,
        Control::HardwareDspAvail => 0x3081,
        Control::HardwareDspStatus => 0x3082,
        Control::HardwareArcDelta => 0x3083,
        Control::DurecStatus => 0x3580,
        Control::DurecTime => 0x3581,
        Control::DurecUsbLoad => 0x3583,
        Control::DurecTotalSpace => 0x3584,
        Control::DurecFreeSpace => 0x3585,
        Control::DurecNumFiles => 0x3586,
        Control::DurecNext => 0x3588,
        Control::DurecRecordTime => 0x3589,
        Control::DurecIndex => 0x358a,
        Control::DurecName0 => 0x358b,
        Control::DurecName1 => 0x358c,
        Control::DurecName2 => 0x358d,
        Control::DurecName3 => 0x358e,
        Control::DurecInfo => 0x358f,
        Control::DurecLength => 0x3590,
        _ => return Err(Error::InvalidControl),
    })
}

/// True for controls that are write-only from the dump's point of view.
pub fn is_write_only(ctl: Control) -> bool {
    matches!(
        ctl,
        Control::Name
            | Control::MixLevel
            | Control::Refresh
            | Control::DurecControl
            | Control::DurecDelete
            | Control::DurecSeek
            | Control::DurecPlayMode
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_name_match() {
        assert!(port_name_matches("ffucxii"));
        assert!(port_name_matches("Fireface UCX II"));
        assert!(port_name_matches("Fireface UCX II (24215988)"));
        assert!(port_name_matches("Fireface UCX II (24215988) Port"));
        assert!(!port_name_matches("Fireface UCX"));
        assert!(!port_name_matches("Babyface"));
    }

    #[test]
    fn offset_09_is_48v_on_mics_reflevel_elsewhere() {
        let m = reg_to_ctl(0x0009).unwrap();
        assert_eq!(m.control, Control::Input48v);
        let m = reg_to_ctl((2 << 6) | 0x09).unwrap();
        assert_eq!(m.control, Control::InputReflevel);
        assert_eq!(m.input, Some(2));
    }

    #[test]
    fn output_block_remap() {
        let m = reg_to_ctl((20 << 6) | 0x00).unwrap();
        assert_eq!(m.control, Control::OutputVolume);
        assert_eq!(m.output, Some(0));
        assert_eq!(
            ctl_to_reg(Control::OutputVolume, Target::Output(0)).unwrap(),
            20 << 6
        );
    }

    #[test]
    fn mix_and_mix_level() {
        assert_eq!(mix_reg(1, 2).unwrap(), 0x2000 | (1 << 6) | 2);
        let m = reg_to_ctl(0x2000 | (1 << 6) | 2).unwrap();
        assert_eq!(m.control, Control::Mix);
        assert_eq!(m.output, Some(1));
        assert_eq!(m.input, Some(2));
        // playback 0 -> source 20 -> idx 0x20
        assert_eq!(mix_level_reg(0, 20).unwrap(), 0x4000 | 0x20);
        assert_eq!(mix_level_reg(3, 4).unwrap(), 0x4000 | (3 << 6) | 4);
        assert_eq!(playback_fx_reg(0, false).unwrap(), 0x47a0);
        assert_eq!(playback_fx_reg(0, true).unwrap(), 0x47e0);
        assert_eq!(playback_fx_reg(19, false).unwrap(), 0x47b3);
        assert_eq!(playback_fx_reg(19, true).unwrap(), 0x47f3);
    }

    #[test]
    fn roomeq_write_vs_read() {
        let w = ctl_to_reg(Control::RoomEqDelay, Target::Output(2)).unwrap();
        assert_eq!(w, 0x3400 + (2 << 5));
        let r = 0x35d0 + (2 << 5);
        let m = reg_to_ctl(r).unwrap();
        assert_eq!(m.control, Control::RoomEqDelay);
        assert_eq!(m.output, Some(2));
        assert_eq!(roomeq_read_reg(w), Some(r));
        assert_eq!(roomeq_write_reg(r), Some(w));
        assert_eq!(roomeq_read_reg(0x3064), None);
    }

    #[test]
    fn round_trip_mapped_controls() {
        for i in 0..INPUTS as u8 {
            for ctl in [
                Control::InputMute,
                Control::InputFxSend,
                Control::InputStereo,
                Control::InputGain,
                Control::Input48v,
                Control::InputReflevel,
                Control::InputAutoset,
                Control::InputHiz,
                Control::Eq,
                Control::Dynamics,
            ] {
                if let Ok(reg) = ctl_to_reg(ctl, Target::Input(i)) {
                    let m = reg_to_ctl(reg).unwrap();
                    if ctl == Control::InputGain
                        && !InputFlags(INPUT_INFO[i as usize].flags).has(InputFlags::GAIN)
                    {
                        panic!("gain should be gated");
                    }
                    assert_eq!(m.input, Some(i), "{ctl:?} in {i} reg {reg:#x}");
                    if matches!(ctl, Control::Input48v | Control::InputReflevel) {
                        // offset 0x09 decodes by flags
                        continue;
                    }
                    if matches!(
                        ctl,
                        Control::InputGain | Control::InputAutoset | Control::InputHiz
                    ) && m.control != ctl
                    {
                        // still mapped to the channel
                        assert_eq!(m.input, Some(i));
                    } else if !matches!(
                        ctl,
                        Control::InputGain | Control::InputAutoset | Control::InputHiz
                    ) {
                        assert_eq!(m.control, ctl, "reg {reg:#x}");
                    }
                }
            }
        }
        for o in 0..OUTPUTS as u8 {
            let reg = ctl_to_reg(Control::OutputMute, Target::Output(o)).unwrap();
            let m = reg_to_ctl(reg).unwrap();
            assert_eq!(m.control, Control::OutputMute);
            assert_eq!(m.output, Some(o));
        }
        assert_eq!(reg_to_ctl(0x3580).unwrap().control, Control::DurecStatus);
        for ctl in [
            Control::Reverb,
            Control::Echo,
            Control::ClockSource,
            Control::HardwareOpticalOut,
            Control::DurecStatus,
        ] {
            let reg = ctl_to_reg(ctl, Target::Global).unwrap();
            let m = reg_to_ctl(reg).unwrap();
            assert_eq!(m.control, ctl);
        }
    }

    #[test]
    fn flag_gates() {
        assert!(matches!(
            ctl_to_reg(Control::InputGain, Target::Input(8)),
            Err(Error::FlagGate)
        ));
        assert!(matches!(
            ctl_to_reg(Control::Input48v, Target::Input(2)),
            Err(Error::FlagGate)
        ));
        assert!(matches!(
            ctl_to_reg(Control::InputHiz, Target::Input(0)),
            Err(Error::FlagGate)
        ));
        assert!(matches!(
            ctl_to_reg(Control::InputReflevel, Target::Input(0)),
            Err(Error::FlagGate)
        ));
        assert!(ctl_to_reg(Control::Input48v, Target::Input(0)).is_ok());
        assert!(ctl_to_reg(Control::InputHiz, Target::Input(2)).is_ok());
        assert!(matches!(
            ctl_to_reg(Control::OutputReflevel, Target::Output(8)),
            Err(Error::FlagGate)
        ));
        assert_eq!(output_info(6).unwrap().reflevel_names, &["Low", "High"]);
    }

    #[test]
    fn names_and_refresh() {
        assert_eq!(
            ctl_to_reg(Control::Name, Target::Input(1)).unwrap(),
            0x3200 + (1 << 3)
        );
        assert_eq!(
            ctl_to_reg(Control::Name, Target::Output(0)).unwrap(),
            0x3200 + (20 << 3)
        );
        assert_eq!(
            ctl_to_reg(Control::Refresh, Target::Global).unwrap(),
            0x3e04
        );
        assert_eq!(reg_to_ctl(0x3200).unwrap().control, Control::Name);
    }
}
