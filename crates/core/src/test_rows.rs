use jira_api::{IssueRow, IssueType, RowFields, Status};

pub fn status(name: &str) -> Status {
    Status {
        id: name.to_string(),
        name: name.to_string(),
        status_category: None,
    }
}

pub fn row_with(key: &str, summary: &str, status_name: &str) -> IssueRow {
    IssueRow {
        key: key.to_string(),
        fields: RowFields {
            summary: summary.to_string(),
            status: status(status_name),
            issuetype: Some(IssueType {
                id: "1".to_string(),
                name: "Task".to_string(),
                hierarchy_level: None,
                subtask: false,
            }),
            priority: None,
            assignee: None,
            parent: None,
            labels: Vec::new(),
            updated: String::new(),
        },
    }
}
