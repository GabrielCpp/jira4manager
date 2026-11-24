use std::rc::Rc;
use std::sync::Arc;

use async_trait::async_trait;
use j4m_core::{Core, DebugOverrides, JiraConnector, Ports};
use jira_api::fake::FakeJira;
use jira_api::{
    Board, CreateField, Created, Credentials, EditField, FieldSchema, IssueDetail, IssueQuery,
    IssueStatus, IssueType, JiraApi, JiraError, Myself, NewIssue, Person, ProjectPage, SearchPage,
    Sprint, Transition, TypeStatuses,
};
use serde_json::json;

use super::Rig;

#[derive(Clone)]
struct DatedJira {
    inner: FakeJira,
    date_times: Vec<(String, String)>,
}

impl JiraConnector for DatedJira {
    fn connect(&self, _: &Credentials) -> Arc<dyn JiraApi> {
        Arc::new(self.clone())
    }
}

#[must_use]
pub fn with_date_times(mut rig: Rig, date_times: &[(&str, &str)]) -> Rig {
    let jira = DatedJira {
        inner: rig.jira.clone(),
        date_times: date_times
            .iter()
            .map(|(id, at)| ((*id).to_owned(), (*at).to_owned()))
            .collect(),
    };
    rig.handle = Rc::new(Core::start(Ports {
        connector: Arc::new(jira),
        credentials: rig.keychain.clone(),
        config: rig.config.clone(),
        clock: rig.clock.clone(),
        overrides: DebugOverrides::default(),
    }));
    rig.quiet();
    rig
}

#[async_trait]
impl JiraApi for DatedJira {
    async fn read_issue(&self, key: &str) -> Result<IssueDetail, JiraError> {
        let mut detail = self.inner.read_issue(key).await?;
        for (id, at) in &self.date_times {
            detail.editmeta.fields.push(EditField {
                id: id.clone(),
                name: id.clone(),
                schema: FieldSchema {
                    custom: Some(
                        "com.atlassian.jira.plugin.system.customfieldtypes:datetime".to_owned(),
                    ),
                    kind: Some("datetime".to_owned()),
                    ..FieldSchema::default()
                },
            });
            detail.fields.values.insert(id.clone(), json!(at));
        }
        Ok(detail)
    }

    async fn myself(&self) -> Result<Myself, JiraError> {
        self.inner.myself().await
    }

    async fn projects_page(&self, start_at: u32) -> Result<ProjectPage, JiraError> {
        self.inner.projects_page(start_at).await
    }

    async fn creatable_types(&self, project_key: &str) -> Result<Vec<IssueType>, JiraError> {
        self.inner.creatable_types(project_key).await
    }

    async fn project_statuses(&self, project_key: &str) -> Result<Vec<TypeStatuses>, JiraError> {
        self.inner.project_statuses(project_key).await
    }

    async fn create_fields(
        &self,
        project_key: &str,
        type_id: &str,
    ) -> Result<Vec<CreateField>, JiraError> {
        self.inner.create_fields(project_key, type_id).await
    }

    async fn project_boards(&self, project_key: &str) -> Result<Vec<Board>, JiraError> {
        self.inner.project_boards(project_key).await
    }

    async fn assignable_people(
        &self,
        project_key: &str,
        query: Option<&str>,
    ) -> Result<Vec<Person>, JiraError> {
        self.inner.assignable_people(project_key, query).await
    }

    async fn find_people(&self, query: &str) -> Result<Vec<Person>, JiraError> {
        self.inner.find_people(query).await
    }

    async fn labels(&self, prefix: Option<&str>) -> Result<Vec<String>, JiraError> {
        self.inner.labels(prefix).await
    }

    async fn board_sprints(&self, board_id: u64) -> Result<Vec<Sprint>, JiraError> {
        self.inner.board_sprints(board_id).await
    }

    async fn create_issue(&self, issue: &NewIssue) -> Result<Created, JiraError> {
        self.inner.create_issue(issue).await
    }

    async fn search_page(
        &self,
        query: &IssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        self.inner.search_page(query, next_page_token).await
    }

    async fn read_status(&self, key: &str) -> Result<IssueStatus, JiraError> {
        self.inner.read_status(key).await
    }

    async fn transitions(&self, key: &str) -> Result<Vec<Transition>, JiraError> {
        self.inner.transitions(key).await
    }

    async fn run_transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError> {
        self.inner.run_transition(key, transition_id).await
    }
}
