use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::config::DebugOverrides;
use crate::config_store::{Config, ConfigError, ConfigStore, StoredFolder, View};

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
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| ConfigError::Unreadable(error.to_string()))?;
        classify(&table)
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

fn text_of(table: &toml::Table, key: &str) -> Result<Option<String>, ConfigError> {
    match table.get(key) {
        None => Ok(None),
        Some(toml::Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(ConfigError::Unreadable(format!("{key} is not text"))),
    }
}

fn filled(text: Option<String>) -> Option<String> {
    text.map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn folder_of(table: &toml::Table) -> Result<Option<PathBuf>, ConfigError> {
    let Some(value) = table.get("copy_folder") else {
        return Ok(None);
    };
    let folder = value
        .clone()
        .try_into::<StoredFolder>()
        .map(PathBuf::from)
        .map_err(|_| ConfigError::Unreadable("copy_folder is not a path".to_owned()))?;
    Ok(Some(folder).filter(|folder| !folder.as_os_str().is_empty()))
}

fn boards_of(table: &toml::Table) -> Result<BTreeMap<String, u64>, ConfigError> {
    let entries = match table.get("boards") {
        None => return Ok(BTreeMap::new()),
        Some(toml::Value::Table(entries)) => entries,
        Some(_) => return Err(ConfigError::Unreadable("boards is not a table".to_owned())),
    };
    entries
        .iter()
        .map(|(project, value)| {
            value
                .as_integer()
                .and_then(|id| u64::try_from(id).ok())
                .filter(|id| *id > 0)
                .map(|id| (project.clone(), id))
                .ok_or_else(|| {
                    ConfigError::Unreadable(format!("boards.{project} is not a board id"))
                })
        })
        .collect()
}

fn classify(table: &toml::Table) -> Result<Option<Config>, ConfigError> {
    let site = filled(text_of(table, "site")?);
    let email = filled(text_of(table, "email")?);
    let last_project = filled(text_of(table, "last_project")?);
    if let Some(site) = &site {
        let url = url::Url::parse(site)
            .map_err(|error| ConfigError::Unreadable(format!("site is not a URL: {error}")))?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
            return Err(ConfigError::Unreadable(
                "site is not an http or https URL".to_owned(),
            ));
        }
    }
    let copy_folder = folder_of(table)?;
    let boards = boards_of(table)?;
    let last_view = match table.get("last_view") {
        None => None,
        Some(toml::Value::String(name)) => {
            toml::Value::String(name.clone()).try_into::<View>().ok()
        }
        Some(_) => {
            return Err(ConfigError::Unreadable("last_view is not text".to_owned()));
        }
    };
    Ok(match (site, email) {
        (Some(site), Some(email)) => Some(Config {
            site,
            email,
            last_project,
            last_view,
            copy_folder,
            boards,
        }),
        _ => None,
    })
}
