use jira_api::{ScreenField, Status};

#[derive(Debug, Clone)]
pub struct Change {
    pub chosen: Status,
    pub fields: Vec<ScreenField>,
}
