//! Persist mixer UI choices under the user config directory.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const SCHEMA_VERSION: u32 = 1;

/// UI-only mixer choices. Hardware registers stay on the card.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MixerConfig {
    pub schema_version: u32,
    pub submix: u8,
    pub input_stereo: [bool; 10],
    pub playback_stereo: [bool; 10],
    pub output_stereo: [bool; 10],
    pub input_solo: [bool; 20],
    pub playback_solo: [bool; 20],
    pub output_solo: [bool; 20],
    pub playback_mute: [bool; 20],
    /// Output M. The card volume is written to `-inf` while this is set.
    #[serde(default)]
    pub output_mute: [bool; 20],
    /// Output volume to restore on unmute, including after restart.
    #[serde(default = "output_unmute_unity")]
    pub output_unmute_db: [f32; 20],
    /// Playback FX send in dB. The card does not return these registers.
    #[serde(default = "playback_fx_off")]
    pub playback_fx_db: [f32; 20],
    /// Playback phase invert. Stored on the computer because the card does not report it.
    #[serde(default)]
    pub playback_phase: [bool; 20],
    /// Playback M/S Proc. per stereo pair.
    #[serde(default)]
    pub playback_ms_proc: [bool; 10],
    /// Dark theme. Missing in older `ui.toml` files, which stay light.
    #[serde(default)]
    pub dark: bool,
    /// Window origin and size in logical pixels. Missing keys keep the default window.
    #[serde(default)]
    pub window_x: Option<f32>,
    #[serde(default)]
    pub window_y: Option<f32>,
    #[serde(default)]
    pub window_width: Option<f32>,
    #[serde(default)]
    pub window_height: Option<f32>,
    /// Mix routing the mixer owns. Missing in older `ui.toml` files.
    /// Playback sends are included because the card does not report them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing: Option<SavedRouting>,
    /// Last chosen UCX II serial. Card index can change across replug.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_serial: Option<String>,
    /// Last chosen UCX II MIDI port name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_name: Option<String>,
    /// Last chosen ALSA `hw:` name. Used when the port has no serial.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_hw_name: Option<String>,
    /// Right-hand section open flags. Missing keys stay open.
    #[serde(default)]
    pub right_panel: RightPanelSections,
    /// Room EQ kept locally when a refresh dump omits a field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_eq: Option<SavedRoomEq>,
}

/// Room EQ values saved beside the other `ui.toml` keys.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedRoomEq {
    pub outputs: Vec<SavedRoomEqChannel>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedRoomEqChannel {
    pub enabled: bool,
    /// Legacy crate float (`raw * 0.001`). New files also write `delay_ms`.
    pub delay_s: f32,
    /// Delay in milliseconds. Missing in older `ui.toml` files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<f32>,
    pub bands: Vec<SavedRoomEqBand>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedRoomEqBand {
    pub kind: i16,
    pub gain_db: f32,
    pub freq: i16,
    pub q: f32,
}

/// Which right-hand mixer sections are open.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RightPanelSections {
    #[serde(default = "section_open")]
    pub midi: bool,
    #[serde(default = "section_open")]
    pub clock: bool,
    #[serde(default = "section_open")]
    pub hardware: bool,
    #[serde(default = "section_open")]
    pub reverb: bool,
    #[serde(default = "section_open")]
    pub echo: bool,
    #[serde(default = "section_open")]
    pub control_room: bool,
    #[serde(default = "section_open")]
    pub durec: bool,
}

impl Default for RightPanelSections {
    fn default() -> Self {
        Self {
            midi: true,
            clock: true,
            hardware: true,
            reverb: true,
            echo: true,
            control_room: true,
            durec: true,
        }
    }
}

impl RightPanelSections {
    pub fn open_indices(self) -> Vec<usize> {
        [
            self.midi,
            self.clock,
            self.hardware,
            self.reverb,
            self.echo,
            self.control_room,
            self.durec,
        ]
        .into_iter()
        .enumerate()
        .filter_map(|(index, open)| open.then_some(index))
        .collect()
    }

    pub fn from_open_indices(indices: &[usize]) -> Self {
        Self {
            midi: indices.contains(&0),
            clock: indices.contains(&1),
            hardware: indices.contains(&2),
            reverb: indices.contains(&3),
            echo: indices.contains(&4),
            control_room: indices.contains(&5),
            durec: indices.contains(&6),
        }
    }
}

fn section_open() -> bool {
    true
}

/// One mix send stored in `ui.toml`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedSend {
    pub db: f32,
    pub pan: i16,
    pub width: i16,
}

impl Default for SavedSend {
    fn default() -> Self {
        Self {
            db: f32::NEG_INFINITY,
            pan: 0,
            width: 100,
        }
    }
}

/// Mix sends saved beside the other `ui.toml` keys.
/// `input[output][input]` and `playback[output][playback]` are 20×20.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct SavedRouting {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Vec<Vec<SavedSend>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback: Option<Vec<Vec<SavedSend>>>,
}

impl SavedRouting {
    pub fn is_empty(&self) -> bool {
        self.input.is_none() && self.playback.is_none()
    }

    pub fn input_sends(&self) -> Option<&[Vec<SavedSend>]> {
        valid_send_table(self.input.as_deref())
    }

    pub fn playback_sends(&self) -> Option<&[Vec<SavedSend>]> {
        valid_send_table(self.playback.as_deref())
    }
}

fn valid_send_table(table: Option<&[Vec<SavedSend>]>) -> Option<&[Vec<SavedSend>]> {
    let table = table?;
    if table.len() == 20 && table.iter().all(|row| row.len() == 20) {
        Some(table)
    } else {
        None
    }
}

impl Default for MixerConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            submix: 0,
            input_stereo: [true; 10],
            playback_stereo: [true; 10],
            output_stereo: [true; 10],
            input_solo: [false; 20],
            playback_solo: [false; 20],
            output_solo: [false; 20],
            playback_mute: [false; 20],
            output_mute: [false; 20],
            output_unmute_db: output_unmute_unity(),
            playback_fx_db: playback_fx_off(),
            playback_phase: [false; 20],
            playback_ms_proc: [false; 10],
            dark: false,
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
            routing: None,
            midi_serial: None,
            midi_name: None,
            midi_hw_name: None,
            right_panel: RightPanelSections::default(),
            room_eq: None,
        }
    }
}

impl MixerConfig {
    /// True when `ui.toml` already names a MIDI port.
    pub fn has_saved_midi(&self) -> bool {
        nonempty(&self.midi_serial) || nonempty(&self.midi_name) || nonempty(&self.midi_hw_name)
    }

    /// Label for the saved port, preferring the ALSA name.
    pub fn saved_midi_label(&self) -> Option<String> {
        self.midi_name
            .clone()
            .filter(|name| !name.is_empty())
            .or_else(|| self.midi_hw_name.clone().filter(|name| !name.is_empty()))
            .or_else(|| {
                self.midi_serial
                    .as_ref()
                    .filter(|serial| !serial.is_empty())
                    .map(|serial| format!("Fireface UCX II ({serial})"))
            })
    }

    /// Remember the port that opened, so the next launch reopens the same card.
    pub fn remember_midi_port(&mut self, serial: Option<&str>, name: &str, hw_name: &str) {
        self.midi_serial = serial.filter(|value| !value.is_empty()).map(str::to_string);
        self.midi_name = (!name.is_empty()).then(|| name.to_string());
        self.midi_hw_name = (!hw_name.is_empty()).then(|| hw_name.to_string());
    }
}

fn nonempty(value: &Option<String>) -> bool {
    value.as_ref().is_some_and(|text| !text.is_empty())
}

fn playback_fx_off() -> [f32; 20] {
    [-65.0; 20]
}

fn output_unmute_unity() -> [f32; 20] {
    [0.0; 20]
}

/// `$XDG_CONFIG_HOME/rme-mixer/ui.toml`, or `~/.config/rme-mixer/ui.toml`.
pub fn config_path() -> PathBuf {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    root.join("rme-mixer").join("ui.toml")
}

pub fn load() -> MixerConfig {
    load_from(&config_path()).unwrap_or_default()
}

pub fn load_from(path: &Path) -> io::Result<MixerConfig> {
    let text = fs::read_to_string(path)?;
    let mut config: MixerConfig = toml::from_str(&text)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.to_string()))?;
    if config.schema_version == 0 {
        config.schema_version = SCHEMA_VERSION;
    }
    if let Some(routing) = &config.routing {
        if routing.is_empty()
            || (routing.input.is_some() && routing.input_sends().is_none())
            || (routing.playback.is_some() && routing.playback_sends().is_none())
        {
            config.routing = None;
        }
    }
    Ok(config)
}

pub fn save(config: &MixerConfig) -> io::Result<()> {
    save_to(&config_path(), config)
}

pub fn save_to(path: &Path, config: &MixerConfig) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    let mut stored = config.clone();
    for db in &mut stored.playback_fx_db {
        if !db.is_finite() {
            *db = -65.0;
        }
    }
    for db in &mut stored.output_unmute_db {
        if !db.is_finite() {
            *db = -65.0;
        }
    }
    let text = toml::to_string_pretty(&stored)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.to_string()))?;
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        load_from, save_to, MixerConfig, RightPanelSections, SavedRoomEq, SavedRoomEqBand,
        SavedRoomEqChannel, SavedRouting, SavedSend,
    };

    #[test]
    fn roundtrip_ui_toml() {
        let dir = std::env::temp_dir().join(format!("rme-mixer-config-{}", std::process::id()));
        let path = dir.join("ui.toml");
        let mut config = MixerConfig::default();
        config.submix = 3;
        config.playback_stereo[1] = false;
        config.dark = true;
        config.window_x = Some(40.0);
        config.window_y = Some(60.0);
        config.window_width = Some(1600.0);
        config.window_height = Some(980.0);
        save_to(&path, &config).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded, config);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn old_output_width_key_is_ignored() {
        let dir = std::env::temp_dir().join(format!(
            "rme-mixer-config-output-width-{}",
            std::process::id()
        ));
        let path = dir.join("ui.toml");
        save_to(&path, &MixerConfig::default()).unwrap();
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str("\noutput_width = [100, 100, 100, 100, 100, 100, 40, 40, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100]\n");
        std::fs::write(&path, text).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded, MixerConfig::default());
        save_to(&path, &loaded).unwrap();
        let rewritten = std::fs::read_to_string(&path).unwrap();
        assert!(!rewritten.contains("output_width"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_dark_defaults_to_light() {
        let dir =
            std::env::temp_dir().join(format!("rme-mixer-config-dark-{}", std::process::id()));
        let path = dir.join("ui.toml");
        save_to(&path, &MixerConfig::default()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let stripped: String = text
            .lines()
            .filter(|line| !line.starts_with("dark"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, stripped).unwrap();
        let loaded = load_from(&path).unwrap();
        assert!(!loaded.dark);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn output_mute_unmute_level_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "rme-mixer-config-output-mute-{}",
            std::process::id()
        ));
        let path = dir.join("ui.toml");
        let mut config = MixerConfig::default();
        config.output_mute[6] = true;
        config.output_mute[7] = true;
        config.output_unmute_db[6] = -6.0;
        config.output_unmute_db[7] = -6.0;
        save_to(&path, &config).unwrap();
        let loaded = load_from(&path).unwrap();
        assert!(loaded.output_mute[6]);
        assert!(loaded.output_mute[7]);
        assert_eq!(loaded.output_unmute_db[6], -6.0);
        assert_eq!(loaded.output_unmute_db[7], -6.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn send_table(fill: SavedSend) -> Vec<Vec<SavedSend>> {
        vec![vec![fill; 20]; 20]
    }

    #[test]
    fn missing_routing_stays_absent() {
        let dir =
            std::env::temp_dir().join(format!("rme-mixer-config-routing-{}", std::process::id()));
        let path = dir.join("ui.toml");
        save_to(&path, &MixerConfig::default()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("routing"));
        let loaded = load_from(&path).unwrap();
        assert!(loaded.routing.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn routing_roundtrip_keeps_playback_sends() {
        let dir = std::env::temp_dir().join(format!(
            "rme-mixer-config-routing-roundtrip-{}",
            std::process::id()
        ));
        let path = dir.join("ui.toml");
        let mut config = MixerConfig::default();
        config.submix = 6;
        let mut playback = send_table(SavedSend::default());
        playback[6][0] = SavedSend {
            db: 0.0,
            pan: 0,
            width: 100,
        };
        playback[7][1] = SavedSend {
            db: -6.0,
            pan: 0,
            width: 100,
        };
        config.routing = Some(SavedRouting {
            input: Some(send_table(SavedSend {
                db: -12.0,
                pan: 0,
                width: 100,
            })),
            playback: Some(playback),
        });
        save_to(&path, &config).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded.submix, 6);
        let routing = loaded.routing.expect("saved routing");
        let playback = routing.playback_sends().expect("playback table");
        assert_eq!(playback[6][0].db, 0.0);
        assert_eq!(playback[7][1].db, -6.0);
        assert!(playback[0][0].db.is_infinite() && playback[0][0].db.is_sign_negative());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn midi_port_roundtrip() {
        let dir =
            std::env::temp_dir().join(format!("rme-mixer-config-midi-{}", std::process::id()));
        let path = dir.join("ui.toml");
        let mut config = MixerConfig::default();
        config.remember_midi_port(
            Some("24215988"),
            "Fireface UCX II (24215988) Port",
            "hw:3,0,1",
        );
        save_to(&path, &config).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded.midi_serial.as_deref(), Some("24215988"));
        assert_eq!(
            loaded.midi_name.as_deref(),
            Some("Fireface UCX II (24215988) Port")
        );
        assert_eq!(loaded.midi_hw_name.as_deref(), Some("hw:3,0,1"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_midi_keys_stay_unset() {
        let dir = std::env::temp_dir().join(format!(
            "rme-mixer-config-midi-missing-{}",
            std::process::id()
        ));
        let path = dir.join("ui.toml");
        save_to(&path, &MixerConfig::default()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("midi_"));
        let loaded = load_from(&path).unwrap();
        assert!(!loaded.has_saved_midi());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_right_panel_keys_stay_open() {
        let dir = std::env::temp_dir().join(format!(
            "rme-mixer-config-right-panel-missing-{}",
            std::process::id()
        ));
        let path = dir.join("ui.toml");
        save_to(&path, &MixerConfig::default()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut skipping = false;
        let stripped: String = text
            .lines()
            .filter(|line| {
                if line.starts_with("[right_panel]") {
                    skipping = true;
                    return false;
                }
                if skipping && line.starts_with('[') {
                    skipping = false;
                }
                !skipping
            })
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, stripped).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded.right_panel, RightPanelSections::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn right_panel_sections_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "rme-mixer-config-right-panel-{}",
            std::process::id()
        ));
        let path = dir.join("ui.toml");
        let mut config = MixerConfig::default();
        config.right_panel.clock = false;
        config.right_panel.echo = false;
        config.right_panel.durec = false;
        save_to(&path, &config).unwrap();
        let loaded = load_from(&path).unwrap();
        assert!(!loaded.right_panel.clock);
        assert!(loaded.right_panel.hardware);
        assert!(!loaded.right_panel.echo);
        assert!(!loaded.right_panel.durec);
        assert_eq!(
            RightPanelSections::from_open_indices(&loaded.right_panel.open_indices()),
            loaded.right_panel
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn room_eq_roundtrip() {
        let dir =
            std::env::temp_dir().join(format!("rme-mixer-config-room-eq-{}", std::process::id()));
        let path = dir.join("ui.toml");
        let mut config = MixerConfig::default();
        config.room_eq = Some(SavedRoomEq {
            outputs: (0..20)
                .map(|out| SavedRoomEqChannel {
                    enabled: out == 2,
                    delay_s: if out == 2 { 0.12 } else { 0.0 },
                    delay_ms: if out == 2 { Some(0.12) } else { Some(0.0) },
                    bands: (0..9)
                        .map(|band| SavedRoomEqBand {
                            kind: 0,
                            gain_db: if out == 2 && band == 0 { -3.0 } else { 0.0 },
                            freq: if out == 2 && band == 0 { 80 } else { 1000 },
                            q: 0.7,
                        })
                        .collect(),
                })
                .collect(),
        });
        save_to(&path, &config).unwrap();
        let loaded = load_from(&path).unwrap();
        let saved = loaded.room_eq.expect("saved room eq");
        assert!(saved.outputs[2].enabled);
        assert_eq!(saved.outputs[2].bands[0].freq, 80);
        assert!((saved.outputs[2].bands[0].gain_db + 3.0).abs() < 1e-5);
        let _ = std::fs::remove_dir_all(dir);
    }
}
