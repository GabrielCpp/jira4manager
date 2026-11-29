use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use jira_api::{Credentials, JiraApi, Token};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeychainError {
    #[error("the keychain is unavailable")]
    Unavailable,
    #[error("the keychain cannot be read")]
    Unreadable,
    #[error("the keychain refused to remove the entry")]
    Refused,
}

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

pub trait CredentialStore: Send + Sync {
    fn read(&self) -> Result<Option<Token>, KeychainError>;
    fn write(&self, token: &Token) -> Result<(), KeychainError>;
    fn delete(&self, issued_for: &Token) -> Result<(), KeychainError>;
}

pub trait ConfigStore: Send + Sync {
    fn load(&self) -> Result<Option<Config>, ConfigError>;
    fn save(&self, config: &Config) -> Result<(), ConfigError>;
}

pub trait Clock: Send + Sync {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()>;
    fn now_unix(&self) -> i64;
    fn offset_at(&self, unix: i64) -> i64;
}

pub trait JiraConnector: Send + Sync {
    fn connect(&self, credentials: &Credentials) -> Arc<dyn JiraApi>;
}
