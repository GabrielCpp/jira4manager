use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use tokio::sync::oneshot;

use crate::error::JiraError;
use crate::model::{
    BoardConfiguration, BoardsPage, CommentPage, CreateField, Created, IssueContent, IssueDetail,
    IssueEdit, IssueRow, IssueStatus, IssueSummary, IssueType, LabelPage, Myself, NewIssue, Person,
    ProjectPage, SearchPage, SprintPage, Transition, TypeStatuses,
};
use crate::port::{
    AssignableIn, BacklogSearch, BoardIssueQuery, IssueQuery, JiraApi, SectionQuery, SprintStates,
};

const MAX_IN_FLIGHT: usize = 4;

#[derive(Debug, Clone, Copy)]
enum Lane {
    Search,
    Count,
}

#[derive(Default)]
struct GateState {
    in_flight: usize,
    searches: VecDeque<oneshot::Sender<()>>,
    counts: VecDeque<oneshot::Sender<()>>,
}

impl GateState {
    fn next_waiter(&mut self) -> Option<oneshot::Sender<()>> {
        self.searches
            .pop_front()
            .or_else(|| self.counts.pop_front())
    }
}

#[derive(Default)]
struct Gate {
    state: Mutex<GateState>,
}

impl Gate {
    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn enter(self: &Arc<Self>, lane: Lane) -> Turn {
        loop {
            let receiver = {
                let mut state = self.lock();
                if state.in_flight < MAX_IN_FLIGHT {
                    state.in_flight += 1;
                    return Turn {
                        gate: Arc::clone(self),
                    };
                }
                let (sender, receiver) = oneshot::channel();
                match lane {
                    Lane::Search => state.searches.push_back(sender),
                    Lane::Count => state.counts.push_back(sender),
                }
                receiver
            };
            let mut waiting = Waiting {
                gate: Arc::clone(self),
                receiver,
            };
            if (&mut waiting.receiver).await.is_ok() {
                return Turn {
                    gate: Arc::clone(self),
                };
            }
        }
    }

    fn release(&self) {
        let mut state = self.lock();
        while let Some(waiter) = state.next_waiter() {
            if waiter.send(()).is_ok() {
                return;
            }
        }
        state.in_flight -= 1;
    }
}

struct Waiting {
    gate: Arc<Gate>,
    receiver: oneshot::Receiver<()>,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.receiver.close();
        if self.receiver.try_recv().is_ok() {
            self.gate.release();
        }
    }
}

struct Turn {
    gate: Arc<Gate>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.gate.release();
    }
}

pub struct Queued {
    inner: Arc<dyn JiraApi>,
    gate: Arc<Gate>,
}

impl Queued {
    #[must_use]
    pub fn new(inner: Arc<dyn JiraApi>) -> Self {
        Self {
            inner,
            gate: Arc::new(Gate::default()),
        }
    }

    async fn turn(&self) -> Turn {
        self.gate.enter(Lane::Search).await
    }
}

#[async_trait]
impl JiraApi for Queued {
    async fn myself(&self) -> Result<Myself, JiraError> {
        let _turn = self.turn().await;
        self.inner.myself().await
    }

    async fn projects_page(&self, start_at: u32) -> Result<ProjectPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.projects_page(start_at).await
    }

    async fn creatable_types(&self, project_key: &str) -> Result<Vec<IssueType>, JiraError> {
        let _turn = self.turn().await;
        self.inner.creatable_types(project_key).await
    }

    async fn project_statuses(&self, project_key: &str) -> Result<Vec<TypeStatuses>, JiraError> {
        let _turn = self.turn().await;
        self.inner.project_statuses(project_key).await
    }

    async fn project_issue_types(&self, project_id: &str) -> Result<Vec<IssueType>, JiraError> {
        let _turn = self.turn().await;
        self.inner.project_issue_types(project_id).await
    }

    async fn create_fields(
        &self,
        project_key: &str,
        type_id: &str,
    ) -> Result<Vec<CreateField>, JiraError> {
        let _turn = self.turn().await;
        self.inner.create_fields(project_key, type_id).await
    }

    async fn project_boards(
        &self,
        project_key: &str,
        start_at: u32,
    ) -> Result<BoardsPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.project_boards(project_key, start_at).await
    }

    async fn assignable_people(
        &self,
        scope: AssignableIn<'_>,
        query: Option<&str>,
    ) -> Result<Vec<Person>, JiraError> {
        let _turn = self.turn().await;
        self.inner.assignable_people(scope, query).await
    }

    async fn find_people(&self, query: &str) -> Result<Vec<Person>, JiraError> {
        let _turn = self.turn().await;
        self.inner.find_people(query).await
    }

    async fn labels_page(&self, start_at: u32) -> Result<LabelPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.labels_page(start_at).await
    }

    async fn board_sprints(
        &self,
        board_id: u64,
        states: SprintStates,
        start_at: u32,
    ) -> Result<SprintPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.board_sprints(board_id, states, start_at).await
    }

    async fn board_configuration(&self, board_id: u64) -> Result<BoardConfiguration, JiraError> {
        let _turn = self.turn().await;
        self.inner.board_configuration(board_id).await
    }

    async fn board_issues_page(
        &self,
        query: &BoardIssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.board_issues_page(query, next_page_token).await
    }

    async fn section_page(
        &self,
        query: &SectionQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.section_page(query, next_page_token).await
    }

    async fn filter_jql(&self, filter_id: &str) -> Result<String, JiraError> {
        let _turn = self.turn().await;
        self.inner.filter_jql(filter_id).await
    }

    async fn backlog_search_page(
        &self,
        query: &BacklogSearch,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.backlog_search_page(query, next_page_token).await
    }

    async fn move_to_sprint(&self, sprint_id: u64, keys: &[String]) -> Result<(), JiraError> {
        let _turn = self.turn().await;
        self.inner.move_to_sprint(sprint_id, keys).await
    }

    async fn move_to_backlog(&self, keys: &[String]) -> Result<(), JiraError> {
        let _turn = self.turn().await;
        self.inner.move_to_backlog(keys).await
    }

    async fn create_issue(&self, issue: &NewIssue) -> Result<Created, JiraError> {
        let _turn = self.turn().await;
        self.inner.create_issue(issue).await
    }

    async fn search_page(
        &self,
        query: &IssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.search_page(query, next_page_token).await
    }

    async fn search_jql(
        &self,
        jql: &str,
        fields: &[&str],
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.search_jql(jql, fields, next_page_token).await
    }

    async fn count_issues(&self, jql: &str) -> Result<u64, JiraError> {
        let _turn = self.gate.enter(Lane::Count).await;
        self.inner.count_issues(jql).await
    }

    async fn read_issue(&self, key: &str) -> Result<IssueDetail, JiraError> {
        let _turn = self.turn().await;
        self.inner.read_issue(key).await
    }

    async fn comments_page(&self, key: &str, start_at: u32) -> Result<CommentPage, JiraError> {
        let _turn = self.turn().await;
        self.inner.comments_page(key, start_at).await
    }

    async fn read_status(&self, key: &str) -> Result<IssueStatus, JiraError> {
        let _turn = self.turn().await;
        self.inner.read_status(key).await
    }

    async fn read_row(&self, key: &str, fields: &[&str]) -> Result<IssueRow, JiraError> {
        let _turn = self.turn().await;
        self.inner.read_row(key, fields).await
    }

    async fn transitions(&self, key: &str) -> Result<Vec<Transition>, JiraError> {
        let _turn = self.turn().await;
        self.inner.transitions(key).await
    }

    async fn move_offer(&self, key: &str) -> Result<Vec<Transition>, JiraError> {
        let _turn = self.turn().await;
        self.inner.move_offer(key).await
    }

    async fn run_transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError> {
        let _turn = self.turn().await;
        self.inner.run_transition(key, transition_id).await
    }

    async fn edit_issue(&self, key: &str, edit: &IssueEdit) -> Result<(), JiraError> {
        let _turn = self.turn().await;
        self.inner.edit_issue(key, edit).await
    }

    async fn read_summary(&self, key: &str) -> Result<IssueSummary, JiraError> {
        let _turn = self.turn().await;
        self.inner.read_summary(key).await
    }

    async fn read_content(&self, key: &str, field_id: &str) -> Result<IssueContent, JiraError> {
        let _turn = self.turn().await;
        self.inner.read_content(key, field_id).await
    }
}
