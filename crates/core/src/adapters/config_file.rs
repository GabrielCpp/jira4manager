use std::path::PathBuf;

use crate::config::DebugOverrides;
use crate::ports::{Config, ConfigError, ConfigStore};

const FILE_NAME: &str = "config.toml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFile {
    path: PathBuf,
}

impl ConfigFile {
    #[must_use]
    pub fn in_dir(dir: impl Into<PathBuf>) -> Self {
        Self {
            path: dir.into().join(FILE_NAME),
        }
    }

    #[must_use]
    pub fn locate(overrides: &DebugOverrides) -> Option<Self> {
        if let Some(dir) = &overrides.config_dir {
            return Some(Self::in_dir(dir));
        }
        directories::ProjectDirs::from("", "", "jira4manager")
            .map(|dirs| Self::in_dir(dirs.config_dir()))
    }

    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl ConfigStore for ConfigFile {
    fn load(&self) -> Result<Option<Config>, ConfigError> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(ConfigError::Unreadable(error.to_string())),
        };
        toml::from_str(&text)
            .map(Some)
            .map_err(|error| ConfigError::Unreadable(error.to_string()))
    }

    fn save(&self, config: &Config) -> Result<(), ConfigError> {
        let text = toml::to_string_pretty(config)
            .map_err(|error| ConfigError::Unwritable(error.to_string()))?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| ConfigError::Unwritable(error.to_string()))?;
        }
        std::fs::write(&self.path, text).map_err(|error| ConfigError::Unwritable(error.to_string()))
    }
}
