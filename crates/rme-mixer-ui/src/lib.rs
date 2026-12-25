//! Reusable gpui-kit mixer controls. The full UCX II mixer is a later step.

pub mod db;
pub mod fader;
pub mod pair;
pub mod stereo;

pub use db::{VolumeScale, MIX_MAX_DB, MIX_MIN_DB, MIX_NEG_INF_DB, MIX_STEP_DB};
pub use fader::{VolumeFader, VolumeFaderEvent};
pub use pair::{mixer_pair, VolumePair, VolumePairEvent};
pub use stereo::{ChannelSide, StereoVolume};
