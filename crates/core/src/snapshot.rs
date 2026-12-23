use std::borrow::Cow;

use crate::state::field_kind::FieldKind;
use crate::state::refused_filter::LineSource;
use adf::DescriptionView;

pub use crate::state::content_edit::{OpenedBy, Tab};
pub use crate::state::properties::{Lead, Reading};

pub use crate::state::groups::{Category, ListKind};
pub use crate::state::value_filters::{EpicGroup, LabelMode, Pill};

pub use crate::state::create::{DESCRIPTION_TARGET, SUBMIT_TARGET, SUMMARY_TARGET};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyDeleteBannerView {
    pub serial: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub screen: Screen,
    pub message: Option<MessageView>,
    pub copy_delete_banner: Option<CopyDeleteBannerView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    Checking,
    SignIn(SignInView),
    Main(Box<MainView>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInView {
    pub site: String,
    pub email: String,
    pub error: Option<String>,
    pub site_marked: bool,
    pub token_marked: bool,
    pub checking: bool,
    pub form_revision: u64,
    pub token_reset: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignOutPromptView {
    pub title: String,
    pub deleting: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignOutReturnTarget {
    Sidebar,
    Control(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignOutReturn {
    pub serial: u64,
    pub target: SignOutReturnTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    Confirmation,
    Failure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageView {
    pub text: String,
    pub kind: MessageKind,
    pub browse: Option<String>,
    pub browse_label: String,
    pub dismiss: bool,
    pub open: Option<Opens>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    Issue(String),
    Epic {
        project: String,
        key: String,
    },
    Child {
        project: String,
        view: ViewKind,
        epic: String,
        key: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateReturn {
    pub serial: u64,
    pub opener: Option<String>,
    pub created: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ViewKind {
    #[default]
    Issues,
    Epics,
    Board,
}

impl ViewKind {
    pub const ALL: [ViewKind; 3] = [ViewKind::Issues, ViewKind::Epics, ViewKind::Board];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Issues => crate::copy::ISSUES,
            Self::Epics => crate::copy::EPICS,
            Self::Board => crate::copy::BOARD,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BoardTab {
    #[default]
    Board,
    Backlog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SectionKey {
    Sprint(u64),
    Backlog,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainView {
    pub view: ViewKind,
    pub projects: ProjectsView,
    pub header: Option<HeaderView>,
    pub issues: Option<IssuesView>,
    pub pane: Option<PaneView>,
    pub epics: Option<EpicsView>,
    pub board: Option<BoardView>,
    pub backlog: Option<BacklogView>,
    pub create: Option<CreateView>,
    pub create_return: Option<CreateReturn>,
    pub signing_out: bool,
    pub nav: Option<NavView>,
    pub palette: Option<PaletteView>,
    pub settings: Option<SettingsView>,
    pub settings_return: u64,
    pub sign_out_prompt: Option<SignOutPromptView>,
    pub sign_out_return: Option<SignOutReturn>,
}

impl MainView {
    #[must_use]
    pub fn pane_open(&self) -> bool {
        self.nav.is_some() || self.settings.is_some()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsTarget {
    #[default]
    Keep,
    Choose,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsFocus {
    pub serial: u64,
    pub target: SettingsTarget,
    pub pressed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsView {
    pub on: bool,
    pub busy: bool,
    pub deleting: bool,
    pub folder: String,
    pub write_failed: Option<String>,
    pub refusal: Option<String>,
    pub focus: SettingsFocus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavView {
    pub serial: u64,
    pub navigated: bool,
    pub palette: bool,
    pub origin_id: String,
    pub origin_row: String,
    pub back: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeOption {
    pub id: String,
    pub name: String,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateView {
    pub revision: u64,
    pub heading: String,
    pub outcome: Option<String>,
    pub project_key: String,
    pub project_name: String,
    pub line: String,
    pub types: Vec<TypeOption>,
    pub none: Option<String>,
    pub loading: bool,
    pub load_error: Option<String>,
    pub fields: Option<FieldList>,
    pub list: Option<ListView>,
    pub values_revision: u64,
    pub focus: Option<(u64, String)>,
    pub description_visible: bool,
    pub mark: Option<String>,
    pub description_mark: Option<String>,
    pub landing: Option<String>,
    pub error: Option<String>,
    pub browser_note: Option<String>,
    pub submit: Submit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldList {
    pub header: String,
    pub rows: Vec<FieldRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldRow {
    pub id: String,
    pub name: String,
    pub required: bool,
    pub control: FieldControl,
    pub mark: Option<String>,
    pub stop: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Number,
    Date,
    Text,
    Url,
}

impl LineKind {
    #[must_use]
    pub const fn of(kind: FieldKind) -> Self {
        match kind {
            FieldKind::Number => Self::Number,
            FieldKind::Date => Self::Date,
            FieldKind::Url => Self::Url,
            FieldKind::Priority
            | FieldKind::Select
            | FieldKind::MultiSelect
            | FieldKind::Radio
            | FieldKind::Checkbox
            | FieldKind::Text
            | FieldKind::Paragraph
            | FieldKind::Person
            | FieldKind::People
            | FieldKind::Labels
            | FieldKind::Components
            | FieldKind::Versions
            | FieldKind::Parent
            | FieldKind::Sprint
            | FieldKind::Locked => Self::Text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionView {
    pub token: String,
    pub label: String,
    pub chosen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldControl {
    Bare,
    Locked,
    Epic {
        key: String,
        summary: String,
    },
    Picker {
        multi: bool,
        text: String,
        detail: Option<String>,
        open: bool,
        defaulted: bool,
    },
    Radio(Vec<OptionView>),
    Checkbox(Vec<OptionView>),
    Line {
        kind: LineKind,
        text: String,
    },
    Paragraph {
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRowView {
    pub token: String,
    pub label: String,
    pub detail: Option<String>,
    pub chosen: bool,
    pub highlighted: bool,
    pub group: Option<RowGroup>,
    pub issue: Option<IssueOption>,
    pub trailing: Option<Trailing>,
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListNote {
    pub id: &'static str,
    pub text: String,
    pub kind: NoteKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteKind {
    Busy,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trailing {
    Shortcut(String),
    Key(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Commands,
    Projects,
    Issues,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaletteContext {
    pub focused: Option<String>,
    pub row: Option<String>,
    pub card: Option<String>,
    pub filter_box: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteIntent {
    Open {
        context: PaletteContext,
        mode: PaletteMode,
    },
    Chord {
        mode: PaletteMode,
    },
    Close,
    Search {
        text: String,
        revision: u64,
    },
    Step {
        down: bool,
    },
    ChooseHighlighted,
    Choose {
        token: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteView {
    pub mode: PaletteMode,
    pub placeholder: &'static str,
    pub list: ListView,
    pub origin: Option<String>,
    pub revision: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowGroup {
    pub id: &'static str,
    pub name: Cow<'static, str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueOption {
    pub issue_type: Option<String>,
    pub key: String,
    pub summary: String,
    pub status: Option<String>,
    pub from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct ListView {
    pub field: String,
    pub name: String,
    pub multi: bool,
    pub radio: bool,
    pub title: Option<String>,
    pub search_label: String,
    pub rows: Vec<ListRowView>,
    pub nothing: Option<String>,
    pub loading: bool,
    pub loading_label: &'static str,
    pub error: Option<String>,
    pub spaces: Option<String>,
    pub footer: Option<ListFooter>,
    pub hint: String,
    pub notes: Vec<ListNote>,
    pub selects_highlight: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListFooter {
    pub text: String,
    pub clear: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Submit {
    Unavailable,
    Available,
    Browser,
    Busy,
}

impl CreateView {
    #[must_use]
    pub fn can_create(&self) -> bool {
        matches!(self.submit, Submit::Available | Submit::Browser)
    }

    #[must_use]
    pub fn browser(&self) -> bool {
        self.submit == Submit::Browser
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        self.submit == Submit::Busy
    }

    #[must_use]
    pub fn neighbour(&self, id: &str, forward: bool) -> Option<String> {
        let at = self.types.iter().position(|kind| kind.id == id)?;
        let count = self.types.len();
        let next = if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        };
        (next != at).then(|| self.types[next].id.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderView {
    pub key: String,
    pub name: String,
    pub view: ViewKind,
    pub sync: Option<Indicator>,
    pub refresh: bool,
    pub board_line: Option<BoardLineView>,
    pub tabs: Option<TabsView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabsView {
    pub selected: BoardTab,
    pub backlog: Option<BacklogTabView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklogTabView {
    pub label: String,
    pub count: Option<String>,
    pub count_quiet: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardLineView {
    pub board: String,
    pub kind: String,
    pub sprint: Option<String>,
    pub ends: Option<String>,
    pub picker: Option<BoardPickerView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardPickerView {
    pub open: bool,
    pub focused: Option<u64>,
    pub rows: Vec<BoardOptionView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardOptionView {
    pub id: u64,
    pub label: String,
    pub current: bool,
}

impl BoardLineView {
    #[must_use]
    pub fn text(&self) -> String {
        [
            self.board.as_str(),
            self.kind.as_str(),
            self.sprint.as_deref().unwrap_or_default(),
            self.ends.as_deref().unwrap_or_default(),
        ]
        .concat()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectsView {
    Loading,
    Loaded(Vec<ProjectEntry>),
    Failed(String),
    NoProject,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectEntry {
    pub key: String,
    pub name: String,
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuesView {
    pub project_key: String,
    pub project_name: String,
    pub toolbar: ToolbarView,
    pub state: IssuesState,
    pub dimmed: bool,
    pub refused: Option<RefusedFilterView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolbarView {
    pub show_done: ToggleView,
    pub count: Option<String>,
    pub count_quiet: bool,
    pub indicator: Indicator,
    pub filters: FilterBarView,
    pub jql: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBoxView {
    pub text: String,
    pub revision: u64,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssigneePickerView {
    pub name: String,
    pub enabled: bool,
    pub ticked: bool,
    pub list: PeopleView,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeopleView {
    Closed,
    Loading,
    Listed {
        search: PillSearch,
        people: Vec<PickerTick>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypePickerView {
    pub name: String,
    pub enabled: bool,
    pub open: bool,
    pub ticked: bool,
    pub options: Vec<PickerTick>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerTick {
    pub id: String,
    pub name: String,
    pub ticked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterBarView {
    pub text: TextBoxView,
    pub types: TypePickerView,
    pub assignee: AssigneePickerView,
    pub pills: Vec<PillView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PillView {
    pub pill: Pill,
    pub name: String,
    pub value_text: Option<String>,
    pub label: String,
    pub applied: bool,
    pub open: bool,
    pub enabled: bool,
    pub list: Option<PillList>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PillRead {
    Ready,
    Loading { line: String },
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PillList {
    pub read: PillRead,
    pub heading: Option<String>,
    pub hint: &'static str,
    pub mode: Option<LabelMode>,
    pub values: Vec<ValueView>,
    pub footer: PillFooter,
    pub empty: Option<String>,
    pub search: PillSearch,
    pub nothing: Option<String>,
    pub highlight: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PillSearch {
    pub label: String,
    pub text: String,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueView {
    pub token: String,
    pub text: String,
    pub ticked: bool,
    pub label: String,
    pub group: Option<EpicGroup>,
    pub tag: Option<String>,
    pub category: Option<Category>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillFooter {
    Pick,
    Selected(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToggleView {
    pub label: String,
    pub on: bool,
    pub pending: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indicator {
    Refreshing,
    RefreshFailed,
    Updated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssuesState {
    Loading,
    Groups {
        groups: Vec<GroupView>,
        ends: Vec<ListEndView>,
        added: Vec<Added>,
        banner: Option<String>,
    },
    Empty {
        banner: Option<String>,
    },
    NoMatch {
        line: String,
        banner: Option<String>,
    },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupHead {
    pub id: String,
    pub name: String,
    pub category: Category,
    pub count_text: String,
    pub count_label: String,
    pub expanded: bool,
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupView {
    pub list: ListId,
    pub head: GroupHead,
    pub rows: Vec<RowView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEndView {
    pub list: ListId,
    pub end: ListEnd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub list: ListId,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEnd {
    Loading,
    More {
        line: String,
        name: String,
        busy: bool,
    },
    PageFailed {
        line: String,
        name: String,
    },
    Unreadable {
        line: String,
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedFilterView {
    pub source: LineSource,
    pub message: String,
    pub retry_enabled: bool,
    pub announcement: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListId {
    Issues(ListKind),
    Epics(ListKind),
    Children,
    Board,
    Section(SectionKey),
    KanbanBacklog,
    AddExisting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicsView {
    pub project_key: String,
    pub project_name: String,
    pub new_epic: NewEpic,
    pub show_done: ToggleView,
    pub count: Option<String>,
    pub count_quiet: bool,
    pub content: EpicsContent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardPage<C> {
    pub project_key: String,
    pub board: Option<u64>,
    pub banner: Option<String>,
    pub bar: Option<BoardBarView>,
    pub content: C,
    pub menu: Option<MoveMenuView>,
    pub selection: Option<SelectionView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardBarView {
    pub filters: FilterBarView,
    pub count: Option<String>,
    pub count_quiet: bool,
    pub jql: Option<String>,
    pub refused: Option<RefusedFilterView>,
    pub dimmed: bool,
}

pub type BoardView = BoardPage<BoardContent>;
pub type BacklogView = BoardPage<BacklogContent>;

impl<C> BoardPage<C> {
    #[must_use]
    pub fn drawn(&self) -> (&str, Option<u64>) {
        (&self.project_key, self.board)
    }
}

impl BacklogView {
    #[must_use]
    pub fn rows(&self) -> Vec<&RowView> {
        match &self.content {
            BacklogContent::Sections(sections) => {
                sections.iter().flat_map(|section| &section.rows).collect()
            }
            BacklogContent::Kanban(held) => held.rows.iter().collect(),
            BacklogContent::Loading | BacklogContent::Failed(_) => Vec::new(),
        }
    }
}

impl IssuesView {
    #[must_use]
    pub fn highlighted(&self) -> Option<&str> {
        let IssuesState::Groups { groups, .. } = &self.state else {
            return None;
        };
        groups
            .iter()
            .flat_map(|group| &group.rows)
            .find(|row| row.selected)
            .map(|row| row.key.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardContent {
    Loading,
    Failed(String),
    NoBoard,
    NoSprint,
    Columns {
        columns: Vec<ColumnView>,
        empty: Option<String>,
        no_match: Option<String>,
        movable: bool,
        end: Option<ListEndView>,
        added: Option<Added>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnView {
    pub name: String,
    pub count: String,
    pub cards: Vec<CardView>,
    pub drop_line: Option<String>,
    pub count_quiet: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardView {
    pub key: String,
    pub summary: String,
    pub issue_type: Option<String>,
    pub priority: Option<String>,
    pub assignee: Option<String>,
    pub label: Option<String>,
    pub epic: Option<EpicChip>,
    pub label_text: String,
    pub saving: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BacklogContent {
    Loading,
    Failed(String),
    Sections(Vec<SectionView>),
    Kanban(KanbanBacklogView),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanBacklogView {
    pub line: Option<String>,
    pub rows: Vec<RowView>,
    pub empty: Option<String>,
    pub no_match: Option<String>,
    pub end: Option<ListEndView>,
    pub added: Option<Added>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionView {
    pub key: SectionKey,
    pub id: String,
    pub name: String,
    pub state: Option<String>,
    pub dates: Option<String>,
    pub goal: Option<String>,
    pub subtitle: Option<String>,
    pub counts: [CategoryCount; 3],
    pub count_text: String,
    pub expanded: bool,
    pub rows: Vec<RowView>,
    pub folded: Vec<FoldedRow>,
    pub past_cap: Vec<String>,
    pub empty: Option<String>,
    pub no_match: Option<String>,
    pub count_quiet: bool,
    pub end: Option<ListEndView>,
    pub added: Option<Added>,
    pub label: String,
    pub marked_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldedRow {
    pub key: String,
    pub saving: bool,
    pub picked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryCount {
    pub category: Category,
    pub count: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewEpic {
    Absent,
    Disabled,
    Enabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EpicsContent {
    Loading,
    NoType,
    Empty {
        heading: String,
        ends: Vec<ListEndView>,
    },
    Groups {
        groups: Vec<EpicGroupView>,
        ends: Vec<ListEndView>,
        added: Vec<Added>,
        progress_failure: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicGroupView {
    pub list: ListId,
    pub head: GroupHead,
    pub rows: Vec<EpicRowView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgressView {
    Loading,
    Counted {
        done: usize,
        in_progress: usize,
        total: usize,
        text: String,
        name: String,
    },
    NoIssues,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicRowView {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub category: Category,
    pub progress: ProgressView,
    pub assignee: Option<String>,
    pub age: String,
    pub selected: bool,
    pub saving: bool,
    pub dimmed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateRow {
    pub key: String,
    pub kind: String,
    pub summary: String,
    pub from: Option<String>,
    pub label: String,
    pub highlighted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidatesView {
    pub epic: String,
    pub opened: u64,
    pub dialog: String,
    pub title: String,
    pub count: String,
    pub count_quiet: bool,
    pub rows: Vec<CandidateRow>,
    pub nothing: Option<String>,
    pub no_match: Option<String>,
    pub text: TextBoxView,
    pub refused: Option<RefusedFilterView>,
    pub dimmed: bool,
    pub end: Option<ListEndView>,
    pub added: Option<Added>,
    pub landed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicParts {
    pub children: Option<ChildrenView>,
    pub child_actions: bool,
    pub picker: Option<Box<CandidatesView>>,
    pub updated: Option<String>,
    pub hints: Vec<KeyHint>,
    pub focus: Option<ChildFocusMove>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildFocus {
    Remove(String),
    Heading,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildFocusMove {
    pub serial: u64,
    pub to: ChildFocus,
    pub only_from: Option<ChildFocus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyHint {
    pub key: &'static str,
    pub action: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildrenView {
    Loading,
    Empty(String),
    Listed {
        label: String,
        progress: ProgressView,
        rows: Vec<ChildRowView>,
        end: Option<Box<ListEndView>>,
        added: Option<Added>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildRowView {
    pub key: String,
    pub issue_type: Option<String>,
    pub summary: String,
    pub status: String,
    pub category: Category,
    pub assignee: Option<String>,
    pub saving: bool,
    pub remove: Option<RemoveView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveView {
    pub label: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicChip {
    pub key: String,
    pub summary: String,
    pub opens: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub selected: bool,
    pub open_in_pane: bool,
    pub saving: bool,
    pub priority: Option<String>,
    pub issue_type: Option<String>,
    pub labels: Vec<String>,
    pub more_labels: Option<String>,
    pub epic: Option<EpicChip>,
    pub assignee: Option<String>,
    pub age: String,
    pub move_to: MoveControl,
    pub targets: Vec<SectionKey>,
    pub checkbox: Option<bool>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MoveControl {
    #[default]
    Hidden,
    Ready,
    Saving,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionView {
    pub count: usize,
    pub text: String,
    pub keys: Vec<String>,
    pub can_move: bool,
    pub to_board: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuSubject {
    Row(String),
    Selection { row: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveMenuView {
    pub subject: MenuSubject,
    pub title: String,
    pub by_key: bool,
    pub items: Vec<MoveItemView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveItemView {
    pub id: String,
    pub to: SectionKey,
    pub name: String,
    pub detail: String,
    pub highlighted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrumbView {
    pub project: String,
    pub issue_type: Option<String>,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneView {
    pub key: String,
    pub crumb: CrumbView,
    pub title: Option<String>,
    pub title_control: TitleControl,
    pub note: Option<String>,
    pub status: String,
    pub saving: bool,
    pub held: Vec<ContentView>,
    pub body: PaneBody,
    pub epic: Option<EpicChip>,
    pub failures: Vec<String>,
    pub epic_parts: Option<EpicParts>,
    pub status_ask: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TitleControl {
    Absent,
    Held,
    Plain,
    Editable,
    Open {
        revision: u64,
        text: String,
        required: Option<String>,
    },
    Saving,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneBody {
    Loading,
    Failed(String),
    Shown {
        description: Box<ContentView>,
        picker: PickerView,
        properties: PropertiesView,
        paragraphs: Vec<ContentView>,
        comments: CommentsView,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentsView {
    Loading,
    Empty,
    Listed {
        header: String,
        rows: Vec<CommentRowView>,
    },
    Failed {
        status: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentRowView {
    pub author: String,
    pub initial: String,
    pub age: Option<String>,
    pub edited: bool,
    pub label: String,
    pub body: DescriptionView,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentView {
    pub prefix: String,
    pub field: String,
    pub name: String,
    pub view: DescriptionView,
    pub empty_text: String,
    pub lock_note: Option<String>,
    pub lock_label: String,
    pub control: ContentControl,
    pub reread: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentControl {
    None,
    Add,
    Edit,
    Saving { add: bool },
    Open(EditorView),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorView {
    pub revision: u64,
    pub text: String,
    pub tab: Tab,
    pub preview: Option<DescriptionView>,
    pub message: Option<String>,
    pub opened_by: OpenedBy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertiesView {
    pub rows: Vec<PropertyRow>,
    pub line: Option<EmptyLine>,
    pub list: Option<Box<ListView>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyRow {
    pub id: String,
    pub name: String,
    pub value: Reading,
    pub leading: bool,
    pub locked: bool,
    pub control: PropertyControl,
    pub style: ValueStyle,
    pub note: Option<String>,
    pub mark: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyControl {
    None,
    Pick,
    Input,
    Open {
        revision: u64,
        text: String,
        kind: LineKind,
        message: Option<String>,
    },
    Saving,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueStyle {
    Plain,
    Muted,
    Chip,
    Person { empty: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyLine {
    pub text: String,
    pub revealed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerView {
    Loading,
    Ready {
        options: Vec<PickerOption>,
        disabled: bool,
    },
    Empty(String),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerOption {
    pub status_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardIntent {
    Retry,
    OpenCard { key: String },
    OpenEpic { card: String, epic: String },
    OpenPicker,
    ClosePicker,
    MovePicker { down: bool },
    ChooseFocused,
    Choose { board: u64 },
    ShowTab { tab: BoardTab },
    ToggleSection { section: SectionKey },
    OpenRow { key: String },
    OpenRowEpic { row: String, epic: String },
    MoveCard { key: String, column: usize },
    OpenMoveMenu { key: String, by_key: bool },
    StepMoveMenu { down: bool },
    ChooseMoveHighlight,
    CloseMoveMenu,
    MoveRow { key: String, to: SectionKey },
    ToggleSelect { key: String },
    RangeSelect { key: String },
    ClearSelection,
    OpenSelectionMenu { by_key: bool },
    MoveSelection { to: SectionKey },
    MoveToBoard { key: String },
    MoveSelectionToBoard,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    OpenSettings,
    CloseSettings,
    PressKeepCopy,
    ChooseFolder,
    FolderPicked {
        serial: u64,
        folder: Option<std::path::PathBuf>,
    },
    OpenRowEpic {
        row: String,
        epic: String,
    },
    OpenPaneEpic {
        epic: String,
    },
    OpenChild {
        key: String,
    },
    SignIn {
        site: String,
        email: String,
        token: String,
    },
    OpenTokenLink,
    SelectProject {
        key: String,
    },
    RetryProjects,
    RetryIssues,
    LoadMore {
        list: ListId,
    },
    RetryList {
        list: ListId,
    },
    TryFilterAgain,
    ShowView {
        view: ViewKind,
    },
    Refresh,
    RetryEpicProgress,
    Board(BoardIntent),
    SelectEpic {
        key: String,
    },
    ToggleShowDone,
    ToggleTypeList,
    CloseTypeList,
    ClearTypes,
    ToggleAssigneeList,
    CloseAssigneeList,
    TickPerson {
        id: String,
    },
    FindPerson {
        text: String,
    },
    ClearPeople,
    TickType {
        id: String,
    },
    SetFilterText {
        text: String,
    },
    ClearFilters,
    TogglePill {
        pill: Pill,
    },
    SetPillSearch {
        text: String,
    },
    MoveValueHighlight {
        down: bool,
    },
    ToggleHighlightedValue,
    HighlightValue {
        token: String,
    },
    ClosePill,
    ToggleValue {
        pill: Pill,
        token: String,
    },
    SetLabelMode {
        mode: LabelMode,
    },
    ClearPill {
        pill: Pill,
    },
    RemovePill {
        pill: Pill,
    },
    TryPillAgain {
        pill: Pill,
    },
    TickLabel {
        label: String,
    },
    ToggleGroup {
        id: String,
    },
    SelectIssue {
        key: String,
    },
    HighlightNext,
    HighlightPrevious,
    OpenHighlighted,
    ClosePane,
    RetryIssue,
    RetryComments,
    ToggleEmptyFields,
    StartTitleEdit {
        key: String,
    },
    SetTitleText {
        key: String,
    },
    SubmitTitle {
        key: String,
        text: String,
    },
    CancelTitleEdit {
        key: String,
    },
    StartContentEdit {
        key: String,
        field: String,
    },
    SetContentText {
        key: String,
        field: String,
    },
    ChooseContentTab {
        key: String,
        field: String,
        tab: Tab,
        text: String,
    },
    SubmitContent {
        key: String,
        field: String,
        text: String,
    },
    CancelContentEdit {
        key: String,
        field: String,
    },
    RetryTransitions,
    PickStatus {
        key: String,
        status_id: String,
    },
    OpenInBrowser {
        key: String,
    },
    OpenLink {
        url: String,
    },
    BrowserFailed {
        url: String,
    },
    DismissMessage,
    OpenCreate,
    OpenEpicCreate {
        opener: Option<String>,
    },
    OpenChildCreate {
        opener: Option<String>,
    },
    RemoveChild {
        key: String,
        keyboard: bool,
    },
    OpenAttachPicker,
    MoveAttachHighlight {
        down: bool,
    },
    ChooseAttachHighlight,
    ChooseAttachRow {
        token: String,
    },
    HighlightCandidate {
        key: String,
    },
    CloseAttachPicker,
    SetCandidateText {
        text: String,
    },
    ClearCandidateText,
    TryCandidatesAgain,
    CloseCreate,
    ChooseCreateType {
        id: String,
    },
    SetCreateSummary {
        text: String,
    },
    SetCreateDescription {
        text: String,
    },
    SetCreateFieldText {
        id: String,
        text: String,
    },
    ChooseCreateOption {
        id: String,
        option: Option<String>,
    },
    ToggleCreateOption {
        id: String,
        option: String,
    },
    OpenCreateList {
        id: String,
    },
    CloseCreateList,
    SetCreateListSearch {
        text: String,
    },
    RetryCreateList,
    ClearCreateList,
    MoveCreateListHighlight {
        down: bool,
    },
    ChooseCreateListHighlight,
    ChooseCreateListRow {
        token: String,
    },
    OpenProperty {
        key: String,
        field: String,
    },
    OpenLead {
        lead: Lead,
    },
    SetPropertySearch {
        text: String,
    },
    MovePropertyHighlight {
        down: bool,
    },
    ChoosePropertyHighlight,
    ChoosePropertyRow {
        token: String,
    },
    RetryPropertyList,
    ClosePropertyControl,
    SetPropertyText {
        key: String,
        field: String,
    },
    SubmitProperty {
        key: String,
        field: String,
        text: String,
    },
    CancelProperty {
        key: String,
        field: String,
    },
    SubmitCreate,
    RetryCreateRead,
    OpenCreated {
        key: String,
    },
    OpenCreatedEpic {
        project: String,
        key: String,
    },
    OpenCreatedChild {
        project: String,
        view: ViewKind,
        epic: String,
        key: String,
    },
    SignOut,
    CancelSignOut,
    KeepCopyAndSignOut,
    DeleteCopyAndSignOut,
    Palette(PaletteIntent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreEvent {
    OpenUrl(String),
    FocusFilter,
    SwitchTheme,
    PickFolder { serial: u64 },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view_of(ids: &[&str]) -> CreateView {
        CreateView {
            revision: 1,
            project_key: "A".to_owned(),
            project_name: "A".to_owned(),
            heading: "A › New issue".to_owned(),
            outcome: None,
            line: "A".to_owned(),
            types: ids
                .iter()
                .map(|id| TypeOption {
                    id: (*id).to_owned(),
                    name: (*id).to_owned(),
                    selected: false,
                })
                .collect(),
            none: None,
            loading: false,
            load_error: None,
            fields: None,
            list: None,
            values_revision: 0,
            focus: None,
            description_visible: true,
            mark: None,
            description_mark: None,
            landing: None,
            error: None,
            browser_note: None,
            submit: Submit::Available,
        }
    }

    #[test]
    fn a_neighbour_wraps_at_both_ends() {
        let view = view_of(&["1", "2", "3"]);
        assert_eq!(view.neighbour("1", true).as_deref(), Some("2"));
        assert_eq!(view.neighbour("3", true).as_deref(), Some("1"));
        assert_eq!(view.neighbour("1", false).as_deref(), Some("3"));
        assert_eq!(view.neighbour("2", false).as_deref(), Some("1"));
    }

    #[test]
    fn a_lone_type_or_an_unknown_id_has_no_neighbour() {
        assert_eq!(view_of(&["1"]).neighbour("1", true), None);
        assert_eq!(view_of(&["1", "2"]).neighbour("9", true), None);
    }
}
