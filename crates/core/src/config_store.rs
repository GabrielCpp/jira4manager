use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::credential_store::KeychainError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("the config file cannot be read: {0}")]
    Unreadable(String),
    #[error("the config file cannot be written: {0}")]
    Unwritable(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum View {
    Issues,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub site: String,
    pub email: String,
    #[serde(default)]
    pub last_project: Option<String>,
    #[serde(default)]
    pub last_view: Option<View>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub boards: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveFailure {
    Settings,
    Keychain(KeychainError),
}

pub trait ConfigStore: Send + Sync {
    fn load(&self) -> Result<Option<Config>, ConfigError>;
    fn save(&self, config: &Config) -> Result<(), ConfigError>;
}
