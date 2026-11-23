use std::collections::HashMap;

use jira_api::{IssueRow, Status};

use crate::app_model::IssuesPage;

#[derive(Debug, Clone)]
pub enum IssuesState {
    Loading,
    Rows { rows: Vec<IssueRow>, more: bool },
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct IssuesLoad {
    pub project: String,
    pub generation: u64,
    pub shown: Option<u64>,
    pub state: IssuesState,
}

#[derive(Debug, Default)]
pub struct IssueCache {
    pages: HashMap<String, (u64, IssuesPage)>,
}

impl IssueCache {
    pub fn remember(&mut self, project: &str, generation: u64, page: IssuesPage) {
        self.pages.insert(project.to_string(), (generation, page));
    }

    #[must_use]
    pub fn earlier(&self, project: &str) -> Option<(u64, &IssuesPage)> {
        self.pages
            .get(project)
            .map(|(generation, page)| (*generation, page))
    }

    pub fn set_status(&mut self, issue_key: &str, status: &Status) {
        for (_, page) in self.pages.values_mut() {
            for row in page.rows.iter_mut().filter(|row| row.key == issue_key) {
                row.fields.status = status.clone();
            }
        }
    }

    pub fn clear(&mut self) {
        self.pages.clear();
    }
}
