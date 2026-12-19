use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use jira_api::Token;

use crate::config_store::{Config, ConfigError, ConfigStore};
use crate::copy_folder::{CopyError, CopyFile, CopyFolder, Verdict, Wrote};
use crate::credential_store::{CredentialStore, KeychainError};
use crate::state::copy_file::same_site;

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
    load_holds: VecDeque<Gate>,
    save_holds: VecDeque<Gate>,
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
        self.lock().load_holds.push_back(gate);
        hold
    }

    #[must_use]
    pub fn hold_save(&self) -> StoreHold {
        let (hold, gate) = gate();
        self.lock().save_holds.push_back(gate);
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
            let held = inner.load_holds.pop_front();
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
        let held = {
            let mut inner = self.lock();
            let held = inner.save_holds.pop_front();
            inner.blocked.admit(held)
        };
        wait_on(held);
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

pub const TEST_HOME: &str = "/home/ana";

#[derive(Default)]
struct Folders {
    refused: Vec<PathBuf>,
    unwritable: Vec<(Option<PathBuf>, String)>,
    kept: Vec<String>,
    judged: Vec<(PathBuf, String)>,
    written: Vec<(PathBuf, CopyFile)>,
    deleted: Vec<(PathBuf, String)>,
    delete_kept: Vec<Option<PathBuf>>,
    aliases: HashMap<PathBuf, PathBuf>,
    delete_failures: Vec<(PathBuf, String, usize)>,
    judge_holds: VecDeque<Gate>,
    write_holds: VecDeque<Gate>,
    delete_holds: VecDeque<Gate>,
    blocked: Blocked,
}

enum Part {
    Prefix(OsString),
    RootDir,
    CurDir,
    ParentDir,
    Normal(OsString),
}

fn parts_of(path: &Path) -> Vec<Part> {
    path.components()
        .map(|comp| match comp {
            Component::Prefix(prefix) => Part::Prefix(prefix.as_os_str().to_os_string()),
            Component::RootDir => Part::RootDir,
            Component::CurDir => Part::CurDir,
            Component::ParentDir => Part::ParentDir,
            Component::Normal(name) => Part::Normal(name.to_os_string()),
        })
        .collect()
}

fn push_normalized(out: &mut PathBuf, part: Part) {
    match part {
        Part::CurDir => {}
        Part::ParentDir => match out.components().next_back() {
            Some(Component::Normal(_)) => {
                out.pop();
            }
            Some(Component::RootDir | Component::Prefix(_)) => {}
            Some(Component::ParentDir | Component::CurDir) | None => {
                out.push(Component::ParentDir);
            }
        },
        Part::RootDir => out.push(Component::RootDir),
        Part::Prefix(prefix) => out.push(prefix),
        Part::Normal(name) => out.push(name),
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        return PathBuf::new();
    }
    let mut out = PathBuf::new();
    for part in parts_of(path) {
        push_normalized(&mut out, part);
    }
    if out.as_os_str().is_empty() {
        out.push(Component::CurDir);
    }
    out
}

fn resolve_canonical(aliases: &HashMap<PathBuf, PathBuf>, folder: &Path) -> PathBuf {
    if folder.as_os_str().is_empty() {
        return PathBuf::new();
    }
    let normalized_aliases: HashMap<PathBuf, &PathBuf> = aliases
        .iter()
        .map(|(alias, target)| (normalize_path(alias), target))
        .collect();
    let mut resolved = PathBuf::new();
    let mut queue: VecDeque<Part> = parts_of(folder).into();
    let mut expansions = 0;
    while let Some(part) = queue.pop_front() {
        let is_normal = matches!(part, Part::Normal(_));
        push_normalized(&mut resolved, part);
        if is_normal
            && expansions < 16
            && let Some(target) = normalized_aliases.get(&resolved)
        {
            expansions += 1;
            if target.is_absolute() {
                resolved.clear();
            } else {
                resolved.pop();
            }
            for target_part in parts_of(target).into_iter().rev() {
                queue.push_front(target_part);
            }
        }
    }
    if resolved.as_os_str().is_empty() {
        resolved.push(Component::CurDir);
    }
    resolved
}

#[derive(Default)]
pub struct MemoryCopyFolder {
    inner: Mutex<Folders>,
}

impl MemoryCopyFolder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Folders> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn refuse(&self, folder: impl Into<PathBuf>) {
        self.lock().refused.push(folder.into());
    }

    pub fn refuse_writes(&self, path: &str) {
        self.lock().unwritable.push((None, path.to_owned()));
    }

    pub fn refuse_writes_in(&self, folder: impl Into<PathBuf>, path: &str) {
        self.lock()
            .unwritable
            .push((Some(folder.into()), path.to_owned()));
    }

    pub fn allow_writes(&self, path: &str) {
        self.lock().unwritable.retain(|(_, held)| held != path);
    }

    pub fn keep_own(&self, path: &str) {
        self.lock().kept.push(path.to_owned());
    }

    #[must_use]
    pub fn judged(&self) -> Vec<(PathBuf, String)> {
        self.lock().judged.clone()
    }

    #[must_use]
    pub fn written(&self) -> Vec<(PathBuf, CopyFile)> {
        self.lock().written.clone()
    }

    pub fn clear_written(&self) {
        self.lock().written.clear();
    }

    #[must_use]
    pub fn written_paths(&self) -> Vec<String> {
        let inner = self.lock();
        inner
            .written
            .iter()
            .map(|(_, file)| file.path.clone())
            .collect()
    }

    #[must_use]
    pub fn text_of(&self, path: &str) -> Option<String> {
        let inner = self.lock();
        let found = inner
            .written
            .iter()
            .rev()
            .find(|(_, file)| file.path == path);
        found.map(|(_, file)| file.text.clone())
    }

    #[must_use]
    pub fn hold_judge(&self) -> StoreHold {
        let (hold, gate) = gate();
        self.lock().judge_holds.push_back(gate);
        hold
    }

    #[must_use]
    pub fn hold_write(&self) -> StoreHold {
        let (hold, gate) = gate();
        self.lock().write_holds.push_back(gate);
        hold
    }

    #[must_use]
    pub fn hold_delete(&self) -> StoreHold {
        let (hold, gate) = gate();
        self.lock().delete_holds.push_back(gate);
        hold
    }

    pub fn fail_delete(&self, folder: impl Into<PathBuf>, count: usize) {
        self.fail_delete_for(folder, super::TEST_SITE, count);
    }

    pub fn fail_delete_for(&self, folder: impl Into<PathBuf>, site: &str, count: usize) {
        let path = folder.into();
        let mut inner = self.lock();
        let target = resolve_canonical(&inner.aliases, &path);
        let aliases = inner.aliases.clone();
        inner.delete_failures.retain(|(held, held_site, _)| {
            !(resolve_canonical(&aliases, held) == target && same_site(held_site, site))
        });
        inner.delete_failures.push((path, site.to_owned(), count));
    }

    pub fn allow_delete(&self, folder: impl AsRef<Path>) {
        let mut inner = self.lock();
        let target = resolve_canonical(&inner.aliases, folder.as_ref());
        let aliases = inner.aliases.clone();
        inner
            .delete_failures
            .retain(|(path, _, _)| resolve_canonical(&aliases, path) != target);
    }

    pub fn alias(&self, alias: impl Into<PathBuf>, target: impl Into<PathBuf>) {
        self.lock().aliases.insert(alias.into(), target.into());
    }

    #[must_use]
    pub fn deleted(&self) -> Vec<(PathBuf, String)> {
        self.lock().deleted.clone()
    }

    #[must_use]
    pub fn delete_kept(&self) -> Vec<Option<PathBuf>> {
        self.lock().delete_kept.clone()
    }

    pub fn clear_deleted(&self) {
        let mut inner = self.lock();
        inner.deleted.clear();
        inner.delete_kept.clear();
    }

    #[must_use]
    pub fn held_calls(&self) -> u64 {
        self.lock().blocked.count()
    }
}

impl CopyFolder for MemoryCopyFolder {
    fn canonical(&self, folder: &Path) -> PathBuf {
        let inner = self.lock();
        resolve_canonical(&inner.aliases, folder)
    }

    fn judge(&self, folder: &Path, site: &str) -> Verdict {
        let held = {
            let mut inner = self.lock();
            let held = inner.judge_holds.pop_front();
            inner.blocked.admit(held)
        };
        wait_on(held);
        let mut inner = self.lock();
        inner.judged.push((folder.to_path_buf(), site.to_owned()));
        let canon = resolve_canonical(&inner.aliases, folder);
        if inner
            .refused
            .iter()
            .any(|refused| resolve_canonical(&inner.aliases, refused) == canon)
        {
            Verdict::Refused
        } else {
            Verdict::Accepted
        }
    }

    fn write(
        &self,
        folder: &Path,
        _site: &str,
        files: &[CopyFile],
    ) -> Vec<Result<Wrote, CopyError>> {
        let held = {
            let mut inner = self.lock();
            let held = inner.write_holds.pop_front();
            inner.blocked.admit(held)
        };
        wait_on(held);
        let mut inner = self.lock();
        let canon = resolve_canonical(&inner.aliases, folder);
        files
            .iter()
            .map(|file| {
                let is_unwritable = inner.unwritable.iter().any(|(target, held)| {
                    held == &file.path
                        && target
                            .as_ref()
                            .is_none_or(|target| resolve_canonical(&inner.aliases, target) == canon)
                });
                if is_unwritable {
                    Err(CopyError::Unwritable {
                        path: file.path.clone(),
                        reason: "the folder is read-only".to_owned(),
                    })
                } else if inner.kept.contains(&file.path) {
                    Ok(Wrote::Skipped)
                } else {
                    inner.written.push((folder.to_path_buf(), file.clone()));
                    Ok(Wrote::Written)
                }
            })
            .collect()
    }

    fn delete_copy(&self, folder: &Path, site: &str, keep: Option<&Path>) -> usize {
        let held = {
            let mut inner = self.lock();
            let held = inner.delete_holds.pop_front();
            inner.blocked.admit(held)
        };
        wait_on(held);
        let mut inner = self.lock();
        let canon_root = resolve_canonical(&inner.aliases, folder);
        let canon_keep = keep.map(|kept| resolve_canonical(&inner.aliases, kept));
        if canon_keep.as_deref() == Some(canon_root.as_path()) {
            return 0;
        }
        inner.deleted.push((folder.to_path_buf(), site.to_owned()));
        inner.delete_kept.push(keep.map(Path::to_path_buf));
        inner
            .delete_failures
            .iter()
            .rev()
            .find(|(path, held_site, _)| {
                resolve_canonical(&inner.aliases, path) == canon_root && same_site(held_site, site)
            })
            .map_or(0, |(_, _, count)| *count)
    }

    fn home(&self) -> Option<PathBuf> {
        Some(PathBuf::from(TEST_HOME))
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::test_support::wait_until;

    #[test]
    fn memory_config_load_holds_release_in_fifo_order() {
        let store = Arc::new(MemoryConfig::new());
        let first = store.hold_load();
        let second = store.hold_load();
        let (done_tx, done_rx) = channel();

        let s1 = Arc::clone(&store);
        let tx1 = done_tx.clone();
        let t1 = thread::spawn(move || {
            let _ = s1.load();
            tx1.send(1).unwrap();
        });
        wait_until("first config load held", || store.held_calls() >= 1);

        let s2 = Arc::clone(&store);
        let t2 = thread::spawn(move || {
            let _ = s2.load();
            done_tx.send(2).unwrap();
        });
        wait_until("second config load held", || store.held_calls() >= 2);

        first.release();
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(2)).unwrap(), 1);
        second.release();
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(2)).unwrap(), 2);
        t1.join().unwrap();
        t2.join().unwrap();
    }

    #[test]
    fn memory_copy_folder_matches_disk_contract_for_keep_aliases_and_same_site() {
        let folder = MemoryCopyFolder::new();
        folder.alias("/home/ana/link", "/home/ana/notes/jira");

        assert_eq!(
            folder.canonical(Path::new("/home/ana/link/sub")),
            PathBuf::from("/home/ana/notes/jira/sub")
        );
        assert_eq!(
            folder.canonical(Path::new("/home/ana/link/sub/..")),
            PathBuf::from("/home/ana/notes/jira")
        );
        assert_eq!(
            folder.canonical(Path::new("/home/ana/link/..")),
            PathBuf::from("/home/ana/notes")
        );
        assert_eq!(
            folder.canonical(Path::new("../../a/../b")),
            PathBuf::from("../../b")
        );

        folder.refuse_writes_in("/home/ana/read-only", "epics/index.md");
        let index = CopyFile {
            path: "epics/index.md".to_owned(),
            text: "---\n".to_owned(),
            issue: None,
        };
        assert!(
            folder.write(
                Path::new("/home/ana/notes/jira"),
                super::super::TEST_SITE,
                std::slice::from_ref(&index)
            )[0]
            .is_ok()
        );
        assert!(
            folder.write(
                Path::new("/home/ana/read-only"),
                super::super::TEST_SITE,
                std::slice::from_ref(&index)
            )[0]
            .is_err()
        );

        folder.refuse("/home/ana/notes/jira/sub");
        assert_eq!(
            folder.judge(Path::new("/home/ana/link/sub"), super::super::TEST_SITE),
            Verdict::Refused
        );

        folder.fail_delete("/home/ana/notes/jira", 2);
        assert_eq!(
            folder.delete_copy(
                Path::new("/home/ana/notes/jira"),
                super::super::TEST_SITE,
                Some(Path::new("/home/ana/link")),
            ),
            0
        );
        assert_eq!(folder.deleted(), []);
        assert_eq!(folder.delete_kept(), []);

        assert_eq!(
            folder.delete_copy(
                Path::new("/home/ana/link"),
                "https://acme-labs.atlassian.net/",
                None,
            ),
            2
        );
        assert_eq!(
            folder.delete_copy(
                Path::new("/home/ana/link"),
                "https://other-labs.atlassian.net",
                None,
            ),
            0
        );

        folder.fail_delete_for(
            "/home/ana/notes/jira",
            "https://other-labs.atlassian.net/",
            4,
        );
        assert_eq!(
            folder.delete_copy(
                Path::new("/home/ana/link"),
                "https://other-labs.atlassian.net",
                None,
            ),
            4
        );
        folder.allow_delete("/home/ana/link");
        assert_eq!(
            folder.delete_copy(
                Path::new("/home/ana/notes/jira"),
                super::super::TEST_SITE,
                None,
            ),
            0
        );
    }

    #[test]
    fn memory_copy_folder_distinguishes_empty_path_from_curdir_and_collapsed_dotdot() {
        let folder = MemoryCopyFolder::new();
        folder.alias("rel-link", "target");

        assert_eq!(folder.canonical(Path::new("")), PathBuf::new());
        assert_eq!(folder.canonical(Path::new(".")), PathBuf::from("."));
        assert_eq!(folder.canonical(Path::new("a/..")), PathBuf::from("."));
        assert_eq!(
            folder.canonical(Path::new("rel-link/..")),
            PathBuf::from(".")
        );
        assert!(!folder.same_folder(Path::new("."), Path::new("")));
        assert!(!folder.same_folder(Path::new("a/.."), Path::new("")));
        assert!(folder.same_folder(Path::new("."), Path::new("a/..")));
        assert_eq!(
            folder.delete_copy(Path::new("."), super::super::TEST_SITE, Some(Path::new("")),),
            0
        );
        assert_eq!(
            folder.deleted(),
            vec![(PathBuf::from("."), super::super::TEST_SITE.to_owned())]
        );
    }
}
