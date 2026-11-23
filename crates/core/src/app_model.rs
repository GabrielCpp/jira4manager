use std::time::Duration;

use adf::to_view;
use jira_api::{
    Credentials, IssueDetail, IssueRow, IssueStatus, JiraError, LoopbackHttp, Myself,
    OpenIssuesQuery, Project, Site, SiteError, Token, Transition,
};

use crate::check::CheckFailure;
use crate::config::DebugSession;
use crate::copy;
use crate::ports::{Config, ConfigError, KeychainError, SaveFailure, View};
use crate::snapshot::{
    HeaderView, Intent, IssuesState as IssuesShown, IssuesView, MainView, MessageKind, PaneBody,
    PaneView, PickerOption, PickerView, ProjectEntry, ProjectsView, RowView, Screen, SignInView,
    Snapshot,
};
use crate::state::detail::{Pane, ReadState};
use crate::state::issues::{Appended, IssueCache, IssueList, IssuesLoad, IssuesState, Paging};
use crate::state::messages::Messages;
use crate::state::picker::{PickerState, options};
use crate::state::projects::ProjectsState;
use crate::state::session::{Form, Mark, Session};
use crate::state::status_change::{Change, Changes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Interactive,
    Relaunch,
    Debug,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteReason {
    SignOut,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextPage {
    pub query: OpenIssuesQuery,
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuesPage {
    pub rows: Vec<IssueRow>,
    pub next: Option<NextPage>,
}

pub enum Msg {
    Boot,
    Intent(Intent),
    ConfigLoaded(Result<Option<Config>, ConfigError>),
    TokenRead(Result<Option<Token>, KeychainError>),
    AccountChecked {
        origin: Origin,
        result: Result<Myself, JiraError>,
    },
    SignInSaved(Result<(), SaveFailure>),
    TokenDeleted {
        epoch: u64,
        reason: DeleteReason,
        result: Result<(), KeychainError>,
    },
    ProjectsLoaded {
        epoch: u64,
        result: Result<Vec<Project>, JiraError>,
    },
    IssuesLoaded {
        epoch: u64,
        project: String,
        generation: u64,
        result: Result<IssuesPage, JiraError>,
    },
    IssueRead {
        epoch: u64,
        generation: u64,
        result: Result<IssueDetail, JiraError>,
    },
    TransitionsLoaded {
        epoch: u64,
        generation: u64,
        result: Result<Vec<Transition>, JiraError>,
    },
    TransitionRan {
        epoch: u64,
        key: String,
        result: Result<(), JiraError>,
    },
    StatusRead {
        epoch: u64,
        key: String,
        result: Result<IssueStatus, JiraError>,
    },
    Timer {
        generation: u64,
    },
}

impl Msg {
    fn rejected_epoch(&self) -> Option<u64> {
        match self {
            Self::ProjectsLoaded {
                epoch,
                result: Err(error),
            }
            | Self::IssuesLoaded {
                epoch,
                result: Err(error),
                ..
            }
            | Self::IssueRead {
                epoch,
                result: Err(error),
                ..
            }
            | Self::TransitionsLoaded {
                epoch,
                result: Err(error),
                ..
            }
            | Self::TransitionRan {
                epoch,
                result: Err(error),
                ..
            }
            | Self::StatusRead {
                epoch,
                result: Err(error),
                ..
            } if error.status_code() == Some(401) => Some(*epoch),
            Self::Boot
            | Self::Intent(_)
            | Self::ConfigLoaded(_)
            | Self::TokenRead(_)
            | Self::AccountChecked { .. }
            | Self::SignInSaved(_)
            | Self::TokenDeleted { .. }
            | Self::ProjectsLoaded { .. }
            | Self::IssuesLoaded { .. }
            | Self::IssueRead { .. }
            | Self::TransitionsLoaded { .. }
            | Self::TransitionRan { .. }
            | Self::StatusRead { .. }
            | Self::Timer { .. } => None,
        }
    }
}

pub enum Cmd {
    LoadConfig,
    ReadToken,
    CheckAccount {
        credentials: Credentials,
        origin: Origin,
    },
    SaveSignIn {
        credentials: Credentials,
    },
    SaveConfig(Config),
    DeleteToken {
        epoch: u64,
        reason: DeleteReason,
        issued_for: Token,
    },
    LoadProjects {
        epoch: u64,
    },
    LoadIssues {
        epoch: u64,
        project: String,
        generation: u64,
    },
    LoadMoreIssues {
        epoch: u64,
        project: String,
        generation: u64,
        next: NextPage,
    },
    StopIssues,
    EndSession,
    ReadIssue {
        epoch: u64,
        key: String,
        generation: u64,
    },
    LoadTransitions {
        epoch: u64,
        key: String,
        generation: u64,
    },
    RunTransition {
        epoch: u64,
        key: String,
        transition_id: String,
    },
    ReadStatus {
        epoch: u64,
        key: String,
    },
    StartTimer {
        generation: u64,
        duration: Duration,
    },
    OpenUrl(String),
}

impl Cmd {
    #[must_use]
    pub fn uses_jira(&self) -> bool {
        match self {
            Self::CheckAccount { .. }
            | Self::LoadProjects { .. }
            | Self::LoadIssues { .. }
            | Self::LoadMoreIssues { .. }
            | Self::ReadIssue { .. }
            | Self::LoadTransitions { .. }
            | Self::RunTransition { .. }
            | Self::ReadStatus { .. } => true,
            Self::LoadConfig
            | Self::ReadToken
            | Self::SaveSignIn { .. }
            | Self::SaveConfig(_)
            | Self::DeleteToken { .. }
            | Self::StopIssues
            | Self::EndSession
            | Self::StartTimer { .. }
            | Self::OpenUrl(_) => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Checking,
    SignIn,
    Main,
}

struct Pending {
    credentials: Credentials,
    display_name: Option<String>,
}

pub struct AppModel {
    loopback: LoopbackHttp,
    debug: Option<DebugSession>,
    epoch: u64,
    generation: u64,
    place: Place,
    form: Form,
    saved: Option<Config>,
    pending: Option<Pending>,
    restore_project: Option<String>,
    session: Option<Session>,
    signing_out: bool,
    projects: ProjectsState,
    current: Option<String>,
    issues: Option<IssuesLoad>,
    cache: IssueCache,
    pane: Option<Pane>,
    changes: Changes,
    messages: Messages,
}

impl AppModel {
    #[must_use]
    pub fn new(debug: Option<DebugSession>) -> Self {
        let loopback = if cfg!(debug_assertions) {
            LoopbackHttp::Allowed
        } else {
            LoopbackHttp::Refused
        };
        Self {
            loopback,
            debug,
            epoch: 0,
            generation: 0,
            place: Place::Checking,
            form: Form::default(),
            saved: None,
            pending: None,
            restore_project: None,
            session: None,
            signing_out: false,
            projects: ProjectsState::Loading,
            current: None,
            issues: None,
            cache: IssueCache::default(),
            pane: None,
            changes: Changes::default(),
            messages: Messages::default(),
        }
    }

    pub fn update(&mut self, msg: Msg) -> Vec<Cmd> {
        let was_main = self.place == Place::Main;
        let mut cmds = self.apply(msg);
        if was_main && self.place != Place::Main {
            cmds.push(Cmd::StopIssues);
        }
        cmds
    }

    fn apply(&mut self, msg: Msg) -> Vec<Cmd> {
        if let Some(epoch) = msg.rejected_epoch() {
            if !self.in_main(epoch) {
                return Vec::new();
            }
            let token = self
                .session
                .as_ref()
                .filter(|session| session.persist)
                .map(|session| session.token.clone());
            return self.revoke(token);
        }
        match msg {
            Msg::Boot => self.boot(),
            Msg::Intent(intent) => self.intent(intent),
            Msg::ConfigLoaded(result) => self.config_loaded(result),
            Msg::TokenRead(result) => self.token_read(result),
            Msg::AccountChecked { origin, result } => self.account_checked(origin, result),
            Msg::SignInSaved(result) => self.sign_in_saved(result),
            Msg::TokenDeleted {
                epoch,
                reason,
                result,
            } => self.token_deleted(epoch, reason, result),
            Msg::Timer { generation } => {
                self.messages.expire(generation);
                Vec::new()
            }
            Msg::ProjectsLoaded { epoch, result } => self.projects_loaded(epoch, result),
            Msg::IssuesLoaded {
                epoch,
                project,
                generation,
                result,
            } => self.issues_loaded(epoch, &project, generation, result),
            Msg::IssueRead {
                epoch,
                generation,
                result,
            } => self.issue_read(epoch, generation, result),
            Msg::TransitionsLoaded {
                epoch,
                generation,
                result,
            } => self.transitions_loaded(epoch, generation, result),
            Msg::TransitionRan { epoch, key, result } => self.transition_ran(epoch, key, result),
            Msg::StatusRead { epoch, key, result } => self.status_read(epoch, &key, result),
        }
    }

    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    fn in_main(&self, epoch: u64) -> bool {
        self.place == Place::Main && epoch == self.epoch
    }

    fn open_pane(&mut self) -> Option<(u64, &mut Pane)> {
        let epoch = self.epoch;
        self.pane.as_mut().map(|pane| (epoch, pane))
    }

    fn live_pane(&mut self, epoch: u64, generation: u64) -> Option<&mut Pane> {
        if !self.in_main(epoch) {
            return None;
        }
        self.pane
            .as_mut()
            .filter(|pane| pane.generation == generation)
    }

    fn toast(&mut self, text: impl Into<String>, kind: MessageKind) -> Vec<Cmd> {
        let (generation, duration) = self.messages.show(text, kind);
        vec![Cmd::StartTimer {
            generation,
            duration,
        }]
    }

    fn boot(&mut self) -> Vec<Cmd> {
        let Some(debug) = self.debug.clone() else {
            return vec![Cmd::LoadConfig];
        };
        self.form.email.clone_from(&debug.email);
        match Site::parse(&debug.site, self.loopback) {
            Ok(site) => {
                self.form.site = site.field_form();
                vec![Cmd::CheckAccount {
                    credentials: Credentials::new(site, debug.email, debug.token),
                    origin: Origin::Debug,
                }]
            }
            Err(error) => {
                self.form.site = match error {
                    SiteError::Credentials => String::new(),
                    SiteError::Invalid => debug.site.trim().to_string(),
                };
                self.open_sign_in(None, Mark::None);
                self.refuse_site(error, &debug.site);
                Vec::new()
            }
        }
    }

    fn revoke(&mut self, rejected: Option<Token>) -> Vec<Cmd> {
        if let Some(session) = self.session.clone() {
            self.form.site = session.site.field_form();
            self.form.email = session.email;
        }
        let removing = self.signing_out;
        self.open_sign_in(Some(copy::TOKEN_STOPPED.to_string()), Mark::Token);
        self.form.revision += 1;
        self.form.token_reset += 1;
        let mut cmds = vec![Cmd::EndSession];
        if let (Some(issued_for), false) = (rejected, removing) {
            cmds.push(Cmd::DeleteToken {
                epoch: self.epoch,
                reason: DeleteReason::Stale,
                issued_for,
            });
        }
        cmds
    }

    fn open_sign_in(&mut self, error: Option<String>, mark: Mark) {
        self.epoch += 1;
        self.place = Place::SignIn;
        self.session = None;
        self.signing_out = false;
        self.projects = ProjectsState::Loading;
        self.current = None;
        self.issues = None;
        self.cache.clear();
        self.pane = None;
        self.pending = None;
        self.restore_project = None;
        self.changes.clear();
        self.messages.clear();
        self.form.error = error;
        self.form.mark = mark;
        self.form.checking = false;
    }

    fn refuse_site(&mut self, error: SiteError, typed: &str) {
        self.form.error = Some(match error {
            SiteError::Credentials => copy::NO_SITE_AT_THAT_ADDRESS.to_string(),
            SiteError::Invalid => copy::no_site_at(typed.trim()),
        });
        self.form.mark = Mark::Site;
        self.form.checking = false;
    }

    fn show_failure(&mut self, failure: CheckFailure, site: &Site) {
        self.pending = None;
        self.form.checking = false;
        match failure {
            CheckFailure::Rejected => {
                self.form.error = Some(copy::REJECTED.to_string());
                self.form.mark = Mark::Token;
                self.form.token_reset += 1;
            }
            CheckFailure::UnknownSite => {
                self.form.error = Some(copy::no_site_at(&site.authority()));
                self.form.mark = Mark::Site;
            }
            CheckFailure::Unreachable => {
                self.form.error = Some(copy::CANNOT_REACH_SITE.to_string());
                self.form.mark = Mark::None;
            }
            CheckFailure::Unverified(code) => {
                self.form.error = Some(copy::unverified(code));
                self.form.mark = Mark::None;
            }
        }
    }

    fn enter_main(&mut self, site: Site, email: String, persist: bool, token: Token) {
        self.place = Place::Main;
        self.signing_out = false;
        self.session = Some(Session {
            site,
            email,
            persist,
            token,
        });
        self.projects = ProjectsState::Loading;
        self.current = None;
        self.issues = None;
        self.cache.clear();
        self.pane = None;
        self.changes.clear();
        self.form.error = None;
        self.form.mark = Mark::None;
        self.form.checking = false;
    }

    fn config_loaded(&mut self, result: Result<Option<Config>, ConfigError>) -> Vec<Cmd> {
        match result {
            Ok(Some(config)) => {
                self.form.site = Site::parse(&config.site, self.loopback)
                    .map_or_else(|_| config.site.clone(), |site| site.field_form());
                self.form.email.clone_from(&config.email);
                self.saved = Some(config);
                vec![Cmd::ReadToken]
            }
            Ok(None) => {
                self.open_sign_in(None, Mark::None);
                Vec::new()
            }
            Err(_) => {
                self.open_sign_in(Some(copy::SETTINGS_UNREADABLE.to_string()), Mark::None);
                Vec::new()
            }
        }
    }

    fn token_read(&mut self, result: Result<Option<Token>, KeychainError>) -> Vec<Cmd> {
        let Some(config) = self.saved.clone() else {
            return Vec::new();
        };
        match result {
            Err(_) => {
                self.open_sign_in(Some(copy::CANNOT_READ.to_string()), Mark::None);
                Vec::new()
            }
            Ok(None) => {
                self.open_sign_in(None, Mark::None);
                Vec::new()
            }
            Ok(Some(token)) => match Site::parse(&config.site, self.loopback) {
                Ok(site) => {
                    self.restore_project.clone_from(&config.last_project);
                    let credentials = Credentials::new(site, config.email, token);
                    self.pending = Some(Pending {
                        credentials: credentials.clone(),
                        display_name: None,
                    });
                    vec![Cmd::CheckAccount {
                        credentials,
                        origin: Origin::Relaunch,
                    }]
                }
                Err(error) => {
                    self.open_sign_in(None, Mark::None);
                    self.refuse_site(error, &config.site);
                    Vec::new()
                }
            },
        }
    }

    fn account_checked(&mut self, origin: Origin, result: Result<Myself, JiraError>) -> Vec<Cmd> {
        match origin {
            Origin::Interactive => self.interactive_checked(result),
            Origin::Relaunch => self.relaunch_checked(result),
            Origin::Debug => self.debug_checked(result),
        }
    }

    fn interactive_checked(&mut self, result: Result<Myself, JiraError>) -> Vec<Cmd> {
        if self.place != Place::SignIn || !self.form.checking {
            return Vec::new();
        }
        match result {
            Ok(me) => {
                let Some(pending) = self.pending.as_mut() else {
                    return Vec::new();
                };
                pending.display_name = Some(me.display_name);
                vec![Cmd::SaveSignIn {
                    credentials: pending.credentials.clone(),
                }]
            }
            Err(error) => {
                if let Some(site) = self.pending.as_ref().map(|p| p.credentials.site.clone()) {
                    self.show_failure(CheckFailure::of(&error), &site);
                }
                Vec::new()
            }
        }
    }

    fn relaunch_checked(&mut self, result: Result<Myself, JiraError>) -> Vec<Cmd> {
        let Some(config) = self.saved.clone() else {
            return Vec::new();
        };
        let credentials = self.pending.take().map(|pending| pending.credentials);
        match result {
            Ok(_) => {
                let (Ok(site), Some(credentials)) =
                    (Site::parse(&config.site, self.loopback), credentials)
                else {
                    return Vec::new();
                };
                self.enter_main(site, config.email, true, credentials.token);
                vec![Cmd::LoadProjects { epoch: self.epoch }]
            }
            Err(error) => {
                let failure = CheckFailure::of(&error);
                if failure == CheckFailure::Rejected {
                    return self.revoke(credentials.map(|credentials| credentials.token));
                }
                self.open_sign_in(None, Mark::None);
                self.form.token_reset += 1;
                match Site::parse(&config.site, self.loopback) {
                    Ok(site) => self.show_failure(failure, &site),
                    Err(site_error) => self.refuse_site(site_error, &config.site),
                }
                Vec::new()
            }
        }
    }

    fn debug_checked(&mut self, result: Result<Myself, JiraError>) -> Vec<Cmd> {
        let Some(debug) = self.debug.clone() else {
            return Vec::new();
        };
        let site = match Site::parse(&debug.site, self.loopback) {
            Ok(site) => site,
            Err(error) => {
                self.open_sign_in(None, Mark::None);
                self.refuse_site(error, &debug.site);
                return Vec::new();
            }
        };
        match result {
            Ok(_) => {
                self.enter_main(site, debug.email, false, debug.token);
                vec![Cmd::LoadProjects { epoch: self.epoch }]
            }
            Err(error) => {
                self.open_sign_in(None, Mark::None);
                self.show_failure(CheckFailure::of(&error), &site);
                Vec::new()
            }
        }
    }

    fn sign_in_saved(&mut self, result: Result<(), SaveFailure>) -> Vec<Cmd> {
        if self.place != Place::SignIn || !self.form.checking {
            return Vec::new();
        }
        let Some(pending) = self.pending.take() else {
            return Vec::new();
        };
        if let Err(failure) = result {
            self.form.checking = false;
            self.form.error = Some(
                match failure {
                    SaveFailure::Settings => copy::CANNOT_SAVE_SETTINGS,
                    SaveFailure::Keychain(_) => copy::CANNOT_STORE,
                }
                .to_string(),
            );
            return Vec::new();
        }
        let credentials = pending.credentials;
        let name = pending.display_name.unwrap_or_default();
        let host = credentials.site.host().to_string();
        self.enter_main(
            credentials.site.clone(),
            credentials.email.clone(),
            true,
            credentials.token.clone(),
        );
        let mut cmds = vec![Cmd::LoadProjects { epoch: self.epoch }];
        cmds.extend(self.toast(copy::signed_in(&host, &name), MessageKind::Confirmation));
        cmds
    }

    fn token_deleted(
        &mut self,
        epoch: u64,
        reason: DeleteReason,
        result: Result<(), KeychainError>,
    ) -> Vec<Cmd> {
        if reason == DeleteReason::Stale || self.place != Place::Main || epoch != self.epoch {
            return Vec::new();
        }
        if result.is_err() {
            self.signing_out = false;
            return self.toast(copy::SIGN_OUT_REFUSED, MessageKind::Failure);
        }
        if let Some(session) = self.session.clone() {
            self.form.site = session.site.field_form();
            self.form.email = session.email;
        }
        self.open_sign_in(None, Mark::None);
        self.form.revision += 1;
        let mut cmds = vec![Cmd::EndSession];
        cmds.extend(self.toast(copy::SIGNED_OUT, MessageKind::Confirmation));
        cmds
    }

    fn intent(&mut self, intent: Intent) -> Vec<Cmd> {
        match intent {
            Intent::SignIn { site, email, token } => self.sign_in(&site, &email, &token),
            Intent::OpenTokenLink => vec![Cmd::OpenUrl(copy::TOKEN_URL.to_string())],
            Intent::SelectProject { key } => self.choose_project(&key),
            Intent::RetryProjects => self.retry_projects(),
            Intent::RetryIssues => self.retry_issues(),
            Intent::SelectIssue { key } => self.select_issue(&key),
            Intent::ClosePane => {
                self.pane = None;
                Vec::new()
            }
            Intent::RetryIssue => self.retry_issue(),
            Intent::RetryTransitions => self.retry_transitions(),
            Intent::PickStatus { key, status_id } => self.pick_status(&key, &status_id),
            Intent::OpenInBrowser { key } => self.open_in_browser(&key),
            Intent::DismissMessage => {
                self.messages.clear();
                Vec::new()
            }
            Intent::SignOut => self.sign_out(),
        }
    }

    fn sign_in(&mut self, site: &str, email: &str, token: &str) -> Vec<Cmd> {
        if self.place != Place::SignIn || self.form.checking {
            return Vec::new();
        }
        self.form.site = site.to_string();
        self.form.email = email.to_string();
        self.form.error = None;
        self.form.mark = Mark::None;
        let mut empty = Vec::new();
        if site.trim().is_empty() {
            empty.push("Site");
        }
        if email.trim().is_empty() {
            empty.push("Email");
        }
        if token.trim().is_empty() {
            empty.push("API token");
        }
        if !empty.is_empty() {
            self.form.error = Some(copy::empty_fields(&empty));
            return Vec::new();
        }
        let parsed = match Site::parse(site, self.loopback) {
            Ok(parsed) => parsed,
            Err(error) => {
                self.refuse_site(error, site);
                return Vec::new();
            }
        };
        let credentials = Credentials::new(parsed, email.trim(), Token::new(token.trim()));
        self.form.checking = true;
        self.pending = Some(Pending {
            credentials: credentials.clone(),
            display_name: None,
        });
        vec![Cmd::CheckAccount {
            credentials,
            origin: Origin::Interactive,
        }]
    }

    fn sign_out(&mut self) -> Vec<Cmd> {
        let Some(session) = self.session.clone() else {
            return Vec::new();
        };
        if self.place != Place::Main || self.signing_out {
            return Vec::new();
        }
        if !session.persist {
            self.form.site = session.site.field_form();
            self.form.email = session.email;
            self.open_sign_in(None, Mark::None);
            self.form.revision += 1;
            return vec![Cmd::EndSession];
        }
        self.signing_out = true;
        vec![Cmd::DeleteToken {
            epoch: self.epoch,
            reason: DeleteReason::SignOut,
            issued_for: session.token,
        }]
    }

    fn projects_loaded(&mut self, epoch: u64, result: Result<Vec<Project>, JiraError>) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        match result {
            Err(error) => {
                self.projects = ProjectsState::Failed(copy::load_failed("projects", &error));
                Vec::new()
            }
            Ok(list) if list.is_empty() => {
                self.projects = ProjectsState::None;
                self.current = None;
                self.issues = None;
                Vec::new()
            }
            Ok(list) => {
                let wanted = self.restore_project.take();
                let key = wanted
                    .filter(|wanted| list.iter().any(|project| &project.key == wanted))
                    .unwrap_or_else(|| list[0].key.clone());
                self.projects = ProjectsState::Loaded(list);
                self.start_project(&key)
            }
        }
    }

    fn retry_projects(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main || !matches!(self.projects, ProjectsState::Failed(_)) {
            return Vec::new();
        }
        self.projects = ProjectsState::Loading;
        vec![Cmd::LoadProjects { epoch: self.epoch }]
    }

    fn choose_project(&mut self, key: &str) -> Vec<Cmd> {
        let ProjectsState::Loaded(list) = &self.projects else {
            return Vec::new();
        };
        if self.place != Place::Main
            || self.current.as_deref() == Some(key)
            || !list.iter().any(|project| project.key == key)
        {
            return Vec::new();
        }
        self.start_project(key)
    }

    fn start_project(&mut self, key: &str) -> Vec<Cmd> {
        let generation = self.next_generation();
        self.current = Some(key.to_string());
        self.pane = None;
        let (shown, state) = match self.cache.earlier(key) {
            Some((earlier, list)) => (
                Some(earlier),
                IssuesState::Rows {
                    list: list.clone(),
                    paging: Paging::Complete,
                },
            ),
            None => (None, IssuesState::Loading),
        };
        self.issues = Some(IssuesLoad {
            project: key.to_string(),
            generation,
            shown,
            state,
        });
        vec![Cmd::LoadIssues {
            epoch: self.epoch,
            project: key.to_string(),
            generation,
        }]
    }

    fn retry_issues(&mut self) -> Vec<Cmd> {
        let Some(load) = self.issues.as_ref() else {
            return Vec::new();
        };
        if self.place != Place::Main {
            return Vec::new();
        }
        let retryable = matches!(
            load.state,
            IssuesState::Failed(_)
                | IssuesState::Rows {
                    paging: Paging::Failed(_),
                    ..
                }
        );
        if !retryable {
            return Vec::new();
        }
        let project = load.project.clone();
        let generation = self.next_generation();
        self.pane = None;
        self.issues = Some(IssuesLoad {
            project: project.clone(),
            generation,
            shown: None,
            state: IssuesState::Loading,
        });
        vec![Cmd::LoadIssues {
            epoch: self.epoch,
            project,
            generation,
        }]
    }

    fn issues_loaded(
        &mut self,
        epoch: u64,
        project: &str,
        generation: u64,
        result: Result<IssuesPage, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        let Some(load) = self.issues.as_mut() else {
            return Vec::new();
        };
        if load.project != project || load.generation != generation {
            return Vec::new();
        }
        let first = load.shown != Some(generation);
        match result {
            Err(error) => {
                let text = copy::issues_failure_line(&error);
                if first {
                    load.shown = Some(generation);
                    load.state = IssuesState::Failed(text);
                } else if let IssuesState::Rows { paging, .. } = &mut load.state {
                    *paging = Paging::Failed(text);
                }
                Vec::new()
            }
            Ok(page) if first && page.rows.is_empty() && page.next.is_some() => page
                .next
                .map(|next| Cmd::LoadMoreIssues {
                    epoch,
                    project: project.to_string(),
                    generation,
                    next,
                })
                .into_iter()
                .collect(),
            Ok(page) => {
                let mut list = if first {
                    IssueList::default()
                } else {
                    match std::mem::replace(&mut load.state, IssuesState::Loading) {
                        IssuesState::Rows { list, .. } => list,
                        other => {
                            load.state = other;
                            return Vec::new();
                        }
                    }
                };
                let (paging, mut cmds) = match list.append(page) {
                    Appended::Next(next) => (
                        Paging::Fetching,
                        vec![Cmd::LoadMoreIssues {
                            epoch,
                            project: project.to_string(),
                            generation,
                            next,
                        }],
                    ),
                    Appended::Complete => (Paging::Complete, Vec::new()),
                    Appended::Capped => (Paging::Capped, Vec::new()),
                };
                load.shown = Some(generation);
                self.cache.remember(project, generation, &list);
                load.state = IssuesState::Rows { list, paging };
                if first {
                    cmds.extend(self.persist_choice(project));
                }
                cmds
            }
        }
    }

    fn persist_choice(&self, project: &str) -> Vec<Cmd> {
        match &self.session {
            Some(session) if session.persist => vec![Cmd::SaveConfig(Config {
                site: session.site.as_str().to_string(),
                email: session.email.clone(),
                last_project: Some(project.to_string()),
                last_view: Some(View::Issues),
            })],
            _ => Vec::new(),
        }
    }

    fn select_issue(&mut self, key: &str) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let Some(IssuesLoad {
            state: IssuesState::Rows { list, .. },
            ..
        }) = &self.issues
        else {
            return Vec::new();
        };
        let Some(row) = list.rows().iter().find(|row| row.key == key).cloned() else {
            return Vec::new();
        };
        if self.pane.as_ref().is_some_and(|pane| pane.key == key) {
            return Vec::new();
        }
        let generation = self.next_generation();
        self.pane = Some(Pane {
            key: row.key.clone(),
            summary: row.fields.summary.clone(),
            status: row.fields.status.clone(),
            generation,
            read: ReadState::Loading,
            picker: PickerState::Loading,
        });
        vec![
            Cmd::ReadIssue {
                epoch: self.epoch,
                key: row.key.clone(),
                generation,
            },
            Cmd::LoadTransitions {
                epoch: self.epoch,
                key: row.key,
                generation,
            },
        ]
    }

    fn issue_read(
        &mut self,
        epoch: u64,
        generation: u64,
        result: Result<IssueDetail, JiraError>,
    ) -> Vec<Cmd> {
        let Some(pane) = self.live_pane(epoch, generation) else {
            return Vec::new();
        };
        pane.read = match result {
            Ok(detail) => ReadState::Done(to_view(detail.fields.description.as_ref())),
            Err(error) => ReadState::Failed(copy::load_failed("issue", &error)),
        };
        Vec::new()
    }

    fn retry_issue(&mut self) -> Vec<Cmd> {
        let Some((epoch, pane)) = self.open_pane() else {
            return Vec::new();
        };
        if !matches!(pane.read, ReadState::Failed(_)) {
            return Vec::new();
        }
        pane.read = ReadState::Loading;
        vec![Cmd::ReadIssue {
            epoch,
            key: pane.key.clone(),
            generation: pane.generation,
        }]
    }

    fn retry_transitions(&mut self) -> Vec<Cmd> {
        let Some((epoch, pane)) = self.open_pane() else {
            return Vec::new();
        };
        if !matches!(pane.picker, PickerState::Failed(_)) {
            return Vec::new();
        }
        pane.picker = PickerState::Loading;
        vec![Cmd::LoadTransitions {
            epoch,
            key: pane.key.clone(),
            generation: pane.generation,
        }]
    }

    fn transitions_loaded(
        &mut self,
        epoch: u64,
        generation: u64,
        result: Result<Vec<Transition>, JiraError>,
    ) -> Vec<Cmd> {
        let Some(pane) = self.live_pane(epoch, generation) else {
            return Vec::new();
        };
        pane.picker = match result {
            Ok(transitions) => PickerState::Ready(transitions),
            Err(error) => PickerState::Failed(copy::load_failed("statuses", &error)),
        };
        Vec::new()
    }

    fn pick_status(&mut self, key: &str, status_id: &str) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        let Some(pane) = self.pane.as_ref().filter(|pane| pane.key == key) else {
            return Vec::new();
        };
        let PickerState::Ready(transitions) = &pane.picker else {
            return Vec::new();
        };
        let Some(offered) = options(transitions, &pane.status.id)
            .into_iter()
            .find(|offered| offered.status.id == status_id)
        else {
            return Vec::new();
        };
        let blocking: Vec<&str> = offered
            .fields
            .iter()
            .filter(|field| field.required && !field.has_default_value)
            .map(|field| field.name.as_str())
            .collect();
        if !blocking.is_empty() {
            return self.screen_stop(key, &offered.status.name, &blocking);
        }
        let change = Change {
            chosen: offered.status,
            fields: offered.fields,
        };
        if !self.changes.begin(key, change) {
            return Vec::new();
        }
        vec![Cmd::RunTransition {
            epoch: self.epoch,
            key: key.to_string(),
            transition_id: offered.transition_id,
        }]
    }

    fn transition_ran(
        &mut self,
        epoch: u64,
        key: String,
        result: Result<(), JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        match result {
            Ok(()) => vec![Cmd::ReadStatus { epoch, key }],
            Err(error) => {
                let change = self.changes.end(&key);
                let mut cmds = match (change, &error) {
                    (
                        Some(change),
                        JiraError::Status {
                            code: 400, fields, ..
                        },
                    ) if !fields.is_empty() => {
                        let names: Vec<&str> = fields
                            .iter()
                            .map(|error| {
                                change
                                    .fields
                                    .iter()
                                    .find(|field| field.id == error.id)
                                    .map_or(error.id.as_str(), |field| field.name.as_str())
                            })
                            .collect();
                        self.screen_stop(&key, &change.chosen.name, &names)
                    }
                    _ => self.toast(copy::change_refused(&key, &error), MessageKind::Failure),
                };
                cmds.extend(self.reload_offer(&key));
                cmds
            }
        }
    }

    fn screen_stop(&mut self, key: &str, status: &str, names: &[&str]) -> Vec<Cmd> {
        let (generation, duration) = self
            .messages
            .show_browse(copy::screen_fields(key, status, names), key);
        vec![Cmd::StartTimer {
            generation,
            duration,
        }]
    }

    fn reload_offer(&mut self, key: &str) -> Vec<Cmd> {
        let epoch = self.epoch;
        let Some(pane) = self.pane.as_mut().filter(|pane| pane.key == key) else {
            return Vec::new();
        };
        pane.picker = PickerState::Loading;
        vec![Cmd::LoadTransitions {
            epoch,
            key: key.to_string(),
            generation: pane.generation,
        }]
    }

    fn open_in_browser(&self, key: &str) -> Vec<Cmd> {
        let Some(session) = self.session.as_ref().filter(|_| self.place == Place::Main) else {
            return Vec::new();
        };
        vec![Cmd::OpenUrl(session.site.url(&format!("/browse/{key}")))]
    }

    fn status_read(
        &mut self,
        epoch: u64,
        key: &str,
        result: Result<IssueStatus, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        self.changes.end(key);
        match result {
            Err(error) => {
                let mut cmds = self.toast(copy::unconfirmed(key, &error), MessageKind::Failure);
                cmds.extend(self.reload_offer(key));
                cmds
            }
            Ok(read) => {
                let status = read.fields.status;
                self.cache.set_status(key, &status);
                if let Some(IssuesLoad {
                    state: IssuesState::Rows { list, .. },
                    ..
                }) = self.issues.as_mut()
                {
                    list.set_status(key, &status);
                }
                if let Some(pane) = self.pane.as_mut().filter(|pane| pane.key == key) {
                    pane.status = status;
                }
                self.reload_offer(key)
            }
        }
    }

    fn shown_status(&self, key: &str, real: &jira_api::Status) -> String {
        self.changes
            .get(key)
            .map_or_else(|| real.name.clone(), |change| change.chosen.name.clone())
    }

    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let screen = match self.place {
            Place::Checking => Screen::Checking,
            Place::SignIn => Screen::SignIn(SignInView {
                site: self.form.site.clone(),
                email: self.form.email.clone(),
                error: self.form.error.clone(),
                site_marked: self.form.mark == Mark::Site,
                token_marked: self.form.mark == Mark::Token,
                checking: self.form.checking,
                form_revision: self.form.revision,
                token_reset: self.form.token_reset,
            }),
            Place::Main => Screen::Main(Box::new(self.main_view())),
        };
        Snapshot {
            screen,
            message: self.messages.view(),
        }
    }

    fn project_name(&self, key: &str) -> String {
        match &self.projects {
            ProjectsState::Loaded(list) => list
                .iter()
                .find(|project| project.key == key)
                .map_or_else(|| key.to_string(), |project| project.name.clone()),
            _ => key.to_string(),
        }
    }

    fn main_view(&self) -> MainView {
        let projects = match &self.projects {
            ProjectsState::Loading => ProjectsView::Loading,
            ProjectsState::Failed(text) => ProjectsView::Failed(text.clone()),
            ProjectsState::None => ProjectsView::NoProject,
            ProjectsState::Loaded(list) => ProjectsView::Loaded(
                list.iter()
                    .map(|project| ProjectEntry {
                        key: project.key.clone(),
                        name: project.name.clone(),
                        current: self.current.as_deref() == Some(project.key.as_str()),
                    })
                    .collect(),
            ),
        };
        let selected = self.pane.as_ref().map(|pane| pane.key.as_str());
        let listed = matches!(self.projects, ProjectsState::Loaded(_));
        let issues = self
            .issues
            .as_ref()
            .filter(|_| listed)
            .map(|load| IssuesView {
                project_key: load.project.clone(),
                project_name: self.project_name(&load.project),
                state: match &load.state {
                    IssuesState::Loading => IssuesShown::Loading,
                    IssuesState::Failed(text) => IssuesShown::Failed(text.clone()),
                    IssuesState::Rows { list, paging }
                        if list.is_empty() && *paging == Paging::Complete =>
                    {
                        IssuesShown::Empty
                    }
                    IssuesState::Rows { list, paging } => IssuesShown::Rows {
                        rows: list
                            .rows()
                            .iter()
                            .map(|row| RowView {
                                key: row.key.clone(),
                                summary: row.fields.summary.clone(),
                                status: self.shown_status(&row.key, &row.fields.status),
                                selected: selected == Some(row.key.as_str()),
                                saving: self.changes.get(&row.key).is_some(),
                            })
                            .collect(),
                        cap_notice: *paging == Paging::Capped,
                        loading_more: *paging == Paging::Fetching,
                        error: match paging {
                            Paging::Failed(text) => Some(text.clone()),
                            _ => None,
                        },
                    },
                },
            });
        let pane = self.pane.as_ref().map(|pane| self.pane_view(pane));
        let header = match (&self.projects, self.current.as_deref()) {
            (ProjectsState::Loaded(list), Some(key)) => list
                .iter()
                .find(|project| project.key == key)
                .map(|project| HeaderView {
                    key: project.key.clone(),
                    name: project.name.clone(),
                }),
            _ => None,
        };
        MainView {
            projects,
            header,
            issues,
            pane,
            signing_out: self.signing_out,
        }
    }

    fn pane_view(&self, pane: &Pane) -> PaneView {
        let saving = self.changes.get(&pane.key).is_some();
        let body = match &pane.read {
            ReadState::Loading => PaneBody::Loading,
            ReadState::Failed(text) => PaneBody::Failed(text.clone()),
            ReadState::Done(description) => PaneBody::Shown {
                description: description.clone(),
                picker: match &pane.picker {
                    PickerState::Loading => PickerView::Loading,
                    PickerState::Failed(text) => PickerView::Failed(text.clone()),
                    PickerState::Ready(transitions) => {
                        let offered = options(transitions, &pane.status.id);
                        if offered.is_empty() {
                            PickerView::Empty(copy::NO_OTHER_STATUS.to_string())
                        } else {
                            PickerView::Ready {
                                options: offered
                                    .into_iter()
                                    .map(|offered| PickerOption {
                                        status_id: offered.status.id,
                                        name: offered.status.name,
                                    })
                                    .collect(),
                                disabled: saving,
                            }
                        }
                    }
                },
            },
        };
        PaneView {
            key: pane.key.clone(),
            summary: pane.summary.clone(),
            status: self.shown_status(&pane.key, &pane.status),
            saving,
            body,
        }
    }
}

#[cfg(test)]
mod tests;
