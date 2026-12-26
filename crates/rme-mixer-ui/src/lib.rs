//! Reusable gpui-kit mixer controls. The full UCX II mixer is a later step.

pub mod balance;
pub mod db;
pub mod dynamics;
pub mod eq;
pub mod fader;
pub mod meter;
pub mod pair;
pub mod settings;
pub mod stereo;
pub mod strip;

pub use balance::{clamp_balance, format_balance, BalanceControl, BalanceEvent};
pub use db::{VolumeScale, MIX_MAX_DB, MIX_MIN_DB, MIX_NEG_INF_DB, MIX_STEP_DB};
pub use dynamics::DynamicsPanel;
pub use eq::EqPanel;
pub use fader::{VolumeFader, VolumeFaderEvent};
pub use meter::{clamp_peak, LevelMeter, MeterPair};
pub use pair::{mixer_pair, stereo_pair_name, VolumePair, VolumePairEvent};
pub use settings::SettingsPanel;
pub use stereo::{apply_balance_split, join_from_mono, ChannelSide, StereoVolume};
pub use strip::{ChannelStrip, ChannelStripEvent, PopoutKind, StripCategory};
