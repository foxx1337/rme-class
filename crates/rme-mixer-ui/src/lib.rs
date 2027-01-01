//! Reusable gpui-kit mixer controls and the wired UCX II mixer window.

pub mod balance;
pub mod bind;
pub mod config;
pub mod control_room;
pub mod db;
pub mod durec;
pub mod dynamics;
pub mod eq;
pub mod fader;
pub mod fx;
pub mod globals;
pub mod host;
pub mod live;
pub mod meter;
pub mod mixer;
pub mod pair;
pub mod room_eq;
pub mod room_eq_preset;
pub mod scale;
pub mod settings;
pub mod stereo;
pub mod strip;

pub use balance::{clamp_balance, format_balance, BalanceControl, BalanceEvent};
pub use config::{
    config_path, load as load_config, save as save_config, MixerConfig, RightPanelSections,
    SavedRoomEq, SavedRoomEqBand, SavedRoomEqChannel, SavedRouting, SavedSend,
};
pub use control_room::ControlRoomPanel;
pub use db::{VolumeScale, MIX_MAX_DB, MIX_MIN_DB, MIX_NEG_INF_DB, MIX_STEP_DB};
pub use durec::DurecPanel;
pub use dynamics::DynamicsPanel;
pub use eq::EqPanel;
pub use fader::{VolumeFader, VolumeFaderEvent};
pub use fx::ReverbEchoPanel;
pub use live::{DynamicsValues, EqValues, SettingsValues, StripLive};
pub use meter::{clamp_peak, LevelMeter, MeterPair};
pub use pair::{mixer_pair, stereo_pair_name, VolumePair, VolumePairEvent};
pub use room_eq::RoomEqPanel;
pub use scale::{
    scaled, scaled_px, window_scale, BASE_REM_PX, MIXER_DESIGN_HEIGHT, MIXER_DESIGN_WIDTH,
    UI_TEST_DESIGN_HEIGHT, UI_TEST_DESIGN_WIDTH,
};
pub use settings::SettingsPanel;
pub use stereo::{apply_balance_split, join_from_mono, ChannelSide, StereoVolume};
pub use strip::{ChannelStrip, ChannelStripEvent, PopoutKind, StripCategory};
