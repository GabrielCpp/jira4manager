use std::sync::{Mutex, PoisonError};

use jira_api::Token;

use crate::ports::{Account, Config, ConfigError, ConfigStore, CredentialStore, KeychainError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeychainMode {
    Works,
    Unavailable,
    Unreadable,
    RefusesDelete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreCall {
    Read(String, String),
    Write(String, String),
    Delete(String, String),
}

struct Keychain {
    mode: KeychainMode,
    entries: Vec<(String, String, String)>,
    calls: Vec<StoreCall>,
}

pub struct FakeCredentialStore {
    inner: Mutex<Keychain>,
}

impl FakeCredentialStore {
    #[must_use]
    pub fn new(mode: KeychainMode) -> Self {
        Self {
            inner: Mutex::new(Keychain {
                mode,
                entries: Vec::new(),
                calls: Vec::new(),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Keychain> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn put(&self, site: &str, email: &str, token: &str) {
        let mut inner = self.lock();
        inner
            .entries
            .retain(|(known_site, known_email, _)| !(known_site == site && known_email == email));
        inner
            .entries
            .push((site.to_string(), email.to_string(), token.to_string()));
    }

    pub fn set_mode(&self, mode: KeychainMode) {
        self.lock().mode = mode;
    }

    #[must_use]
    pub fn token_for(&self, site: &str, email: &str) -> Option<String> {
        self.lock()
            .entries
            .iter()
            .find(|(known_site, known_email, _)| known_site == site && known_email == email)
            .map(|(_, _, token)| token.clone())
    }

    #[must_use]
    pub fn entries(&self) -> usize {
        self.lock().entries.len()
    }

    #[must_use]
    pub fn calls(&self) -> Vec<StoreCall> {
        self.lock().calls.clone()
    }
}

impl CredentialStore for FakeCredentialStore {
    fn read(&self, account: &Account) -> Result<Option<Token>, KeychainError> {
        let mut inner = self.lock();
        inner
            .calls
            .push(StoreCall::Read(account.site.clone(), account.email.clone()));
        match inner.mode {
            KeychainMode::Unavailable => Err(KeychainError::Unavailable),
            KeychainMode::Unreadable => Err(KeychainError::Unreadable),
            _ => Ok(inner
                .entries
                .iter()
                .find(|(site, email, _)| *site == account.site && *email == account.email)
                .map(|(_, _, token)| Token::new(token.clone()))),
        }
    }

    fn write(&self, account: &Account, token: &Token) -> Result<(), KeychainError> {
        let mut inner = self.lock();
        inner.calls.push(StoreCall::Write(
            account.site.clone(),
            account.email.clone(),
        ));
        if inner.mode == KeychainMode::Unavailable {
            return Err(KeychainError::Unavailable);
        }
        inner
            .entries
            .retain(|(site, email, _)| !(*site == account.site && *email == account.email));
        inner.entries.push((
            account.site.clone(),
            account.email.clone(),
            token.expose().to_string(),
        ));
        Ok(())
    }

    fn delete(&self, account: &Account) -> Result<(), KeychainError> {
        let mut inner = self.lock();
        inner.calls.push(StoreCall::Delete(
            account.site.clone(),
            account.email.clone(),
        ));
        if matches!(
            inner.mode,
            KeychainMode::Unavailable | KeychainMode::RefusesDelete
        ) {
            return Err(KeychainError::Refused);
        }
        inner
            .entries
            .retain(|(site, email, _)| !(*site == account.site && *email == account.email));
        Ok(())
    }
}

#[derive(Default)]
struct Memory {
    config: Option<Config>,
    unreadable: bool,
    saves: Vec<Config>,
}

#[derive(Default)]
pub struct MemoryConfig {
    inner: Mutex<Memory>,
}

impl MemoryConfig {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Memory> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn put(&self, config: Config) {
        self.lock().config = Some(config);
    }

    pub fn make_unreadable(&self) {
        self.lock().unreadable = true;
    }

    #[must_use]
    pub fn current(&self) -> Option<Config> {
        self.lock().config.clone()
    }

    #[must_use]
    pub fn saves(&self) -> Vec<Config> {
        self.lock().saves.clone()
    }
}

impl ConfigStore for MemoryConfig {
    fn load(&self) -> Result<Option<Config>, ConfigError> {
        let inner = self.lock();
        if inner.unreadable {
            return Err(ConfigError::Unreadable(
                "the file is unreadable".to_string(),
            ));
        }
        Ok(inner.config.clone())
    }

    fn save(&self, config: &Config) -> Result<(), ConfigError> {
        let mut inner = self.lock();
        inner.config = Some(config.clone());
        inner.saves.push(config.clone());
        Ok(())
    }
}
