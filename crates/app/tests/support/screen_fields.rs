use std::rc::Rc;
use std::sync::Arc;

use async_trait::async_trait;
use gpui::TestAppContext;
use j4m_core::{Core, DebugOverrides, JiraConnector, Ports};
use jira_api::local_jira::FakeJira;
use jira_api::{
    AllowedValue, AssignableIn, BacklogSearch, BoardConfiguration, BoardIssueQuery, BoardsPage,
    CommentPage, CreateField, Created, Credentials, EditField, FieldSchema, IssueContent,
    IssueDetail, IssueEdit, IssueQuery, IssueRow, IssueStatus, IssueSummary, IssueType, JiraApi,
    JiraError, LabelPage, Myself, NewIssue, Person, PriorityPage, ProjectPage, SearchPage,
    SectionQuery, SprintPage, SprintStates, Transition, TypeStatuses,
};
use serde_json::{Value, json};

use super::{Rig, Setup, Ui};

const FIELD_TYPE: &str = "com.atlassian.jira.plugin.system.customfieldtypes:";

#[derive(Clone, Default)]
pub struct ScreenChanges {
    pub added: Vec<(EditField, Value)>,
    pub removed: Vec<String>,
    pub required: Vec<(String, bool)>,
    pub choices: Vec<(String, Vec<AllowedValue>)>,
}

#[derive(Clone)]
struct ExtendedJira {
    inner: FakeJira,
    changes: ScreenChanges,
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
    let changes = ScreenChanges {
        removed: vec![id.to_owned()],
        ..ScreenChanges::default()
    };
    extended(rig, changes)
}

pub fn signed_in_with_screen<'c>(
    cx: &'c mut TestAppContext,
    fake: &FakeJira,
    changes: ScreenChanges,
) -> Ui<'c> {
    let rig = extended(Setup::new().jira(fake).start(), changes);
    let mut ui = rig.open(cx);
    ui.sign_in();
    ui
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
    let changes = ScreenChanges {
        added,
        ..ScreenChanges::default()
    };
    extended(rig, changes)
}

fn extended(mut rig: Rig, changes: ScreenChanges) -> Rig {
    let jira = ExtendedJira {
        inner: rig.jira.clone(),
        changes,
    };
    rig.handle = Rc::new(Core::start(Ports {
        connector: Arc::new(jira),
        credentials: rig.keychain.clone(),
        config: rig.config.clone(),
        copy_folder: rig.folder.clone(),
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
        let changes = &self.changes;
        detail
            .editmeta
            .fields
            .retain(|field| !changes.removed.contains(&field.id));
        for field in &mut detail.editmeta.fields {
            if let Some((_, required)) = changes.required.iter().find(|(id, _)| *id == field.id) {
                field.required = *required;
            }
            if let Some((_, choices)) = changes.choices.iter().find(|(id, _)| *id == field.id) {
                field.allowed_values.clone_from(choices);
            }
        }
        for (field, value) in &changes.added {
            detail.editmeta.fields.push(field.clone());
            detail.fields.values.insert(field.id.clone(), value.clone());
        }
        Ok(detail)
    }

    async fn filter_jql(&self, filter_id: &str) -> Result<String, JiraError> {
        self.inner.filter_jql(filter_id).await
    }

    async fn backlog_search_page(
        &self,
        query: &BacklogSearch,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        self.inner.backlog_search_page(query, next_page_token).await
    }

    async fn myself(&self) -> Result<Myself, JiraError> {
        self.inner.myself().await
    }

    async fn read_row(&self, key: &str, fields: &[&str]) -> Result<IssueRow, JiraError> {
        self.inner.read_row(key, fields).await
    }

    async fn projects_page(&self, start_at: u32) -> Result<ProjectPage, JiraError> {
        self.inner.projects_page(start_at).await
    }

    async fn creatable_types(&self, project_key: &str) -> Result<Vec<IssueType>, JiraError> {
        self.inner.creatable_types(project_key).await
    }

    async fn project_issue_types(&self, project_id: &str) -> Result<Vec<IssueType>, JiraError> {
        self.inner.project_issue_types(project_id).await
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

    async fn project_boards(
        &self,
        project_key: &str,
        start_at: u32,
    ) -> Result<BoardsPage, JiraError> {
        self.inner.project_boards(project_key, start_at).await
    }

    async fn assignable_people(
        &self,
        scope: AssignableIn<'_>,
        query: Option<&str>,
        start_at: u32,
    ) -> Result<Vec<Person>, JiraError> {
        self.inner.assignable_people(scope, query, start_at).await
    }

    async fn find_people(&self, query: &str) -> Result<Vec<Person>, JiraError> {
        self.inner.find_people(query).await
    }

    async fn labels_page(&self, start_at: u32) -> Result<LabelPage, JiraError> {
        self.inner.labels_page(start_at).await
    }

    async fn priorities_page(&self, start_at: u32) -> Result<PriorityPage, JiraError> {
        self.inner.priorities_page(start_at).await
    }

    async fn board_sprints(
        &self,
        board_id: u64,
        states: SprintStates,
        start_at: u32,
    ) -> Result<SprintPage, JiraError> {
        self.inner.board_sprints(board_id, states, start_at).await
    }

    async fn board_configuration(&self, board_id: u64) -> Result<BoardConfiguration, JiraError> {
        self.inner.board_configuration(board_id).await
    }

    async fn board_issues_page(
        &self,
        query: &BoardIssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        self.inner.board_issues_page(query, next_page_token).await
    }

    async fn section_page(
        &self,
        query: &SectionQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        self.inner.section_page(query, next_page_token).await
    }

    async fn move_to_sprint(&self, sprint_id: u64, keys: &[String]) -> Result<(), JiraError> {
        self.inner.move_to_sprint(sprint_id, keys).await
    }

    async fn move_to_backlog(&self, keys: &[String]) -> Result<(), JiraError> {
        self.inner.move_to_backlog(keys).await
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

    async fn search_jql(
        &self,
        jql: &str,
        fields: &[&str],
        max_results: u32,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        self.inner
            .search_jql(jql, fields, max_results, next_page_token)
            .await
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

    async fn comments_page(&self, key: &str, start_at: u32) -> Result<CommentPage, JiraError> {
        self.inner.comments_page(key, start_at).await
    }

    async fn read_summary(&self, key: &str) -> Result<IssueSummary, JiraError> {
        self.inner.read_summary(key).await
    }

    async fn read_content(&self, key: &str, field_id: &str) -> Result<IssueContent, JiraError> {
        self.inner.read_content(key, field_id).await
    }
}
