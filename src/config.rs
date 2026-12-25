// ============================================================================
// config.rs — Atomic Persistent User Settings (~/.config/drivesense)
// ============================================================================

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DriveSenseConfig {
    pub theme_index: usize,
    pub bench_size_mb: u64,
    pub temp_fahrenheit: bool,
    pub last_scan_dir: Option<PathBuf>,
}

impl Default for DriveSenseConfig {
    fn default() -> Self {
        Self {
            theme_index: 0,
            bench_size_mb: 256,
            temp_fahrenheit: false,
            last_scan_dir: dirs::home_dir(),
        }
    }
}

impl DriveSenseConfig {
    pub fn config_path() -> PathBuf {
        let base = dirs::config_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".config")
        });
        base.join("drivesense/config.json")
    }

    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<DriveSenseConfig>(&s).ok())
            .unwrap_or_default()
    }

    pub fn load() -> Self {
        Self::load_from(&Self::config_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)? + "\n";
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::config_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn config_roundtrip_is_atomic() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("drivesense_cfg_{}_{}", std::process::id(), nanos));
        let path = dir.join("config.json");

        let cfg = DriveSenseConfig {
            theme_index: 5,
            bench_size_mb: 512,
            temp_fahrenheit: true,
            last_scan_dir: Some(PathBuf::from("/tmp")),
        };
        cfg.save_to(&path).unwrap();
        let loaded = DriveSenseConfig::load_from(&path);
        assert_eq!(loaded, cfg);
        let _ = fs::remove_dir_all(&dir);
    }
}
