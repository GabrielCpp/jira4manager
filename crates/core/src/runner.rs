use std::cell::Cell;
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::future::Future;
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_channel::{Receiver, Sender};
use futures::future::{Either, select};
use jira_api::{
    AssignableIn, Board, BoardConfiguration, BoardIssueQuery, CardList, CreateField,
    EPIC_ROW_FIELDS, GO_TO_ISSUE_LIMIT, IssueContent, IssueDetail, IssueEdit, IssueQuery, IssueRow,
    IssueType, JiraApi, JiraError, LABEL_PAGE_SIZE, LOOKUP_FIELDS, MEMBERSHIP_FIELDS, PAGE_SIZE,
    Person, PortScope, Priority, ROW_FIELDS, Scope, SearchPage, Sprint, SprintStates,
};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::OnceCell;
use tokio::task::JoinError;

use crate::activity::{Busy, counted};
use crate::app_model::{
    AppModel, Cmd, DeleteReason, EpicsOpened, Gathered, Msg, NewRow, Opened, Origin, PageQuery,
};
use crate::clock::Clock;
use crate::config::DebugOverrides;
use crate::config_store::{Config, ConfigError, ConfigStore, SaveFailure};
use crate::copy::NO_ANSWER_TIME;
use crate::copy_folder::{CopyFile, CopyFolder, Verdict};
use crate::credential_store::{CredentialStore, KeychainError};
use crate::jql::{ListQuery, PaletteQuery, by_keys, ranked_epics};
use crate::ports::JiraConnector;
use crate::snapshot::{CoreEvent, Intent, ListId, Snapshot};
use crate::state::backlog::{BacklogAnswer, HeadLists, section_heads};
use crate::state::board::{
    BoardAnswer, BoardHead, BoardKind, BoardLine, BoardListing, BoardRead, ProjectReads,
    ShownSprint, backlog_column, chosen, visible_columns,
};
use crate::state::board_query::BoardQuery;
use crate::state::comment::{CommentGather, CommentList};
use crate::state::copy_index::RankedList;
use crate::state::detail_pane::{DESCRIPTION_ID, PARENT_ID};
use crate::state::filter::{
    epic_type_ids, is_standard, lacks_levels, levelled_epic_types, levelled_types,
};
use crate::state::filtered::Filtered;
use crate::state::groups::StatusBook;
use crate::state::issue_filter::IssueFilter;
use crate::state::issue_list::{Appended, IssueList};
use crate::state::issue_values::{self, OfferedValue};
use crate::state::kept_copy::{FolderJudge, Story};
use crate::state::paged_list::PageAnswer;
use crate::state::pick_list::{PickAnswer, PickWhat, epic_picks, label_picks, people_picks};
use crate::state::read_list::ReadAnswer;
use crate::state::value_filters::Pill;
use crate::state::when::Zone;

#[derive(Clone)]
pub struct Ports {
    pub connector: Arc<dyn JiraConnector>,
    pub credentials: Arc<dyn CredentialStore>,
    pub config: Arc<dyn ConfigStore>,
    pub copy_folder: Arc<dyn CopyFolder>,
    pub clock: Arc<dyn Clock>,
    pub overrides: DebugOverrides,
}

pub struct CoreHandle {
    messages: Sender<Posted>,
    snapshots: Receiver<Snapshot>,
    events: Receiver<CoreEvent>,
    latest: Arc<Mutex<Snapshot>>,
    revision: Arc<AtomicU64>,
    outstanding: Arc<AtomicU64>,
    shutting_down: Arc<AtomicBool>,
    runtime: Option<Runtime>,
}

struct Posted {
    msg: Msg,
    asked: Option<u64>,
}

tokio::task_local! {
    static ASKED: u64;
}

fn post(messages: &Sender<Posted>, outstanding: &AtomicU64, msg: Msg) {
    let asked = ASKED.try_with(|asked| *asked).ok();
    outstanding.fetch_add(1, Ordering::SeqCst);
    if messages.try_send(Posted { msg, asked }).is_err() {
        outstanding.fetch_sub(1, Ordering::SeqCst);
    }
}

impl CoreHandle {
    pub fn send(&self, intent: Intent) {
        post(&self.messages, &self.outstanding, Msg::Intent(intent));
    }

    #[must_use]
    pub fn snapshots(&self) -> Receiver<Snapshot> {
        self.snapshots.clone()
    }

    #[must_use]
    pub fn events(&self) -> Receiver<CoreEvent> {
        self.events.clone()
    }

    #[must_use]
    pub fn latest(&self) -> Snapshot {
        self.latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }

    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.waits_only_on(0)
    }

    #[must_use]
    pub fn waits_only_on(&self, held_calls: u64) -> bool {
        self.outstanding.load(Ordering::SeqCst) <= held_calls
    }
}

impl Drop for CoreHandle {
    fn drop(&mut self) {
        self.shutting_down.store(true, Ordering::Release);
        self.messages.close();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

const WAIT_ATTEMPTS: u32 = 4;
const JITTER_MILLIS: u64 = 1000;
const SPRINT_PAGES: usize = 20;
const LABEL_PAGES: usize = 100;
const PEOPLE_PAGES: usize = 400;
const VALUE_PAGES: usize = 400;
const RANK_FIELDS: [&str; 1] = ["status"];
const RANK_PAGE_SIZE: u32 = 1000;
const STORY_READ_KEYS: usize = 100;
const KEYLESS: &str = "keyless:";

#[derive(Debug, Clone, Copy)]
enum Backoff {
    AsAsked,
    Growing,
}

impl Backoff {
    fn wait(self, attempt: u32, retry_after: u64) -> Duration {
        match self {
            Self::AsAsked => Duration::from_secs(retry_after),
            Self::Growing => growing_wait(attempt, retry_after, jitter()),
        }
    }
}

fn growing_wait(attempt: u32, retry_after: u64, jitter: Duration) -> Duration {
    let doubled = 1_u64 << (attempt - 1);
    Duration::from_secs(retry_after.max(doubled)) + jitter
}

fn jitter() -> Duration {
    Duration::from_millis(RandomState::new().hash_one(()) % JITTER_MILLIS)
}

struct BoardAsk {
    epoch: u64,
    project: String,
    generation: u64,
    project_id: Option<String>,
    types_held: bool,
    statuses_held: bool,
}

struct Executor {
    ports: Ports,
    api: Mutex<Option<Arc<dyn JiraApi>>>,
    paging: Mutex<Option<tokio::task::AbortHandle>>,
    lists: Mutex<HashMap<ListId, tokio::task::AbortHandle>>,
    reading: Mutex<Option<tokio::task::AbortHandle>>,
    commenting: Mutex<Option<tokio::task::AbortHandle>>,
    people: Mutex<Option<tokio::task::AbortHandle>>,
    searching: Mutex<Option<tokio::task::AbortHandle>>,
    values: Mutex<HashMap<Pill, tokio::task::AbortHandle>>,
    session: Mutex<Vec<tokio::task::AbortHandle>>,
    labels: Mutex<Arc<OnceCell<Vec<String>>>>,
    messages: Sender<Posted>,
    outstanding: Arc<AtomicU64>,
    shutting_down: Arc<AtomicBool>,
    events: Sender<CoreEvent>,
    config_queue: Mutex<ConfigQueue>,
    folder_ops: Sender<(FolderCmd, u64, Busy)>,
    folder_scheduler: Mutex<FolderScheduler>,
}

enum FolderCmd {
    Judge {
        epoch: u64,
        folder: PathBuf,
        site: String,
        current: Option<PathBuf>,
    },
    Write {
        serial: u64,
        folder: PathBuf,
        site: String,
        files: Vec<CopyFile>,
    },
    Delete {
        serial: u64,
        folder: PathBuf,
        site: String,
        keep: Option<PathBuf>,
    },
}

impl FolderCmd {
    fn folder(&self) -> &Path {
        match self {
            Self::Judge { folder, .. }
            | Self::Write { folder, .. }
            | Self::Delete { folder, .. } => folder,
        }
    }
}

struct QueuedFolderCmd {
    canonical: PathBuf,
    cmd: FolderCmd,
    asked: u64,
}

enum ConfigOp {
    SaveConfig(Config),
    SaveSignIn {
        credentials: jira_api::Credentials,
        copy_folder: Option<PathBuf>,
    },
}

pub struct Core;

impl Core {
    #[must_use]
    pub fn start(ports: Ports) -> CoreHandle {
        let (messages, inbox) = async_channel::unbounded::<Posted>();
        let (snapshot_tx, snapshots) = async_channel::unbounded();
        let (event_tx, events) = async_channel::unbounded();
        let (folder_tx, folder_rx) = async_channel::unbounded::<(FolderCmd, u64, Busy)>();
        let mut model = AppModel::new(ports.overrides.session.clone());
        model.set_zone(Zone::of(Arc::clone(&ports.clock)));
        model.set_home(ports.copy_folder.home());
        let latest = Arc::new(Mutex::new(model.snapshot()));
        let revision = Arc::new(AtomicU64::new(0));
        let outstanding = Arc::new(AtomicU64::new(0));
        let shutting_down = Arc::new(AtomicBool::new(false));
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok();
        let executor = Executor::new(
            ports,
            messages.clone(),
            Arc::clone(&outstanding),
            Arc::clone(&shutting_down),
            event_tx,
            folder_tx,
        );
        let router_executor = Arc::downgrade(&executor);
        let published = Arc::clone(&latest);
        let counter = Arc::clone(&revision);
        let unfinished = Arc::clone(&outstanding);
        let body = async move {
            let mut last = published
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            while let Ok(Posted { msg, asked }) = inbox.recv().await {
                model.set_now(executor.ports.clock.now_unix());
                let cmds = model.answered(msg, asked);
                let snapshot = model.snapshot();
                if snapshot != last {
                    *published.lock().unwrap_or_else(PoisonError::into_inner) = snapshot.clone();
                    let _ = snapshot_tx.try_send(snapshot.clone());
                    last = snapshot;
                }
                counter.fetch_add(1, Ordering::SeqCst);
                for cmd in cmds {
                    executor.dispatch(cmd, model.clock());
                }
                unfinished.fetch_sub(1, Ordering::SeqCst);
            }
        };
        if let Some(runtime) = runtime.as_ref() {
            runtime.spawn(async move {
                while let Ok((cmd, asked, busy)) = folder_rx.recv().await {
                    let Some(executor) = router_executor.upgrade() else {
                        break;
                    };
                    executor.route_folder_cmd(cmd, asked, busy).await;
                }
            });
            runtime.spawn(body);
        }
        post(&messages, &outstanding, Msg::Boot);
        CoreHandle {
            messages,
            snapshots,
            events,
            latest,
            revision,
            outstanding,
            shutting_down,
            runtime,
        }
    }
}

enum Route {
    StopIssues(Vec<ListId>),
    StopList(ListId),
    StopRead,
    EndSession,
    Config(ConfigOp),
    Folder(FolderCmd),
    Spawn(Cmd),
}

fn route_cmd(cmd: Cmd) -> Route {
    match cmd {
        Cmd::StopIssues { keep } => Route::StopIssues(keep),
        Cmd::StopList { list } => Route::StopList(list),
        Cmd::StopRead => Route::StopRead,
        Cmd::EndSession => Route::EndSession,
        Cmd::SaveConfig(config) => Route::Config(ConfigOp::SaveConfig(config)),
        Cmd::SaveSignIn {
            credentials,
            copy_folder,
        } => Route::Config(ConfigOp::SaveSignIn {
            credentials,
            copy_folder,
        }),
        Cmd::JudgeFolder {
            epoch,
            folder,
            site,
            current,
        } => Route::Folder(FolderCmd::Judge {
            epoch,
            folder,
            site,
            current,
        }),
        Cmd::WriteCopy {
            serial,
            folder,
            site,
            files,
        } => Route::Folder(FolderCmd::Write {
            serial,
            folder,
            site,
            files,
        }),
        Cmd::DeleteCopy {
            serial,
            folder,
            site,
            keep,
        } => Route::Folder(FolderCmd::Delete {
            serial,
            folder,
            site,
            keep,
        }),
        cmd @ (Cmd::LoadConfig
        | Cmd::ReadToken
        | Cmd::CheckAccount { .. }
        | Cmd::DeleteToken { .. }
        | Cmd::LoadProjects { .. }
        | Cmd::LoadIssues { .. }
        | Cmd::ListPage { .. }
        | Cmd::ReadIssue { .. }
        | Cmd::ReadComments { .. }
        | Cmd::LoadTransitions { .. }
        | Cmd::RunTransition { .. }
        | Cmd::ReadMoveOffer { .. }
        | Cmd::ReadStatus { .. }
        | Cmd::SaveTitle { .. }
        | Cmd::ReadTitle { .. }
        | Cmd::SaveContent { .. }
        | Cmd::ReadContent { .. }
        | Cmd::StartTimer { .. }
        | Cmd::OpenUrl(_)
        | Cmd::Notify(_)
        | Cmd::RankEpics { .. }
        | Cmd::ReadStories { .. }
        | Cmd::LoadCreateTypes { .. }
        | Cmd::LoadCreateFields { .. }
        | Cmd::LoadLanding { .. }
        | Cmd::SaveProperty { .. }
        | Cmd::MoveIssues { .. }
        | Cmd::ReadBoardFilter { .. }
        | Cmd::ReadProperty { .. }
        | Cmd::LoadPicks { .. }
        | Cmd::ReadPeople { .. }
        | Cmd::ReadValues { .. }
        | Cmd::CreateIssue { .. }
        | Cmd::ReadNewRow { .. }
        | Cmd::LoadChildScreens { .. }
        | Cmd::LoadEpics { .. }
        | Cmd::LoadBoard { .. }
        | Cmd::LoadBacklog { .. }
        | Cmd::CountProgress { .. }
        | Cmd::ReadCandidateTypes { .. }
        | Cmd::AttachChild { .. }
        | Cmd::ReadMembership { .. }
        | Cmd::ClearParent { .. }
        | Cmd::ReadRemoval { .. }
        | Cmd::LookUpIssue { .. }
        | Cmd::SearchPalette { .. }) => Route::Spawn(cmd),
    }
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    a == b || a.starts_with(b) || b.starts_with(a)
}

fn keychain_task(
    joined: Result<Result<(), KeychainError>, JoinError>,
) -> Result<(), KeychainError> {
    joined.unwrap_or(Err(KeychainError::Unavailable))
}

impl Executor {
    fn new(
        ports: Ports,
        messages: Sender<Posted>,
        outstanding: Arc<AtomicU64>,
        shutting_down: Arc<AtomicBool>,
        events: Sender<CoreEvent>,
        folder_ops: Sender<(FolderCmd, u64, Busy)>,
    ) -> Arc<Self> {
        Arc::new(Self {
            ports,
            api: Mutex::new(None),
            paging: Mutex::new(None),
            lists: Mutex::new(HashMap::new()),
            reading: Mutex::new(None),
            commenting: Mutex::new(None),
            people: Mutex::new(None),
            searching: Mutex::new(None),
            values: Mutex::new(HashMap::new()),
            session: Mutex::new(Vec::new()),
            labels: Mutex::new(Arc::new(OnceCell::new())),
            messages,
            outstanding,
            shutting_down,
            events,
            config_queue: Mutex::new(ConfigQueue::default()),
            folder_ops,
            folder_scheduler: Mutex::new(FolderScheduler::default()),
        })
    }

    fn dispatch(self: &Arc<Self>, cmd: Cmd, asked: u64) {
        let pages = matches!(cmd, Cmd::LoadIssues { .. });
        let list = match &cmd {
            Cmd::ListPage { list, .. } => Some(*list),
            _ => None,
        };
        let reads = matches!(cmd, Cmd::ReadIssue { .. });
        let commenting = matches!(cmd, Cmd::ReadComments { .. });
        let people = matches!(cmd, Cmd::ReadPeople { .. });
        let searching = matches!(cmd, Cmd::SearchPalette { .. });
        let values = match &cmd {
            Cmd::ReadValues { pill, .. } => Some(*pill),
            _ => None,
        };
        let Some(cmd) = self.dispatch_immediate(cmd, asked) else {
            return;
        };
        let tracked = cmd.uses_jira();
        let executor = Arc::clone(self);
        let handle = tokio::spawn(counted(&self.outstanding, async move {
            ASKED.scope(asked, executor.execute(cmd)).await;
        }));
        if tracked {
            let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
            session.retain(|held| !held.is_finished());
            session.push(handle.abort_handle());
        }
        if let Some(list) = list {
            let previous = self
                .lists
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(list, handle.abort_handle());
            if let Some(previous) = previous {
                previous.abort();
            }
        }
        if pages {
            let previous = self
                .paging
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .replace(handle.abort_handle());
            if let Some(previous) = previous {
                previous.abort();
            }
        }
        if let Some(pill) = values {
            self.track_values(pill, &handle);
        }
        let slot = if reads {
            Some(&self.reading)
        } else if commenting {
            Some(&self.commenting)
        } else if people {
            Some(&self.people)
        } else if searching {
            Some(&self.searching)
        } else {
            None
        };
        if let Some(slot) = slot {
            let previous = slot
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .replace(handle.abort_handle());
            if let Some(previous) = previous {
                previous.abort();
            }
        }
    }

    fn dispatch_immediate(self: &Arc<Self>, cmd: Cmd, asked: u64) -> Option<Cmd> {
        match route_cmd(cmd) {
            Route::StopIssues(keep) => {
                self.stop_paging();
                self.stop_lists_except(&keep);
                None
            }
            Route::StopList(list) => {
                self.stop_list(list);
                None
            }
            Route::StopRead => {
                self.stop_reading();
                None
            }
            Route::EndSession => {
                self.end_session();
                None
            }
            Route::Config(op) => {
                self.enqueue_config(op);
                None
            }
            Route::Folder(folder_cmd) => {
                if !self.shutting_down.load(Ordering::Acquire) {
                    let busy = Busy::new(&self.outstanding);
                    let _ = self.folder_ops.try_send((folder_cmd, asked, busy));
                }
                None
            }
            Route::Spawn(cmd) => Some(cmd),
        }
    }

    fn track_values(&self, pill: Pill, handle: &tokio::task::JoinHandle<()>) {
        let previous = self
            .values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(pill, handle.abort_handle());
        if let Some(previous) = previous {
            previous.abort();
        }
    }

    fn end_session(&self) {
        let held =
            std::mem::take(&mut *self.session.lock().unwrap_or_else(PoisonError::into_inner));
        for task in held {
            task.abort();
        }
        self.stop_paging();
        self.stop_lists();
        self.stop_reading();
        for (_, task) in
            std::mem::take(&mut *self.values.lock().unwrap_or_else(PoisonError::into_inner))
        {
            task.abort();
        }
        *self.labels.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(OnceCell::new());
        *self.api.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn stop_paging(&self) {
        let held = self
            .paging
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(held) = held {
            held.abort();
        }
    }

    fn stop_list(&self, list: ListId) {
        let held = self
            .lists
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&list);
        if let Some(held) = held {
            held.abort();
        }
    }

    fn stop_lists(&self) {
        let held = std::mem::take(&mut *self.lists.lock().unwrap_or_else(PoisonError::into_inner));
        for task in held.into_values() {
            task.abort();
        }
    }

    fn stop_lists_except(&self, keep: &[ListId]) {
        let mut held = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|list, task| {
            let kept = !matches!(list, ListId::Issues(_)) || keep.contains(list);
            if !kept {
                task.abort();
            }
            kept
        });
    }

    fn stop_reading(&self) {
        for slot in [&self.reading, &self.commenting] {
            let held = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(held) = held {
                held.abort();
            }
        }
    }

    fn send(&self, msg: Msg) {
        post(&self.messages, &self.outstanding, msg);
    }

    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, JoinError> {
        let busy = Busy::new(&self.outstanding);
        tokio::task::spawn_blocking(move || (work(), busy))
            .await
            .map(|(done, _busy)| done)
    }

    fn api(&self) -> Result<Arc<dyn JiraApi>, JiraError> {
        self.api
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(JiraError::Unreachable)
    }

    async fn race<T>(
        &self,
        call: impl Future<Output = Result<T, JiraError>> + Send,
    ) -> Result<T, JiraError> {
        let timeout = self.ports.clock.sleep(NO_ANSWER_TIME);
        match select(Box::pin(call), timeout).await {
            Either::Left((result, _)) => result,
            Either::Right(((), _)) => Err(JiraError::Unreachable),
        }
    }

    async fn execute(&self, cmd: Cmd) {
        match cmd {
            Cmd::LoadConfig => self.load_config().await,
            Cmd::ReadToken => self.read_token().await,
            Cmd::CheckAccount {
                credentials,
                origin,
            } => self.check_account(&credentials, origin).await,
            Cmd::DeleteToken {
                epoch,
                reason,
                issued_for,
            } => self.delete_token(epoch, reason, issued_for).await,
            Cmd::LoadProjects { epoch } => {
                let result = self.all_projects().await;
                self.send(Msg::ProjectsLoaded { epoch, result });
            }
            Cmd::LoadIssues {
                epoch,
                project,
                generation,
            } => {
                let result = self.open_issues(&project).await;
                self.send(Msg::IssuesOpened {
                    epoch,
                    project,
                    generation,
                    result,
                });
            }
            cmd @ Cmd::ListPage { .. } => self.execute_list(cmd).await,
            Cmd::StartTimer {
                generation,
                duration,
            } => {
                self.ports.clock.sleep(duration).await;
                self.send(Msg::Timer { generation });
            }
            Cmd::OpenUrl(url) => {
                let _ = self.events.try_send(CoreEvent::OpenUrl(url));
            }
            Cmd::Notify(event) => {
                let _ = self.events.try_send(event);
            }
            other => self.execute_copy(other).await,
        }
    }

    async fn judge_folder(
        &self,
        epoch: u64,
        folder: PathBuf,
        site: String,
        current: Option<PathBuf>,
    ) {
        let port = Arc::clone(&self.ports.copy_folder);
        let judged = folder.clone();
        let outcome = match self
            .blocking(move || {
                if current
                    .as_deref()
                    .is_some_and(|old| port.same_folder(old, &judged))
                {
                    FolderJudge::SameFolder
                } else {
                    FolderJudge::Verdict(port.judge(&judged, &site))
                }
            })
            .await
        {
            Ok(outcome) => outcome,
            Err(error) => {
                tracing::warn!(%error, "the copy folder check did not finish");
                FolderJudge::Verdict(Verdict::Refused)
            }
        };
        self.send(Msg::FolderJudged {
            epoch,
            folder,
            outcome,
        });
    }

    async fn execute_folder(&self, cmd: FolderCmd) {
        match cmd {
            FolderCmd::Judge {
                epoch,
                folder,
                site,
                current,
            } => self.judge_folder(epoch, folder, site, current).await,
            FolderCmd::Write {
                serial,
                folder,
                site,
                files,
            } => {
                let port = Arc::clone(&self.ports.copy_folder);
                let written = self
                    .blocking(move || port.write(&folder, &site, &files))
                    .await;
                let outcomes = match written {
                    Ok(outcomes) => outcomes,
                    Err(error) => {
                        tracing::warn!(%error, "the copy was not written");
                        Vec::new()
                    }
                };
                let refused = outcomes.iter().filter(|outcome| outcome.is_err()).count();
                if let Some(Err(error)) = outcomes.iter().find(|outcome| outcome.is_err()) {
                    tracing::warn!(%error, refused, "the copy was not written whole");
                }
                self.send(Msg::CopyWritten { serial, outcomes });
            }
            FolderCmd::Delete {
                serial,
                folder,
                site,
                keep,
            } => {
                let port = Arc::clone(&self.ports.copy_folder);
                let deleted = folder.clone();
                let failed = match self
                    .blocking(move || port.delete_copy(&deleted, &site, keep.as_deref()))
                    .await
                {
                    Ok(failed) => failed,
                    Err(error) => {
                        tracing::warn!(%error, "the copy deletion did not finish");
                        1
                    }
                };
                self.send(Msg::CopyDeleted {
                    serial,
                    folder,
                    failed,
                });
            }
        }
    }

    async fn execute_copy(&self, cmd: Cmd) {
        match cmd {
            Cmd::RankEpics {
                epoch,
                serial,
                lists,
            } => {
                let result = self.rank_lists(lists).await;
                self.send(Msg::EpicsRanked {
                    epoch,
                    serial,
                    result,
                });
            }
            Cmd::ReadStories {
                epoch,
                serial,
                answer,
                keys,
            } => {
                let result = self.read_stories(keys).await;
                self.send(Msg::StoriesRead {
                    epoch,
                    serial,
                    answer,
                    result,
                });
            }
            other => self.execute_pane(other).await,
        }
    }

    async fn rank_lists(&self, lists: Vec<RankedList>) -> Result<Vec<String>, JiraError> {
        let mut ranks = Vec::new();
        for list in lists {
            ranks.extend(
                self.rank_epics(&list.project, &list.type_ids, list.keys)
                    .await?,
            );
        }
        Ok(ranks)
    }

    async fn read_stories(&self, keys: Vec<String>) -> Result<HashMap<String, Story>, JiraError> {
        let api = self.api()?;
        let mut stories = HashMap::new();
        for chunk in keys.chunks(STORY_READ_KEYS) {
            let jql = by_keys(chunk);
            let mut token: Option<String> = None;
            loop {
                let page = self
                    .with_wait(Backoff::AsAsked, || {
                        api.search_jql(&jql, &MEMBERSHIP_FIELDS, PAGE_SIZE, token.as_deref())
                    })
                    .await?;
                let (rows, next) = token_page(page);
                for row in rows {
                    let story = Story {
                        updated: row.fields.updated,
                        epic: row.fields.parent.map(|parent| parent.key),
                    };
                    stories.insert(row.key, story);
                }
                match next {
                    Some(next) => token = Some(next),
                    None => break,
                }
            }
        }
        Ok(stories)
    }

    async fn rank_epics(
        &self,
        project: &str,
        type_ids: &[String],
        keys: Vec<String>,
    ) -> Result<Vec<String>, JiraError> {
        let api = self.api()?;
        let jql = ranked_epics(project, type_ids);
        let mut wanted: HashSet<String> = keys.into_iter().collect();
        let mut ranks = Vec::with_capacity(wanted.len());
        let mut token: Option<String> = None;
        for _ in 0..VALUE_PAGES {
            let page = self
                .with_wait(Backoff::AsAsked, || {
                    api.search_jql(&jql, &RANK_FIELDS, RANK_PAGE_SIZE, token.as_deref())
                })
                .await?;
            let (rows, next) = token_page(page);
            ranks.extend(
                rows.into_iter()
                    .filter(|row| wanted.remove(&row.key))
                    .map(|row| row.key),
            );
            if wanted.is_empty() || next.is_none() {
                break;
            }
            token = next;
        }
        Ok(ranks)
    }

    async fn execute_pane(&self, cmd: Cmd) {
        match cmd {
            Cmd::ReadIssue {
                epoch,
                key,
                generation,
            } => {
                let result = self.issue_detail(&key).await;
                self.send(Msg::IssueRead {
                    epoch,
                    generation,
                    result,
                });
            }
            Cmd::ReadComments {
                epoch,
                key,
                generation,
            } => {
                let result = self.all_comments(&key).await;
                self.send(Msg::CommentsRead {
                    epoch,
                    key,
                    generation,
                    result,
                });
            }
            Cmd::LoadTransitions {
                epoch,
                key,
                generation,
            } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.transitions(&key)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::TransitionsLoaded {
                    epoch,
                    generation,
                    result,
                });
            }
            Cmd::RunTransition {
                epoch,
                key,
                transition_id,
            } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.run_transition(&key, &transition_id)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::TransitionRan { epoch, key, result });
            }
            Cmd::ReadMoveOffer { epoch, key, retry } => {
                let result = match self.api() {
                    Ok(api) if retry => self.race(api.transitions(&key)).await,
                    Ok(api) => self.race(api.move_offer(&key)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::MoveOfferRead { epoch, key, result });
            }
            Cmd::ReadStatus { epoch, key } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.read_status(&key)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::StatusRead { epoch, key, result });
            }
            Cmd::SaveTitle { epoch, key, edit } => {
                let result = self.send_edit(&key, &edit).await;
                self.send(Msg::TitleSent { epoch, key, result });
            }
            Cmd::ReadTitle { epoch, key } => {
                let result = match self.api() {
                    Ok(api) => {
                        self.with_wait(Backoff::Growing, || api.read_summary(&key))
                            .await
                    }
                    Err(error) => Err(error),
                };
                self.send(Msg::TitleRead { epoch, key, result });
            }
            other => self.execute_content(other).await,
        }
    }

    async fn execute_content(&self, cmd: Cmd) {
        match cmd {
            Cmd::SaveContent {
                epoch,
                key,
                field,
                edit,
            } => {
                let result = self.send_edit(&key, &edit).await;
                self.send(Msg::ContentSent {
                    epoch,
                    key,
                    field,
                    result,
                });
            }
            Cmd::SaveProperty {
                epoch,
                key,
                field,
                edit,
            } => {
                let result = self.send_edit(&key, &edit).await;
                self.send(Msg::PropertySent {
                    epoch,
                    key,
                    field,
                    result,
                });
            }
            Cmd::MoveIssues {
                epoch,
                run,
                keys,
                to,
            } => {
                let result = self.send_move(&keys, to).await;
                self.send(Msg::IssuesMoved { epoch, run, result });
            }
            Cmd::ReadBoardFilter {
                epoch,
                project,
                board,
                generation,
                filter_id,
            } => {
                let result = self.read_board_filter(&filter_id).await;
                self.send(Msg::BoardFilterRead {
                    epoch,
                    project,
                    board,
                    generation,
                    result,
                });
            }
            Cmd::ReadProperty {
                epoch,
                key,
                field,
                save,
            } => {
                let asked: &[&str] = if field == PARENT_ID {
                    &[PARENT_ID, DESCRIPTION_ID]
                } else {
                    &[&field]
                };
                let result = self.read_back(&key, asked).await;
                self.send(Msg::PropertyRead {
                    epoch,
                    key,
                    field,
                    save,
                    result,
                });
            }
            Cmd::ReadContent { epoch, key, field } => {
                let result = self.read_back(&key, &[&field]).await;
                self.send(Msg::ContentRead {
                    epoch,
                    key,
                    field,
                    result,
                });
            }
            other => self.execute_reads(other).await,
        }
    }

    async fn execute_reads(&self, cmd: Cmd) {
        match cmd {
            Cmd::ReadPeople {
                epoch,
                project,
                generation,
            } => {
                let result = match self.api() {
                    Ok(api) => self.all_people(&api, &project).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::PeopleRead {
                    epoch,
                    project,
                    generation,
                    result,
                });
            }
            Cmd::ReadValues {
                epoch,
                project,
                project_id,
                pill,
                epic_types,
                generation,
            } => {
                let result = self
                    .read_values(pill, &project, &project_id, epic_types)
                    .await;
                self.send(Msg::ValuesRead {
                    epoch,
                    project,
                    pill,
                    generation,
                    result,
                });
            }
            other => self.execute_create(other).await,
        }
    }

    async fn execute_create(&self, cmd: Cmd) {
        match cmd {
            Cmd::LoadCreateTypes {
                epoch,
                project,
                generation,
            } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.creatable_types(&project)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::CreateTypesLoaded {
                    epoch,
                    generation,
                    result,
                });
            }
            Cmd::LoadCreateFields {
                epoch,
                project,
                type_id,
                generation,
                read,
            } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.create_fields(&project, &type_id)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::CreateFieldsLoaded {
                    epoch,
                    generation,
                    read,
                    result,
                });
            }
            Cmd::LoadChildScreens {
                epoch,
                project,
                project_id,
                generation,
                creatable,
            } => {
                self.load_child_screens(epoch, generation, &project, &project_id, &creatable)
                    .await;
            }
            Cmd::LoadLanding {
                epoch,
                project,
                generation,
            } => {
                let (boards, statuses) = match self.api() {
                    Ok(api) => {
                        let boards = || api.project_boards(&project, 0);
                        let (boards, statuses) = futures::join!(
                            self.with_wait(Backoff::Growing, boards),
                            self.race(api.project_statuses(&project)),
                        );
                        (boards.map(|page| page.values), statuses)
                    }
                    Err(error) => (Err(error.clone()), Err(error)),
                };
                self.send(Msg::LandingLoaded {
                    epoch,
                    generation,
                    boards,
                    statuses,
                });
            }
            Cmd::LoadPicks { epoch, owner, read } => {
                let serial = read.serial;
                let result = match self.api() {
                    Ok(api) => self.read_picks(&api, read.what).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::PicksLoaded {
                    epoch,
                    owner,
                    serial,
                    result,
                });
            }
            Cmd::CreateIssue {
                epoch,
                generation,
                issue,
            } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.create_issue(&issue)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::IssueCreated {
                    epoch,
                    generation,
                    result,
                });
            }
            other => self.execute_epics(other).await,
        }
    }

    async fn read_new_row(&self, epoch: u64, project: String, key: String, of: NewRow) {
        let fields: &[&str] = match of {
            NewRow::Epic => &EPIC_ROW_FIELDS,
            NewRow::Child { .. } => &ROW_FIELDS,
        };
        let result = match self.api() {
            Ok(api) => {
                self.with_wait(Backoff::AsAsked, || api.read_row(&key, fields))
                    .await
            }
            Err(error) => Err(error),
        };
        self.send(Msg::NewRowRead {
            epoch,
            project,
            key,
            of,
            result,
        });
    }

    async fn load_child_screens(
        &self,
        epoch: u64,
        generation: u64,
        project: &str,
        project_id: &str,
        creatable: &[IssueType],
    ) {
        let result = self.child_screens(project, project_id, creatable).await;
        self.send(Msg::ChildScreensLoaded {
            epoch,
            generation,
            result,
        });
    }

    async fn child_screens(
        &self,
        project: &str,
        project_id: &str,
        creatable: &[IssueType],
    ) -> Result<Vec<(IssueType, Vec<CreateField>)>, JiraError> {
        let api = self.api()?;
        let levels = if lacks_levels(creatable) {
            Some(self.race(api.project_issue_types(project_id)).await?)
        } else {
            None
        };
        let api = &api;
        let screens = standard_types(creatable, levels.as_deref())
            .into_iter()
            .map(|kind| async move {
                let fields = self.race(api.create_fields(project, &kind.id)).await?;
                Ok::<_, JiraError>((kind, fields))
            });
        futures::future::try_join_all(screens).await
    }

    async fn execute_epics(&self, cmd: Cmd) {
        match cmd {
            Cmd::ReadNewRow {
                epoch,
                project,
                key,
                of,
            } => self.read_new_row(epoch, project, key, of).await,
            Cmd::LoadEpics {
                epoch,
                project,
                project_id,
                generation,
            } => {
                let result = self.open_epic_list(epoch, &project, &project_id).await;
                self.send(Msg::EpicsOpened {
                    epoch,
                    project,
                    generation,
                    result,
                });
            }
            Cmd::CountProgress {
                epoch,
                project,
                generation,
                serial,
                keys,
            } => {
                let query = IssueQuery::under(&project, &keys, PortScope::Progress);
                let result = self.gathered(&query, 0).await;
                self.send(Msg::ProgressCounted {
                    epoch,
                    project,
                    generation,
                    serial,
                    result,
                });
            }
            other => self.execute_board(other).await,
        }
    }

    async fn execute_board(&self, cmd: Cmd) {
        match cmd {
            Cmd::LoadBoard {
                epoch,
                project,
                generation,
                read,
                project_id,
                types_held,
                statuses_held,
            } => {
                let asked = BoardAsk {
                    epoch,
                    project,
                    generation,
                    project_id,
                    types_held,
                    statuses_held,
                };
                self.load_board(&asked, read).await;
            }
            Cmd::LoadBacklog {
                epoch,
                project,
                generation,
                read,
                scrum,
                project_id,
                types_held,
                statuses_held,
            } => {
                let asked = BoardAsk {
                    epoch,
                    project,
                    generation,
                    project_id,
                    types_held,
                    statuses_held,
                };
                self.load_backlog(&asked, read, scrum).await;
            }
            other => self.execute_palette(other).await,
        }
    }

    async fn load_board(&self, asked: &BoardAsk, read: BoardRead) {
        let (board, result) = match read {
            BoardRead::Full { choice } => self.full_board_load(asked, choice).await,
            BoardRead::Board(line) => {
                let board = line.id;
                let result = self.read_board(asked, line).await;
                (Some(board), result)
            }
        };
        let result = self.with_project_reads(asked, result).await;
        self.send(Msg::BoardLoaded {
            epoch: asked.epoch,
            project: asked.project.clone(),
            generation: asked.generation,
            board,
            result,
        });
    }

    async fn with_project_reads<T>(
        &self,
        asked: &BoardAsk,
        read: Result<(T, bool), JiraError>,
    ) -> Result<T, JiraError> {
        let (answer, wanted_statuses) = read?;
        let api = self.api()?;
        let reads = self.project_reads(&api, asked, wanted_statuses).await?;
        self.send(Msg::BoardProjectRead {
            epoch: asked.epoch,
            project: asked.project.clone(),
            reads,
        });
        Ok(answer)
    }

    async fn full_board_load(
        &self,
        asked: &BoardAsk,
        choice: Option<u64>,
    ) -> (Option<u64>, Result<(BoardAnswer, bool), JiraError>) {
        let (boards, line) = match self.listed_choice(&asked.project, choice).await {
            Ok(listed) => listed,
            Err(error) => return (None, Err(error)),
        };
        self.send(Msg::BoardListed {
            epoch: asked.epoch,
            project: asked.project.clone(),
            generation: asked.generation,
            boards,
            chosen: line.clone(),
        });
        let Some(line) = line else {
            return (None, Ok((BoardAnswer::NoBoard, false)));
        };
        let board = line.id;
        let result = self.read_board(asked, line).await;
        (Some(board), result)
    }

    async fn project_reads(
        &self,
        api: &Arc<dyn JiraApi>,
        asked: &BoardAsk,
        wanted_statuses: bool,
    ) -> Result<ProjectReads, JiraError> {
        let types = async {
            let Some(project_id) = asked.project_id.as_deref().filter(|_| !asked.types_held) else {
                return Ok(None);
            };
            let read = self.levelled_read(api, &asked.project, project_id).await;
            tolerated(read.map(|(creatable, levels)| standard_types(&creatable, levels.as_deref())))
        };
        let statuses = async {
            if !wanted_statuses {
                return Ok(None);
            }
            let read = || api.project_statuses(&asked.project);
            let read = self.with_wait(Backoff::Growing, read).await;
            tolerated(read.map(|types| StatusBook::new(&types)))
        };
        let (types, statuses) = futures::join!(types, statuses);
        Ok(ProjectReads {
            types: types?,
            statuses: statuses?,
        })
    }

    async fn listed_choice(
        &self,
        project: &str,
        choice: Option<u64>,
    ) -> Result<(Vec<BoardLine>, Option<BoardLine>), JiraError> {
        let boards = self.all_boards(project).await?;
        let line = chosen(&boards, choice).cloned();
        Ok((boards, line))
    }

    async fn load_backlog(&self, asked: &BoardAsk, read: BoardRead, scrum: bool) {
        let line = match read {
            BoardRead::Board(line) => line,
            BoardRead::Full { choice } => {
                let (boards, line) = match self.listed_choice(&asked.project, choice).await {
                    Ok(listed) => listed,
                    Err(error) => {
                        self.send(Msg::BacklogLoaded {
                            epoch: asked.epoch,
                            project: asked.project.clone(),
                            generation: asked.generation,
                            board: None,
                            result: Err(error),
                        });
                        return;
                    }
                };
                self.send(Msg::BacklogListed {
                    epoch: asked.epoch,
                    project: asked.project.clone(),
                    generation: asked.generation,
                    boards,
                    chosen: line.clone(),
                });
                match line {
                    Some(line) if line.kind != BoardKind::Scrum || scrum => line,
                    _ => return,
                }
            }
        };
        let board = line.id;
        let result = if line.kind == BoardKind::Scrum {
            self.read_backlog(asked, line).await.map(Some)
        } else {
            self.read_kanban_backlog(asked, line).await
        };
        let result = match result {
            Ok(Some(read)) => Ok(read),
            Ok(None) => return,
            Err(error) => Err(error),
        };
        let result = self.with_project_reads(asked, result).await;
        self.send(Msg::BacklogLoaded {
            epoch: asked.epoch,
            project: asked.project.clone(),
            generation: asked.generation,
            board: Some(board),
            result,
        });
    }

    async fn read_backlog(
        &self,
        asked: &BoardAsk,
        line: BoardLine,
    ) -> Result<(BacklogAnswer, bool), JiraError> {
        let api = &self.api()?;
        let heads = section_heads(&self.all_sprints(api, line.id).await?);
        let active = heads
            .iter()
            .find(|head| head.active)
            .map(ShownSprint::of_head);
        self.send(Msg::BacklogSprintsRead {
            epoch: asked.epoch,
            project: asked.project.clone(),
            generation: asked.generation,
            board: line.id,
            sprint: active.clone(),
        });
        let answer = BacklogAnswer {
            line,
            active,
            lists: HeadLists::Sections(heads),
        };
        Ok((answer, false))
    }

    async fn read_kanban_backlog(
        &self,
        asked: &BoardAsk,
        line: BoardLine,
    ) -> Result<Option<(BacklogAnswer, bool)>, JiraError> {
        let api = &self.api()?;
        let configuration = self.configuration(api, asked, &line).await?;
        let Some(column) = backlog_column(&configuration.columns) else {
            return Ok(None);
        };
        let wanted = !asked.statuses_held && !column.status_ids.is_empty();
        let answer = BacklogAnswer {
            line,
            active: None,
            lists: HeadLists::Kanban {
                status_ids: column.status_ids,
                filter_id: configuration.filter_id,
            },
        };
        Ok(Some((answer, wanted)))
    }

    async fn read_board_filter(&self, filter_id: &str) -> Result<String, JiraError> {
        let api = self.api()?;
        self.with_wait(Backoff::Growing, || api.filter_jql(filter_id))
            .await
    }

    async fn configuration(
        &self,
        api: &Arc<dyn JiraApi>,
        asked: &BoardAsk,
        line: &BoardLine,
    ) -> Result<BoardConfiguration, JiraError> {
        let read = || api.board_configuration(line.id);
        let configuration = self.with_wait(Backoff::Growing, read).await?;
        if line.kind != BoardKind::Scrum {
            self.send(Msg::BoardConfigured {
                epoch: asked.epoch,
                project: asked.project.clone(),
                generation: asked.generation,
                board: line.id,
                backlog: backlog_column(&configuration.columns),
            });
        }
        Ok(configuration)
    }

    async fn all_boards(&self, project: &str) -> Result<Vec<BoardLine>, JiraError> {
        let api = &self.api()?;
        let mut listing = BoardListing::default();
        loop {
            let start = listing.next_start();
            let read = || api.project_boards(project, start);
            let page = self.with_wait(Backoff::Growing, read).await?;
            if !listing.append(&page) {
                return Ok(listing.lines);
            }
        }
    }

    async fn read_board(
        &self,
        asked: &BoardAsk,
        line: BoardLine,
    ) -> Result<(BoardAnswer, bool), JiraError> {
        let api = &self.api()?;
        let configuration = self.configuration(api, asked, &line).await?;
        let probed = match line.kind {
            BoardKind::Scrum => Some(self.active_sprint(api, line.id).await?),
            BoardKind::Simple => match self.active_sprint(api, line.id).await {
                Ok(Some(sprint)) => Some(Some(sprint)),
                Ok(None) => None,
                Err(error) if error.status_code() == Some(400) => None,
                Err(error) => return Err(error),
            },
            BoardKind::Kanban => None,
        };
        let (columns, list, sprint) = if let Some(sprint) = probed {
            self.send(Msg::BoardSprintRead {
                epoch: asked.epoch,
                project: asked.project.clone(),
                generation: asked.generation,
                board: line.id,
                sprint: sprint.clone(),
            });
            let Some(sprint) = sprint else {
                return Ok((BoardAnswer::NoSprint(line), false));
            };
            let list = CardList::Sprint {
                sprint_id: sprint.id,
                project_key: asked.project.clone(),
            };
            (configuration.columns, list, Some(sprint))
        } else {
            let list = CardList::Board {
                board_id: line.id,
                sub_query: configuration.sub_query,
            };
            (visible_columns(&configuration.columns), list, None)
        };
        let status_ids: Vec<String> = columns
            .iter()
            .flat_map(|column| column.status_ids.iter().cloned())
            .collect();
        let wanted = sprint.is_none() && !asked.statuses_held && !status_ids.is_empty();
        let query = (!status_ids.is_empty()).then_some(BoardQuery::Cards {
            kind: line.kind,
            query: BoardIssueQuery {
                clauses: Vec::new(),
                list,
                status_ids,
            },
            filter: IssueFilter::default(),
        });
        let head = BoardHead {
            line,
            columns,
            sprint,
        };
        Ok((BoardAnswer::Cards(head, query.map(Box::new)), wanted))
    }

    async fn active_sprint(
        &self,
        api: &Arc<dyn JiraApi>,
        board_id: u64,
    ) -> Result<Option<ShownSprint>, JiraError> {
        let read = || api.board_sprints(board_id, SprintStates::Active, 0);
        let page = self.with_wait(Backoff::Growing, read).await?;
        Ok(page.values.first().map(ShownSprint::of))
    }

    async fn execute_palette(&self, cmd: Cmd) {
        match cmd {
            Cmd::LookUpIssue { epoch, key, serial } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.read_row(&key, &LOOKUP_FIELDS)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::IssueLookedUp {
                    epoch,
                    key,
                    serial,
                    result,
                });
            }
            Cmd::SearchPalette {
                epoch,
                serial,
                query,
            } => {
                let result = self.palette_search(&query).await;
                self.send(Msg::PaletteSearched {
                    epoch,
                    serial,
                    result,
                });
            }
            other => self.execute_attach(other).await,
        }
    }

    async fn palette_search(&self, query: &PaletteQuery) -> Result<Vec<IssueRow>, JiraError> {
        let api = self.api()?;
        let plain = query.without_key();
        let (page, _) = read_keyed(query, plain.as_ref(), None, |wanted, _| {
            let api = &api;
            async move {
                let jql = wanted.jql();
                self.with_wait(Backoff::AsAsked, || {
                    api.search_jql(&jql, &LOOKUP_FIELDS, GO_TO_ISSUE_LIMIT, None)
                })
                .await
            }
        })
        .await?;
        Ok(token_page(page).0)
    }

    async fn execute_attach(&self, cmd: Cmd) {
        match cmd {
            Cmd::ReadCandidateTypes {
                epoch,
                project,
                project_id,
                serial,
            } => {
                let result = self.candidate_types(&project, &project_id).await;
                self.send(Msg::CandidateTypesRead {
                    epoch,
                    project,
                    serial,
                    result,
                });
            }
            Cmd::AttachChild { epoch, key, epic } => {
                let edit = IssueEdit::set_parent(&epic);
                let result = self.send_edit(&key, &edit).await;
                self.send(Msg::AttachSent { epoch, key, result });
            }
            Cmd::ClearParent { epoch, key } => {
                let result = self.send_edit(&key, &IssueEdit::clear_parent()).await;
                self.send(Msg::ParentCleared { epoch, key, result });
            }
            Cmd::ReadRemoval { epoch, key } => {
                let result = self.read_back(&key, &[PARENT_ID]).await;
                self.send(Msg::RemovalRead { epoch, key, result });
            }
            Cmd::ReadMembership { epoch, key } => {
                let result = self.read_membership(&key).await;
                self.send(Msg::MembershipRead { epoch, key, result });
            }
            other => {
                tracing::error!(
                    cmd = ?std::mem::discriminant(&other),
                    "unhandled command reached execute_attach"
                );
                debug_assert!(false, "unhandled command reached execute_attach");
            }
        }
    }

    async fn check_account(&self, credentials: &jira_api::Credentials, origin: Origin) {
        let api = self.ports.connector.connect(credentials);
        *self.api.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&api));
        let result = self.race(api.myself()).await;
        self.send(Msg::AccountChecked { origin, result });
    }

    async fn delete_token(&self, epoch: u64, reason: DeleteReason, issued_for: jira_api::Token) {
        let store = Arc::clone(&self.ports.credentials);
        let result = keychain_task(self.blocking(move || store.delete(&issued_for)).await);
        self.send(Msg::TokenDeleted {
            epoch,
            reason,
            result,
        });
    }

    async fn load_config(&self) {
        let store = Arc::clone(&self.ports.config);
        let result = self
            .blocking(move || store.load())
            .await
            .unwrap_or_else(|_| {
                Err(ConfigError::Unreadable(
                    "the read did not finish".to_string(),
                ))
            });
        self.send(Msg::ConfigLoaded(result));
    }

    async fn read_token(&self) {
        let store = Arc::clone(&self.ports.credentials);
        let result = self
            .blocking(move || store.read())
            .await
            .unwrap_or(Err(KeychainError::Unavailable));
        self.send(Msg::TokenRead(result));
    }

    async fn save_sign_in(&self, credentials: jira_api::Credentials, copy_folder: Option<PathBuf>) {
        let store = Arc::clone(&self.ports.credentials);
        let config = Arc::clone(&self.ports.config);
        let result = self
            .blocking(move || {
                let earlier = store.read().ok().flatten();
                store
                    .write(&credentials.token)
                    .map_err(SaveFailure::Keychain)?;
                let saved = config.save(&Config {
                    site: credentials.site.as_str().to_string(),
                    email: credentials.email.clone(),
                    last_project: None,
                    last_view: None,
                    copy_folder,
                    boards: BTreeMap::new(),
                });
                if saved.is_err() {
                    let restored = match &earlier {
                        Some(token) => store.write(token),
                        None => store.delete(&credentials.token),
                    };
                    if let Err(error) = restored {
                        tracing::warn!(%error, "the earlier keychain entry was not restored");
                    }
                    return Err(SaveFailure::Settings);
                }
                Ok(())
            })
            .await
            .unwrap_or(Err(SaveFailure::Keychain(KeychainError::Unavailable)));
        self.send(Msg::SignInSaved(result));
    }

    async fn save_config(&self, config: Config) {
        let store = Arc::clone(&self.ports.config);
        match self.blocking(move || store.save(&config)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(%error, "the settings file was not written");
            }
            Err(error) => {
                tracing::warn!(%error, "the settings save did not finish");
            }
        }
    }

    async fn all_projects(&self) -> Result<Vec<jira_api::Project>, JiraError> {
        let api = self.api()?;
        let mut all = Vec::new();
        let mut start = 0_u32;
        loop {
            let page = self.race(api.projects_page(start)).await?;
            let count = u32::try_from(page.values.len()).unwrap_or(u32::MAX);
            for project in page.values {
                if all
                    .iter()
                    .all(|seen: &jira_api::Project| seen.key != project.key)
                {
                    all.push(project);
                }
            }
            start = start.saturating_add(count);
            let finished = count == 0
                || page.is_last == Some(true)
                || page.total.is_some_and(|total| start >= total)
                || (page.is_last.is_none() && page.total.is_none() && count < page.max_results);
            if finished {
                return Ok(all);
            }
        }
    }

    async fn open_issues(&self, project: &str) -> Result<Opened, JiraError> {
        let api = self.api()?;
        let (statuses, types) = futures::join!(
            self.race(api.project_statuses(project)),
            self.race(api.creatable_types(project)),
        );
        let statuses = statuses?;
        let types = tolerated(types)?;
        let epic_types = types.as_deref().map(epic_type_ids);
        let standard: Option<Vec<IssueType>> = types.map(|types| {
            types
                .into_iter()
                .filter(is_standard)
                .collect::<Vec<IssueType>>()
        });
        if standard.as_ref().is_some_and(Vec::is_empty) {
            return Ok(Opened {
                statuses,
                types: standard,
                epics: HashMap::new(),
                epic_types,
            });
        }
        let epics = self
            .read_epics(&api, project, epic_types.as_deref().unwrap_or_default())
            .await?;
        Ok(Opened {
            statuses,
            types: standard,
            epics,
            epic_types,
        })
    }

    async fn read_epics(
        &self,
        api: &Arc<dyn JiraApi>,
        project: &str,
        epic_types: &[String],
    ) -> Result<HashMap<String, String>, JiraError> {
        let mut epics = HashMap::new();
        if epic_types.is_empty() {
            return Ok(epics);
        }
        let query = IssueQuery::new(project, epic_types, PortScope::Epics);
        for epic in self.search_all(api, &query, Backoff::AsAsked).await? {
            epics.insert(epic.key, epic.fields.summary);
        }
        Ok(epics)
    }

    async fn search_all(
        &self,
        api: &Arc<dyn JiraApi>,
        query: &IssueQuery,
        backoff: Backoff,
    ) -> Result<Vec<IssueRow>, JiraError> {
        let gathered = self.gather_search(api, query, 0, backoff).await?;
        Ok(gathered.list.into_rows())
    }

    async fn gather_search(
        &self,
        api: &Arc<dyn JiraApi>,
        query: &IssueQuery,
        listed_before: usize,
        backoff: Backoff,
    ) -> Result<Gathered, JiraError> {
        let read = |token: Option<String>| async move {
            let page = api.search_page(query, token.as_deref()).await?;
            Ok(searched_page(page, query))
        };
        self.gather(listed_before, backoff, read).await
    }

    async fn gather<F>(
        &self,
        listed_before: usize,
        backoff: Backoff,
        read: impl Fn(Option<String>) -> F,
    ) -> Result<Gathered, JiraError>
    where
        F: Future<Output = Result<(Vec<IssueRow>, Option<String>), JiraError>> + Send,
    {
        let mut listed = Listed {
            list: IssueList::default(),
            before: listed_before,
        };
        let capped = self.gather_from(&mut listed, backoff, None, read).await?;
        Ok(Gathered {
            capped,
            list: listed.list,
        })
    }

    async fn gather_from<F>(
        &self,
        sink: &mut Listed,
        backoff: Backoff,
        mut token: Option<String>,
        read: impl Fn(Option<String>) -> F,
    ) -> Result<bool, JiraError>
    where
        F: Future<Output = Result<(Vec<IssueRow>, Option<String>), JiraError>> + Send,
    {
        loop {
            let (rows, next) = self.with_wait(backoff, || read(token.clone())).await?;
            match sink.take(rows, next) {
                Appended::Next(next) => token = Some(next),
                done => return Ok(done == Appended::Capped),
            }
        }
    }

    async fn gathered(&self, query: &IssueQuery, taken: usize) -> Result<Gathered, JiraError> {
        let api = self.api()?;
        self.gather_search(&api, query, taken, Backoff::AsAsked)
            .await
    }

    async fn open_epic_list(
        &self,
        epoch: u64,
        project: &str,
        project_id: &str,
    ) -> Result<EpicsOpened, JiraError> {
        let api = self.api()?;
        let (creatable, levels) = self.levelled_read(&api, project, project_id).await?;
        let types = levelled_epic_types(&creatable, levels.as_deref());
        let type_ids: Vec<String> = types.iter().map(|kind| kind.id.clone()).collect();
        self.send(Msg::EpicTypesRead {
            epoch,
            project: project.to_owned(),
            types,
            standard: ids_of(&standard_types(&creatable, levels.as_deref())),
        });
        if type_ids.is_empty() {
            return Ok(EpicsOpened::NoType);
        }
        Ok(EpicsOpened::Listed { type_ids })
    }

    async fn levelled_read(
        &self,
        api: &Arc<dyn JiraApi>,
        project: &str,
        project_id: &str,
    ) -> Result<(Vec<IssueType>, Option<Vec<IssueType>>), JiraError> {
        let read = || api.creatable_types(project);
        let creatable = self.with_wait(Backoff::Growing, read).await?;
        let levels = if lacks_levels(&creatable) {
            let read = || api.project_issue_types(project_id);
            Some(self.with_wait(Backoff::Growing, read).await?)
        } else {
            None
        };
        Ok((creatable, levels))
    }

    async fn candidate_types(
        &self,
        project: &str,
        project_id: &str,
    ) -> Result<Vec<String>, JiraError> {
        let api = self.api()?;
        let (creatable, levels) = self.levelled_read(&api, project, project_id).await?;
        Ok(ids_of(&standard_types(&creatable, levels.as_deref())))
    }

    async fn read_membership(&self, key: &str) -> Result<IssueRow, JiraError> {
        let api = self.api()?;
        self.with_wait(Backoff::Growing, || api.read_row(key, &MEMBERSHIP_FIELDS))
            .await
    }

    async fn issue_detail(&self, key: &str) -> Result<IssueDetail, JiraError> {
        let api = self.api()?;
        self.with_wait(Backoff::AsAsked, || api.read_issue(key))
            .await
    }

    async fn all_comments(&self, key: &str) -> Result<CommentList, JiraError> {
        let api = self.api()?;
        let mut gather = CommentGather::default();
        let mut start = 0;
        loop {
            let page = self
                .with_wait(Backoff::AsAsked, || api.comments_page(key, start))
                .await?;
            match gather.take(page) {
                Some(next) => start = next,
                None => return Ok(gather.finish()),
            }
        }
    }

    async fn read_picks(
        &self,
        api: &Arc<dyn JiraApi>,
        what: PickWhat,
    ) -> Result<PickAnswer, JiraError> {
        let picks = match what {
            PickWhat::Assignable {
                project,
                issue,
                text,
            } => {
                let scope = issue
                    .as_deref()
                    .map_or(AssignableIn::Project(&project), AssignableIn::Issue);
                let read = || api.assignable_people(scope, text.as_deref(), 0);
                people_picks(&self.with_wait(Backoff::Growing, read).await?)
            }
            PickWhat::People { text } => {
                let read = || api.find_people(&text);
                people_picks(&self.with_wait(Backoff::Growing, read).await?)
            }
            PickWhat::Labels => {
                let held = Arc::clone(&self.labels.lock().unwrap_or_else(PoisonError::into_inner));
                let labels = held.get_or_try_init(|| self.all_labels(api)).await?;
                label_picks(labels)
            }
            PickWhat::Epics { project, types } => {
                epic_picks(&self.open_epics(api, &project, types).await?)
            }
            PickWhat::Sprints { project } => {
                let read = || api.project_boards(&project, 0);
                let boards = self.with_wait(Backoff::Growing, read).await?.values;
                let scrum =
                    |board: &&Board| BoardKind::parse(&board.kind) == Some(BoardKind::Scrum);
                let Some(board) = boards.first().filter(scrum) else {
                    return Ok(PickAnswer::NoBoard);
                };
                return match self.all_sprints(api, board.id).await {
                    Ok(sprints) => Ok(PickAnswer::Sprints(sprints)),
                    Err(error) if error.status_code() == Some(400) => Ok(PickAnswer::NoBoard),
                    Err(error) => Err(error),
                };
            }
        };
        Ok(PickAnswer::Picks(picks))
    }

    async fn open_epics(
        &self,
        api: &Arc<dyn JiraApi>,
        project: &str,
        known: Option<Vec<String>>,
    ) -> Result<Vec<IssueRow>, JiraError> {
        let types = if let Some(types) = known {
            types
        } else {
            let read = || api.creatable_types(project);
            epic_type_ids(&self.with_wait(Backoff::Growing, read).await?)
        };
        if types.is_empty() {
            return Ok(Vec::new());
        }
        let query = IssueQuery::new(project, &types, PortScope::OpenEpics);
        self.search_all(api, &query, Backoff::Growing).await
    }

    async fn read_back(&self, key: &str, fields: &[&str]) -> Result<IssueContent, JiraError> {
        let api = self.api()?;
        self.with_wait(Backoff::Growing, || api.read_content(key, fields))
            .await
    }

    async fn send_edit(&self, key: &str, edit: &IssueEdit) -> Result<(), JiraError> {
        let api = self.api()?;
        self.with_wait(Backoff::Growing, || api.edit_issue(key, edit))
            .await
    }

    async fn send_move(&self, keys: &[String], to: Option<u64>) -> Result<(), JiraError> {
        let api = self.api()?;
        match to {
            Some(sprint) => self.race(api.move_to_sprint(sprint, keys)).await,
            None => self.race(api.move_to_backlog(keys)).await,
        }
    }

    async fn all_people(
        &self,
        api: &Arc<dyn JiraApi>,
        project: &str,
    ) -> Result<ReadAnswer<Person>, JiraError> {
        read_people(|start| async move {
            let read = || api.assignable_people(AssignableIn::Project(project), None, start);
            self.with_wait(Backoff::Growing, read).await
        })
        .await
    }

    async fn all_labels(&self, api: &Arc<dyn JiraApi>) -> Result<Vec<String>, JiraError> {
        Ok(self.labels_by_offset(api, LABEL_PAGES).await?.0)
    }

    async fn labels_by_offset(
        &self,
        api: &Arc<dyn JiraApi>,
        pages: usize,
    ) -> Result<(Vec<String>, bool), JiraError> {
        let size = usize::try_from(LABEL_PAGE_SIZE).unwrap_or(usize::MAX);
        read_by_offset(pages, Clone::clone, |start| async move {
            let read = || api.labels_page(start);
            let page = self.with_wait(Backoff::Growing, read).await?;
            let last = page.is_final(size);
            Ok((page.values, last))
        })
        .await
    }

    async fn all_priorities(
        &self,
        api: &Arc<dyn JiraApi>,
    ) -> Result<(Vec<Priority>, bool), JiraError> {
        read_by_offset(
            VALUE_PAGES,
            |priority: &Priority| priority.id.clone(),
            |start| async move {
                let read = || api.priorities_page(start);
                let page = self.with_wait(Backoff::Growing, read).await?;
                let last = page.is_final();
                Ok((page.values, last))
            },
        )
        .await
    }

    async fn epic_chain(
        &self,
        api: &Arc<dyn JiraApi>,
        query: &IssueQuery,
    ) -> Result<(Vec<IssueRow>, bool), JiraError> {
        let mut rows = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..VALUE_PAGES {
            let page = self
                .with_wait(Backoff::Growing, || {
                    api.search_page(query, token.as_deref())
                })
                .await?;
            let (found, next) = token_page(page);
            rows.extend(found);
            match next {
                Some(next) => token = Some(next),
                None => return Ok((rows, true)),
            }
        }
        Ok((rows, false))
    }

    async fn all_epics(
        &self,
        api: &Arc<dyn JiraApi>,
        project: &str,
        project_id: &str,
        known: Option<Vec<String>>,
    ) -> Result<ReadAnswer<OfferedValue>, JiraError> {
        let type_ids = if let Some(known) = known {
            known
        } else {
            let (creatable, levels) = self.levelled_read(api, project, project_id).await?;
            ids_of(&levelled_epic_types(&creatable, levels.as_deref()))
        };
        if type_ids.is_empty() {
            return Ok(ReadAnswer::Listed(Vec::new()));
        }
        let open = IssueQuery::new(project, &type_ids, PortScope::OpenEpics);
        let (open, open_whole) = self.epic_chain(api, &open).await?;
        if !open_whole {
            return Ok(ReadAnswer::PastTheLimit);
        }
        let done = IssueQuery::new(project, &type_ids, PortScope::DoneEpics);
        let (done, done_whole) = self.epic_chain(api, &done).await?;
        Ok(if done_whole {
            ReadAnswer::Listed(issue_values::epics(open, done))
        } else {
            ReadAnswer::PastTheLimit
        })
    }

    async fn read_values(
        &self,
        pill: Pill,
        project: &str,
        project_id: &str,
        epic_types: Option<Vec<String>>,
    ) -> Result<ReadAnswer<OfferedValue>, JiraError> {
        let api = self.api()?;
        let answer = match pill {
            Pill::Epic => return self.all_epics(&api, project, project_id, epic_types).await,
            Pill::Label => {
                let (labels, whole) = self.labels_by_offset(&api, VALUE_PAGES).await?;
                whole.then(|| issue_values::labels(labels))
            }
            Pill::Priority => {
                let (found, whole) = self.all_priorities(&api).await?;
                whole.then(|| issue_values::priorities(found))
            }
            Pill::Status => {
                let read = || api.project_statuses(project);
                let types = self.with_wait(Backoff::Growing, read).await?;
                Some(issue_values::statuses(&types))
            }
            Pill::Assignee => Some(Vec::new()),
        };
        Ok(answer.map_or(ReadAnswer::PastTheLimit, ReadAnswer::Listed))
    }

    async fn all_sprints(
        &self,
        api: &Arc<dyn JiraApi>,
        board_id: u64,
    ) -> Result<Vec<Sprint>, JiraError> {
        let mut sprints = Vec::new();
        let mut listed = HashSet::new();
        let mut start = 0;
        for _ in 0..SPRINT_PAGES {
            let read = || api.board_sprints(board_id, SprintStates::ActiveAndFuture, start);
            let page = self.with_wait(Backoff::Growing, read).await?;
            let count = u32::try_from(page.values.len()).unwrap_or(u32::MAX);
            start = start.saturating_add(count);
            let before = sprints.len();
            sprints.extend(
                page.values
                    .into_iter()
                    .filter(|sprint| listed.insert(sprint.id)),
            );
            if page.is_last || sprints.len() == before {
                break;
            }
        }
        Ok(sprints)
    }

    async fn execute_list(&self, cmd: Cmd) {
        if let Cmd::ListPage {
            epoch,
            project,
            list,
            generation,
            asked,
            query,
            token,
        } = cmd
        {
            let result = match &query {
                PageQuery::Issues(query) => self.list_page(query, token.as_deref()).await,
                PageQuery::Rows(query) => self.rows_page(query, token.as_deref()).await,
                PageQuery::Candidates(query) => self.candidates_page(query, token.as_deref()).await,
                PageQuery::Board(query) => self.board_page(query, token.as_deref()).await,
            };
            self.send(Msg::ListPage {
                epoch,
                project,
                list,
                generation,
                asked,
                token,
                result,
            });
        }
    }

    async fn rows_page(&self, query: &IssueQuery, token: Option<&str>) -> PageAnswer {
        let api = self.api()?;
        let page = self
            .with_wait(Backoff::AsAsked, || api.search_page(query, token))
            .await?;
        Ok(searched_page(page, query))
    }

    async fn candidates_page(
        &self,
        query: &Filtered<IssueQuery>,
        token: Option<&str>,
    ) -> PageAnswer {
        let api = self.api()?;
        let plain = query.without_key();
        let (page, fell_back) = read_keyed(query, plain.as_ref(), token, |wanted, cursor| {
            let port = wanted.list.clone().with_clauses(wanted.filter.clauses());
            let api = &api;
            async move {
                self.with_wait(Backoff::AsAsked, || api.search_page(&port, cursor))
                    .await
            }
        })
        .await?;
        let (rows, next) = searched_page(page, &query.list);
        Ok((rows, keyed_token(next, fell_back)))
    }

    async fn board_page(&self, query: &BoardQuery, token: Option<&str>) -> PageAnswer {
        let api = self.api()?;
        let backoff = if query.growing() {
            Backoff::Growing
        } else {
            Backoff::AsAsked
        };
        let plain = query.without_key();
        let (page, fell_back) = read_keyed(query, plain.as_ref(), token, |wanted, cursor| {
            let api = &api;
            async move {
                self.with_wait(backoff, || board_read(api, wanted, cursor))
                    .await
            }
        })
        .await?;
        let (mut rows, next) = token_page(page);
        rows.retain(|row| query.keeps(row));
        Ok((rows, keyed_token(next, fell_back)))
    }

    async fn list_page(&self, query: &ListQuery, token: Option<&str>) -> PageAnswer {
        let api = self.api()?;
        let plain = query.without_key();
        let (page, fell_back) = read_keyed(query, plain.as_ref(), token, |wanted, cursor| {
            self.list_search(&api, wanted, cursor)
        })
        .await?;
        let (mut rows, next) = token_page(page);
        standard_only(&query.type_ids, &mut rows);
        Ok((rows, keyed_token(next, fell_back)))
    }

    async fn list_search(
        &self,
        api: &Arc<dyn JiraApi>,
        query: &ListQuery,
        token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let jql = query.jql();
        self.with_wait(Backoff::AsAsked, || {
            api.search_jql(&jql, &ROW_FIELDS, PAGE_SIZE, token)
        })
        .await
    }

    async fn with_wait<T, F, Fut>(&self, backoff: Backoff, mut op: F) -> Result<T, JiraError>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<T, JiraError>> + Send,
    {
        let mut attempt = 1;
        loop {
            match self.race(op()).await {
                Err(JiraError::RateLimited {
                    retry_after: Some(seconds),
                    ..
                }) if attempt < WAIT_ATTEMPTS => {
                    self.ports.clock.sleep(backoff.wait(attempt, seconds)).await;
                    attempt += 1;
                }
                result => return result,
            }
        }
    }
}

struct Listed {
    list: IssueList,
    before: usize,
}

impl Listed {
    fn take(&mut self, rows: Vec<IssueRow>, next: Option<String>) -> Appended<String> {
        self.list.append_rows(rows, next, self.before)
    }
}

fn keyless_retry<'a, Q>(
    plain: Option<&'a Q>,
    cursor: Option<&str>,
    error: &JiraError,
) -> Option<&'a Q> {
    plain.filter(|_| cursor.is_none() && error.status_code() == Some(400))
}

async fn read_keyed<'a, Q, T, F, Fut>(
    query: &'a Q,
    plain: Option<&'a Q>,
    token: Option<&'a str>,
    mut read: F,
) -> Result<(T, bool), JiraError>
where
    F: FnMut(&'a Q, Option<&'a str>) -> Fut,
    Fut: Future<Output = Result<T, JiraError>>,
{
    let (cursor, keyless) = match token.and_then(|held| held.strip_prefix(KEYLESS)) {
        Some(rest) => (Some(rest), true),
        None => (token, false),
    };
    if keyless {
        return Ok((read(plain.unwrap_or(query), cursor).await?, true));
    }
    match read(query, cursor).await {
        Err(error) => match keyless_retry(plain, cursor, &error) {
            Some(plain) => Ok((read(plain, None).await?, true)),
            None => Err(error),
        },
        Ok(page) => Ok((page, false)),
    }
}

fn keyed_token(next: Option<String>, fell_back: bool) -> Option<String> {
    next.map(|held| {
        if fell_back {
            format!("{KEYLESS}{held}")
        } else {
            held
        }
    })
}

async fn board_read(
    api: &Arc<dyn JiraApi>,
    query: &BoardQuery,
    token: Option<&str>,
) -> Result<SearchPage, JiraError> {
    let clauses = query.filter().clauses();
    match query {
        BoardQuery::Cards { query, .. } => {
            api.board_issues_page(&query.clone().with_clauses(clauses), token)
                .await
        }
        BoardQuery::Section { query, .. } | BoardQuery::Kanban { query, .. } => {
            api.section_page(&query.clone().with_clauses(clauses), token)
                .await
        }
        BoardQuery::Search { search, .. } => {
            api.backlog_search_page(&search.clone().with_clauses(&clauses), token)
                .await
        }
    }
}

async fn read_by_offset<T, F, Fut>(
    pages: usize,
    identity: impl Fn(&T) -> String,
    mut read: F,
) -> Result<(Vec<T>, bool), JiraError>
where
    F: FnMut(u32) -> Fut,
    Fut: Future<Output = Result<(Vec<T>, bool), JiraError>>,
{
    let mut found: Vec<T> = Vec::new();
    let mut listed = HashSet::new();
    let mut start = 0_u32;
    for _ in 0..pages {
        let (page, last) = read(start).await?;
        if page.is_empty() {
            return Ok((found, true));
        }
        start = start.saturating_add(u32::try_from(page.len()).unwrap_or(u32::MAX));
        found.extend(
            page.into_iter()
                .filter(|value| listed.insert(identity(value))),
        );
        if last {
            return Ok((found, true));
        }
    }
    Ok((found, false))
}

async fn read_people<F, Fut>(mut read: F) -> Result<ReadAnswer<Person>, JiraError>
where
    F: FnMut(u32) -> Fut,
    Fut: Future<Output = Result<Vec<Person>, JiraError>>,
{
    let (people, whole) = read_by_offset(
        PEOPLE_PAGES + 1,
        |person: &Person| person.account_id.clone(),
        |start| {
            let page = read(start);
            async move { Ok((page.await?, false)) }
        },
    )
    .await?;
    Ok(if whole {
        ReadAnswer::Listed(people)
    } else {
        ReadAnswer::PastTheLimit
    })
}

fn tolerated<T>(read: Result<T, JiraError>) -> Result<Option<T>, JiraError> {
    match read {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.status_code() == Some(401) => Err(error),
        Err(_) => Ok(None),
    }
}

fn standard_types(creatable: &[IssueType], levels: Option<&[IssueType]>) -> Vec<IssueType> {
    levelled_types(creatable, levels, 0)
        .into_iter()
        .filter(|kind| !kind.subtask)
        .collect()
}

fn ids_of(types: &[IssueType]) -> Vec<String> {
    types.iter().map(|kind| kind.id.clone()).collect()
}

fn searched_page(page: SearchPage, query: &IssueQuery) -> (Vec<IssueRow>, Option<String>) {
    let (mut rows, next) = token_page(page);
    if matches!(query.scope, Scope::Open | Scope::DoneRecent) {
        standard_only(&query.type_ids, &mut rows);
    }
    (rows, next)
}

fn standard_only(type_ids: &[String], rows: &mut Vec<IssueRow>) {
    if type_ids.is_empty() {
        rows.retain(|row| row.fields.issuetype.as_ref().is_none_or(is_standard));
    }
}

fn token_page(mut page: SearchPage) -> (Vec<IssueRow>, Option<String>) {
    let next = if page.continues() {
        page.next_page_token.take()
    } else {
        None
    };
    (page.issues, next)
}

#[cfg(test)]
struct TaskSlots<K> {
    next_id: u64,
    ids: HashMap<K, u64>,
    tasks: HashMap<K, tokio::task::AbortHandle>,
}

#[cfg(test)]
impl<K: Eq + std::hash::Hash> Default for TaskSlots<K> {
    fn default() -> Self {
        Self {
            next_id: 0,
            ids: HashMap::new(),
            tasks: HashMap::new(),
        }
    }
}

#[cfg(test)]
impl<K: Eq + std::hash::Hash> TaskSlots<K> {
    fn claim(&mut self, key: K) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.ids.insert(key, id);
        id
    }

    fn record(&mut self, key: K, id: u64, abort: tokio::task::AbortHandle) {
        if self.ids.get(&key) == Some(&id) && !abort.is_finished() {
            self.tasks.insert(key, abort);
        }
    }

    fn remove<Q: ?Sized + Eq + std::hash::Hash>(&mut self, key: &Q)
    where
        K: std::borrow::Borrow<Q>,
    {
        self.ids.remove(key);
        self.tasks.remove(key);
    }
}

#[derive(Default)]
struct FolderScheduler {
    active: Vec<PathBuf>,
    #[cfg(test)]
    tasks: TaskSlots<PathBuf>,
    pending: VecDeque<QueuedFolderCmd>,
}

impl FolderScheduler {
    fn enqueue(&mut self, item: QueuedFolderCmd) -> Vec<QueuedFolderCmd> {
        self.pending.push_back(item);
        self.take_ready()
    }

    fn release(&mut self, canonical: &Path) {
        if let Some(index) = self.active.iter().position(|active| active == canonical) {
            self.active.swap_remove(index);
        }
        #[cfg(test)]
        self.tasks.remove(canonical);
    }

    fn finish(&mut self, canonical: &Path) -> Vec<QueuedFolderCmd> {
        self.release(canonical);
        self.take_ready()
    }

    fn take_ready(&mut self) -> Vec<QueuedFolderCmd> {
        let mut ready = Vec::new();
        let mut remaining = VecDeque::with_capacity(self.pending.len());
        while let Some(item) = self.pending.pop_front() {
            let blocked = self
                .active
                .iter()
                .any(|active| paths_overlap(active, &item.canonical))
                || remaining.iter().any(|earlier: &QueuedFolderCmd| {
                    paths_overlap(&earlier.canonical, &item.canonical)
                });
            if blocked {
                remaining.push_back(item);
            } else {
                self.active.push(item.canonical.clone());
                ready.push(item);
            }
        }
        self.pending = remaining;
        ready
    }
}

#[derive(Default)]
struct ConfigQueue {
    running: bool,
    #[cfg(test)]
    tasks: TaskSlots<()>,
    pending: VecDeque<ConfigOp>,
}

impl ConfigQueue {
    fn enqueue(&mut self, op: ConfigOp) -> bool {
        if matches!(op, ConfigOp::SaveConfig(_))
            && matches!(self.pending.back(), Some(ConfigOp::SaveConfig(_)))
        {
            self.pending.pop_back();
        }
        self.pending.push_back(op);
        if self.running {
            false
        } else {
            self.running = true;
            true
        }
    }

    fn stop(&mut self) {
        self.running = false;
        #[cfg(test)]
        self.tasks.remove(&());
    }

    fn next(&mut self) -> Option<ConfigOp> {
        let next = self.pending.pop_front();
        if next.is_none() {
            self.stop();
        }
        next
    }
}

thread_local! {
    static IN_GUARD_DROP: Cell<bool> = const { Cell::new(false) };
}

struct GuardDropScope(bool);

impl GuardDropScope {
    fn enter() -> Self {
        let previous = IN_GUARD_DROP.with(|flag| flag.replace(true));
        Self(previous)
    }
}

impl Drop for GuardDropScope {
    fn drop(&mut self) {
        IN_GUARD_DROP.with(|flag| flag.set(self.0));
    }
}

struct ConfigQueueGuard {
    executor: Arc<Executor>,
    active: bool,
}

impl ConfigQueueGuard {
    fn new(executor: Arc<Executor>) -> Self {
        Self {
            executor,
            active: true,
        }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for ConfigQueueGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let can_spawn = self.executor.latch_and_allow_drop_respawn();
        let restart = {
            let mut queue = self
                .executor
                .config_queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if !can_spawn || queue.pending.is_empty() {
                queue.stop();
                false
            } else {
                true
            }
        };
        if restart {
            let _scope = GuardDropScope::enter();
            self.executor.spawn_config_queue();
        }
    }
}

struct FolderSlotGuard {
    executor: Arc<Executor>,
    canonical: PathBuf,
}

impl Drop for FolderSlotGuard {
    fn drop(&mut self) {
        let can_spawn = self.executor.latch_and_allow_drop_respawn();
        let ready = {
            let mut scheduler = self
                .executor
                .folder_scheduler
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if can_spawn {
                scheduler.finish(&self.canonical)
            } else {
                scheduler.release(&self.canonical);
                Vec::new()
            }
        };
        if !ready.is_empty() {
            let _scope = GuardDropScope::enter();
            for next in ready {
                self.executor.spawn_folder_cmd(next);
            }
        }
    }
}

impl Executor {
    fn latch_and_allow_drop_respawn(&self) -> bool {
        let reentrant = IN_GUARD_DROP.with(Cell::get);
        if reentrant {
            self.shutting_down.store(true, Ordering::Release);
        }
        !reentrant
            && !self.shutting_down.load(Ordering::Acquire)
            && tokio::runtime::Handle::try_current().is_ok()
    }

    fn spawn_if_running<M, T, Fut>(
        self: &Arc<Self>,
        mutex: &std::sync::Mutex<M>,
        arg: T,
        on_shutdown: impl FnOnce(&mut M, T),
        #[cfg(test)] claim: impl FnOnce(&mut M, &T) -> u64,
        #[cfg(test)] record: impl FnOnce(&mut M, u64, tokio::task::AbortHandle),
        body: impl FnOnce(T) -> Fut,
    ) where
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let mut state = mutex.lock().unwrap_or_else(PoisonError::into_inner);
        if self.shutting_down.load(Ordering::Acquire) {
            on_shutdown(&mut state, arg);
            return;
        }
        #[cfg(test)]
        let task_id = claim(&mut state, &arg);
        drop(state);

        #[cfg(test)]
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<()>();
        let fut = body(arg);
        let handle = tokio::spawn(counted(&self.outstanding, async move {
            #[cfg(test)]
            let _ = ready_rx.await;
            fut.await;
        }));
        #[cfg(test)]
        {
            let abort = handle.abort_handle();
            let mut state = mutex.lock().unwrap_or_else(PoisonError::into_inner);
            record(&mut state, task_id, abort);
            drop(state);
            let _ = ready_tx.send(());
        }
        drop(handle);
    }

    fn spawn_config_queue(self: &Arc<Self>) {
        self.spawn_if_running(
            &self.config_queue,
            (),
            |queue, ()| queue.stop(),
            #[cfg(test)]
            |queue, ()| queue.tasks.claim(()),
            #[cfg(test)]
            |queue, id, abort| queue.tasks.record((), id, abort),
            |()| {
                let executor = Arc::clone(self);
                let guard = ConfigQueueGuard::new(Arc::clone(&executor));
                async move { executor.run_config_queue(guard).await }
            },
        );
    }

    fn enqueue_config(self: &Arc<Self>, op: ConfigOp) {
        let start = {
            let mut queue = self
                .config_queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.shutting_down.load(Ordering::Acquire) {
                false
            } else {
                queue.enqueue(op)
            }
        };
        if start {
            self.spawn_config_queue();
        }
    }

    async fn run_config_queue(self: Arc<Self>, mut guard: ConfigQueueGuard) {
        loop {
            let next = {
                let mut queue = self
                    .config_queue
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if self.shutting_down.load(Ordering::Acquire) {
                    queue.stop();
                    None
                } else {
                    queue.next()
                }
            };
            let Some(op) = next else {
                guard.disarm();
                return;
            };
            match op {
                ConfigOp::SaveConfig(config) => self.save_config(config).await,
                ConfigOp::SaveSignIn {
                    credentials,
                    copy_folder,
                } => self.save_sign_in(credentials, copy_folder).await,
            }
        }
    }

    async fn route_folder_cmd(self: Arc<Self>, cmd: FolderCmd, asked: u64, _busy: Busy) {
        if self.shutting_down.load(Ordering::Acquire) {
            return;
        }
        let port = Arc::clone(&self.ports.copy_folder);
        let raw = cmd.folder().to_path_buf();
        let lookup = raw.clone();
        let canonical = match self.blocking(move || port.canonical(&lookup)).await {
            Ok(canonical) => canonical,
            Err(error) => {
                tracing::warn!(%error, "the copy folder path could not be resolved");
                raw
            }
        };
        let ready = {
            let mut scheduler = self
                .folder_scheduler
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.shutting_down.load(Ordering::Acquire) {
                return;
            }
            scheduler.enqueue(QueuedFolderCmd {
                canonical,
                cmd,
                asked,
            })
        };
        for item in ready {
            self.spawn_folder_cmd(item);
        }
    }

    fn spawn_folder_cmd(self: &Arc<Self>, item: QueuedFolderCmd) {
        #[cfg(test)]
        let record_key = item.canonical.clone();
        self.spawn_if_running(
            &self.folder_scheduler,
            item,
            |scheduler, item| scheduler.release(&item.canonical),
            #[cfg(test)]
            |scheduler, item| scheduler.tasks.claim(item.canonical.clone()),
            #[cfg(test)]
            |scheduler, id, abort| scheduler.tasks.record(record_key, id, abort),
            |item| {
                let QueuedFolderCmd {
                    canonical,
                    cmd,
                    asked,
                } = item;
                let executor = Arc::clone(self);
                let slot_guard = FolderSlotGuard {
                    executor: Arc::clone(&executor),
                    canonical,
                };
                async move {
                    let _slot_guard = slot_guard;
                    if executor.shutting_down.load(Ordering::Acquire) {
                        return;
                    }
                    ASKED.scope(asked, executor.execute_folder(cmd)).await;
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::time::Duration;

    use jira_api::{Credentials, JiraError, LoopbackHttp, Person, Site, Token};

    use super::{
        Backoff, Busy, ConfigOp, ConfigQueue, Executor, FolderCmd, FolderScheduler, PEOPLE_PAGES,
        Ports, Posted, QueuedFolderCmd, growing_wait, jitter, keyless_retry, read_by_offset,
        read_people,
    };
    use crate::app_model::{Cmd, Msg};
    use crate::config::DebugOverrides;
    use crate::config_store::{Config, ConfigError, ConfigStore};
    use crate::copy_folder::{CopyFile, CopyFolder, Verdict};
    use crate::jql::ListQuery;
    use crate::snapshot::{Intent, Screen};
    use crate::state::groups::ListKind;
    use crate::state::issue_filter::IssueFilter;
    use crate::state::kept_copy::FolderJudge;
    use crate::state::read_list::ReadAnswer;
    use crate::state::search_text::SearchText;
    use crate::test_support::{
        CoreHarness, FakeConnector, FakeCredentialStore, KeychainMode, ManualClock, MemoryConfig,
        MemoryCopyFolder, TEST_SITE, with_captured_log,
    };
    use async_channel::Receiver;
    use jira_api::local_jira::FakeJira;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    fn person(id: &str) -> Person {
        Person {
            account_id: id.to_owned(),
            display_name: id.to_owned(),
            email_address: None,
        }
    }

    fn read_pages(
        pages: &[(u32, Vec<Person>)],
    ) -> (Vec<u32>, Result<ReadAnswer<Person>, JiraError>) {
        let asked = Mutex::new(Vec::new());
        let runtime = current_thread_runtime();
        let answer = runtime.block_on(read_people(|start| {
            asked.lock().unwrap().push(start);
            let page = pages
                .iter()
                .find(|(at, _)| *at == start)
                .map(|(_, page)| page.clone())
                .unwrap_or_default();
            async move { Ok(page) }
        }));
        (asked.into_inner().unwrap(), answer)
    }

    fn read_numbers(pages: usize, answers: &[(Vec<u32>, bool)]) -> (Vec<u32>, (Vec<u32>, bool)) {
        let asked = Mutex::new(Vec::new());
        let runtime = current_thread_runtime();
        let answer = runtime.block_on(read_by_offset(pages, u32::to_string, |start| {
            let mut asked = asked.lock().unwrap();
            let page = answers.get(asked.len()).cloned().unwrap_or_default();
            asked.push(start);
            async move { Ok(page) }
        }));
        (asked.into_inner().unwrap(), answer.unwrap())
    }

    #[test]
    fn a_page_marked_last_ends_the_read_whole_and_a_cap_reached_first_says_it_was_not() {
        let more = [(vec![1, 2], false), (vec![3], false), (vec![4], false)];
        let last = [(vec![1, 2], false), (vec![3], true), (vec![4], false)];

        let (asked, (found, whole)) = read_numbers(3, &last);
        assert_eq!((asked, found, whole), (vec![0, 2], vec![1, 2, 3], true));

        let (asked, (found, whole)) = read_numbers(3, &more);
        assert_eq!(
            (asked, found, whole),
            (vec![0, 2, 3], vec![1, 2, 3, 4], false)
        );
    }

    #[test]
    fn a_page_of_repeated_rows_moves_the_offset_by_its_rows_and_ends_nothing() {
        let pages = [
            (0, vec![person("a"), person("b")]),
            (2, vec![person("a"), person("b")]),
            (4, vec![person("carol")]),
        ];

        let (asked, answer) = read_pages(&pages);

        assert_eq!(asked, [0, 2, 4, 5]);
        let Ok(ReadAnswer::Listed(people)) = answer else {
            panic!("expected a list, found {answer:?}");
        };
        let ids: Vec<&str> = people.iter().map(|p| p.account_id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "carol"]);
    }

    #[test]
    fn a_short_page_moves_the_offset_by_the_rows_it_holds_and_the_read_ends_on_an_empty_page() {
        let pages = [(0, vec![person("a")]), (1, vec![person("b"), person("c")])];

        let (asked, answer) = read_pages(&pages);

        assert_eq!(asked, [0, 1, 3]);
        assert!(matches!(answer, Ok(ReadAnswer::Listed(people)) if people.len() == 3));
    }

    #[test]
    fn a_list_that_never_ends_stops_past_the_page_limit() {
        let pages: Vec<(u32, Vec<Person>)> = (0..=u32::try_from(PEOPLE_PAGES).unwrap())
            .map(|at| (at, vec![person(&format!("p{at}"))]))
            .collect();

        let (asked, answer) = read_pages(&pages);

        assert_eq!(asked.len(), PEOPLE_PAGES + 1);
        assert!(matches!(answer, Ok(ReadAnswer::PastTheLimit)));
    }

    fn refused() -> JiraError {
        JiraError::status(400, vec!["Error in the JQL Query".to_owned()])
    }

    fn query_for(text: &str) -> ListQuery {
        let filter = IssueFilter {
            text: SearchText::read(text),
            ..IssueFilter::default()
        };
        ListQuery::of(ListKind::Open, "CASE", &[], &filter)
    }

    #[test]
    fn only_the_first_page_of_a_keyed_list_asks_again_without_the_key_and_on_a_400_alone() {
        let keyed = query_for("case-9");
        let plain = keyed.without_key();

        assert_eq!(
            keyless_retry(plain.as_ref(), None, &refused()),
            plain.as_ref()
        );
        assert_eq!(
            keyless_retry(plain.as_ref(), Some("keyed-token"), &refused()),
            None
        );
        assert_eq!(
            keyless_retry(plain.as_ref(), None, &JiraError::status(500, Vec::new())),
            None
        );
        assert_eq!(
            keyless_retry::<crate::state::board_query::BoardQuery>(None, None, &refused()),
            None
        );
        assert_eq!(query_for("export").without_key(), None);
    }

    fn choosing(board: u64) -> Config {
        Config {
            site: String::new(),
            email: String::new(),
            last_project: None,
            last_view: None,
            copy_folder: None,
            boards: BTreeMap::from([("MULTI".to_owned(), board)]),
        }
    }

    fn sign_in_op(site: &str) -> ConfigOp {
        ConfigOp::SaveSignIn {
            credentials: Credentials {
                site: Site::parse(site, LoopbackHttp::Allowed).unwrap(),
                email: "ana@example.com".to_owned(),
                token: Token::new("token"),
            },
            copy_folder: None,
        }
    }

    #[test]
    fn config_queue_runs_one_worker_coalesces_configs_and_preserves_sign_in_order() {
        let mut queue = ConfigQueue::default();

        assert!(queue.enqueue(ConfigOp::SaveConfig(choosing(5))));
        assert!(matches!(queue.next(), Some(ConfigOp::SaveConfig(c)) if c == choosing(5)));

        assert!(!queue.enqueue(ConfigOp::SaveConfig(choosing(6))));
        assert!(!queue.enqueue(ConfigOp::SaveConfig(choosing(7))));
        assert!(!queue.enqueue(sign_in_op("https://other.atlassian.net")));
        assert!(!queue.enqueue(ConfigOp::SaveConfig(choosing(8))));

        assert!(matches!(queue.next(), Some(ConfigOp::SaveConfig(c)) if c == choosing(7)));
        assert!(matches!(
            queue.next(),
            Some(ConfigOp::SaveSignIn { credentials, .. })
                if credentials.site.as_str() == "https://other.atlassian.net"
        ));
        assert!(matches!(queue.next(), Some(ConfigOp::SaveConfig(c)) if c == choosing(8)));
        assert!(queue.next().is_none());

        assert!(queue.enqueue(ConfigOp::SaveConfig(choosing(9))));
    }

    fn queued_folder(path: &str, serial: u64) -> QueuedFolderCmd {
        let canonical = std::path::PathBuf::from(path);
        QueuedFolderCmd {
            canonical: canonical.clone(),
            cmd: FolderCmd::Delete {
                serial,
                folder: canonical,
                site: TEST_SITE.to_owned(),
                keep: None,
            },
            asked: serial,
        }
    }

    #[test]
    fn folder_scheduler_serializes_overlapping_paths_without_blocking_disjoint_ones() {
        let mut scheduler = FolderScheduler::default();

        let started = scheduler.enqueue(queued_folder("/home/ana/notes/jira", 1));
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].asked, 1);

        assert!(
            scheduler
                .enqueue(queued_folder("/home/ana/notes/jira/sub", 2))
                .is_empty()
        );
        let disjoint = scheduler.enqueue(queued_folder("/home/ana/work/copy", 3));
        assert_eq!(disjoint.len(), 1);
        assert_eq!(disjoint[0].asked, 3);

        assert!(
            scheduler
                .enqueue(queued_folder("/home/ana/notes", 4))
                .is_empty()
        );
        assert!(
            scheduler
                .enqueue(queued_folder("/home/ana/notes/other", 5))
                .is_empty()
        );

        let after_root = scheduler.finish(std::path::Path::new("/home/ana/notes/jira"));
        assert_eq!(after_root.len(), 1);
        assert_eq!(after_root[0].asked, 2);

        let after_sub = scheduler.finish(std::path::Path::new("/home/ana/notes/jira/sub"));
        assert_eq!(after_sub.len(), 1);
        assert_eq!(after_sub[0].asked, 4);

        let after_parent = scheduler.finish(std::path::Path::new("/home/ana/notes"));
        assert_eq!(after_parent.len(), 1);
        assert_eq!(after_parent[0].asked, 5);
    }

    #[test]
    fn a_growing_wait_is_at_least_retry_after_and_doubles_each_attempt() {
        for jitter in [Duration::ZERO, Duration::from_millis(999)] {
            for (attempt, retry_after, base) in [
                (1, 0, 1),
                (2, 0, 2),
                (3, 0, 4),
                (1, 3, 3),
                (2, 3, 3),
                (3, 3, 4),
                (1, 30, 30),
                (3, 30, 30),
            ] {
                assert_eq!(
                    growing_wait(attempt, retry_after, jitter),
                    Duration::from_secs(base) + jitter,
                    "attempt {attempt} after {retry_after}"
                );
            }
        }
    }

    #[test]
    fn the_jitter_stays_under_a_second() {
        for _ in 0..200 {
            assert!(jitter() < Duration::from_secs(1));
        }
    }

    #[test]
    fn a_growing_backoff_draws_a_new_jitter_under_a_second_for_each_wait() {
        let waits: Vec<Duration> = (0..200).map(|_| Backoff::Growing.wait(1, 0)).collect();

        let band = Duration::from_secs(1)..Duration::from_secs(2);
        assert!(waits.iter().all(|wait| band.contains(wait)));
        assert!(waits.iter().any(|wait| *wait != waits[0]));
    }

    #[test]
    fn a_wait_as_asked_is_exactly_retry_after() {
        assert_eq!(Backoff::AsAsked.wait(3, 2), Duration::from_secs(2));
    }

    type FolderOpsRx = Receiver<(FolderCmd, u64, Busy)>;

    fn test_executor(
        config: Arc<dyn ConfigStore>,
        folder: Arc<dyn CopyFolder>,
    ) -> (Arc<Executor>, Receiver<Posted>, FolderOpsRx) {
        let (messages, messages_rx) = async_channel::unbounded();
        let (events, _) = async_channel::unbounded();
        let (folder_ops, folder_rx) = async_channel::unbounded();
        let executor = Executor::new(
            Ports {
                connector: Arc::new(FakeConnector::new(FakeJira::mockup_world())),
                credentials: Arc::new(FakeCredentialStore::new(KeychainMode::Works)),
                config,
                copy_folder: folder,
                clock: Arc::new(ManualClock::new()),
                overrides: DebugOverrides::default(),
            },
            messages,
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicBool::new(false)),
            events,
            folder_ops,
        );
        (executor, messages_rx, folder_rx)
    }

    fn is_idle(executor: &Executor, messages_rx: &Receiver<Posted>) -> bool {
        executor.outstanding.load(Ordering::SeqCst) == messages_rx.len() as u64
    }

    async fn await_until(what: &str, reached: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + crate::test_support::WAIT_TIMEOUT;
        while !reached() {
            assert!(std::time::Instant::now() < deadline, "{what}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn delete_cmd(path: &str, serial: u64) -> Cmd {
        Cmd::DeleteCopy {
            serial,
            folder: PathBuf::from(path),
            site: TEST_SITE.to_owned(),
            keep: None,
        }
    }

    fn current_thread_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    struct MemoryRunner {
        config: Arc<MemoryConfig>,
        folder: Arc<MemoryCopyFolder>,
        executor: Arc<Executor>,
        messages_rx: Receiver<Posted>,
        folder_rx: FolderOpsRx,
        runtime: tokio::runtime::Runtime,
    }

    fn memory_runner() -> MemoryRunner {
        let config = Arc::new(MemoryConfig::new());
        let folder = Arc::new(MemoryCopyFolder::new());
        let (executor, messages_rx, folder_rx) =
            test_executor(Arc::clone(&config) as _, Arc::clone(&folder) as _);
        MemoryRunner {
            config,
            folder,
            executor,
            messages_rx,
            folder_rx,
            runtime: current_thread_runtime(),
        }
    }

    async fn route_delete(
        executor: &Arc<Executor>,
        folder_rx: &FolderOpsRx,
        path: &str,
        serial: u64,
    ) {
        assert!(
            executor
                .dispatch_immediate(delete_cmd(path, serial), serial)
                .is_none()
        );
        let (cmd, asked, busy) = folder_rx.recv().await.unwrap();
        Arc::clone(executor)
            .route_folder_cmd(cmd, asked, busy)
            .await;
    }

    enum CanonicalBehavior {
        Block {
            entered: std::sync::Mutex<Option<std::sync::mpsc::Sender<()>>>,
            release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
        },
        Panic,
    }

    struct ScriptedCopyFolder {
        canonical: CanonicalBehavior,
        panic_judge: bool,
        panic_delete: AtomicBool,
        deleted: Mutex<Vec<PathBuf>>,
    }

    impl CopyFolder for ScriptedCopyFolder {
        fn canonical(&self, folder: &Path) -> PathBuf {
            match &self.canonical {
                CanonicalBehavior::Block { entered, release } => {
                    if let Some(tx) = entered.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                    let _ = release.lock().unwrap().recv();
                    folder.to_path_buf()
                }
                CanonicalBehavior::Panic => panic!("simulated canonical panic"),
            }
        }

        fn judge(&self, _folder: &Path, _site: &str) -> Verdict {
            assert!(!self.panic_judge, "simulated judge panic");
            Verdict::Accepted
        }

        fn write(
            &self,
            _folder: &Path,
            _site: &str,
            _files: &[CopyFile],
        ) -> Vec<Result<crate::copy_folder::Wrote, crate::copy_folder::CopyError>> {
            Vec::new()
        }

        fn delete_copy(&self, folder: &Path, _site: &str, _keep: Option<&Path>) -> usize {
            assert!(
                !self.panic_delete.load(Ordering::Acquire),
                "simulated delete panic"
            );
            self.deleted.lock().unwrap().push(folder.to_path_buf());
            0
        }

        fn home(&self) -> Option<PathBuf> {
            None
        }
    }

    struct BlockedCanonical {
        folder: Arc<ScriptedCopyFolder>,
        executor: Arc<Executor>,
        folder_rx: FolderOpsRx,
        entered_rx: std::sync::mpsc::Receiver<()>,
        release_tx: std::sync::mpsc::Sender<()>,
    }

    impl BlockedCanonical {
        fn new() -> Self {
            let (entered_tx, entered_rx) = std::sync::mpsc::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let folder = Arc::new(ScriptedCopyFolder {
                canonical: CanonicalBehavior::Block {
                    entered: std::sync::Mutex::new(Some(entered_tx)),
                    release: std::sync::Mutex::new(release_rx),
                },
                panic_judge: false,
                panic_delete: AtomicBool::new(false),
                deleted: Mutex::new(Vec::new()),
            });
            let (executor, _messages_rx, folder_rx) =
                test_executor(Arc::new(MemoryConfig::new()), Arc::clone(&folder) as _);
            Self {
                folder,
                executor,
                folder_rx,
                entered_rx,
                release_tx,
            }
        }

        async fn start_delete(&self, path: &str, serial: u64) -> tokio::task::JoinHandle<()> {
            assert!(
                self.executor
                    .dispatch_immediate(delete_cmd(path, serial), serial)
                    .is_none()
            );
            assert_eq!(self.executor.outstanding.load(Ordering::SeqCst), 1);
            let (cmd, asked, busy) = self.folder_rx.recv().await.unwrap();
            let router =
                tokio::spawn(Arc::clone(&self.executor).route_folder_cmd(cmd, asked, busy));
            await_until("canonical entered blocking pool", || {
                self.entered_rx.try_recv().is_ok()
            })
            .await;
            router
        }
    }

    impl MemoryRunner {
        async fn route_delete(&self, path: &str, serial: u64) {
            route_delete(&self.executor, &self.folder_rx, path, serial).await;
        }

        async fn hold_first_and_queue_second_config(&self) -> crate::test_support::StoreHold {
            let hold = self.config.hold_save();
            self.executor
                .enqueue_config(ConfigOp::SaveConfig(choosing(1)));
            await_until("config save held", || self.config.held_calls() == 1).await;
            self.executor
                .enqueue_config(ConfigOp::SaveConfig(choosing(2)));
            hold
        }

        async fn abort_held_config(&self, active: u64, queued: Option<u64>) {
            let hold = self.config.hold_save();
            self.executor
                .enqueue_config(ConfigOp::SaveConfig(choosing(active)));
            await_until("config save held", || self.config.held_calls() == 1).await;
            if let Some(next) = queued {
                self.executor
                    .enqueue_config(ConfigOp::SaveConfig(choosing(next)));
            }
            let abort = self
                .executor
                .config_queue
                .lock()
                .unwrap()
                .tasks
                .tasks
                .get(&())
                .cloned()
                .unwrap();
            abort.abort();
            await_until("aborted config task finished", || abort.is_finished()).await;
            hold.release();
            await_until("config queue drained", || {
                is_idle(&self.executor, &self.messages_rx)
                    && self.config.saves().contains(&choosing(active))
            })
            .await;
            assert!(!self.executor.config_queue.lock().unwrap().running);
        }
    }

    #[test]
    fn raii_guards_recover_config_queue_folder_scheduler_and_folder_outstanding_on_drop() {
        let runner = memory_runner();
        runner.runtime.block_on(async {
            runner.abort_held_config(1, Some(2)).await;
            let mut saves = runner.config.saves();
            assert_eq!(saves.len(), 2);
            saves.sort_by_key(|config| config.boards.get("MULTI").copied());
            assert_eq!(saves, vec![choosing(1), choosing(2)]);

            runner.abort_held_config(3, None).await;
            let mut saves = runner.config.saves();
            assert_eq!(saves.len(), 3);
            saves.sort_by_key(|config| config.boards.get("MULTI").copied());
            assert_eq!(saves, vec![choosing(1), choosing(2), choosing(3)]);

            let del_hold = runner.folder.hold_delete();
            runner.route_delete("/home/ana/notes/jira", 1).await;
            await_until("first delete held", || runner.folder.held_calls() == 1).await;

            runner.route_delete("/home/ana/notes/jira/sub", 2).await;

            let first_folder_task = {
                let scheduler = runner.executor.folder_scheduler.lock().unwrap();
                assert!(
                    !scheduler
                        .tasks
                        .tasks
                        .contains_key(Path::new("/home/ana/notes/jira/sub"))
                );
                scheduler
                    .tasks
                    .tasks
                    .get(Path::new("/home/ana/notes/jira"))
                    .cloned()
                    .unwrap()
            };
            first_folder_task.abort();
            await_until("aborted folder task finished", || {
                first_folder_task.is_finished()
            })
            .await;
            del_hold.release();
            await_until("overlapping folder delete drained", || {
                is_idle(&runner.executor, &runner.messages_rx) && runner.folder.deleted().len() >= 2
            })
            .await;
            let mut deleted = runner.folder.deleted();
            assert_eq!(deleted.len(), 2);
            deleted.sort();
            assert_eq!(
                deleted,
                vec![
                    (PathBuf::from("/home/ana/notes/jira"), TEST_SITE.to_owned()),
                    (
                        PathBuf::from("/home/ana/notes/jira/sub"),
                        TEST_SITE.to_owned(),
                    ),
                ]
            );
            assert_eq!(
                runner.executor.folder_scheduler.lock().unwrap().active,
                Vec::<PathBuf>::new()
            );
            assert_eq!(
                runner
                    .executor
                    .folder_scheduler
                    .lock()
                    .unwrap()
                    .tasks
                    .tasks
                    .keys()
                    .collect::<Vec<_>>(),
                Vec::<&PathBuf>::new()
            );
            let mut posted = Vec::new();
            while let Ok(item) = runner.messages_rx.try_recv() {
                posted.push(item.msg);
            }
            assert_eq!(posted.len(), 1);
            assert!(matches!(
                &posted[0],
                Msg::CopyDeleted {
                    serial: 2,
                    folder,
                    failed: 0,
                } if folder == Path::new("/home/ana/notes/jira/sub")
            ));
        });
    }

    #[test]
    fn route_folder_cmd_releases_outstanding_on_live_abort_and_router_shutdown() {
        let blocked = BlockedCanonical::new();
        let runtime = current_thread_runtime();
        runtime.block_on(async {
            let router = blocked.start_delete("/home/ana/work", 3).await;
            router.abort();
            let _ = router.await;
            blocked.release_tx.send(()).unwrap();
            await_until("aborted route_folder_cmd released outstanding", || {
                blocked.executor.outstanding.load(Ordering::SeqCst) == 0
            })
            .await;

            assert!(
                blocked
                    .executor
                    .dispatch_immediate(delete_cmd("/home/ana/work", 4), 4)
                    .is_none()
            );
            let outstanding = Arc::clone(&blocked.executor.outstanding);
            assert_eq!(outstanding.load(Ordering::SeqCst), 1);
            drop(blocked);
            assert_eq!(outstanding.load(Ordering::SeqCst), 0);
        });
    }

    #[test]
    fn runtime_shutdown_does_not_recurse_or_chain_pending_guards() {
        let parent = PathBuf::from("/home/ana/notes/jira");
        let sub = PathBuf::from("/home/ana/notes/jira/sub");
        let expected_delete = vec![(parent.clone(), TEST_SITE.to_owned())];

        let config_runner = memory_runner();
        let cfg_hold = config_runner
            .runtime
            .block_on(config_runner.hold_first_and_queue_second_config());
        config_runner.runtime.shutdown_background();
        cfg_hold.release();

        assert!(config_runner.executor.shutting_down.load(Ordering::Acquire));
        {
            let queue = config_runner.executor.config_queue.lock().unwrap();
            assert!(!queue.running);
            assert_eq!(queue.pending.len(), 1);
            assert!(matches!(
                queue.pending.front(),
                Some(ConfigOp::SaveConfig(config)) if *config == choosing(2)
            ));
        }
        crate::test_support::wait_until("initial config save recorded", || {
            !config_runner.config.saves().is_empty()
        });
        assert_eq!(config_runner.config.saves(), vec![choosing(1)]);

        let folder_runner = memory_runner();
        let del_hold = folder_runner.folder.hold_delete();
        folder_runner.runtime.block_on(async {
            folder_runner.route_delete("/home/ana/notes/jira", 1).await;
            await_until("folder delete held", || {
                folder_runner.folder.held_calls() == 1
            })
            .await;

            folder_runner
                .route_delete("/home/ana/notes/jira/a", 2)
                .await;
            folder_runner
                .route_delete("/home/ana/notes/jira/b", 3)
                .await;
            for seq in 4..=21 {
                folder_runner
                    .route_delete("/home/ana/notes/jira/sub", seq)
                    .await;
            }
        });
        folder_runner.runtime.shutdown_background();
        del_hold.release();

        assert!(folder_runner.executor.shutting_down.load(Ordering::Acquire));
        {
            let scheduler = folder_runner.executor.folder_scheduler.lock().unwrap();
            assert_eq!(scheduler.active, Vec::<PathBuf>::new());
            assert_eq!(scheduler.pending.len(), 17);
        }
        crate::test_support::wait_until("initial parent delete recorded", || {
            !folder_runner.folder.deleted().is_empty()
        });
        assert_eq!(folder_runner.folder.deleted(), expected_delete);

        let harness = CoreHarness::builder().start();
        let folder = Arc::clone(&harness.folder);
        let config = Arc::clone(&harness.config);
        harness.sign_in();
        harness.send(Intent::OpenSettings);
        harness.send(Intent::PressKeepCopy);
        let serial = harness.pick_serial();
        harness.send(Intent::FolderPicked {
            serial,
            folder: Some(parent),
        });
        let saves_before = config.saves().len();
        let written_before = folder.written().len();

        let handle_hold = config.hold_save();
        let handle_del_hold = folder.hold_delete();
        harness.send(Intent::ChooseFolder);
        let move_serial = harness.pick_serial();
        harness.send_without_settling(Intent::FolderPicked {
            serial: move_serial,
            folder: Some(sub.clone()),
        });
        crate::test_support::wait_until("harness config save and folder delete held", || {
            config.held_calls() == 1 && folder.held_calls() == 1 && harness.waits_only_on(2)
        });
        assert_eq!((config.held_calls(), folder.held_calls()), (1, 1));

        harness.send_without_settling(Intent::PressKeepCopy);
        crate::test_support::wait_until("second overlapping folder command queued", || {
            harness.waits_only_on(2)
                && matches!(
                    &harness.snapshot().screen,
                    Screen::Main(main) if main.settings.as_ref().is_some_and(|s| s.deleting)
                )
        });
        drop(harness);
        handle_hold.release();
        handle_del_hold.release();

        crate::test_support::wait_until("held harness ops recorded", || {
            !folder.deleted().is_empty() && config.saves().len() > saves_before
        });
        assert_eq!(folder.deleted(), expected_delete);
        assert_eq!(folder.written().len(), written_before);
        assert_eq!(config.saves().len(), saves_before + 1);
        assert_eq!(config.saves().last().unwrap().copy_folder, Some(sub));
    }

    #[test]
    fn latched_shutdown_stops_queued_config_saves_and_folder_routes_across_awaits() {
        let runner = memory_runner();
        runner.runtime.block_on(async {
            let hold = runner.hold_first_and_queue_second_config().await;
            runner.executor.shutting_down.store(true, Ordering::Release);
            hold.release();
            await_until("config queue exited on shutdown", || {
                is_idle(&runner.executor, &runner.messages_rx)
            })
            .await;
            {
                let queue = runner.executor.config_queue.lock().unwrap();
                assert!(!queue.running);
                assert_eq!(queue.pending.len(), 1);
            }
            assert_eq!(runner.config.saves(), vec![choosing(1)]);

            runner.executor.config_queue.lock().unwrap().running = true;
            runner.executor.spawn_config_queue();
            assert!(!runner.executor.config_queue.lock().unwrap().running);
            assert_eq!(runner.config.saves(), vec![choosing(1)]);

            let item = queued_folder("/home/ana/notes/late", 6);
            runner
                .executor
                .folder_scheduler
                .lock()
                .unwrap()
                .active
                .push(item.canonical.clone());
            runner.executor.spawn_folder_cmd(item);
            assert_eq!(
                runner.executor.folder_scheduler.lock().unwrap().active,
                Vec::<PathBuf>::new()
            );
            assert_eq!(runner.folder.deleted(), Vec::<(PathBuf, String)>::new());
        });

        let blocked = BlockedCanonical::new();
        let runtime = current_thread_runtime();
        runtime.block_on(async {
            let router = blocked.start_delete("/home/ana/work", 5).await;
            blocked
                .executor
                .shutting_down
                .store(true, Ordering::Release);
            blocked.release_tx.send(()).unwrap();
            router.await.unwrap();
            assert_eq!(blocked.executor.outstanding.load(Ordering::SeqCst), 0);
            assert_eq!(
                *blocked.folder.deleted.lock().unwrap(),
                Vec::<PathBuf>::new()
            );
            let scheduler = blocked.executor.folder_scheduler.lock().unwrap();
            assert_eq!(scheduler.active, Vec::<PathBuf>::new());
            assert_eq!(scheduler.pending.len(), 0);
        });
    }

    struct PanickingConfigStore;

    impl ConfigStore for PanickingConfigStore {
        fn load(&self) -> Result<Option<Config>, ConfigError> {
            Ok(None)
        }

        fn save(&self, _config: &Config) -> Result<(), ConfigError> {
            panic!("simulated save panic");
        }
    }

    #[test]
    fn save_config_logs_warning_when_blocking_task_panics() {
        let folder = Arc::new(MemoryCopyFolder::new());
        let (executor, _messages_rx, _folder_rx) =
            test_executor(Arc::new(PanickingConfigStore), folder);
        let runtime = current_thread_runtime();

        let ((), logged) = with_captured_log(|| {
            runtime.block_on(executor.save_config(choosing(1)));
        });

        assert!(
            logged.contains("the settings save did not finish"),
            "{logged}"
        );
    }

    #[test]
    fn folder_blocking_task_panics_log_warnings_and_fall_back() {
        let folder = Arc::new(ScriptedCopyFolder {
            canonical: CanonicalBehavior::Panic,
            panic_judge: true,
            panic_delete: AtomicBool::new(false),
            deleted: Mutex::new(Vec::new()),
        });
        let (executor, messages_rx, folder_rx) = test_executor(
            Arc::new(MemoryConfig::new()),
            Arc::clone(&folder) as Arc<dyn CopyFolder>,
        );
        let runtime = current_thread_runtime();

        let ((), logged) = with_captured_log(|| {
            runtime.block_on(async {
                route_delete(&executor, &folder_rx, "/home/ana/raw", 7).await;
                await_until("fallback delete finished", || {
                    is_idle(&executor, &messages_rx)
                })
                .await;

                executor
                    .judge_folder(
                        9,
                        PathBuf::from("/home/ana/bad"),
                        TEST_SITE.to_owned(),
                        None,
                    )
                    .await;

                folder.panic_delete.store(true, Ordering::Release);
                route_delete(&executor, &folder_rx, "/home/ana/boom", 11).await;
                await_until("panicking delete settled", || {
                    is_idle(&executor, &messages_rx)
                })
                .await;
            });
        });

        assert!(
            logged.contains("the copy folder path could not be resolved"),
            "{logged}"
        );
        assert!(
            logged.contains("the copy folder check did not finish"),
            "{logged}"
        );
        assert!(
            logged.contains("the copy deletion did not finish"),
            "{logged}"
        );
        assert_eq!(
            *folder.deleted.lock().unwrap(),
            vec![PathBuf::from("/home/ana/raw")]
        );
        assert!(matches!(
            messages_rx.try_recv().unwrap().msg,
            Msg::CopyDeleted {
                serial: 7,
                ref folder,
                failed: 0,
            } if folder == Path::new("/home/ana/raw")
        ));
        assert!(matches!(
            messages_rx.try_recv().unwrap().msg,
            Msg::FolderJudged {
                epoch: 9,
                ref folder,
                outcome: FolderJudge::Verdict(Verdict::Refused),
            } if folder == Path::new("/home/ana/bad")
        ));
        assert!(matches!(
            messages_rx.try_recv().unwrap().msg,
            Msg::CopyDeleted {
                serial: 11,
                ref folder,
                failed: 1,
            } if folder == Path::new("/home/ana/boom")
        ));
    }
}
