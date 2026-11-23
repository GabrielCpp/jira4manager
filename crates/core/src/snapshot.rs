use adf::DescriptionView;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub screen: Screen,
    pub message: Option<MessageView>,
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainView {
    pub projects: ProjectsView,
    pub header: Option<HeaderView>,
    pub issues: Option<IssuesView>,
    pub pane: Option<PaneView>,
    pub signing_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderView {
    pub key: String,
    pub name: String,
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
    pub state: IssuesState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssuesState {
    Loading,
    Rows {
        rows: Vec<RowView>,
        cap_notice: bool,
        loading_more: bool,
        error: Option<String>,
    },
    Empty,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub selected: bool,
    pub saving: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneView {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub saving: bool,
    pub body: PaneBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneBody {
    Loading,
    Failed(String),
    Shown {
        description: DescriptionView,
        picker: PickerView,
    },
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
pub enum Intent {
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
    SelectIssue {
        key: String,
    },
    ClosePane,
    RetryIssue,
    RetryTransitions,
    PickStatus {
        key: String,
        status_id: String,
    },
    OpenInBrowser {
        key: String,
    },
    DismissMessage,
    SignOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreEvent {
    OpenUrl(String),
}
