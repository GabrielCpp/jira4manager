use adf::DescriptionView;
use jira_api::Status;

use super::picker::PickerState;

#[derive(Debug, Clone)]
pub enum ReadState {
    Loading,
    Failed(String),
    Done(DescriptionView),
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
    pub generation: u64,
    pub read: ReadState,
    pub picker: PickerState,
}
