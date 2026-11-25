use adf::DescriptionView;
use jira_api::Status;

use super::picker::PickerState;
use super::properties::Screen;
use super::title_save::PaneTitle;

#[derive(Debug, Clone)]
pub enum ReadState {
    Loading,
    Failed(String),
    Done(Box<Loaded>),
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub description: DescriptionView,
    pub lock_note: Option<String>,
    pub screen: Screen,
    pub title_editable: bool,
}

#[derive(Debug, Clone)]
pub struct Crumb {
    pub project: String,
    pub issue_type: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Pane {
    pub key: String,
    pub crumb: Crumb,
    pub title: Option<String>,
    pub status: Status,
    pub status_confirmed: bool,
    pub generation: u64,
    pub read: ReadState,
    pub reveal: bool,
    pub picker: PickerState,
    pub retitle: PaneTitle,
}
