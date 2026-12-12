use jira_api::JiraError;

use super::{AppModel, Cmd};
use crate::copy;
use crate::snapshot::{CommentRowView, CommentsView, Intent};
use crate::state::comment::{CommentList, Comments, CommentsState};
use crate::state::detail_pane::Pane;

impl AppModel {
    pub(super) fn start_comments(&mut self) -> Vec<Cmd> {
        let asked = self.next_generation();
        let epoch = self.epoch;
        let Some(pane) = self.pane.as_mut() else {
            return Vec::new();
        };
        pane.comments = Comments::loading(asked);
        vec![Cmd::ReadComments {
            epoch,
            key: pane.key.clone(),
            generation: asked,
        }]
    }

    pub(super) fn retry_read(&mut self, intent: &Intent) -> Vec<Cmd> {
        if matches!(intent, Intent::RetryComments) {
            self.retry_comments()
        } else {
            self.retry_issue()
        }
    }

    fn retry_comments(&mut self) -> Vec<Cmd> {
        let failed = self
            .pane
            .as_ref()
            .is_some_and(|pane| matches!(pane.comments.state, CommentsState::Failed(_)));
        if failed {
            self.start_comments()
        } else {
            Vec::new()
        }
    }

    pub(super) fn comments_read(
        &mut self,
        epoch: u64,
        key: &str,
        generation: u64,
        result: Result<CommentList, JiraError>,
    ) -> Vec<Cmd> {
        let state = match result {
            Ok(list) => CommentsState::from_list(&list),
            Err(error) => CommentsState::Failed(self.without_token(copy::answer_status(&error))),
        };
        if !self.in_main(epoch) {
            return Vec::new();
        }
        if let Some(pane) = self
            .pane
            .as_mut()
            .filter(|pane| pane.key == key && pane.comments.asked == generation)
        {
            pane.comments.state = state;
        }
        Vec::new()
    }

    pub(super) fn comments_view(&self, pane: &Pane) -> CommentsView {
        match &pane.comments.state {
            CommentsState::Loading => CommentsView::Loading,
            CommentsState::Empty => CommentsView::Empty,
            CommentsState::Failed(status) => CommentsView::Failed {
                status: status.clone(),
            },
            CommentsState::Listed { total, rows } => CommentsView::Listed {
                header: copy::comments_header(*total),
                rows: rows
                    .iter()
                    .map(|row| {
                        let age = row.created.map(|created| copy::age(created, self.now));
                        CommentRowView {
                            author: row.author.clone(),
                            initial: row.initial.clone(),
                            label: copy::comment_label(&row.author, age.as_deref(), row.edited),
                            age,
                            edited: row.edited,
                            body: row.body.clone(),
                        }
                    })
                    .collect(),
            },
        }
    }
}
