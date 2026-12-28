//! Fireface UCX II control over USB MIDI SysEx.
//!
//! Protocol and register maps follow the oscmix UCX II device description.
//! This crate opens the class-compliant MIDI port itself. It does not speak OSC.

#![deny(unsafe_op_in_unsafe_fn)]

mod alsa_midi;
pub mod convert;
pub mod dump;
mod error;
pub mod map;
pub mod mix;
mod session;
pub mod state;
pub mod sysex;
pub mod transport;

pub use convert::*;
pub use error::{Error, Result};
pub use map::{
    ctl_to_reg, input_info, output_info, port_name_matches, reg_to_ctl, Control, InputFlags,
    Mapped, OutputFlags, Target, DEVICE_ID, DEVICE_NAME, DEVICE_VERSION, INPUTS, OUTPUTS,
    REFRESH_REG, REFRESH_VALUE, SOURCES,
};
pub use map::{
    playback_fx_reg, roomeq_read_reg, roomeq_write_reg, CLOCK_SAMPLERATE_REG, CLOCK_SOURCE_REG,
    ROOMEQ_READ_BASE, ROOMEQ_WRITE_BASE,
};
pub use mix::{calc_level, db_to_linear, linear_to_db, pack_mix_level, MixSend};
pub use session::{open, open_fake, open_with, open_with_options, Session, SessionOptions};
pub use state::{
    ChannelFx, ChannelMeters, ConnectionState, DurecCommand, DurecFile, DurecState, Event, Globals,
    InputStrip, MeterDemand, MixSource, OutputStrip, PlaybackStrip, RestoreHint, UcxiiState,
};
pub use sysex::{
    decode_register_word, encode_register_packet, encode_register_word, pack_7bit, unpack_7bit,
    SysExAssembler, SYSEX_MAX,
};
pub use transport::{DeviceId, FakeDevice, FakeHandle, MidiTransport};

/// Discover Fireface UCX II class-compliant MIDI ports.
pub fn list_devices() -> Result<Vec<DeviceId>> {
    alsa_midi::list_devices()
}

/// True when a nonblocking MIDI read is idle (`EAGAIN` / ALSA errno `-11`).
pub fn is_idle_midi_read(err: &std::io::Error) -> bool {
    alsa_midi::is_idle_midi_read(err)
}

/// Format a typed snapshot for the `--dump` command.
pub fn format_snapshot(state: &UcxiiState) -> String {
    dump::format_snapshot(state)
}
