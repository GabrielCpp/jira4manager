use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use adf::is_web_address;
use jira_api::{
    AllowedValue, Board, CreateField, Created, Credentials, FieldError, IssueContent, IssueDetail,
    IssueEdit, IssueQuery, IssueRow, IssueStatus, IssueSummary, IssueType, JiraError, LoopbackHttp,
    Myself, NewIssue, Person, Project, Site, SiteError, Status, Token, Transition, TypeStatuses,
    format_jira_time, parse_jira_time,
};

use crate::check::CheckFailure;
use crate::config::DebugSession;
use crate::config_store::{Config, ConfigError, SaveFailure, View};
use crate::copy::{self, Messages};
use crate::copy_folder::{CopyError, CopyFile, Wrote};
use crate::credential_store::KeychainError;
use crate::jql::{ListQuery, PaletteQuery};
use crate::snapshot::{
    BoardTab, ChildFocusMove, CopyDeleteBannerView, CoreEvent, CreateReturn, CrumbView, HeaderView,
    Indicator, Intent, ListId, MainView, MessageKind, PaneBody, PaneView, PickerOption, PickerView,
    ProjectEntry, ProjectsView, Screen, SignInView, SignOutPromptView, SignOutReturn,
    SignOutReturnTarget, Snapshot, ViewKind,
};
use crate::state::backlog::BacklogAnswer;
use crate::state::backlog_move::{BacklogMove, MoveRun};
use crate::state::board::{
    BacklogColumn, BoardAnswer, BoardLine, BoardLoad, BoardMemory, BoardRead, ProjectReads,
    ShownSprint,
};
use crate::state::board_filters::BoardFilters;
use crate::state::board_query::BoardQuery;
use crate::state::card_move::{BoardMoveRun, CardMove};
use crate::state::comment::CommentList;
use crate::state::content_edit::{ContentSave, SaveKey};
use crate::state::copy_index::RankedList;
use crate::state::create::CreateDialog;
use crate::state::detail_pane::{Loaded, Pane, PaneKind, ReadState, issue_type_of, updated_of};
use crate::state::epic_list::{EpicPane, EpicsLoad, EpicsMemory};
use crate::state::filter::Filters;
use crate::state::in_flight::InFlight;
use crate::state::issue_list::{
    ASSIGNEE_ID, IssueList, IssuesLoad, PRIORITY_ID, ProjectMemory, RowPatch, RowValue,
};
use crate::state::issue_values::{IssueValues, OfferedValue};
use crate::state::kept_copy::{FolderJudge, Keeping, KeptCopy, Story};
use crate::state::left_saves::LeftSaves;
use crate::state::membership::ParentMove;
use crate::state::message::{Messages as Toasts, Timer, Toast};
use crate::state::navigation::Navigation;
use crate::state::paged_list::PageAnswer;
use crate::state::palette::{Palette, PendingPick, Recent};
use crate::state::pause::Pause;
use crate::state::people::People;
use crate::state::pick_list::{PickAnswer, PickRead};
use crate::state::picker::{Offered, PickerState, options};
use crate::state::project::ProjectsState;
use crate::state::properties::KeptScreens;
use crate::state::property_edit::PropertySave;
use crate::state::read_list::ReadAnswer;
use crate::state::selection::Selection;
use crate::state::session::{Form, Mark, Session};
use crate::state::settings::SettingsPane;
use crate::state::status_change::Change;
use crate::state::title_save::{Kept, TitleSave};
use crate::state::value_filters::Pill;
use crate::state::when::Zone;
use jira_time::Heard;
use navigate::{LineShown, SaveStart};

const STATUS_ID: &str = "status";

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
pub struct Gathered {
    pub list: IssueList,
    pub capped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EpicsOpened {
    NoType,
    Listed { type_ids: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageQuery {
    Issues(ListQuery),
    Rows(IssueQuery),
    Candidates(Box<crate::state::filtered::Filtered<IssueQuery>>),
    Board(Box<BoardQuery>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub statuses: Vec<TypeStatuses>,
    pub types: Option<Vec<IssueType>>,
    pub epics: HashMap<String, String>,
    pub epic_types: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickOwner {
    Create(u64),
    Pane(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewRow {
    Epic,
    Child { epic: String },
}

pub enum Msg {
    Boot,
    FolderJudged {
        epoch: u64,
        folder: PathBuf,
        outcome: FolderJudge,
    },
    CopyWritten {
        serial: u64,
        outcomes: Vec<Result<Wrote, CopyError>>,
    },
    CopyDeleted {
        serial: u64,
        folder: PathBuf,
        failed: usize,
    },
    EpicsRanked {
        epoch: u64,
        serial: u64,
        result: Result<Vec<String>, JiraError>,
    },
    StoriesRead {
        epoch: u64,
        serial: u64,
        answer: u64,
        result: Result<HashMap<String, Story>, JiraError>,
    },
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
    IssuesOpened {
        epoch: u64,
        project: String,
        generation: u64,
        result: Result<Opened, JiraError>,
    },
    ListPage {
        epoch: u64,
        project: String,
        list: ListId,
        generation: u64,
        asked: u64,
        token: Option<String>,
        result: PageAnswer,
    },
    IssueRead {
        epoch: u64,
        generation: u64,
        result: Result<IssueDetail, JiraError>,
    },
    CommentsRead {
        epoch: u64,
        key: String,
        generation: u64,
        result: Result<CommentList, JiraError>,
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
    MoveOfferRead {
        epoch: u64,
        key: String,
        result: Result<Vec<Transition>, JiraError>,
    },
    StatusRead {
        epoch: u64,
        key: String,
        result: Result<IssueStatus, JiraError>,
    },
    TitleSent {
        epoch: u64,
        key: String,
        result: Result<(), JiraError>,
    },
    TitleRead {
        epoch: u64,
        key: String,
        result: Result<IssueSummary, JiraError>,
    },
    ContentSent {
        epoch: u64,
        key: String,
        field: String,
        result: Result<(), JiraError>,
    },
    ContentRead {
        epoch: u64,
        key: String,
        field: String,
        result: Result<IssueContent, JiraError>,
    },
    Timer {
        generation: u64,
    },
    CreateTypesLoaded {
        epoch: u64,
        generation: u64,
        result: Result<Vec<IssueType>, JiraError>,
    },
    CreateFieldsLoaded {
        epoch: u64,
        generation: u64,
        read: u64,
        result: Result<Vec<CreateField>, JiraError>,
    },
    PropertySent {
        epoch: u64,
        key: String,
        field: String,
        result: Result<(), JiraError>,
    },
    PropertyRead {
        epoch: u64,
        key: String,
        field: String,
        save: u64,
        result: Result<IssueContent, JiraError>,
    },
    IssuesMoved {
        epoch: u64,
        run: u64,
        result: Result<(), JiraError>,
    },
    PicksLoaded {
        epoch: u64,
        owner: PickOwner,
        serial: u64,
        result: Result<PickAnswer, JiraError>,
    },
    PeopleRead {
        epoch: u64,
        project: String,
        generation: u64,
        result: Result<ReadAnswer<Person>, JiraError>,
    },
    ValuesRead {
        epoch: u64,
        project: String,
        pill: Pill,
        generation: u64,
        result: Result<ReadAnswer<OfferedValue>, JiraError>,
    },
    LandingLoaded {
        epoch: u64,
        generation: u64,
        boards: Result<Vec<Board>, JiraError>,
        statuses: Result<Vec<TypeStatuses>, JiraError>,
    },
    IssueCreated {
        epoch: u64,
        generation: u64,
        result: Result<Created, JiraError>,
    },
    EpicsOpened {
        epoch: u64,
        project: String,
        generation: u64,
        result: Result<EpicsOpened, JiraError>,
    },
    ProgressCounted {
        epoch: u64,
        project: String,
        generation: u64,
        serial: u64,
        result: Result<Gathered, JiraError>,
    },
    EpicTypesRead {
        epoch: u64,
        project: String,
        types: Vec<IssueType>,
        standard: Vec<String>,
    },
    CandidateTypesRead {
        epoch: u64,
        project: String,
        serial: u64,
        result: Result<Vec<String>, JiraError>,
    },
    AttachSent {
        epoch: u64,
        key: String,
        result: Result<(), JiraError>,
    },
    MembershipRead {
        epoch: u64,
        key: String,
        result: Result<IssueRow, JiraError>,
    },
    ParentCleared {
        epoch: u64,
        key: String,
        result: Result<(), JiraError>,
    },
    RemovalRead {
        epoch: u64,
        key: String,
        result: Result<IssueContent, JiraError>,
    },
    NewRowRead {
        epoch: u64,
        project: String,
        key: String,
        of: NewRow,
        result: Result<IssueRow, JiraError>,
    },
    IssueLookedUp {
        epoch: u64,
        key: String,
        serial: u64,
        result: Result<IssueRow, JiraError>,
    },
    PaletteSearched {
        epoch: u64,
        serial: u64,
        result: Result<Vec<IssueRow>, JiraError>,
    },
    ChildScreensLoaded {
        epoch: u64,
        generation: u64,
        result: Result<Vec<(IssueType, Vec<CreateField>)>, JiraError>,
    },
    BoardListed {
        epoch: u64,
        project: String,
        generation: u64,
        boards: Vec<BoardLine>,
        chosen: Option<BoardLine>,
    },
    BoardSprintRead {
        epoch: u64,
        project: String,
        generation: u64,
        board: u64,
        sprint: Option<ShownSprint>,
    },
    BoardLoaded {
        epoch: u64,
        project: String,
        generation: u64,
        board: Option<u64>,
        result: Result<BoardAnswer, JiraError>,
    },
    BoardProjectRead {
        epoch: u64,
        project: String,
        reads: ProjectReads,
    },
    BoardFilterRead {
        epoch: u64,
        project: String,
        board: u64,
        generation: u64,
        result: Result<String, JiraError>,
    },
    BoardConfigured {
        epoch: u64,
        project: String,
        generation: u64,
        board: u64,
        backlog: Option<BacklogColumn>,
    },
    BacklogListed {
        epoch: u64,
        project: String,
        generation: u64,
        boards: Vec<BoardLine>,
        chosen: Option<BoardLine>,
    },
    BacklogSprintsRead {
        epoch: u64,
        project: String,
        generation: u64,
        board: u64,
        sprint: Option<ShownSprint>,
    },
    BacklogLoaded {
        epoch: u64,
        project: String,
        generation: u64,
        board: Option<u64>,
        result: Result<BacklogAnswer, JiraError>,
    },
}

impl Msg {
    fn failed_answer(&self) -> Option<(u64, &JiraError)> {
        if let Self::TransitionRan {
            epoch,
            result: Err(error),
            ..
        }
        | Self::StatusRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::MoveOfferRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::TitleSent {
            epoch,
            result: Err(error),
            ..
        }
        | Self::TitleRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::ContentSent {
            epoch,
            result: Err(error),
            ..
        }
        | Self::ContentRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::PropertySent {
            epoch,
            result: Err(error),
            ..
        }
        | Self::PropertyRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::EpicsOpened {
            epoch,
            result: Err(error),
            ..
        }
        | Self::ProgressCounted {
            epoch,
            result: Err(error),
            ..
        }
        | Self::NewRowRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::CandidateTypesRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::AttachSent {
            epoch,
            result: Err(error),
            ..
        }
        | Self::MembershipRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::ParentCleared {
            epoch,
            result: Err(error),
            ..
        }
        | Self::RemovalRead {
            epoch,
            result: Err(error),
            ..
        } = self
        {
            Some((*epoch, error))
        } else {
            None
        }
    }

    fn failed_lookup(&self) -> Option<(u64, &JiraError)> {
        match self {
            Self::IssueLookedUp {
                epoch,
                result: Err(error),
                ..
            }
            | Self::PaletteSearched {
                epoch,
                result: Err(error),
                ..
            } => Some((*epoch, error)),
            _ => None,
        }
    }

    fn failed_move(&self) -> Option<(u64, &JiraError)> {
        if let Self::IssuesMoved {
            epoch,
            result: Err(error),
            ..
        } = self
        {
            Some((*epoch, error))
        } else {
            None
        }
    }

    fn failed_read(&self) -> Option<(u64, &JiraError)> {
        if let Self::ProjectsLoaded {
            epoch,
            result: Err(error),
        }
        | Self::EpicsRanked {
            epoch,
            result: Err(error),
            ..
        }
        | Self::StoriesRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::IssuesOpened {
            epoch,
            result: Err(error),
            ..
        }
        | Self::ListPage {
            epoch,
            result: Err(error),
            ..
        }
        | Self::IssueRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::CommentsRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::TransitionsLoaded {
            epoch,
            result: Err(error),
            ..
        }
        | Self::CreateTypesLoaded {
            epoch,
            result: Err(error),
            ..
        }
        | Self::CreateFieldsLoaded {
            epoch,
            result: Err(error),
            ..
        }
        | Self::ChildScreensLoaded {
            epoch,
            result: Err(error),
            ..
        }
        | Self::PicksLoaded {
            epoch,
            result: Err(error),
            ..
        }
        | Self::PeopleRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::ValuesRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::IssueCreated {
            epoch,
            result: Err(error),
            ..
        }
        | Self::BoardLoaded {
            epoch,
            result: Err(error),
            ..
        }
        | Self::BoardFilterRead {
            epoch,
            result: Err(error),
            ..
        }
        | Self::BacklogLoaded {
            epoch,
            result: Err(error),
            ..
        } = self
        {
            Some((*epoch, error))
        } else {
            None
        }
    }

    fn rejected_epoch(&self) -> Option<u64> {
        match self {
            Self::TransitionRan { .. }
            | Self::StatusRead { .. }
            | Self::MoveOfferRead { .. }
            | Self::TitleSent { .. }
            | Self::TitleRead { .. }
            | Self::ContentSent { .. }
            | Self::ContentRead { .. }
            | Self::PropertySent { .. }
            | Self::PropertyRead { .. }
            | Self::IssuesMoved { .. }
            | Self::EpicsOpened { .. }
            | Self::EpicsRanked { .. }
            | Self::StoriesRead { .. }
            | Self::ProgressCounted { .. }
            | Self::NewRowRead { .. }
            | Self::IssueLookedUp { .. }
            | Self::PaletteSearched { .. }
            | Self::CandidateTypesRead { .. }
            | Self::AttachSent { .. }
            | Self::MembershipRead { .. }
            | Self::ParentCleared { .. }
            | Self::RemovalRead { .. }
            | Self::ProjectsLoaded { .. }
            | Self::IssuesOpened { .. }
            | Self::ListPage { .. }
            | Self::IssueRead { .. }
            | Self::CommentsRead { .. }
            | Self::TransitionsLoaded { .. }
            | Self::CreateTypesLoaded { .. }
            | Self::CreateFieldsLoaded { .. }
            | Self::ChildScreensLoaded { .. }
            | Self::PicksLoaded { .. }
            | Self::PeopleRead { .. }
            | Self::ValuesRead { .. }
            | Self::IssueCreated { .. }
            | Self::BoardLoaded { .. }
            | Self::BoardFilterRead { .. }
            | Self::BacklogLoaded { .. } => self
                .failed_answer()
                .or_else(|| self.failed_read())
                .or_else(|| self.failed_move())
                .or_else(|| self.failed_lookup())
                .filter(|(_, error)| error.status_code() == Some(401))
                .map(|(epoch, _)| epoch),
            Self::LandingLoaded {
                epoch,
                boards,
                statuses,
                ..
            } => unauthorized([boards.as_ref().err(), statuses.as_ref().err()]).then_some(*epoch),
            Self::Boot
            | Self::Intent(_)
            | Self::ConfigLoaded(_)
            | Self::TokenRead(_)
            | Self::AccountChecked { .. }
            | Self::SignInSaved(_)
            | Self::FolderJudged { .. }
            | Self::CopyWritten { .. }
            | Self::CopyDeleted { .. }
            | Self::TokenDeleted { .. }
            | Self::EpicTypesRead { .. }
            | Self::BoardListed { .. }
            | Self::BoardSprintRead { .. }
            | Self::BoardProjectRead { .. }
            | Self::BoardConfigured { .. }
            | Self::BacklogListed { .. }
            | Self::BacklogSprintsRead { .. }
            | Self::Timer { .. } => None,
        }
    }
}

fn unauthorized(errors: [Option<&JiraError>; 2]) -> bool {
    errors
        .into_iter()
        .flatten()
        .any(|error| error.status_code() == Some(401))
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
        copy_folder: Option<PathBuf>,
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
    ListPage {
        epoch: u64,
        project: String,
        list: ListId,
        generation: u64,
        asked: u64,
        query: PageQuery,
        token: Option<String>,
    },
    StopList {
        list: ListId,
    },
    StopIssues {
        keep: Vec<ListId>,
    },
    StopRead,
    EndSession,
    ReadIssue {
        epoch: u64,
        key: String,
        generation: u64,
    },
    ReadComments {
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
    ReadMoveOffer {
        epoch: u64,
        key: String,
        retry: bool,
    },
    ReadStatus {
        epoch: u64,
        key: String,
    },
    SaveTitle {
        epoch: u64,
        key: String,
        edit: IssueEdit,
    },
    ReadTitle {
        epoch: u64,
        key: String,
    },
    SaveContent {
        epoch: u64,
        key: String,
        field: String,
        edit: IssueEdit,
    },
    ReadContent {
        epoch: u64,
        key: String,
        field: String,
    },
    StartTimer {
        generation: u64,
        duration: Duration,
    },
    OpenUrl(String),
    Notify(CoreEvent),
    JudgeFolder {
        epoch: u64,
        folder: PathBuf,
        site: String,
        current: Option<PathBuf>,
    },
    WriteCopy {
        serial: u64,
        folder: PathBuf,
        site: String,
        files: Vec<CopyFile>,
    },
    DeleteCopy {
        serial: u64,
        folder: PathBuf,
        site: String,
        keep: Option<PathBuf>,
    },
    RankEpics {
        epoch: u64,
        serial: u64,
        lists: Vec<RankedList>,
    },
    ReadStories {
        epoch: u64,
        serial: u64,
        answer: u64,
        keys: Vec<String>,
    },
    LoadCreateTypes {
        epoch: u64,
        project: String,
        generation: u64,
    },
    LoadCreateFields {
        epoch: u64,
        project: String,
        type_id: String,
        generation: u64,
        read: u64,
    },
    LoadLanding {
        epoch: u64,
        project: String,
        generation: u64,
    },
    SaveProperty {
        epoch: u64,
        key: String,
        field: String,
        edit: IssueEdit,
    },
    MoveIssues {
        epoch: u64,
        run: u64,
        keys: Vec<String>,
        to: Option<u64>,
    },
    ReadBoardFilter {
        epoch: u64,
        project: String,
        board: u64,
        generation: u64,
        filter_id: String,
    },
    ReadProperty {
        epoch: u64,
        key: String,
        field: String,
        save: u64,
    },
    LoadPicks {
        epoch: u64,
        owner: PickOwner,
        read: PickRead,
    },
    ReadPeople {
        epoch: u64,
        project: String,
        generation: u64,
    },
    ReadValues {
        epoch: u64,
        project: String,
        project_id: String,
        pill: Pill,
        epic_types: Option<Vec<String>>,
        generation: u64,
    },
    CreateIssue {
        epoch: u64,
        generation: u64,
        issue: NewIssue,
    },
    ReadNewRow {
        epoch: u64,
        project: String,
        key: String,
        of: NewRow,
    },
    LoadChildScreens {
        epoch: u64,
        project: String,
        project_id: String,
        generation: u64,
        creatable: Vec<IssueType>,
    },
    LoadEpics {
        epoch: u64,
        project: String,
        project_id: String,
        generation: u64,
    },
    LoadBoard {
        epoch: u64,
        project: String,
        generation: u64,
        read: BoardRead,
        project_id: Option<String>,
        types_held: bool,
        statuses_held: bool,
    },
    LoadBacklog {
        epoch: u64,
        project: String,
        generation: u64,
        read: BoardRead,
        scrum: bool,
        project_id: Option<String>,
        types_held: bool,
        statuses_held: bool,
    },
    CountProgress {
        epoch: u64,
        project: String,
        generation: u64,
        serial: u64,
        keys: Vec<String>,
    },
    ReadCandidateTypes {
        epoch: u64,
        project: String,
        project_id: String,
        serial: u64,
    },
    AttachChild {
        epoch: u64,
        key: String,
        epic: String,
    },
    ReadMembership {
        epoch: u64,
        key: String,
    },
    ClearParent {
        epoch: u64,
        key: String,
    },
    ReadRemoval {
        epoch: u64,
        key: String,
    },
    LookUpIssue {
        epoch: u64,
        key: String,
        serial: u64,
    },
    SearchPalette {
        epoch: u64,
        serial: u64,
        query: PaletteQuery,
    },
}

impl Cmd {
    #[must_use]
    pub fn uses_jira(&self) -> bool {
        match self {
            Self::CheckAccount { .. }
            | Self::LoadProjects { .. }
            | Self::LoadBoard { .. }
            | Self::LoadBacklog { .. }
            | Self::LoadIssues { .. }
            | Self::ListPage { .. }
            | Self::ReadIssue { .. }
            | Self::LookUpIssue { .. }
            | Self::SearchPalette { .. }
            | Self::ReadComments { .. }
            | Self::LoadTransitions { .. }
            | Self::RunTransition { .. }
            | Self::ReadMoveOffer { .. }
            | Self::ReadStatus { .. }
            | Self::SaveTitle { .. }
            | Self::ReadTitle { .. }
            | Self::SaveContent { .. }
            | Self::ReadContent { .. }
            | Self::LoadCreateTypes { .. }
            | Self::LoadCreateFields { .. }
            | Self::LoadLanding { .. }
            | Self::LoadPicks { .. }
            | Self::ReadPeople { .. }
            | Self::ReadValues { .. }
            | Self::SaveProperty { .. }
            | Self::MoveIssues { .. }
            | Self::ReadBoardFilter { .. }
            | Self::ReadProperty { .. }
            | Self::CreateIssue { .. }
            | Self::LoadEpics { .. }
            | Self::CountProgress { .. }
            | Self::ReadNewRow { .. }
            | Self::LoadChildScreens { .. }
            | Self::ReadCandidateTypes { .. }
            | Self::AttachChild { .. }
            | Self::ReadMembership { .. }
            | Self::ClearParent { .. }
            | Self::ReadRemoval { .. } => true,
            Self::JudgeFolder { .. }
            | Self::WriteCopy { .. }
            | Self::DeleteCopy { .. }
            | Self::RankEpics { .. }
            | Self::ReadStories { .. }
            | Self::LoadConfig
            | Self::ReadToken
            | Self::SaveSignIn { .. }
            | Self::SaveConfig(_)
            | Self::DeleteToken { .. }
            | Self::StopList { .. }
            | Self::StopIssues { .. }
            | Self::StopRead
            | Self::EndSession
            | Self::StartTimer { .. }
            | Self::OpenUrl(_)
            | Self::Notify(_) => false,
        }
    }
}

fn timer(started: Option<Timer>) -> Vec<Cmd> {
    started
        .map(|(generation, duration)| Cmd::StartTimer {
            generation,
            duration,
        })
        .into_iter()
        .collect()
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

struct CopyDeleteBanner {
    serial: u64,
    text: String,
}

struct SignOutPrompt {
    folder: PathBuf,
    return_focus: SignOutReturnTarget,
    deleting: Option<u64>,
}

enum PendingSignOut {
    Keep,
    DeleteWithBanner(Option<CopyDeleteBanner>),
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
    board_choices: BTreeMap<String, u64>,
    session: Option<Session>,
    signing_out: bool,
    projects: ProjectsState,
    current: Option<String>,
    issues: Option<IssuesLoad>,
    memories: HashMap<String, ProjectMemory>,
    now: i64,
    zone: Zone,
    pane: Option<Pane>,
    create: Option<CreateDialog>,
    last_created: Option<IssueRow>,
    highlight: Option<String>,
    view: ViewKind,
    epics: Option<EpicsLoad>,
    epic_memories: HashMap<String, EpicsMemory>,
    board: Option<BoardLoad>,
    board_memories: HashMap<String, BoardMemory>,
    epic_highlight: Option<String>,
    epic_pane: Option<EpicPane>,
    epic_kinds: HashMap<String, Option<IssueType>>,
    held_epics: HashMap<String, Vec<IssueRow>>,
    create_return: Option<CreateReturn>,
    nav: Option<Navigation>,
    left: LeftSaves,
    filters: Filters,
    board_filters: BoardFilters,
    changes: InFlight<Change>,
    card_moves: InFlight<CardMove>,
    board_runs: HashMap<u64, BoardMoveRun>,
    backlog_moves: InFlight<BacklogMove>,
    move_runs: HashMap<u64, MoveRun>,
    selection: Selection,
    title_saves: InFlight<TitleSave>,
    kept: HashMap<String, Vec<Kept>>,
    jira_reads: HashMap<String, Heard>,
    unread_parents: HashMap<String, Option<i64>>,
    clock: u64,
    opened_epics: HashSet<String>,
    save_starts: HashMap<SaveKey, SaveStart>,
    title_revision: u64,
    content_saves: InFlight<ContentSave, SaveKey>,
    editor_revision: u64,
    property_saves: InFlight<PropertySave, SaveKey>,
    control_serial: u64,
    messages: Toasts,
    standard_types: HashMap<String, Vec<String>>,
    parent_moves: HashMap<String, ParentMove>,
    child_focus: Option<(String, ChildFocusMove)>,
    palette: Option<Palette>,
    palette_serial: u64,
    pause: Pause,
    people: People,
    values: IssueValues,
    recent: Recent,
    kept_screens: KeptScreens,
    pending_pick: Option<PendingPick>,
    status_asks: u64,
    settings: Option<SettingsPane>,
    settings_serial: u64,
    settings_return: u64,
    kept_copy: KeptCopy,
    copy_serial: u64,
    pick_serial: u64,
    delete_serial: u64,
    active_delete: Option<u64>,
    banner_serial: u64,
    copy_delete_banner: Option<CopyDeleteBanner>,
    sign_out_prompt: Option<SignOutPrompt>,
    sign_out_return: Option<SignOutReturn>,
    sign_out_return_serial: u64,
    pending_sign_out: Option<PendingSignOut>,
    home: Option<PathBuf>,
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
            board_choices: BTreeMap::new(),
            session: None,
            signing_out: false,
            projects: ProjectsState::Loading,
            current: None,
            issues: None,
            memories: HashMap::new(),
            now: 0,
            zone: Zone::default(),
            pane: None,
            create: None,
            last_created: None,
            highlight: None,
            view: ViewKind::default(),
            epics: None,
            epic_memories: HashMap::new(),
            board: None,
            board_memories: HashMap::new(),
            epic_highlight: None,
            epic_pane: None,
            epic_kinds: HashMap::new(),
            held_epics: HashMap::new(),
            create_return: None,
            nav: None,
            left: LeftSaves::default(),
            filters: Filters::default(),
            board_filters: BoardFilters::default(),
            changes: InFlight::default(),
            card_moves: InFlight::default(),
            board_runs: HashMap::new(),
            backlog_moves: InFlight::default(),
            move_runs: HashMap::new(),
            selection: Selection::default(),
            title_saves: InFlight::default(),
            kept: HashMap::new(),
            jira_reads: HashMap::new(),
            unread_parents: HashMap::new(),
            clock: 0,
            opened_epics: HashSet::new(),
            save_starts: HashMap::new(),
            title_revision: 0,
            content_saves: InFlight::default(),
            editor_revision: 0,
            property_saves: InFlight::default(),
            control_serial: 0,
            messages: Toasts::default(),
            standard_types: HashMap::new(),
            parent_moves: HashMap::new(),
            child_focus: None,
            palette: None,
            palette_serial: 0,
            pause: Pause::default(),
            people: People::Unread,
            values: IssueValues::default(),
            recent: Recent::default(),
            kept_screens: KeptScreens::default(),
            pending_pick: None,
            status_asks: 0,
            settings: None,
            settings_serial: 0,
            settings_return: 0,
            kept_copy: KeptCopy::default(),
            copy_serial: 0,
            pick_serial: 0,
            delete_serial: 0,
            active_delete: None,
            banner_serial: 0,
            copy_delete_banner: None,
            sign_out_prompt: None,
            sign_out_return: None,
            sign_out_return_serial: 0,
            pending_sign_out: None,
            home: None,
        }
    }

    pub fn set_now(&mut self, now: i64) {
        self.now = now;
    }

    pub fn set_zone(&mut self, zone: Zone) {
        self.zone = zone;
    }

    #[must_use]
    pub fn clock(&self) -> u64 {
        self.clock
    }

    #[cfg(test)]
    pub fn update(&mut self, msg: Msg) -> Vec<Cmd> {
        self.answered(msg, None)
    }

    pub fn answered(&mut self, msg: Msg, asked: Option<u64>) -> Vec<Cmd> {
        self.clock += 1;
        let was_main = self.place == Place::Main;
        let epic_in_sight = self.selected_epic_in_sight();
        let shown = self.shown_place();
        let handing = self.hand_before(&msg);
        let heard = self.learn_jira_reads(&msg, asked.unwrap_or(self.clock));
        let mut cmds = self.apply(msg);
        cmds.extend(self.hand_after(handing, &heard));
        self.settle_settings(&shown);
        cmds.extend(self.start_pending_lookup());
        self.settle_board_filters();
        self.settle_tab_run();
        self.retain_highlight();
        self.drop_hidden_epic_selection(epic_in_sight.as_deref());
        self.close_unoffered_sprint_picker();
        self.settle_selection();
        self.settle_move_menu();
        if was_main && self.place != Place::Main {
            self.filters.values.close_list();
            self.board_filters.filters.values.close_list();
            self.palette = None;
            self.recent.clear();
            self.kept_screens.clear();
            self.pending_pick = None;
            cmds.push(Cmd::StopIssues { keep: Vec::new() });
            cmds.extend(Self::epic_stops());
            self.settings = None;
        }
        cmds
    }

    #[allow(clippy::too_many_lines)]
    fn apply(&mut self, msg: Msg) -> Vec<Cmd> {
        if let Some(epoch) = msg.rejected_epoch() {
            let mut cmds = if self.in_main(epoch) {
                let token = self
                    .session
                    .as_ref()
                    .filter(|session| session.persist)
                    .map(|session| session.token.clone());
                self.revoke(token)
            } else {
                Vec::new()
            };
            match msg {
                Msg::EpicsRanked { serial, result, .. } => {
                    cmds.extend(self.epics_ranked(serial, result));
                }
                Msg::StoriesRead {
                    serial,
                    answer,
                    result,
                    ..
                } => cmds.extend(self.stories_read(serial, answer, result)),
                _ => {}
            }
            return cmds;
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
            Msg::Timer { generation } => self.timer_fired(generation),
            answer @ (Msg::FolderJudged { .. }
            | Msg::CopyWritten { .. }
            | Msg::CopyDeleted { .. }
            | Msg::EpicsRanked { .. }
            | Msg::StoriesRead { .. }) => self.copy_answered(answer),
            Msg::ProjectsLoaded { epoch, result } => self.projects_loaded(epoch, result),
            Msg::IssuesOpened {
                epoch,
                project,
                generation,
                result,
            } => self.issues_opened(epoch, &project, generation, result),
            msg @ Msg::ListPage { .. } => self.list_message(msg),
            Msg::PeopleRead {
                epoch,
                project,
                generation,
                result,
            } => self.people_read(epoch, &project, generation, result),
            Msg::ValuesRead {
                epoch,
                project,
                pill,
                generation,
                result,
            } => self.values_read(epoch, &project, pill, generation, result),
            Msg::IssueRead {
                epoch,
                generation,
                result,
            } => self.issue_read(epoch, generation, self.read_shown(result)),
            Msg::CommentsRead {
                epoch,
                key,
                generation,
                result,
            } => self.comments_read(epoch, &key, generation, result),
            Msg::TransitionsLoaded {
                epoch,
                generation,
                result,
            } => self.transitions_loaded(epoch, generation, result),
            change @ (Msg::TransitionRan { .. }
            | Msg::MoveOfferRead { .. }
            | Msg::StatusRead { .. }
            | Msg::TitleSent { .. }
            | Msg::TitleRead { .. }
            | Msg::ContentSent { .. }
            | Msg::ContentRead { .. }
            | Msg::PropertySent { .. }
            | Msg::PropertyRead { .. }) => self.change_answered(change),
            moved @ Msg::IssuesMoved { .. } => self.backlog_move_answered(moved),
            epic @ (Msg::EpicsOpened { .. }
            | Msg::ProgressCounted { .. }
            | Msg::EpicTypesRead { .. }
            | Msg::NewRowRead { .. }) => self.epics_answered(epic),
            board @ (Msg::BoardListed { .. }
            | Msg::BoardSprintRead { .. }
            | Msg::BoardLoaded { .. }
            | Msg::BoardProjectRead { .. }
            | Msg::BoardFilterRead { .. }
            | Msg::BoardConfigured { .. }) => self.board_answered(board),
            backlog @ (Msg::BacklogListed { .. }
            | Msg::BacklogSprintsRead { .. }
            | Msg::BacklogLoaded { .. }) => self.backlog_answered(backlog),
            attach @ (Msg::CandidateTypesRead { .. }
            | Msg::AttachSent { .. }
            | Msg::MembershipRead { .. }) => self.attach_answered(attach),
            removal @ (Msg::ParentCleared { .. } | Msg::RemovalRead { .. }) => {
                self.removal_answered(removal)
            }
            Msg::IssueLookedUp {
                epoch,
                key,
                serial,
                result,
            } => self.lookup_answered(epoch, &key, serial, result),
            Msg::PaletteSearched {
                epoch,
                serial,
                result,
            } => self.palette_searched(epoch, serial, result),
            create @ (Msg::CreateTypesLoaded { .. }
            | Msg::CreateFieldsLoaded { .. }
            | Msg::PicksLoaded { .. }
            | Msg::LandingLoaded { .. }
            | Msg::IssueCreated { .. }
            | Msg::ChildScreensLoaded { .. }) => self.create_answered(create),
        }
    }

    fn change_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::TransitionRan { epoch, key, result } => {
                self.transition_ran(epoch, key, self.token_hidden(result))
            }
            Msg::MoveOfferRead { epoch, key, result } => {
                self.move_offer_read(epoch, &key, self.token_hidden(result))
            }
            Msg::StatusRead { epoch, key, result } => {
                self.status_read(epoch, &key, self.token_hidden(result))
            }
            Msg::TitleSent { epoch, key, result } => {
                self.title_sent(epoch, &key, self.token_hidden(result))
            }
            Msg::TitleRead { epoch, key, result } => {
                self.title_read(epoch, &key, self.token_hidden(result))
            }
            Msg::ContentSent {
                epoch,
                key,
                field,
                result,
            } => self.content_sent(epoch, &key, &field, self.token_hidden(result)),
            Msg::ContentRead {
                epoch,
                key,
                field,
                result,
            } => self.content_read(epoch, &key, &field, self.token_hidden(result)),
            Msg::PropertySent {
                epoch,
                key,
                field,
                result,
            } => self.property_sent(
                epoch,
                &SaveKey::new(&key, &field),
                self.token_hidden(result),
            ),
            Msg::PropertyRead {
                epoch,
                key,
                field,
                save,
                result,
            } => self.property_read(
                epoch,
                &SaveKey::new(&key, &field),
                save,
                self.token_hidden(result),
            ),
            _ => Vec::new(),
        }
    }

    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    fn in_main(&self, epoch: u64) -> bool {
        self.place == Place::Main && epoch == self.epoch
    }

    fn in_project(&self, epoch: u64, project: &str) -> bool {
        self.in_main(epoch) && self.current.as_deref() == Some(project)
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

    fn post(&mut self, toast: Toast) -> Vec<Cmd> {
        timer(self.messages.post(toast))
    }

    fn toast(&mut self, text: impl Into<String>, kind: MessageKind) -> Vec<Cmd> {
        self.post(Toast::plain(text, kind))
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
        let deleting_for_sign_out = self
            .sign_out_prompt
            .as_ref()
            .and_then(|prompt| prompt.deleting);
        let pending = self.pending_sign_out.take();
        let mut cmds = self.finish_sign_out_copy(pending);
        self.open_sign_in(Some(copy::TOKEN_STOPPED.to_string()), Mark::Token);
        self.active_delete = deleting_for_sign_out;
        self.form.revision += 1;
        self.form.token_reset += 1;
        cmds.push(Cmd::EndSession);
        if let (Some(issued_for), false) = (rejected, removing) {
            cmds.push(Cmd::DeleteToken {
                epoch: self.epoch,
                reason: DeleteReason::Stale,
                issued_for,
            });
        }
        cmds
    }

    fn forget_project_state(&mut self) {
        self.projects = ProjectsState::Loading;
        self.current = None;
        self.issues = None;
        self.memories.clear();
        self.filters.reset();
        self.forget_people();
        self.forget_values();
        self.board_filters = BoardFilters::default();
        self.pane = None;
        self.create = None;
        self.last_created = None;
        self.highlight = None;
        self.view = ViewKind::default();
        self.epics = None;
        self.epic_memories.clear();
        self.board = None;
        self.board_memories.clear();
        self.selection = Selection::default();
        self.epic_highlight = None;
        self.epic_pane = None;
        self.epic_kinds.clear();
        self.standard_types.clear();
        self.held_epics.clear();
        self.create_return = None;
        self.nav = None;
        self.settings = None;
    }

    fn open_sign_in(&mut self, error: Option<String>, mark: Mark) {
        self.epoch += 1;
        self.place = Place::SignIn;
        self.session = None;
        self.signing_out = false;
        self.forget_project_state();
        self.pending = None;
        self.restore_project = None;
        self.forget_saves();
        self.messages.clear();
        self.kept_copy.signed_out();
        self.active_delete = None;
        self.sign_out_prompt = None;
        self.sign_out_return = None;
        self.pending_sign_out = None;
        self.form.error = error;
        self.form.mark = mark;
        self.form.checking = false;
    }

    fn forget_saves(&mut self) {
        self.changes.clear();
        self.card_moves.clear();
        self.board_runs.clear();
        self.backlog_moves.clear();
        self.move_runs.clear();
        self.title_saves.clear();
        self.content_saves.clear();
        self.property_saves.clear();
        self.parent_moves.clear();
        self.child_focus = None;
        self.kept.clear();
        self.jira_reads.clear();
        self.unread_parents.clear();
        self.opened_epics.clear();
        self.save_starts.clear();
        self.left.clear();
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
        self.kept_copy.signed_in(site.as_str());
        self.session = Some(Session {
            site,
            email,
            persist,
            token,
        });
        self.forget_project_state();
        self.forget_saves();
        self.board_choices.clear();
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
                if let Some(folder) = &config.copy_folder {
                    self.copy_serial += 1;
                    self.kept_copy = KeptCopy::On(Box::new(Keeping::new(
                        self.copy_serial,
                        folder.clone(),
                        config.site.clone(),
                        false,
                    )));
                }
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
                let credentials = pending.credentials.clone();
                vec![Cmd::SaveSignIn {
                    copy_folder: self.kept_copy.folder_for(credentials.site.as_str()),
                    credentials,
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
                self.board_choices = config.boards;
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
            if let Some(PendingSignOut::DeleteWithBanner(Some(banner))) =
                self.pending_sign_out.take()
            {
                self.copy_delete_banner = Some(banner);
            }
            return self.toast(copy::SIGN_OUT_REFUSED, MessageKind::Failure);
        }
        let pending = self.pending_sign_out.take();
        let mut cmds = self.finish_sign_out_copy(pending);
        if let Some(session) = self.session.clone() {
            self.form.site = session.site.field_form();
            self.form.email = session.email;
        }
        self.open_sign_in(None, Mark::None);
        self.form.revision += 1;
        cmds.push(Cmd::EndSession);
        cmds.extend(self.toast(copy::SIGNED_OUT, MessageKind::Confirmation));
        cmds
    }

    #[allow(clippy::too_many_lines)]
    fn intent(&mut self, intent: Intent) -> Vec<Cmd> {
        if self.sign_out_prompt.is_some()
            && !matches!(
                intent,
                Intent::CancelSignOut
                    | Intent::KeepCopyAndSignOut
                    | Intent::DeleteCopyAndSignOut
                    | Intent::FolderPicked { .. }
                    | Intent::BrowserFailed { .. }
            )
        {
            return Vec::new();
        }
        match intent {
            intent if self.epics_view_takes(&intent) => self.epics_intent(intent),
            intent @ (Intent::ShowView { .. }
            | Intent::Refresh
            | Intent::RetryEpicProgress
            | Intent::SelectEpic { .. }
            | Intent::OpenEpicCreate { .. }
            | Intent::OpenCreatedEpic { .. }
            | Intent::OpenChildCreate { .. }
            | Intent::OpenCreatedChild { .. }) => self.epics_intent(intent),
            Intent::Board(intent) => self.board_intent(intent),
            intent @ (Intent::OpenAttachPicker
            | Intent::MoveAttachHighlight { .. }
            | Intent::HighlightCandidate { .. }
            | Intent::ChooseAttachHighlight
            | Intent::ChooseAttachRow { .. }
            | Intent::CloseAttachPicker
            | Intent::SetCandidateText { .. }
            | Intent::ClearCandidateText
            | Intent::TryCandidatesAgain) => self.attach_intent(intent),
            Intent::RemoveChild { key, keyboard } => self.remove_child(&key, keyboard),
            Intent::OpenRowEpic { row, epic } => self.open_row_epic(&row, &epic),
            Intent::OpenPaneEpic { epic } => self.open_pane_epic(&epic),
            Intent::OpenChild { key } => self.open_child(&key),
            Intent::SignIn { site, email, token } => self.sign_in(&site, &email, &token),
            Intent::OpenTokenLink => vec![Cmd::OpenUrl(copy::TOKEN_URL.to_string())],
            Intent::SelectProject { key } => self.choose_project(&key),
            Intent::RetryProjects => self.retry_projects(),
            Intent::RetryIssues => self.retry_issues(),
            Intent::ToggleShowDone => self.toggle_show_done(),
            Intent::SetFilterText { text } => self.set_filter_text(&text),
            Intent::ClearFilters => self.clear_filters(),
            intent @ (Intent::LoadMore { .. }
            | Intent::RetryList { .. }
            | Intent::TryFilterAgain
            | Intent::ToggleTypeList
            | Intent::CloseTypeList
            | Intent::ClearTypes
            | Intent::ToggleAssigneeList
            | Intent::CloseAssigneeList
            | Intent::TickPerson { .. }
            | Intent::FindPerson { .. }
            | Intent::ClearPeople
            | Intent::TickType { .. }) => self.list_intent(&intent),
            Intent::TogglePill { pill } => self.toggle_pill(pill),
            Intent::ToggleValue { pill, token } => self.toggle_value(pill, &token),
            Intent::SetPillSearch { text } => self.set_pill_search(&text),
            Intent::MoveValueHighlight { down } => self.move_value_highlight(down),
            Intent::ToggleHighlightedValue => self.toggle_highlighted_value(),
            Intent::HighlightValue { token } => self.highlight_value(&token),
            Intent::ClosePill => self.close_pill(),
            Intent::SetLabelMode { mode } => self.set_label_mode(mode),
            Intent::ClearPill { pill } => self.clear_pill(pill),
            Intent::RemovePill { pill } => self.remove_pill(pill),
            Intent::TryPillAgain { pill } => self.try_pill_again(pill),
            Intent::TickLabel { label } => self.tick_label(&label),
            Intent::ToggleGroup { id } => self.toggle_group(&id),
            Intent::SelectIssue { key } => self.select_issue(&key),
            Intent::HighlightNext => self.move_highlight(true),
            Intent::HighlightPrevious => self.move_highlight(false),
            Intent::OpenHighlighted => self.open_highlighted(),
            Intent::ClosePane => self.clear_detail(),
            intent @ (Intent::RetryIssue | Intent::RetryComments) => self.retry_read(&intent),
            Intent::ToggleEmptyFields => self.toggle_empty_fields(),
            intent @ (Intent::StartTitleEdit { .. }
            | Intent::SetTitleText { .. }
            | Intent::SubmitTitle { .. }
            | Intent::CancelTitleEdit { .. }
            | Intent::StartContentEdit { .. }
            | Intent::SetContentText { .. }
            | Intent::ChooseContentTab { .. }
            | Intent::SubmitContent { .. }
            | Intent::CancelContentEdit { .. }) => self.edit_intent(intent),
            intent @ (Intent::OpenProperty { .. }
            | Intent::OpenLead { .. }
            | Intent::SetPropertySearch { .. }
            | Intent::MovePropertyHighlight { .. }
            | Intent::ChoosePropertyHighlight
            | Intent::ChoosePropertyRow { .. }
            | Intent::RetryPropertyList
            | Intent::ClosePropertyControl
            | Intent::SetPropertyText { .. }
            | Intent::SubmitProperty { .. }
            | Intent::CancelProperty { .. }) => self.property_intent(intent),
            Intent::RetryTransitions => self.retry_transitions(),
            Intent::PickStatus { key, status_id } => self.pick_status(&key, &status_id),
            Intent::OpenInBrowser { key } => self.open_in_browser(&key),
            Intent::OpenLink { url } => self.open_link(url),
            Intent::BrowserFailed { url } => self.browser_failed(&url),
            Intent::DismissMessage => timer(self.messages.dismiss()),
            intent @ (Intent::OpenCreate
            | Intent::CloseCreate
            | Intent::ChooseCreateType { .. }
            | Intent::SetCreateSummary { .. }
            | Intent::SetCreateDescription { .. }
            | Intent::SetCreateFieldText { .. }
            | Intent::ChooseCreateOption { .. }
            | Intent::ToggleCreateOption { .. }
            | Intent::OpenCreateList { .. }
            | Intent::CloseCreateList
            | Intent::SetCreateListSearch { .. }
            | Intent::RetryCreateList
            | Intent::ClearCreateList
            | Intent::MoveCreateListHighlight { .. }
            | Intent::ChooseCreateListHighlight
            | Intent::ChooseCreateListRow { .. }
            | Intent::SubmitCreate
            | Intent::RetryCreateRead
            | Intent::OpenCreated { .. }) => self.create_intent(intent),
            intent @ (Intent::SignOut
            | Intent::CancelSignOut
            | Intent::KeepCopyAndSignOut
            | Intent::DeleteCopyAndSignOut
            | Intent::Palette(_)) => self.window_intent(intent),
            intent @ (Intent::OpenSettings
            | Intent::CloseSettings
            | Intent::PressKeepCopy
            | Intent::ChooseFolder
            | Intent::FolderPicked { .. }) => self.settings_intent(intent),
        }
    }

    fn window_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        match intent {
            Intent::Palette(intent) => self.palette_intent(intent),
            Intent::SignOut => self.trigger_sign_out(SignOutReturnTarget::Sidebar),
            Intent::CancelSignOut => self.cancel_sign_out(),
            Intent::KeepCopyAndSignOut => self.keep_copy_and_sign_out(),
            Intent::DeleteCopyAndSignOut => self.delete_copy_and_sign_out(),
            _ => Vec::new(),
        }
    }

    fn epics_view_takes(&self, intent: &Intent) -> bool {
        self.view == ViewKind::Epics && epic_list::takes(intent)
    }

    fn edit_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        match intent {
            Intent::StartTitleEdit { .. }
            | Intent::SetTitleText { .. }
            | Intent::SubmitTitle { .. }
            | Intent::CancelTitleEdit { .. } => self.title_intent(intent),
            _ => self.content_intent(intent),
        }
    }

    fn content_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        match intent {
            Intent::StartContentEdit { key, field } => {
                self.start_content_edit(&key, &field);
                Vec::new()
            }
            Intent::SetContentText { key, field } => {
                self.set_content_text(&key, &field);
                Vec::new()
            }
            Intent::ChooseContentTab {
                key,
                field,
                tab,
                text,
            } => {
                self.choose_content_tab(&key, &field, tab, text);
                Vec::new()
            }
            Intent::SubmitContent { key, field, text } => self.submit_content(&key, &field, text),
            Intent::CancelContentEdit { key, field } => {
                self.cancel_content_edit(&key, &field);
                Vec::new()
            }
            _ => Vec::new(),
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

    fn trigger_sign_out(&mut self, return_focus: SignOutReturnTarget) -> Vec<Cmd> {
        if self.place != Place::Main
            || self.signing_out
            || self.sign_out_prompt.is_some()
            || self.session.is_none()
        {
            return Vec::new();
        }
        self.sign_out_return = None;
        self.pending_pick = None;
        if let Some(keeping) = self.kept_copy.keeping() {
            self.sign_out_prompt = Some(SignOutPrompt {
                folder: keeping.folder().to_path_buf(),
                return_focus,
                deleting: None,
            });
            return Vec::new();
        }
        self.begin_sign_out(None)
    }

    fn cancel_sign_out(&mut self) -> Vec<Cmd> {
        let Some(prompt) = self
            .sign_out_prompt
            .take_if(|prompt| prompt.deleting.is_none())
        else {
            return Vec::new();
        };
        self.sign_out_return_serial += 1;
        self.sign_out_return = Some(SignOutReturn {
            serial: self.sign_out_return_serial,
            target: prompt.return_focus,
        });
        Vec::new()
    }

    fn keep_copy_and_sign_out(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main || self.signing_out {
            return Vec::new();
        }
        if self
            .sign_out_prompt
            .take_if(|prompt| prompt.deleting.is_none())
            .is_none()
        {
            return Vec::new();
        }
        self.begin_sign_out(Some(PendingSignOut::Keep))
    }

    fn begin_sign_out(&mut self, pending: Option<PendingSignOut>) -> Vec<Cmd> {
        let Some(session) = self.session.clone() else {
            return Vec::new();
        };
        if self.place != Place::Main || self.signing_out {
            return Vec::new();
        }
        if !session.persist {
            let mut cmds = self.finish_sign_out_copy(pending);
            self.form.site = session.site.field_form();
            self.form.email = session.email;
            self.open_sign_in(None, Mark::None);
            self.form.revision += 1;
            cmds.push(Cmd::EndSession);
            return cmds;
        }
        self.signing_out = true;
        self.pending_sign_out = pending;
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

    fn persist_choice(&self, project: &str) -> Vec<Cmd> {
        self.saved_config(Some(project.to_string()))
            .map(Cmd::SaveConfig)
            .into_iter()
            .collect()
    }

    fn saved_config(&self, last_project: Option<String>) -> Option<Config> {
        let session = self.session.as_ref().filter(|session| session.persist)?;
        Some(Config {
            site: session.site.as_str().to_string(),
            email: session.email.clone(),
            last_project,
            last_view: Some(View::Issues),
            copy_folder: self.kept_copy.folder_for(session.site.as_str()),
            boards: self.board_choices.clone(),
        })
    }

    fn without_token(&self, line: String) -> String {
        match &self.session {
            Some(session) if !session.token.is_blank() => {
                line.replace(session.token.expose(), copy::TOKEN_HIDDEN)
            }
            _ => line,
        }
    }

    fn token_hidden<T>(&self, result: Result<T, JiraError>) -> Result<T, JiraError> {
        let hidden = |line: String| self.without_token(line);
        let fields = |fields: Vec<FieldError>| {
            fields
                .into_iter()
                .map(|field| FieldError {
                    text: hidden(field.text),
                    ..field
                })
                .collect()
        };
        result.map_err(|error| match error {
            JiraError::Status {
                code,
                messages,
                fields: refused,
            } => JiraError::Status {
                code,
                messages: messages.into_iter().map(hidden).collect(),
                fields: fields(refused),
            },
            JiraError::RateLimited {
                retry_after,
                messages,
                fields: refused,
            } => JiraError::RateLimited {
                retry_after,
                messages: messages.into_iter().map(hidden).collect(),
                fields: fields(refused),
            },
            JiraError::Plain { code, line } => JiraError::Plain {
                code,
                line: hidden(line),
            },
            JiraError::Decode(line) => JiraError::Decode(hidden(line)),
            unspoken @ (JiraError::Unreachable | JiraError::NoSuchHost) => unspoken,
        })
    }

    fn read_shown<T>(&self, result: Result<T, JiraError>) -> Result<T, String> {
        result.map_err(|error| self.without_token(copy::http_line(&error, Messages::First)))
    }

    fn issue_read(
        &mut self,
        epoch: u64,
        generation: u64,
        result: Result<IssueDetail, String>,
    ) -> Vec<Cmd> {
        let Some(key) = self
            .live_pane(epoch, generation)
            .map(|pane| pane.key.clone())
        else {
            return Vec::new();
        };
        let kind = if self.pane_shows(&key) {
            PaneKind::Epic
        } else {
            PaneKind::Issue
        };
        let unseen = match result {
            Ok(_) => self.left.take(&key),
            Err(_) => Vec::new(),
        };
        let Some(pane) = self.live_pane(epoch, generation) else {
            return Vec::new();
        };
        let asked = pane.read_asked;
        let fresh = result.as_ref().ok().map(|detail| {
            let patch = RowPatch {
                summary: Some(detail.fields.summary.clone()),
                values: [PRIORITY_ID, ASSIGNEE_ID]
                    .into_iter()
                    .filter_map(|field| RowValue::of(field, detail.fields.values.get(field)?))
                    .collect(),
                ..RowPatch::default()
            };
            (patch, updated_of(detail))
        });
        let priorities: Vec<AllowedValue> = result
            .iter()
            .flat_map(|detail| &detail.editmeta.fields)
            .filter(|field| field.id == PRIORITY_ID)
            .flat_map(|field| field.allowed_values.clone())
            .collect();
        let mut kept = None;
        match result {
            Ok(detail) => {
                pane.failures.extend(unseen);
                if let Some(kind) = issue_type_of(&detail) {
                    pane.crumb.issue_type = Some(kind);
                }
                if !pane.retitle.kept {
                    pane.title = Some(detail.fields.summary.clone());
                }
                if !pane.status_confirmed {
                    pane.status = detail.fields.status.clone();
                }
                let mut loaded = Loaded::read(&detail, kind);
                pane.updated = pane.updated.max(updated_of(&detail));
                for (field, ended) in &pane.ended_content {
                    if ended.over_read {
                        loaded.set_content(field, ended.doc.as_ref());
                    }
                }
                for (field, value) in &pane.ended_props {
                    loaded.set_value(field, value.clone());
                }
                if let Some(value) = &pane.ended_sprint {
                    loaded.set_sprint(value.clone());
                }
                kept = issue_type_of(&detail).map(|kind| (kind, loaded.screen.leads()));
                pane.read = ReadState::Done(Box::new(loaded));
            }
            Err(line) => pane.read = ReadState::Failed(line),
        }
        if let Some((project, _)) = key.rsplit_once('-') {
            self.learn_priorities(project, &priorities);
            let saved = self
                .kept
                .get(&key)
                .and_then(|ends| Kept::merged_since(ends, asked));
            if let (Some((fresh, seen)), Some(memory)) = (fresh, self.memories.get_mut(project)) {
                memory.offer_parked(&key, &fresh, seen);
                if let Some(saved) = saved {
                    memory.patch_parked(&key, &saved);
                }
            }
        }
        if let (Some((kind, leads)), Some(project)) = (kept, self.current.clone()) {
            self.kept_screens.keep(&project, &kind, leads);
        }
        self.settle_pending_pick(generation)
    }

    fn retry_issue(&mut self) -> Vec<Cmd> {
        let asked = self.generation + 1;
        let Some((epoch, pane)) = self.open_pane() else {
            return Vec::new();
        };
        if !matches!(pane.read, ReadState::Failed(_)) {
            return Vec::new();
        }
        pane.read_asked = asked;
        pane.read = ReadState::Loading;
        pane.reveal = false;
        pane.status_confirmed = false;
        pane.retitle.kept = false;
        pane.ended_content.clear();
        pane.control = None;
        pane.ended_props.clear();
        pane.ended_sprint = None;
        pane.sprint_fixed = false;
        let read = Cmd::ReadIssue {
            epoch,
            key: pane.key.clone(),
            generation: pane.generation,
        };
        self.next_generation();
        self.bump_navigated();
        let mut cmds = vec![read];
        cmds.extend(self.start_comments());
        cmds
    }

    fn toggle_empty_fields(&mut self) -> Vec<Cmd> {
        if self.counts_an_empty_field(ContentSave::counts_as_empty)
            && let Some(pane) = self.pane.as_mut()
        {
            pane.reveal = !pane.reveal;
            if !pane.reveal && pane.hides_its_input() {
                pane.control = None;
            }
        }
        Vec::new()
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
        if self.place != Place::Main || self.card_moves.contains(key) {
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
        let blocking = offered.blocking_names();
        if !blocking.is_empty() {
            if !self.pane_shows(key) {
                return self.screen_stop(key, &offered.status.name, &blocking);
            }
            let text = copy::epic_screen_fields(key, &offered.status.name, &blocking);
            return self.post(Toast::finish(text, key));
        }
        if self.changes.contains(key) {
            return Vec::new();
        }
        self.restart_save(key, STATUS_ID);
        self.send_transition(key, offered)
    }

    fn send_transition(&mut self, key: &str, offered: Offered) -> Vec<Cmd> {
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
        if self.card_moves.contains(&key) {
            return self.move_written(&key, result);
        }
        match result {
            Ok(()) => vec![Cmd::ReadStatus { epoch, key }],
            Err(error) => {
                let epic = self.saved_as_epic(&key, STATUS_ID);
                let change = self.changes.end(&key);
                self.refused_save(
                    &key,
                    STATUS_ID,
                    copy::STATUS_LABEL,
                    &error,
                    Messages::First,
                    LineShown::WhereLeft,
                );
                self.settle_left(&key);
                let refused = change.as_ref().and_then(|change| {
                    let names = change.refused_names(&error)?;
                    Some((&change.chosen.name, names))
                });
                let mut cmds = match refused {
                    Some((status, names)) => {
                        if epic {
                            let text = copy::epic_change_refused_fields(&key, status, &names, 400);
                            let at = self.next_generation();
                            self.post(Toast::finish(text, &key).about(&key, at))
                        } else {
                            self.screen_stop(&key, status, &names)
                        }
                    }
                    _ if epic => copy::not_saved(&key, STATUS_ID, copy::STATUS_LABEL, &error)
                        .map_or_else(Vec::new, |text| self.save_failed(&key, text)),
                    _ => self.toast(copy::change_refused(&key, &error), MessageKind::Failure),
                };
                cmds.extend(self.reload_offer(&key));
                cmds
            }
        }
    }

    fn screen_stop(&mut self, key: &str, status: &str, names: &[&str]) -> Vec<Cmd> {
        self.post(Toast::browse(copy::screen_fields(key, status, names), key))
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

    fn browser_failed(&mut self, url: &str) -> Vec<Cmd> {
        if let Some(dialog) = self
            .create
            .as_mut()
            .filter(|dialog| dialog.handed.iter().any(|handed| handed == url))
        {
            if dialog.last_address.as_deref() == Some(url) {
                dialog.browser_failed = true;
            }
            return Vec::new();
        }
        self.post(Toast::dismissable(
            copy::browser_failed(url),
            copy::BROWSER_FAILURE_TIME,
        ))
    }

    fn open_in_browser(&mut self, key: &str) -> Vec<Cmd> {
        let Some(session) = self.session.as_ref().filter(|_| self.place == Place::Main) else {
            return Vec::new();
        };
        let open = Cmd::OpenUrl(session.site.url(&format!("/browse/{key}")));
        let mut cmds = timer(self.messages.dismiss_finish(key));
        cmds.push(open);
        cmds
    }

    fn open_link(&self, url: String) -> Vec<Cmd> {
        if self.session.is_none() || self.place != Place::Main || !is_web_address(&url) {
            return Vec::new();
        }
        vec![Cmd::OpenUrl(url)]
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
        if self.card_moves.contains(key) {
            return self.move_read_back(key, result);
        }
        let change = self.changes.end(key);
        self.settle_left(key);
        let mut cmds = self.reread_epics_after(key, STATUS_ID);
        match result {
            Err(error) => {
                if let Some(change) = change.filter(|_| self.saved_as_epic(key, STATUS_ID)) {
                    cmds.extend(self.status_confirmed(key, change.chosen, self.now));
                }
                cmds.extend(self.toast(copy::unconfirmed(key, &error), MessageKind::Failure));
            }
            Ok(read) => {
                let updated = parse_jira_time(&read.fields.updated).unwrap_or(self.now);
                cmds.extend(self.status_confirmed(key, read.fields.status, updated));
            }
        }
        cmds.extend(self.reload_offer(key));
        cmds
    }

    fn status_confirmed(&mut self, key: &str, status: Status, updated: i64) -> Vec<Cmd> {
        for memory in self.memories.values_mut() {
            memory.set_status(key, &status, Some(updated));
        }
        let patch = RowPatch {
            status: Some(status.clone()),
            updated: Some(format_jira_time(updated)),
            ..RowPatch::default()
        };
        self.keep(key, patch);
        if let Some(pane) = self.pane.as_mut().filter(|pane| pane.key == key) {
            pane.status = status;
            pane.status_confirmed = true;
        }
        self.write_confirmed(key, STATUS_ID, updated)
    }

    fn shown_status(&self, key: &str, real: &Status) -> String {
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
            Place::Main => {
                let mut main = self.main_view();
                main.palette = self.palette_view(&main);
                Screen::Main(Box::new(main))
            }
        };
        let copy_delete_banner = match self.place {
            Place::Checking => None,
            Place::SignIn | Place::Main => {
                self.copy_delete_banner
                    .as_ref()
                    .map(|banner| CopyDeleteBannerView {
                        serial: banner.serial,
                        text: banner.text.clone(),
                    })
            }
        };
        Snapshot {
            screen,
            message: self.messages.view(),
            copy_delete_banner,
        }
    }

    fn reads_held(&self, project: &str) -> (bool, bool) {
        let issues = self.memories.get(project);
        let board = self.board_memories.get(project);
        let types = issues.is_some_and(|memory| memory.types.is_some())
            || board.is_some_and(|memory| memory.types.is_some());
        let statuses = issues.is_some() || board.is_some_and(|memory| memory.statuses.is_some());
        (types, statuses)
    }

    fn project_id(&self, key: &str) -> Option<String> {
        match &self.projects {
            ProjectsState::Loaded(list) => list
                .iter()
                .find(|project| project.key == key)
                .map(|project| project.id.clone()),
            _ => None,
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
        let listed = matches!(self.projects, ProjectsState::Loaded(_));
        let issues = self
            .issues
            .as_ref()
            .filter(|_| listed)
            .map(|load| self.issues_view(load));
        let pane = self.pane.as_ref().map(|pane| self.pane_view(pane));
        let epics = self
            .epics
            .as_ref()
            .filter(|_| listed)
            .map(|load| self.epics_view(load));
        let board = self.board.as_ref().filter(|_| listed);
        let nav = self.nav_view();
        let header = match (&self.projects, self.current.as_deref()) {
            (ProjectsState::Loaded(list), Some(key)) => list
                .iter()
                .find(|project| project.key == key)
                .map(|project| HeaderView {
                    key: project.key.clone(),
                    name: project.name.clone(),
                    view: self.view,
                    sync: self.view_indicator(),
                    refresh: self.view_indicator().is_some()
                        || (self.view == ViewKind::Issues && self.issues.is_some()),
                    board_line: board.and_then(|load| self.header_board_line(load)),
                    tabs: board.and_then(|load| self.tabs_view(load)),
                }),
            _ => None,
        };
        MainView {
            view: self.view,
            projects,
            header,
            issues,
            pane,
            epics,
            board: board
                .filter(|load| load.tab == BoardTab::Board)
                .map(|load| self.board_view(load)),
            backlog: board
                .filter(|load| load.tab == BoardTab::Backlog)
                .map(|load| self.backlog_view(load)),
            create: self.create.as_ref().map(Self::create_view),
            create_return: self.create_return.clone(),
            settings: self.settings_view(),
            settings_return: self.settings_return,
            sign_out_prompt: self.sign_out_prompt.as_ref().map(|prompt| {
                let shown =
                    crate::state::kept_copy::shown_path(&prompt.folder, self.home.as_deref());
                SignOutPromptView {
                    title: copy::sign_out_prompt_title(&shown),
                    deleting: prompt.deleting.is_some(),
                }
            }),
            sign_out_return: self.sign_out_return.clone(),
            signing_out: self.signing_out,
            nav,
            palette: None,
        }
    }

    fn view_indicator(&self) -> Option<Indicator> {
        match self.view {
            ViewKind::Issues => None,
            ViewKind::Epics => self.epics_indicator(),
            ViewKind::Board => self.board_indicator(),
        }
    }

    fn pane_view(&self, pane: &Pane) -> PaneView {
        let moving = self.card_moves.contains(&pane.key);
        let changing = moving || self.changes.contains(&pane.key);
        let epic = self.epic_pane.as_ref().filter(|epic| epic.key == pane.key);
        let saving = if epic.is_some() {
            moving || self.saves_running(&pane.key)
        } else {
            changing || self.property_saving(&pane.key)
        };
        let body = match &pane.read {
            ReadState::Loading => PaneBody::Loading,
            ReadState::Failed(text) => PaneBody::Failed(text.clone()),
            ReadState::Done(loaded) => PaneBody::Shown {
                description: Box::new(self.content_view(pane, &loaded.description)),
                properties: self.properties_view(pane, loaded),
                paragraphs: self.paragraph_views(pane, &loaded.paragraphs),
                comments: self.comments_view(pane),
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
                                disabled: changing,
                            }
                        }
                    }
                },
            },
        };
        let saving_title = self.title_saves.contains(&pane.key);
        let title = self
            .shown_title(pane)
            .filter(|_| epic.is_none() || !self.withheld(pane));
        let title_control = title::control(pane, saving_title, title.as_deref());
        PaneView {
            key: pane.key.clone(),
            crumb: CrumbView {
                project: pane.crumb.project.clone(),
                issue_type: pane.crumb.issue_type.clone(),
                key: pane.key.clone(),
            },
            title,
            title_control,
            note: pane.retitle.reread.then(|| copy::REREAD.to_string()),
            status: self.shown_status(&pane.key, &pane.status),
            saving,
            held: self.held_content(pane),
            epic: match &pane.read {
                ReadState::Done(loaded) => self.pane_epic(pane, loaded),
                ReadState::Loading | ReadState::Failed(_) => None,
            },
            failures: pane
                .failures
                .iter()
                .map(|failure| failure.line.clone())
                .collect(),
            epic_parts: epic.map(|epic| self.epic_parts(pane, epic)),
            status_ask: pane.status_ask,
            body,
        }
    }
}

mod attach;
mod attach_search;
mod backlog;
mod backlog_move;
mod board;
mod board_filters;
mod board_lists;
mod board_move;
mod board_search;
mod card_move;
mod comment;
mod content_edit;
mod copy_hooks;
mod create;
mod create_fields;
mod epic_list;
mod go_to_issue;
mod issue_list;
mod issue_lists;
mod issue_values;
mod jira_time;
mod kept_copy;
mod list_end;
mod membership;
mod navigate;
mod option_list;
mod palette;
mod people;
mod pills;
mod properties;
mod property_edit;
mod remove;
mod selection;
mod settings;
mod sprint_move;
mod title;

#[cfg(test)]
mod tests;
