use std::rc::Rc;
use std::sync::Arc;

use async_trait::async_trait;
use j4m_core::{Core, DebugOverrides, JiraConnector, Ports};
use jira_api::fake::FakeJira;
use jira_api::{
    AssignableIn, Board, CreateField, Created, Credentials, EditField, FieldSchema, IssueContent,
    IssueDetail, IssueEdit, IssueQuery, IssueStatus, IssueSummary, IssueType, JiraApi, JiraError,
    Myself, NewIssue, Person, ProjectPage, SearchPage, Sprint, Transition, TypeStatuses,
};
use serde_json::{Value, json};

use super::Rig;

const FIELD_TYPE: &str = "com.atlassian.jira.plugin.system.customfieldtypes:";

#[derive(Clone)]
struct ExtendedJira {
    inner: FakeJira,
    added: Vec<(EditField, Value)>,
    removed: Vec<String>,
}

impl JiraConnector for ExtendedJira {
    fn connect(&self, _: &Credentials) -> Arc<dyn JiraApi> {
        Arc::new(self.clone())
    }
}

fn custom_field(id: &str, kind: &str, custom: &str) -> EditField {
    EditField {
        id: id.to_owned(),
        name: id.to_owned(),
        required: false,
        schema: FieldSchema {
            custom: Some(format!("{FIELD_TYPE}{custom}")),
            kind: Some(kind.to_owned()),
            ..FieldSchema::default()
        },
        ..EditField::default()
    }
}

#[must_use]
pub fn with_date_times(rig: Rig, date_times: &[(&str, &str)]) -> Rig {
    let added = date_times
        .iter()
        .map(|(id, at)| (custom_field(id, "datetime", "datetime"), json!(at)))
        .collect();
    with_added(rig, added)
}

#[must_use]
pub fn with_texts(rig: Rig, texts: &[(String, String)]) -> Rig {
    let added = texts
        .iter()
        .map(|(id, text)| (custom_field(id, "string", "textfield"), json!(text)))
        .collect();
    with_added(rig, added)
}

#[must_use]
pub fn with_required_paragraph(rig: Rig, id: &str) -> Rig {
    let mut field = custom_field(id, "string", "textarea");
    field.required = true;
    with_added(rig, vec![(field, Value::Null)])
}

#[must_use]
pub fn with_paragraph(rig: Rig, id: &str, value: Value) -> Rig {
    let field = custom_field(id, "string", "textarea");
    with_added(rig, vec![(field, value)])
}

#[must_use]
pub fn without_edit_field(rig: Rig, id: &str) -> Rig {
    extended(rig, Vec::new(), vec![id.to_owned()])
}

#[must_use]
pub fn with_app_people(rig: Rig, one: (&str, Value), many: (&str, Value)) -> Rig {
    let (one_id, person) = one;
    let (many_id, people) = many;
    let added = vec![
        (app_field(one_id, "user", None), person),
        (app_field(many_id, "array", Some("user")), people),
    ];
    with_added(rig, added)
}

fn app_field(id: &str, kind: &str, items: Option<&str>) -> EditField {
    EditField {
        id: id.to_owned(),
        name: id.to_owned(),
        required: false,
        schema: FieldSchema {
            custom: Some(format!("com.example.app:{id}")),
            kind: Some(kind.to_owned()),
            items: items.map(str::to_owned),
            ..FieldSchema::default()
        },
        ..EditField::default()
    }
}

fn with_added(rig: Rig, added: Vec<(EditField, Value)>) -> Rig {
    extended(rig, added, Vec::new())
}

fn extended(mut rig: Rig, added: Vec<(EditField, Value)>, removed: Vec<String>) -> Rig {
    let jira = ExtendedJira {
        inner: rig.jira.clone(),
        added,
        removed,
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
impl JiraApi for ExtendedJira {
    async fn read_issue(&self, key: &str) -> Result<IssueDetail, JiraError> {
        let mut detail = self.inner.read_issue(key).await?;
        detail
            .editmeta
            .fields
            .retain(|field| !self.removed.contains(&field.id));
        for (field, value) in &self.added {
            detail.editmeta.fields.push(field.clone());
            detail.fields.values.insert(field.id.clone(), value.clone());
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
        scope: AssignableIn<'_>,
        query: Option<&str>,
    ) -> Result<Vec<Person>, JiraError> {
        self.inner.assignable_people(scope, query).await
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

    async fn edit_issue(&self, key: &str, edit: &IssueEdit) -> Result<(), JiraError> {
        self.inner.edit_issue(key, edit).await
    }

    async fn read_summary(&self, key: &str) -> Result<IssueSummary, JiraError> {
        self.inner.read_summary(key).await
    }

    async fn read_content(&self, key: &str, field_id: &str) -> Result<IssueContent, JiraError> {
        self.inner.read_content(key, field_id).await
    }
}
