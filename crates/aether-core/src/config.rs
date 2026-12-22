use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::{AetherError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AetherConfig {
    pub hardware_decoding: bool,
    pub default_volume: f64,
    pub max_volume: f64,
    pub auto_resume: bool,
    pub hud_autohide_ms: u64,
    pub adaptive_accent: bool,
    pub ytdlp_path: Option<PathBuf>,
    pub subtitle_font_size: u32,
    pub subtitle_opacity: f32,
}

impl Default for AetherConfig {
    fn default() -> Self {
        Self {
            hardware_decoding: true,
            default_volume: 100.0,
            max_volume: 200.0,
            auto_resume: true,
            hud_autohide_ms: 2500,
            adaptive_accent: true,
            ytdlp_path: None,
            subtitle_font_size: 42,
            subtitle_opacity: 0.95,
        }
    }
}

impl AetherConfig {
    /// Returns the platform-appropriate config file path (`config.toml`).
    pub fn default_path() -> Result<PathBuf> {
        let dirs = ProjectDirs::from("io", "aether", "AetherPlayer")
            .ok_or_else(|| AetherError::Config("unable to resolve platform config dir".into()))?;
        Ok(dirs.config_dir().join("config.toml"))
    }

    /// Loads configuration from disk, returning defaults if the file does not exist yet.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)?;
        toml::from_str(&raw).map_err(|err| AetherError::Config(err.to_string()))
    }

    /// Persists configuration to disk as pretty TOML.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let serialized =
            toml::to_string_pretty(self).map_err(|err| AetherError::Config(err.to_string()))?;
        std::fs::write(path, serialized)?;
        Ok(())
    }
}
