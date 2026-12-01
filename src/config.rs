use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const APP_NAME: &str = "cmdradio";

#[derive(Debug, Default, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VisualizerMode {
    Bars,
    #[default]
    Spectrum,
}

impl VisualizerMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Bars => Self::Spectrum,
            Self::Spectrum => Self::Bars,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bars => "Bars",
            Self::Spectrum => "Spectrum",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub playlists_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default = "default_stream_start_timeout_secs")]
    pub stream_start_timeout_secs: u64,
    #[serde(default)]
    pub visualizer_mode: VisualizerMode,
}

impl AppConfig {
    pub fn load_or_create() -> Result<Self, String> {
        let paths = AppPaths::detect()?;
        fs::create_dir_all(&paths.config_dir).map_err(|e| {
            format!(
                "failed to create config directory {}: {e}",
                paths.config_dir.display()
            )
        })?;

        if paths.config_file.exists() {
            let raw = fs::read_to_string(&paths.config_file).map_err(|e| {
                format!(
                    "failed reading config file {}: {e}",
                    paths.config_file.display()
                )
            })?;
            toml::from_str::<Self>(&raw).map_err(|e| {
                format!(
                    "invalid config format in {}: {e}",
                    paths.config_file.display()
                )
            })
        } else {
            let cfg = Self {
                playlists_dir: paths.playlists_dir.clone(),
                data_dir: paths.data_dir.clone(),
                cache_dir: paths.cache_dir.clone(),
                volume: default_volume(),
                stream_start_timeout_secs: default_stream_start_timeout_secs(),
                visualizer_mode: VisualizerMode::default(),
            };
            cfg.save()?;
            Ok(cfg)
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let paths = AppPaths::detect()?;
        fs::create_dir_all(&paths.config_dir).map_err(|e| {
            format!(
                "failed to create config directory {}: {e}",
                paths.config_dir.display()
            )
        })?;

        let raw =
            toml::to_string_pretty(self).map_err(|e| format!("failed to serialize config: {e}"))?;
        fs::write(&paths.config_file, raw).map_err(|e| {
            format!(
                "failed writing config file {}: {e}",
                paths.config_file.display()
            )
        })
    }

    pub fn ensure_directories(&self) -> Result<(), String> {
        Self::ensure_writable_dir(&self.data_dir)?;
        Self::ensure_writable_dir(&self.playlists_dir)?;
        Self::ensure_writable_dir(&self.cache_dir)
    }

    pub fn bootstrap_example_playlist(&self) -> Result<PathBuf, String> {
        let source = Path::new("assets").join("bootstrap").join("example.m3u");

        if !source.exists() {
            return Err(format!("bootstrap source not found: {}", source.display()));
        }

        let target = self.playlists_dir.join("example.m3u");
        if !target.exists() {
            fs::copy(&source, &target).map_err(|e| {
                format!(
                    "failed to copy bootstrap playlist from {} to {}: {e}",
                    source.display(),
                    target.display()
                )
            })?;
        }
        Ok(target)
    }

    pub fn diagnostics_log_path(&self) -> PathBuf {
        self.data_dir.join("cmdradio.log")
    }

    fn ensure_writable_dir(path: &Path) -> Result<(), String> {
        fs::create_dir_all(path)
            .map_err(|e| format!("failed to create directory {}: {e}", path.display()))?;

        let test_file = path.join(".write_test");
        fs::write(&test_file, b"ok").map_err(|e| {
            format!(
                "directory not writable {}: {e}. This folder may be locked down by antivirus/EDR \
                policy or leftover permissions from another account. Try fixing permissions on \
                that folder, or set CMDRADIO_DATA_DIR / CMDRADIO_CACHE_DIR / CMDRADIO_CONFIG_DIR \
                to a writable location.",
                path.display()
            )
        })?;
        fs::remove_file(&test_file)
            .map_err(|e| format!("failed cleanup in {}: {e}", path.display()))?;
        Ok(())
    }
}

fn default_stream_start_timeout_secs() -> u64 {
    8
}

fn default_volume() -> f32 {
    1.0
}

#[cfg(test)]
mod tests {
    use super::{AppConfig, VisualizerMode};

    #[test]
    fn existing_config_defaults_to_spectrum_visualizer() {
        let config: AppConfig = toml::from_str(
            r#"
playlists_dir = "playlists"
data_dir = "data"
cache_dir = "cache"
volume = 0.5
stream_start_timeout_secs = 8
"#,
        )
        .unwrap();

        assert_eq!(config.visualizer_mode, VisualizerMode::Spectrum);
    }

    #[test]
    fn visualizer_mode_round_trips() {
        let config: AppConfig = toml::from_str(
            r#"
playlists_dir = "playlists"
data_dir = "data"
cache_dir = "cache"
volume = 0.5
stream_start_timeout_secs = 8
visualizer_mode = "bars"
"#,
        )
        .unwrap();

        assert_eq!(config.visualizer_mode, VisualizerMode::Bars);
    }
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub playlists_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl AppPaths {
    pub fn detect() -> Result<Self, String> {
        let (default_config_dir, default_data_dir, default_cache_dir) = Self::default_dirs()?;

        let config_dir = env::var_os("CMDRADIO_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or(default_config_dir);
        let data_dir = env::var_os("CMDRADIO_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or(default_data_dir);
        let cache_dir = env::var_os("CMDRADIO_CACHE_DIR")
            .map(PathBuf::from)
            .unwrap_or(default_cache_dir);
        let playlists_dir = data_dir.join("playlists");
        let config_file = config_dir.join("config.toml");

        Ok(Self {
            config_dir,
            config_file,
            data_dir,
            playlists_dir,
            cache_dir,
        })
    }

    fn default_dirs() -> Result<(PathBuf, PathBuf, PathBuf), String> {
        if cfg!(target_os = "windows") {
            let appdata = env::var_os("APPDATA")
                .map(PathBuf::from)
                .ok_or_else(|| String::from("APPDATA is not set"))?;
            let local_appdata = env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .ok_or_else(|| String::from("LOCALAPPDATA is not set"))?;

            let config_dir = appdata.join(APP_NAME);
            let data_dir = local_appdata.join(APP_NAME);
            let cache_dir = data_dir.join("cache");

            Ok((config_dir, data_dir, cache_dir))
        } else {
            let home = env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or_else(|| String::from("HOME is not set"))?;

            let config_dir = home.join(".config").join(APP_NAME);
            let data_dir = home.join(".local").join("share").join(APP_NAME);
            let cache_dir = home.join(".cache").join(APP_NAME);

            Ok((config_dir, data_dir, cache_dir))
        }
    }
}
