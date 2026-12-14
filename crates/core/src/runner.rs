use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_channel::{Receiver, Sender};
use futures::future::{Either, select};
use jira_api::{
    AssignableIn, BacklogSearch, Board, BoardConfiguration, BoardIssueQuery, CardList, CreateField,
    EPIC_ROW_FIELDS, IssueContent, IssueDetail, IssueEdit, IssueQuery, IssueRow, IssueType,
    JiraApi, JiraError, LABEL_PAGE_SIZE, LOOKUP_FIELDS, MEMBERSHIP_FIELDS, Person, PortScope,
    Priority, ROW_FIELDS, Scope, SearchPage, SectionList, SectionQuery, Sprint, SprintStates,
};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::OnceCell;
use tokio::task::JoinError;

use crate::activity::{Busy, counted};
use crate::app_model::{
    AppModel, Candidates, Cmd, DeleteReason, EpicsOpened, Gathered, Msg, NewRow, Opened, Origin,
};
use crate::clock::Clock;
use crate::config::DebugOverrides;
use crate::config_store::{Config, ConfigError, ConfigStore, SaveFailure};
use crate::copy::NO_ANSWER_TIME;
use crate::credential_store::{CredentialStore, KeychainError};
use crate::jql::ListQuery;
use crate::ports::JiraConnector;
use crate::snapshot::{CoreEvent, Intent, ListId, SectionKey, Snapshot};
use crate::state::attach::Gather;
use crate::state::backlog::{
    BacklogLists, BacklogResult, KanbanRows, Section, SectionRows, SprintHead, section_heads,
};
use crate::state::board::{
    BoardCards, BoardKind, BoardLine, BoardListing, BoardRead, BoardResult, ProjectReads,
    ShownSprint, backlog_column, chosen, visible_columns,
};
use crate::state::comment::{CommentGather, CommentList};
use crate::state::detail_pane::PARENT_ID;
use crate::state::filter::{
    epic_type_ids, is_standard, lacks_levels, levelled_epic_types, levelled_types,
};
use crate::state::groups::StatusBook;
use crate::state::issue_list::{Appended, IssueList, PageSink};
use crate::state::issue_values::{self, OfferedValue};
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
    pub clock: Arc<dyn Clock>,
    pub overrides: DebugOverrides,
}

pub struct CoreHandle {
    messages: Sender<Msg>,
    snapshots: Receiver<Snapshot>,
    events: Receiver<CoreEvent>,
    latest: Arc<Mutex<Snapshot>>,
    revision: Arc<AtomicU64>,
    outstanding: Arc<AtomicU64>,
    runtime: Option<Runtime>,
}

fn post(messages: &Sender<Msg>, outstanding: &AtomicU64, msg: Msg) {
    outstanding.fetch_add(1, Ordering::SeqCst);
    if messages.try_send(msg).is_err() {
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
    values: Mutex<HashMap<Pill, tokio::task::AbortHandle>>,
    session: Mutex<Vec<tokio::task::AbortHandle>>,
    labels: Mutex<Arc<OnceCell<Vec<String>>>>,
    messages: Sender<Msg>,
    outstanding: Arc<AtomicU64>,
    events: Sender<CoreEvent>,
    config_serial: AtomicU64,
    config_writes: Arc<Mutex<ConfigWrites>>,
}

#[derive(Debug, Default)]
struct ConfigWrites {
    written: u64,
}

impl ConfigWrites {
    fn admit(&mut self, serial: u64) -> bool {
        if serial <= self.written {
            return false;
        }
        self.written = serial;
        true
    }
}

fn write_in_order(
    writes: &Mutex<ConfigWrites>,
    store: &dyn ConfigStore,
    serial: u64,
    config: &Config,
) -> Result<(), ConfigError> {
    let mut writes = writes.lock().unwrap_or_else(PoisonError::into_inner);
    if writes.admit(serial) {
        store.save(config)
    } else {
        Ok(())
    }
}

pub struct Core;

impl Core {
    #[must_use]
    pub fn start(ports: Ports) -> CoreHandle {
        let (messages, inbox) = async_channel::unbounded::<Msg>();
        let (snapshot_tx, snapshots) = async_channel::unbounded();
        let (event_tx, events) = async_channel::unbounded();
        let mut model = AppModel::new(ports.overrides.session.clone());
        model.set_zone(Zone::of(Arc::clone(&ports.clock)));
        let latest = Arc::new(Mutex::new(model.snapshot()));
        let revision = Arc::new(AtomicU64::new(0));
        let outstanding = Arc::new(AtomicU64::new(0));
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok();
        let executor = Arc::new(Executor {
            ports,
            api: Mutex::new(None),
            paging: Mutex::new(None),
            lists: Mutex::new(HashMap::new()),
            reading: Mutex::new(None),
            commenting: Mutex::new(None),
            people: Mutex::new(None),
            values: Mutex::new(HashMap::new()),
            session: Mutex::new(Vec::new()),
            labels: Mutex::new(Arc::new(OnceCell::new())),
            messages: messages.clone(),
            outstanding: Arc::clone(&outstanding),
            events: event_tx,
            config_serial: AtomicU64::new(0),
            config_writes: Arc::new(Mutex::new(ConfigWrites::default())),
        });
        let published = Arc::clone(&latest);
        let counter = Arc::clone(&revision);
        let unfinished = Arc::clone(&outstanding);
        let body = async move {
            let mut last = published
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            while let Ok(msg) = inbox.recv().await {
                model.set_now(executor.ports.clock.now_unix());
                let cmds = model.update(msg);
                let snapshot = model.snapshot();
                if snapshot != last {
                    *published.lock().unwrap_or_else(PoisonError::into_inner) = snapshot.clone();
                    let _ = snapshot_tx.try_send(snapshot.clone());
                    last = snapshot;
                }
                counter.fetch_add(1, Ordering::SeqCst);
                for cmd in cmds {
                    executor.dispatch(cmd);
                }
                unfinished.fetch_sub(1, Ordering::SeqCst);
            }
        };
        if let Some(runtime) = runtime.as_ref() {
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
            runtime,
        }
    }
}

fn keychain_task(
    joined: Result<Result<(), KeychainError>, JoinError>,
) -> Result<(), KeychainError> {
    joined.unwrap_or(Err(KeychainError::Unavailable))
}

impl Executor {
    fn dispatch(self: &Arc<Self>, cmd: Cmd) {
        let pages = matches!(cmd, Cmd::LoadIssues { .. });
        let list = match &cmd {
            Cmd::ListPage { list, .. } => Some(*list),
            _ => None,
        };
        let reads = matches!(cmd, Cmd::ReadIssue { .. });
        let commenting = matches!(cmd, Cmd::ReadComments { .. });
        let people = matches!(cmd, Cmd::ReadPeople { .. });
        let values = match &cmd {
            Cmd::ReadValues { pill, .. } => Some(*pill),
            _ => None,
        };
        match cmd {
            Cmd::StopIssues { keep } => {
                self.stop_paging();
                self.stop_lists_except(&keep);
                return;
            }
            Cmd::StopList { list } => {
                self.stop_list(list);
                return;
            }
            Cmd::StopRead => {
                self.stop_reading();
                return;
            }
            Cmd::EndSession => {
                self.end_session();
                return;
            }
            _ => {}
        }
        let cmd = match cmd {
            Cmd::SaveConfig(config) => {
                let serial = self.config_serial.fetch_add(1, Ordering::SeqCst) + 1;
                let executor = Arc::clone(self);
                tokio::spawn(counted(&self.outstanding, async move {
                    executor.save_config(serial, config).await;
                }));
                return;
            }
            other => other,
        };
        let tracked = cmd.uses_jira();
        let executor = Arc::clone(self);
        let handle = tokio::spawn(counted(&self.outstanding, async move {
            executor.execute(cmd).await;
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
            let kept = keep.contains(list);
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
            Cmd::SaveSignIn { credentials } => self.save_sign_in(credentials).await,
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
            Cmd::StopList { .. } | Cmd::StopIssues { .. } | Cmd::StopRead | Cmd::EndSession => {}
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
            other => self.execute_pane(other).await,
        }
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
            Cmd::RereadSections {
                epoch,
                project,
                board,
                generation,
                lists,
            } => {
                let result = self.reread_sections(&project, board, &lists).await;
                self.send(Msg::SectionsReread {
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
                let result = self.read_back(&key, &field).await;
                self.send(Msg::PropertyRead {
                    epoch,
                    key,
                    field,
                    save,
                    result,
                });
            }
            Cmd::ReadContent { epoch, key, field } => {
                let result = self.read_back(&key, &field).await;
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
            Cmd::LoadDoneEpics {
                epoch,
                project,
                generation,
                serial,
                type_ids,
                taken,
            } => {
                let query = IssueQuery::new(&project, &type_ids, PortScope::DoneEpicRows);
                let result = self.gathered(&query, taken).await;
                self.send(Msg::DoneEpicsLoaded {
                    epoch,
                    project,
                    generation,
                    serial,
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
            Cmd::LoadChildren {
                epoch,
                project,
                key,
                generation,
            } => {
                let parents = std::slice::from_ref(&key);
                let query = IssueQuery::under(&project, parents, PortScope::Children);
                let result = self.gathered(&query, 0).await;
                self.send(Msg::ChildrenLoaded {
                    epoch,
                    project,
                    key,
                    generation,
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
            other => self.execute_attach(other).await,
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
        self.send(Msg::BoardLoaded {
            epoch: asked.epoch,
            project: asked.project.clone(),
            generation: asked.generation,
            board,
            result,
        });
    }

    async fn full_board_load(
        &self,
        asked: &BoardAsk,
        choice: Option<u64>,
    ) -> (Option<u64>, Result<BoardResult, JiraError>) {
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
            return (None, Ok(BoardResult::NoBoard));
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
            self.read_backlog(asked, line).await
        } else {
            let Some(result) = self.read_kanban_backlog(asked, line).await.transpose() else {
                return;
            };
            result
        };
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
    ) -> Result<BacklogResult, JiraError> {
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
        let board = line.id;
        let reads = self.project_reads(api, asked, false);
        let listed = self.read_sections(api, &asked.project, board, heads);
        let (reads, sections) = futures::join!(reads, listed);
        Ok(BacklogResult {
            reads: reads?,
            line,
            active,
            lists: BacklogLists::Sections(sections?),
        })
    }

    async fn read_sections(
        &self,
        api: &Arc<dyn JiraApi>,
        project: &str,
        board: u64,
        heads: Vec<SprintHead>,
    ) -> Result<Vec<Section>, JiraError> {
        let lists = heads
            .into_iter()
            .map(|head| (SectionKey::Sprint(head.id), Some(head)))
            .chain([(SectionKey::Backlog, None)]);
        let mut taken = HashSet::new();
        let mut sections = Vec::new();
        for (key, head) in lists {
            let section = self
                .read_section(api, project, board, key, head, &taken)
                .await?;
            taken.extend(section.list.rows().iter().map(|row| row.key.clone()));
            sections.push(section);
        }
        Ok(sections)
    }

    async fn read_section(
        &self,
        api: &Arc<dyn JiraApi>,
        project: &str,
        board: u64,
        key: SectionKey,
        head: Option<SprintHead>,
        taken: &HashSet<String>,
    ) -> Result<Section, JiraError> {
        let list = match key {
            SectionKey::Sprint(id) => SectionList::Sprint(id),
            SectionKey::Backlog => SectionList::Backlog(board),
        };
        let query = &SectionQuery {
            list,
            project_key: project.to_owned(),
        };
        let read = |token: Option<String>| async move {
            let page = api.section_page(query, token.as_deref()).await?;
            Ok(token_page(page))
        };
        let mut rows = SectionRows::new(key == SectionKey::Backlog, taken);
        self.gather_from(&mut rows, Backoff::AsAsked, None, read)
            .await?;
        Ok(rows.into_section(key, head))
    }

    async fn reread_sections(
        &self,
        project: &str,
        board: u64,
        lists: &[SectionKey],
    ) -> Result<Vec<Section>, JiraError> {
        let api = &self.api()?;
        let taken = HashSet::new();
        let mut sections = Vec::new();
        for &key in lists {
            sections.push(
                self.read_section(api, project, board, key, None, &taken)
                    .await?,
            );
        }
        Ok(sections)
    }

    async fn read_kanban_backlog(
        &self,
        asked: &BoardAsk,
        line: BoardLine,
    ) -> Result<Option<BacklogResult>, JiraError> {
        let api = &self.api()?;
        let configuration = self.configuration(api, asked, &line).await?;
        let Some(column) = backlog_column(&configuration.columns) else {
            return Ok(None);
        };
        let query = &SectionQuery {
            list: SectionList::Kanban(line.id),
            project_key: asked.project.clone(),
        };
        let wanted = !asked.statuses_held && !column.status_ids.is_empty();
        let reads = self.project_reads(api, asked, wanted);
        let mut rows = KanbanRows::new(column.status_ids.clone(), line.kind);
        let filter = configuration.filter_id.as_deref();
        let listed = self.gather_kanban(api, query, filter, &column.status_ids, &mut rows);
        let (reads, listed) = futures::join!(reads, listed);
        let reads = reads?;
        listed?;
        Ok(Some(BacklogResult {
            line,
            active: None,
            lists: BacklogLists::Kanban(rows.into()),
            reads,
        }))
    }

    async fn gather_kanban(
        &self,
        api: &Arc<dyn JiraApi>,
        query: &SectionQuery,
        filter: Option<&str>,
        status_ids: &[String],
        rows: &mut KanbanRows,
    ) -> Result<(), JiraError> {
        if status_ids.is_empty() {
            return Ok(());
        }
        let list = |token: Option<String>| async move {
            let page = api.section_page(query, token.as_deref()).await?;
            Ok(token_page(page))
        };
        match self.with_wait(Backoff::Growing, || list(None)).await {
            Ok((first, next)) => {
                if let Appended::Next(token) = rows.take(first, next) {
                    self.gather_from(rows, Backoff::Growing, Some(token), list)
                        .await?;
                }
            }
            Err(error) if error.status_code() == Some(400) => {
                let filter = filter.ok_or_else(|| {
                    JiraError::Decode("the board configuration names no filter".to_owned())
                })?;
                let read = || api.filter_jql(filter);
                let jql = self.with_wait(Backoff::Growing, read).await?;
                let search = &BacklogSearch::new(&jql, status_ids);
                let read = |token: Option<String>| async move {
                    let page = api.backlog_search_page(search, token.as_deref()).await?;
                    Ok(token_page(page))
                };
                self.gather_from(rows, Backoff::Growing, None, read).await?;
            }
            Err(error) => return Err(error),
        }
        Ok(())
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
    ) -> Result<BoardResult, JiraError> {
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
                return Ok(BoardResult::NoSprint(line));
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
        let query = BoardIssueQuery {
            list,
            status_ids: columns
                .iter()
                .flat_map(|column| column.status_ids.iter().cloned())
                .collect(),
        };
        let wanted = sprint.is_none() && !asked.statuses_held && !query.status_ids.is_empty();
        let reads = self.project_reads(api, asked, wanted);
        let listed = async {
            if query.status_ids.is_empty() {
                return Ok(Gathered {
                    list: IssueList::default(),
                    capped: false,
                });
            }
            let query = &query;
            let read = |token: Option<String>| async move {
                let page = api.board_issues_page(query, token.as_deref()).await?;
                Ok(token_page(page))
            };
            self.gather(0, Backoff::AsAsked, read).await
        };
        let (reads, gathered) = futures::join!(reads, listed);
        let reads = reads?;
        let gathered = gathered?;
        Ok(BoardResult::Cards(Box::new(BoardCards {
            line,
            columns,
            list: gathered.list,
            capped: gathered.capped,
            sprint,
            reads,
        })))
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

    async fn execute_attach(&self, cmd: Cmd) {
        match cmd {
            Cmd::LoadCandidates {
                epoch,
                project,
                project_id,
                epic,
                serial,
                type_ids,
                excluded,
            } => {
                let gather = Gather::new(&epic, &excluded);
                let result = self
                    .gather_candidates(&project, &project_id, type_ids, gather)
                    .await;
                self.send(Msg::CandidatesLoaded {
                    epoch,
                    project,
                    epic,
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
                let result = self.read_back(&key, PARENT_ID).await;
                self.send(Msg::RemovalRead { epoch, key, result });
            }
            Cmd::ReadMembership { epoch, key } => {
                let result = self.read_membership(&key).await;
                self.send(Msg::MembershipRead { epoch, key, result });
            }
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
            _ => {}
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

    async fn save_sign_in(&self, credentials: jira_api::Credentials) {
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

    async fn save_config(&self, serial: u64, config: Config) {
        let store = Arc::clone(&self.ports.config);
        let writes = Arc::clone(&self.config_writes);
        let saved = self
            .blocking(move || write_in_order(&writes, store.as_ref(), serial, &config))
            .await;
        if let Ok(Err(error)) = saved {
            tracing::warn!(%error, "the settings file was not written");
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
        sink: &mut (impl PageSink + Send),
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
        let query = IssueQuery::new(project, &type_ids, PortScope::OpenEpicRows);
        let gathered = self
            .gather_search(&api, &query, 0, Backoff::AsAsked)
            .await?;
        Ok(EpicsOpened::Listed { type_ids, gathered })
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

    async fn gather_candidates(
        &self,
        project: &str,
        project_id: &str,
        known: Option<Vec<String>>,
        mut gather: Gather,
    ) -> Result<Candidates, JiraError> {
        let api = self.api()?;
        let type_ids = if let Some(known) = known {
            known
        } else {
            let (creatable, levels) = self.levelled_read(&api, project, project_id).await?;
            ids_of(&standard_types(&creatable, levels.as_deref()))
        };
        if !type_ids.is_empty() {
            let query = IssueQuery::new(project, &type_ids, PortScope::Candidates);
            let mut token: Option<String> = None;
            loop {
                let page = self
                    .search_with_wait(&api, &query, token.as_deref())
                    .await?;
                let continues = page.continues();
                token = page.next_page_token;
                if gather.take(page.issues) || !continues {
                    break;
                }
            }
        }
        let (rows, more) = gather.finish();
        Ok(Candidates {
            rows,
            more,
            type_ids,
        })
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

    async fn search_with_wait(
        &self,
        api: &Arc<dyn JiraApi>,
        query: &IssueQuery,
        token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        self.with_wait(Backoff::AsAsked, || api.search_page(query, token))
            .await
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

    async fn read_back(&self, key: &str, field: &str) -> Result<IssueContent, JiraError> {
        let api = self.api()?;
        self.with_wait(Backoff::Growing, || api.read_content(key, field))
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
            let result = self.list_page(&query, token.as_deref()).await;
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

    async fn list_page(&self, query: &ListQuery, token: Option<&str>) -> PageAnswer {
        let api = self.api()?;
        let plain = query.without_key();
        let (cursor, keyless) = match token.and_then(|held| held.strip_prefix(KEYLESS)) {
            Some(rest) => (Some(rest), true),
            None => (token, false),
        };
        let (page, fell_back) = if keyless {
            (
                self.list_search(&api, plain.as_ref().unwrap_or(query), cursor)
                    .await?,
                true,
            )
        } else {
            match self.list_search(&api, query, cursor).await {
                Err(error) => match keyless_retry(plain.as_ref(), cursor, &error) {
                    Some(plain) => (self.list_search(&api, plain, None).await?, true),
                    None => return Err(error),
                },
                Ok(page) => (page, false),
            }
        };
        let (mut rows, next) = token_page(page);
        standard_only(&query.type_ids, &mut rows);
        let next = next.map(|held| {
            if fell_back {
                format!("{KEYLESS}{held}")
            } else {
                held
            }
        });
        Ok((rows, next))
    }

    async fn list_search(
        &self,
        api: &Arc<dyn JiraApi>,
        query: &ListQuery,
        token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let jql = query.jql();
        self.with_wait(Backoff::AsAsked, || {
            api.search_jql(&jql, &ROW_FIELDS, token)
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

impl PageSink for Listed {
    fn take(&mut self, rows: Vec<IssueRow>, next: Option<String>) -> Appended<String> {
        self.list.append_rows(rows, next, self.before)
    }
}

fn keyless_retry<'a>(
    plain: Option<&'a ListQuery>,
    cursor: Option<&str>,
    error: &JiraError,
) -> Option<&'a ListQuery> {
    plain.filter(|_| cursor.is_none() && error.status_code() == Some(400))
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
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use jira_api::{JiraError, Person};

    use super::{
        Backoff, ConfigWrites, PEOPLE_PAGES, growing_wait, jitter, keyless_retry, read_by_offset,
        read_people, write_in_order,
    };
    use crate::config_store::{Config, ConfigError, ConfigStore};
    use crate::jql::ListQuery;
    use crate::state::groups::ListKind;
    use crate::state::issue_filter::IssueFilter;
    use crate::state::read_list::ReadAnswer;
    use crate::state::search_text::SearchText;
    use crate::test_support::MemoryConfig;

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
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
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
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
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
        assert_eq!(keyless_retry(None, None, &refused()), None);
        assert_eq!(query_for("export").without_key(), None);
    }

    fn choosing(board: u64) -> Config {
        Config {
            site: String::new(),
            email: String::new(),
            last_project: None,
            last_view: None,
            boards: BTreeMap::from([("MULTI".to_owned(), board)]),
        }
    }

    #[derive(Default)]
    struct OrderProbe {
        writes: Mutex<ConfigWrites>,
        left_open: AtomicBool,
    }

    impl ConfigStore for OrderProbe {
        fn load(&self) -> Result<Option<Config>, ConfigError> {
            Ok(None)
        }

        fn save(&self, _: &Config) -> Result<(), ConfigError> {
            let open = self.writes.try_lock().is_ok();
            self.left_open.store(open, Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn an_older_choice_that_reaches_the_file_late_leaves_the_newer_one() {
        let writes = Mutex::new(ConfigWrites::default());
        let file = MemoryConfig::new();

        write_in_order(&writes, &file, 2, &choosing(6)).unwrap();
        write_in_order(&writes, &file, 1, &choosing(5)).unwrap();

        assert_eq!(file.current(), Some(choosing(6)));
    }

    #[test]
    fn no_other_config_write_can_start_while_one_is_being_written() {
        let probe = OrderProbe::default();

        write_in_order(&probe.writes, &probe, 1, &choosing(5)).unwrap();

        assert!(!probe.left_open.load(Ordering::SeqCst));
    }

    #[test]
    fn a_save_that_arrives_after_a_newer_one_is_not_written() {
        let mut writes = ConfigWrites::default();

        assert!(writes.admit(2));
        assert!(!writes.admit(1));
        assert!(!writes.admit(2));
        assert!(writes.admit(3));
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
}
