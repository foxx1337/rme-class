use std::fmt;
use std::io;

/// Crate result type.
pub type Result<T> = std::result::Result<T, Error>;

/// Typed errors for MIDI open, I/O, protocol, and session control.
#[derive(Debug)]
pub enum Error {
    /// No ALSA MIDI port matched Fireface UCX II.
    NoMatchingPort,
    /// Opening the MIDI device node failed (permissions, busy, missing node).
    OpenFailed { path: String, reason: String },
    /// MIDI read or write failed, including unplug.
    Io { path: String, source: io::Error },
    /// Session is not connected.
    Disconnected,
    /// Incoming SysEx was malformed.
    BadSysex,
    /// Register word failed the parity check.
    BadParity { word: u32 },
    /// Unknown SysEx sub-id.
    UnknownSubId(u8),
    /// Refresh dump did not arrive in time.
    RefreshTimeout,
    /// Control is not valid for this target.
    InvalidControl,
    /// Channel lacks the flag required for this control.
    FlagGate,
    /// Value is out of range or the wrong type.
    InvalidValue,
    /// Index is outside 0..20.
    InvalidIndex,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoMatchingPort => write!(f, "no Fireface UCX II MIDI port found"),
            Error::OpenFailed { path, reason } => {
                write!(f, "failed to open MIDI device {path}: {reason}")
            }
            Error::Io { path, source } => write!(f, "MIDI I/O error on {path}: {source}"),
            Error::Disconnected => write!(f, "UCX II MIDI session is disconnected"),
            Error::BadSysex => write!(f, "malformed SysEx packet"),
            Error::BadParity { word } => write!(f, "register word {word:#010x} failed parity"),
            Error::UnknownSubId(id) => write!(f, "unknown SysEx sub-id {id}"),
            Error::RefreshTimeout => write!(f, "timed out waiting for register refresh dump"),
            Error::InvalidControl => write!(f, "control is not valid for this target"),
            Error::FlagGate => write!(f, "channel does not support this control"),
            Error::InvalidValue => write!(f, "invalid control value"),
            Error::InvalidIndex => write!(f, "channel index out of range"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
