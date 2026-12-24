use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::sync::watch;

use crate::error::{FieldError, JiraError};
use crate::model::{
    BoardConfiguration, BoardsPage, CommentPage, CreateField, Created, IssueContent, IssueDetail,
    IssueEdit, IssueRow, IssueStatus, IssueSummary, IssueType, LabelPage, NewIssue, Paged, Person,
    PriorityPage, SavedFilter, SprintPage,
};
use crate::model::{Myself, ProjectPage, SearchPage, Transition, Transitions, TypeStatuses};
use crate::port::{
    AssignableIn, BacklogSearch, BoardIssueQuery, CardList, IssueQuery, JiraApi, LABEL_PAGE_SIZE,
    PAGE_SIZE, PRIORITY_PAGE_SIZE, ROW_FIELDS, Scope, SectionList, SectionQuery, SprintStates,
};

pub mod descriptions;
pub mod http;
pub mod jql;

pub use crate::world::{
    Answer, BacklogFault, BoardDef, FAKE_EPOCH, Outcome, PageAsk, Refusal, Screen, ScreenKind,
    SprintDef, World,
};
pub use crate::world::{
    CommentRec, FakeGroup, FakeSection, FilterFault, GroupSearch, ListFault, PageAnswer,
    PickerRead, RILEY_ID, SAM_ID,
};

#[must_use]
pub fn status_400(messages: &[&str], fields: &[(&str, &str)]) -> JiraError {
    JiraError::Status {
        code: 400,
        messages: messages.iter().map(|text| (*text).to_owned()).collect(),
        fields: fields
            .iter()
            .map(|(id, text)| FieldError {
                id: (*id).to_owned(),
                text: (*text).to_owned(),
            })
            .collect(),
    }
}

const NEVER: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Call {
    Myself,
    Projects,
    CreatableTypes,
    ProjectStatuses,
    Search,
    SearchEpics,
    ReadIssue,
    ReadStatus,
    Transitions,
    RunTransition,
    CreateFields,
    Boards,
    CreateIssue,
    AssignablePeople,
    People,
    Labels,
    Priorities,
    Sprints,
    SearchOpenEpics,
    EditIssue,
    ReadSummary,
    ReadContent,
    MoveToSprint,
    MoveToBacklog,
    SprintIssues,
    SearchEpicRows,
    SearchDoneEpics,
    SearchProgress,
    SearchChildren,
    ListProjectIssueTypes,
    ReadRow,
    SearchCandidates,
    BoardConfiguration,
    BoardIssues,
    BoardBacklog,
    Filter,
    RankIssues,
    IssueComments,
    SearchOpen,
    SearchPalette,
}

impl Call {
    pub const ALL: [Call; 40] = [
        Call::Myself,
        Call::Projects,
        Call::CreatableTypes,
        Call::ProjectStatuses,
        Call::Search,
        Call::SearchEpics,
        Call::ReadIssue,
        Call::ReadStatus,
        Call::Transitions,
        Call::RunTransition,
        Call::CreateFields,
        Call::Boards,
        Call::CreateIssue,
        Call::AssignablePeople,
        Call::People,
        Call::Labels,
        Call::Priorities,
        Call::Sprints,
        Call::SearchOpenEpics,
        Call::EditIssue,
        Call::ReadSummary,
        Call::ReadContent,
        Call::MoveToSprint,
        Call::MoveToBacklog,
        Call::SprintIssues,
        Call::SearchEpicRows,
        Call::SearchDoneEpics,
        Call::SearchProgress,
        Call::SearchChildren,
        Call::ListProjectIssueTypes,
        Call::ReadRow,
        Call::SearchCandidates,
        Call::BoardConfiguration,
        Call::BoardIssues,
        Call::BoardBacklog,
        Call::Filter,
        Call::RankIssues,
        Call::IssueComments,
        Call::SearchOpen,
        Call::SearchPalette,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Open,
    Answered,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub call: Call,
    pub target: String,
    pub detail: String,
    pub token: Option<String>,
    pub ending: Ending,
}

pub(crate) type ListedIssues = fn(&mut World, &str, &PageAsk) -> Outcome;

struct Listing<'a> {
    call: Call,
    id: String,
    jql: String,
    fields: &'a [&'a str],
}

#[derive(Debug, Clone)]
struct ScriptedPage {
    keys: Vec<String>,
    is_last: Option<bool>,
    token: Option<String>,
}

struct Hold {
    call: Call,
    target: Option<String>,
    detail: Option<String>,
    page: Option<(FakeGroup, String, u32)>,
    token_page: Option<u32>,
    detail_has: Option<String>,
    gate: watch::Receiver<bool>,
}

impl Hold {
    fn meets(
        &self,
        call: Option<Call>,
        target: &str,
        detail: &str,
        searched: Option<&GroupSearch>,
        token_page: Option<u32>,
    ) -> bool {
        Some(self.call) == call
            && self
                .token_page
                .is_none_or(|wanted| token_page == Some(wanted))
            && self
                .detail_has
                .as_ref()
                .is_none_or(|part| detail.contains(part.as_str()))
            && matches_target(self.target.as_ref(), target)
            && matches_target(self.detail.as_ref(), detail)
            && self.page.as_ref().is_none_or(|(group, project, page)| {
                searched.is_some_and(|searched| {
                    searched.group == *group
                        && searched.project.eq_ignore_ascii_case(project)
                        && searched.page == *page
                })
            })
    }
}

struct Refuse {
    call: Call,
    target: Option<String>,
    status: u16,
}

struct Failure {
    call: Call,
    target: Option<String>,
    detail: Option<String>,
    error: JiraError,
}

struct State {
    world: World,
    log: Vec<Recorded>,
    serials: Vec<u64>,
    next_serial: u64,
    refusals: Vec<Refuse>,
    failures: Vec<Failure>,
    lost: Vec<Call>,
    ignored: Vec<(Call, String)>,
    holds: Vec<Hold>,
    writes: Option<u16>,
    revoked: bool,
    delay: Duration,
    delays: Vec<(Call, Option<String>, Duration)>,
    offered: HashMap<String, Vec<IssueType>>,
    in_flight: usize,
    peak_in_flight: usize,
}

impl State {
    fn record(&mut self, recorded: Recorded) -> u64 {
        self.log.push(recorded);
        self.next_serial += 1;
        self.serials.push(self.next_serial);
        self.next_serial
    }

    fn delay_for(
        &mut self,
        call: Option<Call>,
        target: &str,
        searched: Option<&GroupSearch>,
    ) -> Duration {
        let todo_delay = searched
            .and_then(|searched| self.world.group_delay(searched))
            .map_or(Duration::ZERO, Duration::from_millis);
        self.delay
            .max(todo_delay)
            .max(call.map_or(Duration::ZERO, |c| {
                self.delays
                    .iter()
                    .filter(|(held, wanted, _)| {
                        *held == c && matches_target(wanted.as_ref(), target)
                    })
                    .map(|(_, _, by)| *by)
                    .max()
                    .unwrap_or(Duration::ZERO)
            }))
    }
}

struct Flight {
    state: Arc<Mutex<State>>,
}

struct Logged {
    state: Arc<Mutex<State>>,
    serial: Option<u64>,
    answered: bool,
}

impl Logged {
    fn answered(mut self) {
        self.answered = true;
    }
}

impl Drop for Logged {
    fn drop(&mut self) {
        let Some(serial) = self.serial else {
            return;
        };
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(at) = state.serials.iter().position(|held| *held == serial) else {
            return;
        };
        state.log[at].ending = if self.answered {
            Ending::Answered
        } else {
            Ending::Cancelled
        };
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.in_flight = state.in_flight.saturating_sub(1);
    }
}

#[derive(Debug)]
pub struct Held {
    gate: watch::Sender<bool>,
}

impl Held {
    pub fn release(self) {
        let _ = self.gate.send(true);
    }
}

#[derive(Clone)]
pub struct FakeJira {
    state: Arc<Mutex<State>>,
    scripted: Arc<Mutex<VecDeque<ScriptedPage>>>,
}

impl std::fmt::Debug for FakeJira {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeJira").finish_non_exhaustive()
    }
}

fn matches_target(wanted: Option<&String>, target: &str) -> bool {
    wanted.is_none_or(|w| w == target)
}

#[must_use]
pub fn move_target(keys: &[String]) -> String {
    keys.join(",")
}

fn refusal_for(status: u16) -> Refusal {
    if status == 401 {
        Refusal::empty(401)
    } else {
        Refusal::new(
            status,
            &format!("The fake refused this call with {status}."),
        )
    }
}

impl FakeJira {
    #[must_use]
    pub fn new(world: World) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                world,
                log: Vec::new(),
                serials: Vec::new(),
                next_serial: 0,
                refusals: Vec::new(),
                failures: Vec::new(),
                lost: Vec::new(),
                ignored: Vec::new(),
                holds: Vec::new(),
                writes: None,
                revoked: false,
                delay: Duration::ZERO,
                delays: Vec::new(),
                offered: HashMap::new(),
                in_flight: 0,
                peak_in_flight: 0,
            })),
            scripted: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    #[must_use]
    pub fn mockup_world() -> Self {
        Self::new(World::mockup())
    }

    pub fn offer_types(&self, project: &str, types: Vec<IssueType>) {
        self.lock().offered.insert(project.to_owned(), types);
    }

    pub fn offer_only(&self, project: &str, names: &[&str]) {
        let Ok(answer) = self.with_world(|world| world.creatable_types(project, None, None)) else {
            return;
        };
        let Ok(page) = serde_json::from_value::<Paged<IssueType>>(answer.body) else {
            return;
        };
        let kept = page
            .items
            .into_iter()
            .filter(|kind| names.contains(&kind.name.as_str()))
            .collect();
        self.offer_types(project, kept);
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn with_world<R>(&self, f: impl FnOnce(&mut World) -> R) -> R {
        f(&mut self.lock().world)
    }

    pub fn refuse_next(&self, call: Call, status: u16) {
        self.lock().refusals.push(Refuse {
            call,
            target: None,
            status,
        });
    }

    pub fn refuse_next_on(&self, call: Call, target: &str, status: u16) {
        self.lock().refusals.push(Refuse {
            call,
            target: Some(target.to_owned()),
            status,
        });
    }

    pub fn fail_next(&self, call: Call, error: JiraError) {
        self.lock().failures.push(Failure {
            call,
            target: None,
            detail: None,
            error,
        });
    }

    pub fn fail_next_on(&self, call: Call, target: &str, error: JiraError) {
        self.lock().failures.push(Failure {
            call,
            target: Some(target.to_owned()),
            detail: None,
            error,
        });
    }

    pub fn fail_where(&self, call: Call, detail: &str, error: JiraError) {
        self.lock().failures.push(Failure {
            call,
            target: None,
            detail: Some(detail.to_owned()),
            error,
        });
    }

    pub fn lose_next(&self, call: Call) {
        self.lock().lost.push(call);
    }

    pub fn ignore_next_on(&self, call: Call, target: &str) {
        self.lock().ignored.push((call, target.to_owned()));
    }

    pub fn answer_next_search(&self, keys: &[&str], is_last: Option<bool>, token: Option<&str>) {
        self.scripted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(ScriptedPage {
                keys: keys.iter().map(|key| (*key).to_owned()).collect(),
                is_last,
                token: token.map(str::to_owned),
            });
    }

    pub fn refuse_writes(&self, status: u16) {
        self.lock().writes = Some(status);
    }

    pub fn accept_writes(&self) {
        self.lock().writes = None;
    }

    pub fn revoke(&self) {
        self.lock().revoked = true;
    }

    pub fn restore(&self) {
        self.lock().revoked = false;
    }

    pub fn delay(&self, by: Duration) {
        self.lock().delay = by;
    }

    pub fn keep_dated(&self, key: &str) {
        self.lock().world.keep_dated(key);
    }

    pub fn delay_on(&self, call: Call, target: Option<&str>, by: Duration) {
        self.lock()
            .delays
            .push((call, target.map(str::to_owned), by));
    }

    pub fn transition_screen(&self, name: &str) {
        self.screen(name, ScreenKind::Required);
    }

    pub fn screen(&self, name: &str, kind: ScreenKind) {
        self.lock().world.transition_screen = Some(Screen {
            target: name.to_owned(),
            kind,
        });
    }

    pub fn clear_transition_screen(&self) {
        self.lock().world.transition_screen = None;
    }

    #[must_use]
    pub fn hold(&self, call: Call) -> Held {
        self.add_hold(call, None, None)
    }

    #[must_use]
    pub fn hold_on(&self, call: Call, target: &str) -> Held {
        self.add_hold(call, Some(target.to_owned()), None)
    }

    #[must_use]
    pub fn hold_where(&self, call: Call, detail: &str) -> Held {
        self.add_hold(call, None, Some(detail.to_owned()))
    }

    #[must_use]
    pub fn hold_group_page(&self, group: FakeGroup, project: &str, page: u32) -> Held {
        let (gate, receiver) = watch::channel(false);
        let call = match group {
            FakeGroup::Done => Call::Search,
            FakeGroup::Open => Call::SearchOpen,
            FakeGroup::OpenEpics => Call::SearchEpicRows,
            FakeGroup::DoneEpics => Call::SearchDoneEpics,
            FakeGroup::Children => Call::SearchChildren,
            FakeGroup::Candidates => Call::SearchCandidates,
        };
        self.lock().holds.push(Hold {
            call,
            target: None,
            detail: None,
            page: Some((group, project.to_owned(), page)),
            token_page: None,
            detail_has: None,
            gate: receiver,
        });
        Held { gate }
    }

    fn add_hold(&self, call: Call, target: Option<String>, detail: Option<String>) -> Held {
        let (gate, receiver) = watch::channel(false);
        self.lock().holds.push(Hold {
            call,
            target,
            detail,
            page: None,
            token_page: None,
            detail_has: None,
            gate: receiver,
        });
        Held { gate }
    }

    #[must_use]
    pub fn hold_section_page(&self, section: FakeSection, page: u32) -> Held {
        self.hold_section(section, page, None)
    }

    #[must_use]
    pub fn hold_section_search(&self, section: FakeSection, page: u32, word: &str) -> Held {
        self.hold_section(section, page, Some(format!("\"{word}")))
    }

    fn hold_section(&self, section: FakeSection, page: u32, detail_has: Option<String>) -> Held {
        let (gate, receiver) = watch::channel(false);
        let (call, target) = match section {
            FakeSection::Sprint(id) => (Call::SprintIssues, Some(id.to_string())),
            FakeSection::Backlog(id) => (Call::BoardBacklog, Some(id.to_string())),
            FakeSection::Cards(id) => (Call::BoardIssues, Some(id.to_string())),
        };
        self.lock().holds.push(Hold {
            call,
            target,
            detail: None,
            page: None,
            token_page: Some(page),
            detail_has,
            gate: receiver,
        });
        Held { gate }
    }

    #[must_use]
    pub fn hold_fallback_page(&self, page: u32) -> Held {
        let (gate, receiver) = watch::channel(false);
        self.lock().holds.push(Hold {
            call: Call::Search,
            target: None,
            detail: None,
            page: None,
            token_page: Some(page),
            detail_has: Some("ORDER BY Rank ASC".to_owned()),
            gate: receiver,
        });
        Held { gate }
    }

    pub fn list_fault(&self, fault: ListFault) {
        self.lock().world.add_list_fault(fault);
    }

    pub fn clear_list_faults(&self) {
        self.lock().world.clear_list_faults();
    }

    #[must_use]
    pub fn peak_in_flight(&self) -> usize {
        self.lock().peak_in_flight
    }

    #[must_use]
    pub fn requests(&self) -> Vec<Recorded> {
        self.lock().log.clone()
    }

    pub fn clear_requests(&self) {
        let mut state = self.lock();
        state.log.clear();
        state.serials.clear();
    }

    fn enter(&self) -> Flight {
        let mut state = self.lock();
        state.in_flight += 1;
        state.peak_in_flight = state.peak_in_flight.max(state.in_flight);
        Flight {
            state: Arc::clone(&self.state),
        }
    }

    async fn admit(
        &self,
        call: Option<Call>,
        target: &str,
        detail: &str,
        token: Option<&str>,
        write: bool,
        failures: bool,
    ) -> (Admission, Logged) {
        let (gates, delay, admission, serial) = {
            let mut state = self.lock();
            let serial = call.map(|call| {
                state.record(Recorded {
                    call,
                    target: target.to_owned(),
                    detail: detail.to_owned(),
                    token: token.map(str::to_owned),
                    ending: Ending::Open,
                })
            });
            let failure = call
                .filter(|_| failures)
                .and_then(|c| {
                    state.failures.iter().position(|failure| {
                        failure.call == c
                            && matches_target(failure.target.as_ref(), target)
                            && matches_target(failure.detail.as_ref(), detail)
                    })
                })
                .map(|at| state.failures.remove(at).error);
            let lost = call
                .and_then(|c| state.lost.iter().position(|held| *held == c))
                .map(|at| state.lost.remove(at))
                .is_some();
            let ignored = call
                .filter(|_| failures)
                .and_then(|c| {
                    state
                        .ignored
                        .iter()
                        .position(|(held, wanted)| *held == c && wanted == target)
                })
                .map(|at| state.ignored.remove(at))
                .is_some();
            let planned = if state.revoked {
                Some(401)
            } else if let Some(at) = call.and_then(|c| {
                state
                    .refusals
                    .iter()
                    .position(|r| r.call == c && matches_target(r.target.as_ref(), target))
            }) {
                Some(state.refusals.remove(at).status)
            } else if write {
                state.writes
            } else {
                None
            };
            let admission = match (failure, planned) {
                (Some(error), _) => Admission::Fail(error),
                (None, Some(status)) => Admission::Refuse(status),
                (None, None) if lost => Admission::Lose,
                (None, None) if ignored => Admission::Ignore,
                (None, None) => Admission::Go,
            };
            state.holds.retain(|h| !*h.gate.borrow());
            let page = state.world.page_of(token);
            let searched = call
                .filter(|c| {
                    matches!(
                        c,
                        Call::Search
                            | Call::SearchOpen
                            | Call::SearchEpicRows
                            | Call::SearchDoneEpics
                            | Call::SearchChildren
                            | Call::SearchCandidates
                    )
                })
                .and_then(|_| state.world.group_search(detail, token));
            let gates: Vec<watch::Receiver<bool>> = state
                .holds
                .iter()
                .filter(|h| h.meets(call, target, detail, searched.as_ref(), page))
                .map(|h| h.gate.clone())
                .collect();
            let delay = state.delay_for(call, target, searched.as_ref());
            (gates, delay, admission, serial)
        };
        let logged = Logged {
            state: Arc::clone(&self.state),
            serial,
            answered: false,
        };
        for mut gate in gates {
            if gate.wait_for(|open| *open).await.is_err() {
                std::future::pending::<()>().await;
            }
        }
        if delay > NEVER {
            std::future::pending::<()>().await;
        } else if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        (admission, logged)
    }

    pub async fn run<F>(
        &self,
        call: Option<Call>,
        target: &str,
        detail: &str,
        write: bool,
        op: F,
    ) -> Outcome
    where
        F: FnOnce(&mut World) -> Outcome,
    {
        self.run_with_token(call, target, detail, None, write, op)
            .await
    }

    pub async fn run_with_token<F>(
        &self,
        call: Option<Call>,
        target: &str,
        detail: &str,
        token: Option<&str>,
        write: bool,
        op: F,
    ) -> Outcome
    where
        F: FnOnce(&mut World) -> Outcome,
    {
        let _flight = self.enter();
        let (admission, logged) = self.admit(call, target, detail, token, write, false).await;
        logged.answered();
        match admission {
            Admission::Refuse(status) => Err(refusal_for(status)),
            Admission::Lose => {
                drop(op(&mut self.lock().world));
                std::future::pending().await
            }
            Admission::Fail(_) | Admission::Go | Admission::Ignore => op(&mut self.lock().world),
        }
    }

    async fn typed<T: DeserializeOwned>(
        &self,
        call: Call,
        target: &str,
        detail: &str,
        op: impl FnOnce(&mut World) -> Outcome,
    ) -> Result<T, JiraError> {
        self.typed_with_token(call, target, detail, None, op).await
    }

    async fn token_listed(
        &self,
        listing: Listing<'_>,
        next_page_token: Option<&str>,
        list: ListedIssues,
    ) -> Result<SearchPage, JiraError> {
        let fields: Vec<String> = listing.fields.iter().map(|f| (*f).to_owned()).collect();
        self.typed_with_token(
            listing.call,
            &listing.id,
            &listing.jql,
            next_page_token,
            |w| {
                let ask = PageAsk {
                    text: Some(&listing.jql),
                    max_results: Some(PAGE_SIZE),
                    fields: &fields,
                    token: next_page_token,
                };
                list(w, &listing.id, &ask)
            },
        )
        .await
    }

    async fn typed_with_token<T: DeserializeOwned>(
        &self,
        call: Call,
        target: &str,
        detail: &str,
        token: Option<&str>,
        op: impl FnOnce(&mut World) -> Outcome,
    ) -> Result<T, JiraError> {
        let answer = self
            .answered(call, target, detail, token, false, op)
            .await?;
        serde_json::from_value(answer.body).map_err(|e| JiraError::Decode(e.to_string()))
    }

    async fn answered(
        &self,
        call: Call,
        target: &str,
        detail: &str,
        token: Option<&str>,
        write: bool,
        op: impl FnOnce(&mut World) -> Outcome,
    ) -> Result<Answer, JiraError> {
        let _flight = self.enter();
        let (admission, logged) = self
            .admit(Some(call), target, detail, token, write, true)
            .await;
        logged.answered();
        match admission {
            Admission::Fail(error) => return Err(error),
            Admission::Refuse(status) => Err(refusal_for(status)),
            Admission::Go => op(&mut self.lock().world),
            Admission::Ignore => Ok(Answer {
                status: 204,
                body: serde_json::Value::Null,
            }),
            Admission::Lose => {
                drop(op(&mut self.lock().world));
                return Err(JiraError::Unreachable);
            }
        }
        .map_err(|refusal| into_error(&refusal))
    }
}

enum Admission {
    Go,
    Lose,
    Ignore,
    Refuse(u16),
    Fail(JiraError),
}

fn into_error(refusal: &Refusal) -> JiraError {
    if refusal.status == 429 {
        return JiraError::rate_limited(refusal.retry_after);
    }
    JiraError::Status {
        code: refusal.status,
        messages: refusal.messages(),
        fields: refusal
            .fields()
            .into_iter()
            .map(|(id, text)| FieldError { id, text })
            .collect(),
    }
}

#[async_trait]
impl JiraApi for FakeJira {
    async fn myself(&self) -> Result<Myself, JiraError> {
        self.typed(Call::Myself, "", "", World::myself).await
    }

    async fn projects_page(&self, start_at: u32) -> Result<ProjectPage, JiraError> {
        self.typed(Call::Projects, "", &format!("startAt={start_at}"), |w| {
            w.search_projects(Some(start_at), Some(PAGE_SIZE), Some("name"))
        })
        .await
    }

    async fn creatable_types(&self, project_key: &str) -> Result<Vec<IssueType>, JiraError> {
        let page: Paged<IssueType> = self
            .typed(Call::CreatableTypes, project_key, "", |w| {
                w.creatable_types(project_key, None, None)
            })
            .await?;
        let offered = self.lock().offered.get(project_key).cloned();
        Ok(offered.unwrap_or(page.items))
    }

    async fn project_issue_types(&self, project_id: &str) -> Result<Vec<IssueType>, JiraError> {
        self.typed(Call::ListProjectIssueTypes, project_id, "", |w| {
            w.project_issue_types(Some(project_id))
        })
        .await
    }

    async fn project_statuses(&self, project_key: &str) -> Result<Vec<TypeStatuses>, JiraError> {
        self.typed(Call::ProjectStatuses, project_key, "", |w| {
            w.project_statuses(project_key)
        })
        .await
    }

    async fn create_fields(
        &self,
        project_key: &str,
        type_id: &str,
    ) -> Result<Vec<CreateField>, JiraError> {
        let page: Paged<CreateField> = self
            .typed(Call::CreateFields, project_key, type_id, |w| {
                w.create_fields(project_key, type_id, None, None)
            })
            .await?;
        Ok(page.items)
    }

    async fn project_boards(
        &self,
        project_key: &str,
        start_at: u32,
    ) -> Result<BoardsPage, JiraError> {
        self.typed(
            Call::Boards,
            project_key,
            &format!("startAt={start_at}"),
            |w| w.boards(Some(project_key), Some(start_at), None),
        )
        .await
    }

    async fn board_configuration(&self, board_id: u64) -> Result<BoardConfiguration, JiraError> {
        let id = board_id.to_string();
        self.typed(Call::BoardConfiguration, &id, "", |w| {
            w.board_configuration(&id)
        })
        .await
    }

    async fn board_issues_page(
        &self,
        query: &BoardIssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let (call, id, list): (Call, u64, ListedIssues) = match &query.list {
            CardList::Board { board_id, .. } => (Call::BoardIssues, *board_id, World::board_issues),
            CardList::Sprint { sprint_id, .. } => {
                (Call::SprintIssues, *sprint_id, World::sprint_issues)
            }
        };
        let listing = Listing {
            call,
            id: id.to_string(),
            jql: query.jql(),
            fields: &ROW_FIELDS,
        };
        self.token_listed(listing, next_page_token, list).await
    }

    async fn assignable_people(
        &self,
        scope: AssignableIn<'_>,
        query: Option<&str>,
        start_at: u32,
    ) -> Result<Vec<Person>, JiraError> {
        let (project, issue, target) = match scope {
            AssignableIn::Project(key) => (Some(key), None, key),
            AssignableIn::Issue(key) => (None, Some(key), key),
        };
        let text = query.unwrap_or_default();
        let detail = match (start_at, text.is_empty()) {
            (0, _) => text.to_owned(),
            (_, true) => format!("startAt={start_at}"),
            (_, false) => format!("{text} startAt={start_at}"),
        };
        self.typed(Call::AssignablePeople, target, &detail, |w| {
            w.assignable_for(project, issue, query, Some(start_at), None)
        })
        .await
    }

    async fn find_people(&self, query: &str) -> Result<Vec<Person>, JiraError> {
        self.typed(Call::People, "", query, |w| w.find_people(Some(query)))
            .await
    }

    async fn labels_page(&self, start_at: u32) -> Result<LabelPage, JiraError> {
        self.typed(Call::Labels, "", &format!("startAt={start_at}"), |w| {
            w.labels(Some(start_at), Some(LABEL_PAGE_SIZE))
        })
        .await
    }

    async fn priorities_page(&self, start_at: u32) -> Result<PriorityPage, JiraError> {
        self.typed(Call::Priorities, "", &format!("startAt={start_at}"), |w| {
            w.priorities(Some(start_at), Some(PRIORITY_PAGE_SIZE))
        })
        .await
    }

    async fn board_sprints(
        &self,
        board_id: u64,
        states: SprintStates,
        start_at: u32,
    ) -> Result<SprintPage, JiraError> {
        let id = board_id.to_string();
        let states = states.query();
        let detail = format!("state={states}&startAt={start_at}");
        self.typed(Call::Sprints, &id, &detail, |w| {
            w.board_sprints(&id, Some(states), Some(start_at), None)
        })
        .await
    }

    async fn section_page(
        &self,
        query: &SectionQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let (call, id, list): (Call, u64, ListedIssues) = match query.list {
            SectionList::Sprint(sprint_id) => (Call::SprintIssues, sprint_id, World::sprint_issues),
            SectionList::Backlog(board_id) | SectionList::Kanban(board_id) => {
                (Call::BoardBacklog, board_id, World::board_backlog)
            }
        };
        let listing = Listing {
            call,
            id: id.to_string(),
            jql: query.jql().unwrap_or_default(),
            fields: query.fields(),
        };
        self.token_listed(listing, next_page_token, list).await
    }

    async fn filter_jql(&self, filter_id: &str) -> Result<String, JiraError> {
        let filter: SavedFilter = self
            .typed(Call::Filter, filter_id, filter_id, |w| {
                w.read_filter(filter_id)
            })
            .await?;
        Ok(filter.jql)
    }

    async fn backlog_search_page(
        &self,
        query: &BacklogSearch,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let jql = &query.jql;
        let fields: Vec<String> = query.fields().iter().map(|f| (*f).to_owned()).collect();
        let project = http::project_of(jql);
        self.typed_with_token(Call::Search, &project, jql, next_page_token, |w| {
            w.search(jql, Some(PAGE_SIZE), &fields, next_page_token)
        })
        .await
    }

    async fn move_to_sprint(&self, sprint_id: u64, keys: &[String]) -> Result<(), JiraError> {
        let id = sprint_id.to_string();
        let payload = json!({ "issues": keys });
        self.answered(
            Call::MoveToSprint,
            &move_target(keys),
            &format!("{id} {payload}"),
            None,
            true,
            |w| w.move_to_sprint(&id, &payload),
        )
        .await?;
        Ok(())
    }

    async fn move_to_backlog(&self, keys: &[String]) -> Result<(), JiraError> {
        let payload = json!({ "issues": keys });
        self.answered(
            Call::MoveToBacklog,
            &move_target(keys),
            &payload.to_string(),
            None,
            true,
            |w| w.move_to_backlog(&payload),
        )
        .await?;
        Ok(())
    }

    async fn create_issue(&self, issue: &NewIssue) -> Result<Created, JiraError> {
        let payload = issue.body();
        let (key, summary) = (&issue.project_key, &issue.summary);
        let answer = self
            .answered(Call::CreateIssue, key, summary, None, true, |w| {
                w.create_issue(&payload)
            })
            .await?;
        serde_json::from_value(answer.body).map_err(|error| JiraError::Decode(error.to_string()))
    }

    async fn search_page(
        &self,
        query: &IssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let jql = query.jql();
        let fields: Vec<String> = query.fields().iter().map(|f| (*f).to_owned()).collect();
        let scripted = Arc::clone(&self.scripted);
        let unscripted = !matches!(query.scope, Scope::Open | Scope::DoneRecent);
        let call = match query.scope {
            Scope::Epics => Call::SearchEpics,
            Scope::OpenEpics => Call::SearchOpenEpics,
            Scope::Open | Scope::DoneRecent => Call::Search,
            Scope::OpenEpicRows => Call::SearchEpicRows,
            Scope::DoneEpics | Scope::DoneEpicRows => Call::SearchDoneEpics,
            Scope::Progress => Call::SearchProgress,
            Scope::Children => Call::SearchChildren,
            Scope::Candidates => Call::SearchCandidates,
        };
        self.typed_with_token(call, &query.project_key, &jql, next_page_token, |w| {
            let next = if unscripted {
                None
            } else {
                scripted
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .pop_front()
            };
            match next {
                Some(page) => w.scripted_search_page(&page.keys, page.is_last, page.token, &fields),
                None => w.search(&jql, Some(PAGE_SIZE), &fields, next_page_token),
            }
        })
        .await
    }

    async fn search_jql(
        &self,
        jql: &str,
        fields: &[&str],
        max_results: u32,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let fields: Vec<String> = fields.iter().map(|f| (*f).to_owned()).collect();
        let call = http::search_call(jql, &fields);
        let target = http::project_of(jql);
        self.typed_with_token(call, &target, jql, next_page_token, |w| {
            w.search(jql, Some(max_results), &fields, next_page_token)
        })
        .await
    }

    async fn read_issue(&self, key: &str) -> Result<IssueDetail, JiraError> {
        self.typed(Call::ReadIssue, key, "", |w| {
            w.read_issue(key, Some("*all"), Some("names,schema,editmeta"))
        })
        .await
    }

    async fn comments_page(&self, key: &str, start_at: u32) -> Result<CommentPage, JiraError> {
        self.typed(
            Call::IssueComments,
            key,
            &format!("startAt={start_at}"),
            |w| w.issue_comments(key, Some(start_at), Some(PAGE_SIZE), Some("created")),
        )
        .await
    }

    async fn read_status(&self, key: &str) -> Result<IssueStatus, JiraError> {
        self.typed(Call::ReadStatus, key, "", |w| {
            w.read_issue(key, Some("status,updated"), None)
        })
        .await
    }

    async fn read_row(&self, key: &str, fields: &[&str]) -> Result<IssueRow, JiraError> {
        let fields = fields.join(",");
        self.typed(Call::ReadRow, key, &fields, |w| {
            w.read_issue(key, Some(&fields), None)
        })
        .await
    }

    async fn transitions(&self, key: &str) -> Result<Vec<Transition>, JiraError> {
        let list: Transitions = self
            .typed(Call::Transitions, key, "", |w| w.transitions(key))
            .await?;
        Ok(list.transitions)
    }

    async fn run_transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError> {
        self.answered(Call::RunTransition, key, transition_id, None, true, |w| {
            w.run_transition(key, transition_id)
        })
        .await
        .map(|_| ())
    }

    async fn edit_issue(&self, key: &str, edit: &IssueEdit) -> Result<(), JiraError> {
        let payload = edit.body();
        let detail = payload.to_string();
        self.answered(Call::EditIssue, key, &detail, None, true, |w| {
            w.edit_issue(key, &payload)
        })
        .await
        .map(|_| ())
    }

    async fn read_summary(&self, key: &str) -> Result<IssueSummary, JiraError> {
        self.typed(Call::ReadSummary, key, "", |w| {
            w.read_issue(key, Some("summary,updated"), None)
        })
        .await
    }

    async fn read_content(&self, key: &str, fields: &[&str]) -> Result<IssueContent, JiraError> {
        let fields = fields.join(",");
        self.typed(Call::ReadContent, key, &fields, |w| {
            w.read_issue(key, Some(&format!("{fields},updated")), None)
        })
        .await
    }
}
