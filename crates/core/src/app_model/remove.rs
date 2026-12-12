use jira_api::{IssueContent, IssueRow, JiraError, ParentRef, parse_jira_time};
use serde_json::Value;

use super::membership::{Joining, ParentEnd, parent_save, under};
use super::{AppModel, Cmd, Msg, Place};
use crate::copy;
use crate::snapshot::{ChildFocus, ChildFocusMove};
use crate::state::detail_pane::PARENT_ID;
use crate::state::epic_list::Children;
use crate::state::membership::{ParentMove, read_parent};
use crate::state::message::Toast;
use crate::state::progress::order_children;

impl AppModel {
    pub(super) fn remove_child(&mut self, key: &str, keyboard: bool) -> Vec<Cmd> {
        if self.place != Place::Main || self.parent_writing(key) {
            return Vec::new();
        }
        let Some((project, epic)) = self.child_target() else {
            return Vec::new();
        };
        let Some((row, beside)) = self.listed_child(key) else {
            return Vec::new();
        };
        let Some(former) = self.pane.as_ref().map(|pane| self.epic_ref(pane)) else {
            return Vec::new();
        };
        let focus_put = keyboard.then_some(beside);
        let save = parent_save(self.next_generation(), Value::Null);
        self.start_save(key, PARENT_ID, save);
        self.parent_moves.insert(
            key.to_owned(),
            ParentMove {
                project: project.clone(),
                to: None,
                former: Some(former),
                row: under(&row, None),
                confirmed_at: None,
                focus_put: focus_put.clone(),
            },
        );
        self.shift_member(&project, key, Some((&epic, &row.fields.status)), None);
        if let Some(place) = focus_put {
            self.focus_child(&epic, place, None);
        }
        self.settle_property_list();
        vec![Cmd::ClearParent {
            epoch: self.epoch,
            key: key.to_owned(),
        }]
    }

    pub(super) fn removal_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::ParentCleared { epoch, key, result } if self.in_main(epoch) => {
                self.parent_cleared(&key, self.token_hidden(result))
            }
            Msg::RemovalRead { epoch, key, result } if self.in_main(epoch) => {
                self.removal_read(&key, self.token_hidden(result))
            }
            _ => Vec::new(),
        }
    }

    fn listed_child(&self, key: &str) -> Option<(IssueRow, ChildFocus)> {
        let Children::Listed { list, .. } = &self.epic_pane.as_ref()?.children else {
            return None;
        };
        let mut rows: Vec<&IssueRow> = list.rows().iter().collect();
        order_children(&mut rows);
        let at = rows.iter().position(|row| row.key == key)?;
        let beside = rows
            .get(at + 1)
            .or_else(|| at.checked_sub(1).and_then(|before| rows.get(before)))
            .map_or(ChildFocus::Heading, |row| {
                ChildFocus::Remove(row.key.clone())
            });
        Some((rows[at].clone(), beside))
    }

    fn focus_child(&mut self, epic: &str, to: ChildFocus, only_from: Option<ChildFocus>) {
        let serial = self.next_generation();
        let focus = ChildFocusMove {
            serial,
            to,
            only_from,
        };
        self.child_focus = Some((epic.to_owned(), focus));
    }

    fn removal(&mut self, key: &str) -> Option<(&mut ParentMove, String)> {
        let moving = self
            .parent_moves
            .get_mut(key)
            .filter(|moving| moving.to.is_none())?;
        let epic = moving.former.as_ref()?.key.clone();
        Some((moving, epic))
    }

    fn parent_cleared(&mut self, key: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
        let now = self.now;
        let Some((moving, epic)) = self.removal(key) else {
            return Vec::new();
        };
        match result {
            Ok(()) => {
                moving.confirmed_at = Some(now);
                vec![Cmd::ReadRemoval {
                    epoch: self.epoch,
                    key: key.to_owned(),
                }]
            }
            Err(error) => {
                let line = copy::removal_refused(key, &epic, &copy::removal_reason(&error));
                self.restore_child(key, &epic, line)
            }
        }
    }

    fn removal_read(&mut self, key: &str, result: Result<IssueContent, JiraError>) -> Vec<Cmd> {
        let now = self.now;
        let Some((moving, epic)) = self.removal(key) else {
            return Vec::new();
        };
        let sent = moving.confirmed_at.unwrap_or(now);
        let read = result.and_then(|read| {
            let updated = read.fields.get("updated").and_then(Value::as_str);
            read_parent(&read).map(|parent| (parent, updated.and_then(parse_jira_time)))
        });
        match read {
            Ok((Some(parent), _)) if parent.key == epic => {
                let line = copy::removal_kept(key, &epic);
                self.restore_child(key, &epic, line)
            }
            Ok((parent, updated)) => {
                let left = parent.is_none();
                let mut cmds = self.end_removal(key, parent, updated.unwrap_or(sent), true);
                if left {
                    cmds.extend(self.post(Toast::removed(copy::removed_from(key, &epic))));
                }
                cmds
            }
            Err(error) => {
                let line = copy::removal_unconfirmed(key, &epic, &copy::removal_reason(&error));
                let mut cmds = self.end_removal(key, None, sent, false);
                let line = self.without_token(line);
                cmds.extend(self.save_failed(key, line));
                cmds
            }
        }
    }

    fn end_removal(
        &mut self,
        key: &str,
        parent: Option<ParentRef>,
        updated: i64,
        confirmed: bool,
    ) -> Vec<Cmd> {
        let Some(removal) = self.end_move(key) else {
            return Vec::new();
        };
        if let Some(new) = &parent {
            let moved = under(&removal.row, parent.clone());
            self.shift_member(
                &removal.project,
                key,
                None,
                Some((&new.key, &moved, Joining::New)),
            );
        }
        let end = ParentEnd {
            parent,
            status: None,
            updated,
            confirmed,
        };
        self.settle_parent_end(key, end)
    }

    fn restore_child(&mut self, key: &str, epic: &str, line: String) -> Vec<Cmd> {
        let Some(removal) = self.undo_move(key) else {
            return Vec::new();
        };
        let shown = self.epic_pane.as_ref().is_some_and(|pane| pane.key == epic);
        if let Some(put) = removal.focus_put.filter(|_| shown) {
            self.focus_child(epic, ChildFocus::Remove(key.to_owned()), Some(put));
        }
        let line = self.without_token(line);
        self.save_failed(key, line)
    }
}
