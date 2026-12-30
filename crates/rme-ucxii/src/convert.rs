//! Unit conversions matching oscmix.c scales. The UI never needs raw register
//! integers unless it asks for them.

use crate::error::{Error, Result};
use crate::map::{input_info, Control, Target, INPUTS};

/// Sample-rate table from `getsamplerate`.
pub const SAMPLE_RATES: [u32; 9] = [
    32000, 44100, 48000, 64000, 88200, 96000, 128000, 176400, 192000,
];

pub fn sample_rate_from_index(val: i16) -> u32 {
    if val >= 0 && (val as usize) < SAMPLE_RATES.len() {
        SAMPLE_RATES[val as usize]
    } else {
        0
    }
}

pub fn sample_rate_to_index(hz: u32) -> Option<i16> {
    SAMPLE_RATES.iter().position(|&r| r == hz).map(|i| i as i16)
}

/// Mix send: `-inf` at or below -65 dB.
pub const MIX_NEG_INF_DB: f32 = -65.0;

pub fn mix_db_from_hardware(tenths: i16) -> f32 {
    let v = sign15(tenths as u16);
    if v <= -650 {
        f32::NEG_INFINITY
    } else {
        v as f32 / 10.0
    }
}

pub fn mix_db_to_hardware(db: f32) -> u16 {
    let tenths = if db.is_infinite() && db.is_sign_negative() || db <= MIX_NEG_INF_DB {
        -650
    } else {
        (db * 10.0).round() as i32
    };
    (tenths as u16) & 0x7fff
}

fn sign15(v: u16) -> i32 {
    (((v & 0x7fff) ^ 0x4000) as i32) - 0x4000
}

pub fn gain_db(tenths: i16) -> f32 {
    tenths as f32 / 10.0
}

pub fn gain_tenths(db: f32, input: u8) -> Result<i16> {
    let info = input_info(input as usize)?;
    if info.gain_max == 0 && info.flags == 0 {
        return Err(Error::FlagGate);
    }
    let mut t = (db * 10.0).round() as i32;
    if t < info.gain_min as i32 {
        t = info.gain_min as i32;
    }
    if t > info.gain_max as i32 {
        t = info.gain_max as i32;
    }
    Ok(t as i16)
}

/// Fixed-point scale for a control, if it uses one.
pub fn scale_for(ctl: Control) -> Option<f32> {
    Some(match ctl {
        Control::InputFxSend | Control::OutputFxReturn => 0.1,
        Control::EqBand1Gain
        | Control::EqBand2Gain
        | Control::EqBand3Gain
        | Control::EqBand1Q
        | Control::EqBand2Q
        | Control::EqBand3Q => 0.1,
        Control::DynamicsGain
        | Control::DynamicsCompThres
        | Control::DynamicsCompRatio
        | Control::DynamicsExpThres
        | Control::DynamicsExpRatio => 0.1,
        Control::AutolevelMaxGain | Control::AutolevelHeadroom | Control::AutolevelRiseTime => 0.1,
        Control::OutputVolume => 0.1,
        Control::OutputVolumeCal => 0.01,
        // Protocol wiki: int*100, 0.00ms-42.5ms. oscmix still uses 0.001/max 425.
        Control::RoomEqDelay => 0.01,
        Control::RoomEqBand1Gain
        | Control::RoomEqBand2Gain
        | Control::RoomEqBand3Gain
        | Control::RoomEqBand4Gain
        | Control::RoomEqBand5Gain
        | Control::RoomEqBand6Gain
        | Control::RoomEqBand7Gain
        | Control::RoomEqBand8Gain
        | Control::RoomEqBand9Gain
        | Control::RoomEqBand1Q
        | Control::RoomEqBand2Q
        | Control::RoomEqBand3Q
        | Control::RoomEqBand4Q
        | Control::RoomEqBand5Q
        | Control::RoomEqBand6Q
        | Control::RoomEqBand7Q
        | Control::RoomEqBand8Q
        | Control::RoomEqBand9Q => 0.1,
        Control::ReverbRoomscale | Control::ReverbWidth => 0.01,
        Control::ReverbTime | Control::ReverbVolume => 0.1,
        Control::EchoDelay => 0.001,
        Control::EchoVolume => 0.1,
        Control::EchoWidth => 0.01,
        Control::CtlroomDimReduction | Control::CtlroomRecallVolume => 0.1,
        _ => return None,
    })
}

pub fn from_fixed(raw: i16, scale: f32) -> f32 {
    raw as f32 * scale
}

pub fn to_fixed(ui: f32, scale: f32) -> i16 {
    (ui / scale).round() as i16
}

/// Peak integer to dB, matching `handlelevels`.
pub fn meter_peak_db(peak: u32) -> f32 {
    let lin = (peak >> 4) as f32 / 8388608.0; // 0x1p23
    if lin <= 0.0 {
        f32::NEG_INFINITY
    } else {
        20.0 * lin.log10()
    }
}

/// RMS integer to dB, matching `handlelevels`.
pub fn meter_rms_db(rms: u64) -> f32 {
    let lin = rms as f32 / 18014398509481984.0; // 0x1p54
    if lin <= 0.0 {
        f32::NEG_INFINITY
    } else {
        10.0 * lin.log10()
    }
}

pub fn durec_space_gb(raw: i16) -> f32 {
    raw as f32 / 16.0
}

pub fn durec_position(status_word: i16) -> i32 {
    ((status_word as u16 >> 8) as i32) * 100 / 65
}

pub fn dsp_load(raw: i16) -> u8 {
    (raw as u16 & 0xff) as u8
}

pub fn dsp_vers(raw: i16) -> u8 {
    ((raw as u16) >> 8) as u8
}

/// Dynamics/autolevel meter register holds two 8-bit meters.
pub fn meter_pair(raw: i16) -> (u8, u8) {
    let v = raw as u16;
    (((v >> 8) & 0xff) as u8, (v & 0xff) as u8)
}

pub const REVERB_TYPES: &[&str] = &[
    "Small Room",
    "Medium Room",
    "Large Room",
    "Walls",
    "Shorty",
    "Attack",
    "Swagger",
    "Old School",
    "Echoistic",
    "8plus9",
    "Grand Wide",
    "Thicker",
    "Envelope",
    "Gated",
    "Space",
];

pub const ECHO_TYPES: &[&str] = &["Stereo Echo", "Stereo Cross", "Pong Echo"];
pub const ECHO_HIGHCUT: &[&str] = &["Off", "16kHz", "12kHz", "8kHz", "4kHz", "2kHz"];
pub const CLOCK_SOURCES: &[&str] = &["Internal", "Word Clock", "SPDIF", "AES", "Optical"];
pub const CTLROOM_MAINOUT: &[&str] = &[
    "1/2", "3/4", "5/6", "7/8", "9/10", "11/12", "13/14", "15/16", "17/18", "19/20", "None",
];
pub const CTLROOM_MAINOUT_VALS: &[i16] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, -1];
pub const OPTICAL_OUT: &[&str] = &["ADAT", "SPDIF"];
pub const SPDIF_OUT: &[&str] = &["Consumer", "Professional"];
pub const CC_MIX: &[&str] = &["TotalMix App", "6ch + phones", "8ch", "20ch"];
pub const STANDALONE_ARC: &[&str] = &["Volume", "1s Op", "Normal"];
pub const LOCK_KEYS: &[&str] = &["Off", "Keys", "All"];
pub const EQ_BAND1_TYPES: &[&str] = &["Peak", "Low Shelf", "High Pass", "Low Pass"];
pub const EQ_BAND3_TYPES: &[&str] = &["Peak", "High Shelf", "Low Pass", "High Pass"];
pub const DUREC_STATUS: &[&str] = &[
    "No Media",
    "Filesystem Error",
    "Initializing",
    "Reinitializing",
    "",
    "Stopped",
    "Recording",
    "",
    "",
    "",
    "Playing",
    "Paused",
];
pub const DUREC_PLAYMODE: &[&str] = &[
    "Single",
    "UFX Single",
    "Continuous",
    "Single Next",
    "Repeat Single",
    "Repeat All",
];

pub fn enum_name(names: &'static [&'static str], val: i16) -> Option<&'static str> {
    if val >= 0 {
        names.get(val as usize).copied().filter(|s| !s.is_empty())
    } else {
        None
    }
}

pub fn ctlroom_mainout_name(val: i16) -> Option<&'static str> {
    CTLROOM_MAINOUT_VALS
        .iter()
        .position(|&v| v == val)
        .and_then(|i| CTLROOM_MAINOUT.get(i).copied())
}

/// UI-facing value for set/get.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i32),
    Float(f32),
    Enum(i32),
}

impl Value {
    pub fn as_bool(&self) -> Result<bool> {
        match self {
            Value::Bool(v) => Ok(*v),
            Value::Int(v) => Ok(*v != 0),
            _ => Err(Error::InvalidValue),
        }
    }

    pub fn as_i32(&self) -> Result<i32> {
        match self {
            Value::Int(v) | Value::Enum(v) => Ok(*v),
            Value::Bool(v) => Ok(if *v { 1 } else { 0 }),
            Value::Float(v) => Ok(v.round() as i32),
        }
    }

    pub fn as_f32(&self) -> Result<f32> {
        match self {
            Value::Float(v) => Ok(*v),
            Value::Int(v) => Ok(*v as f32),
            Value::Bool(v) => Ok(if *v { 1.0 } else { 0.0 }),
            Value::Enum(v) => Ok(*v as f32),
        }
    }
}

/// Convert a UI value to the 16-bit register payload.
pub fn encode_ui_value(ctl: Control, target: Target, value: &Value) -> Result<u16> {
    match ctl {
        Control::InputGain => {
            let Target::Input(i) = target else {
                return Err(Error::InvalidControl);
            };
            Ok(gain_tenths(value.as_f32()?, i)? as u16)
        }
        Control::ClockSamplerate => {
            let hz = value.as_i32()? as u32;
            sample_rate_to_index(hz)
                .map(|i| i as u16)
                .ok_or(Error::InvalidValue)
        }
        _ if scale_for(ctl).is_some() => {
            let scale = scale_for(ctl).unwrap();
            Ok(to_fixed(value.as_f32()?, scale) as u16)
        }
        _ => Ok(value.as_i32()? as u16),
    }
}

/// Convert a raw register value to a UI value.
pub fn decode_ui_value(ctl: Control, raw: i16) -> Value {
    match ctl {
        Control::InputGain => Value::Float(gain_db(raw)),
        Control::ClockSamplerate => Value::Int(sample_rate_from_index(raw) as i32),
        Control::InputMute
        | Control::InputStereo
        | Control::InputRecord
        | Control::InputMsProc
        | Control::InputPhase
        | Control::Input48v
        | Control::InputAutoset
        | Control::InputHiz
        | Control::OutputMute
        | Control::OutputStereo
        | Control::OutputRecord
        | Control::OutputPhase
        | Control::Lowcut
        | Control::Eq
        | Control::Dynamics
        | Control::Autolevel
        | Control::RoomEq
        | Control::Reverb
        | Control::Echo
        | Control::CtlroomMainMono
        | Control::CtlroomMuteEnable
        | Control::CtlroomDim
        | Control::ClockWckOut
        | Control::ClockWckSingle
        | Control::ClockWckTerm
        | Control::HardwareCcMode
        | Control::HardwareStandaloneMidi
        | Control::HardwareRemapKeys => Value::Bool(raw != 0),
        _ if scale_for(ctl).is_some() => Value::Float(from_fixed(raw, scale_for(ctl).unwrap())),
        _ => Value::Int(raw as i32),
    }
}

pub fn clamp_pan(pan: i32) -> i16 {
    pan.clamp(-100, 100) as i16
}

pub fn input_count() -> usize {
    INPUTS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_rate_table() {
        assert_eq!(sample_rate_from_index(0), 32000);
        assert_eq!(sample_rate_from_index(2), 48000);
        assert_eq!(sample_rate_from_index(8), 192000);
        assert_eq!(sample_rate_from_index(9), 0);
        assert_eq!(sample_rate_to_index(44100), Some(1));
    }

    #[test]
    fn room_eq_delay_scale_is_hundredths_of_a_millisecond() {
        let scale = scale_for(Control::RoomEqDelay).unwrap();
        assert!((scale - 0.01).abs() < 1e-6);
        assert_eq!(to_fixed(6.06, scale), 606);
        assert!((from_fixed(606, scale) - 6.06).abs() < 1e-5);
        assert_eq!(to_fixed(0.01, scale), 1);
        assert_eq!(to_fixed(42.0, scale), 4200);
    }

    #[test]
    fn mix_neg_inf() {
        assert!(mix_db_from_hardware((-650i16) as u16 as i16).is_infinite());
        assert_eq!(
            mix_db_to_hardware(f32::NEG_INFINITY) & 0x7fff,
            (-650i16) as u16 & 0x7fff
        );
        assert!((mix_db_from_hardware(0) - 0.0).abs() < 1e-6);
        assert!((mix_db_from_hardware(-120) + 12.0).abs() < 1e-6);
    }

    #[test]
    fn gain_clamp() {
        assert_eq!(gain_tenths(12.0, 0).unwrap(), 120);
        assert_eq!(gain_tenths(80.0, 0).unwrap(), 750);
        assert_eq!(gain_tenths(-1.0, 0).unwrap(), 0);
        assert_eq!(gain_tenths(30.0, 2).unwrap(), 240);
        assert!(gain_tenths(1.0, 8).is_err());
    }

    #[test]
    fn meter_db_silence() {
        assert!(meter_peak_db(0).is_infinite());
        assert!(meter_rms_db(0).is_infinite());
        // peak >> 4 / 2^23 == 1 when peak == 2^27
        let full = 1u32 << 27;
        assert!((meter_peak_db(full) - 0.0).abs() < 0.01);
    }

    #[test]
    fn phones_reflevel_names_live_on_device_info() {
        assert_eq!(
            crate::map::output_info(6).unwrap().reflevel_names,
            &["Low", "High"]
        );
        assert_eq!(
            crate::map::output_info(0).unwrap().reflevel_names,
            &["+4dBu", "+13dBu", "+19dBu"]
        );
    }
}
