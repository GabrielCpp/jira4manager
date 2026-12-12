use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use jira_api::Token;

use crate::config_store::{Config, ConfigError, ConfigStore};
use crate::credential_store::{CredentialStore, KeychainError};

#[must_use]
pub fn remembered_boards(entries: &[(&str, u64)]) -> BTreeMap<String, u64> {
    entries
        .iter()
        .map(|(project, board)| ((*project).to_owned(), *board))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeychainMode {
    Works,
    Unavailable,
    Unreadable,
    RefusesDelete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreCall {
    Read,
    Write,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreOp {
    Read,
    Delete,
}

impl StoreOp {
    fn call(self) -> StoreCall {
        match self {
            Self::Read => StoreCall::Read,
            Self::Delete => StoreCall::Delete,
        }
    }
}

#[derive(Debug)]
pub struct StoreHold {
    _gate: Sender<()>,
    released: Arc<AtomicBool>,
}

impl StoreHold {
    pub fn release(self) {
        drop(self);
    }
}

impl Drop for StoreHold {
    fn drop(&mut self) {
        self.released.store(true, Ordering::SeqCst);
    }
}

struct Gate {
    open: Receiver<()>,
    released: Arc<AtomicBool>,
}

fn gate() -> (StoreHold, Gate) {
    let (sender, open) = channel();
    let released = Arc::new(AtomicBool::new(false));
    let hold = StoreHold {
        _gate: sender,
        released: Arc::clone(&released),
    };
    (hold, Gate { open, released })
}

#[derive(Default)]
struct Blocked(Vec<Arc<AtomicBool>>);

impl Blocked {
    fn admit(&mut self, gate: Option<Gate>) -> Option<Gate> {
        if let Some(gate) = &gate {
            self.0.push(Arc::clone(&gate.released));
        }
        gate
    }

    fn count(&self) -> u64 {
        let held = self.0.iter().filter(|done| !done.load(Ordering::SeqCst));
        held.map(|_| 1).sum()
    }
}

fn wait_on(gate: Option<Gate>) {
    if let Some(gate) = gate {
        let _ = gate.open.recv();
    }
}

struct Keychain {
    mode: KeychainMode,
    entry: Option<String>,
    calls: Vec<StoreCall>,
    deletions: Vec<String>,
    holds: Vec<(StoreOp, Gate)>,
    blocked: Blocked,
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
                entry: None,
                calls: Vec::new(),
                deletions: Vec::new(),
                holds: Vec::new(),
                blocked: Blocked::default(),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Keychain> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn put(&self, token: &str) {
        self.lock().entry = Some(token.to_string());
    }

    pub fn set_mode(&self, mode: KeychainMode) {
        self.lock().mode = mode;
    }

    #[must_use]
    pub fn token(&self) -> Option<String> {
        self.lock().entry.clone()
    }

    #[must_use]
    pub fn entries(&self) -> Vec<String> {
        self.lock().entry.iter().cloned().collect()
    }

    #[must_use]
    pub fn calls(&self) -> Vec<StoreCall> {
        self.lock().calls.clone()
    }

    #[must_use]
    pub fn deletions(&self) -> Vec<String> {
        self.lock().deletions.clone()
    }

    #[must_use]
    pub fn hold(&self, op: StoreOp) -> StoreHold {
        let (hold, gate) = gate();
        self.lock().holds.push((op, gate));
        hold
    }

    #[must_use]
    pub fn held_calls(&self) -> u64 {
        self.lock().blocked.count()
    }

    fn arrive(&self, op: StoreOp) {
        let held = {
            let mut inner = self.lock();
            inner.calls.push(op.call());
            let held = inner
                .holds
                .iter()
                .position(|(held, _)| *held == op)
                .map(|at| inner.holds.remove(at).1);
            inner.blocked.admit(held)
        };
        wait_on(held);
    }
}

impl CredentialStore for FakeCredentialStore {
    fn read(&self) -> Result<Option<Token>, KeychainError> {
        self.arrive(StoreOp::Read);
        let inner = self.lock();
        match inner.mode {
            KeychainMode::Unavailable => Err(KeychainError::Unavailable),
            KeychainMode::Unreadable => Err(KeychainError::Unreadable),
            _ => Ok(inner.entry.clone().map(Token::new)),
        }
    }

    fn write(&self, token: &Token) -> Result<(), KeychainError> {
        let mut inner = self.lock();
        inner.calls.push(StoreCall::Write);
        if inner.mode == KeychainMode::Unavailable {
            return Err(KeychainError::Unavailable);
        }
        inner.entry = Some(token.expose().to_string());
        Ok(())
    }

    fn delete(&self, issued_for: &Token) -> Result<(), KeychainError> {
        self.arrive(StoreOp::Delete);
        let mut inner = self.lock();
        inner.deletions.push(issued_for.expose().to_string());
        if matches!(
            inner.mode,
            KeychainMode::Unavailable | KeychainMode::Unreadable | KeychainMode::RefusesDelete
        ) {
            return Err(KeychainError::Refused);
        }
        if inner.entry.as_deref() == Some(issued_for.expose()) {
            inner.entry = None;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Memory {
    config: Option<Config>,
    unreadable: bool,
    unwritable: bool,
    saves: Vec<Config>,
    load_holds: Vec<Gate>,
    blocked: Blocked,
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

    pub fn make_unwritable(&self) {
        self.lock().unwritable = true;
    }

    #[must_use]
    pub fn current(&self) -> Option<Config> {
        self.lock().config.clone()
    }

    #[must_use]
    pub fn saves(&self) -> Vec<Config> {
        self.lock().saves.clone()
    }

    #[must_use]
    pub fn hold_load(&self) -> StoreHold {
        let (hold, gate) = gate();
        self.lock().load_holds.push(gate);
        hold
    }

    #[must_use]
    pub fn held_calls(&self) -> u64 {
        self.lock().blocked.count()
    }
}

impl ConfigStore for MemoryConfig {
    fn load(&self) -> Result<Option<Config>, ConfigError> {
        let held = {
            let mut inner = self.lock();
            let held = inner.load_holds.pop();
            inner.blocked.admit(held)
        };
        wait_on(held);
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
        if inner.unwritable {
            return Err(ConfigError::Unwritable(
                "the folder is read-only".to_string(),
            ));
        }
        inner.unreadable = false;
        inner.config = Some(config.clone());
        inner.saves.push(config.clone());
        Ok(())
    }
}

#[must_use]
pub fn arranged_stores(
    mode: KeychainMode,
    token: Option<&str>,
    config: Option<Config>,
    unreadable: bool,
    unwritable: bool,
    holds: &[StoreOp],
) -> (Arc<FakeCredentialStore>, Arc<MemoryConfig>, Vec<StoreHold>) {
    let keychain = Arc::new(FakeCredentialStore::new(mode));
    if let Some(token) = token {
        keychain.put(token);
    }
    let file = Arc::new(MemoryConfig::new());
    if let Some(saved) = config {
        file.put(saved);
    }
    if unreadable {
        file.make_unreadable();
    }
    if unwritable {
        file.make_unwritable();
    }
    let held = holds.iter().map(|op| keychain.hold(*op)).collect();
    (keychain, file, held)
}
