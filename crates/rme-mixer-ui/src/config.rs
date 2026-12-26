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
    pub output_width: [i16; 20],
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
            output_width: [100; 20],
            dark: false,
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
        }
    }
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
    let text = toml::to_string_pretty(config)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.to_string()))?;
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{load_from, save_to, MixerConfig};

    #[test]
    fn roundtrip_ui_toml() {
        let dir = std::env::temp_dir().join(format!("rme-mixer-config-{}", std::process::id()));
        let path = dir.join("ui.toml");
        let mut config = MixerConfig::default();
        config.submix = 3;
        config.playback_stereo[1] = false;
        config.output_width[6] = 40;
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
}
