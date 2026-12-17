use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "stored_folder"
    )]
    pub copy_folder: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub boards: BTreeMap<String, u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum StoredFolder {
    Text(String),
    Units(Vec<Unit>),
}

#[cfg(unix)]
type Unit = u8;
#[cfg(windows)]
type Unit = u16;

impl From<&Path> for StoredFolder {
    fn from(folder: &Path) -> Self {
        folder.to_str().map_or_else(
            || Self::Units(units(folder)),
            |text| Self::Text(text.to_owned()),
        )
    }
}

impl From<StoredFolder> for PathBuf {
    fn from(stored: StoredFolder) -> Self {
        match stored {
            StoredFolder::Text(text) => text.into(),
            StoredFolder::Units(units) => from_units(units),
        }
    }
}

#[cfg(unix)]
fn units(folder: &Path) -> Vec<Unit> {
    std::os::unix::ffi::OsStrExt::as_bytes(folder.as_os_str()).to_vec()
}

#[cfg(unix)]
fn from_units(units: Vec<Unit>) -> PathBuf {
    <OsString as std::os::unix::ffi::OsStringExt>::from_vec(units).into()
}

#[cfg(windows)]
fn units(folder: &Path) -> Vec<Unit> {
    std::os::windows::ffi::OsStrExt::encode_wide(folder.as_os_str()).collect()
}

#[cfg(windows)]
fn from_units(units: Vec<Unit>) -> PathBuf {
    <OsString as std::os::windows::ffi::OsStringExt>::from_wide(&units).into()
}

mod stored_folder {
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::StoredFolder;

    #[allow(clippy::ref_option)]
    pub fn serialize<S: Serializer>(
        folder: &Option<PathBuf>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        folder
            .as_deref()
            .map(<StoredFolder as From<&Path>>::from)
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<PathBuf>, D::Error> {
        Ok(Option::<StoredFolder>::deserialize(deserializer)?.map(PathBuf::from))
    }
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
