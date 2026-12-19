use std::collections::HashSet;

use jira_api::IssueRow;

use super::jira_time::{Refile, detail_row};
use super::membership::moved_as_read;
use super::{AppModel, Cmd, Msg, NewRow};
use crate::snapshot::{Intent, ListId, ViewKind};
use crate::state::copy_file::description_text;
use crate::state::groups::ListKind;
use crate::state::kept_copy::{Answer, Kin, Shown};
use crate::state::kept_list::AnsweredList;

pub(super) enum Handing {
    Page {
        project: String,
        list: ListId,
        generation: u64,
        keys: HashSet<String>,
    },
    More {
        project: String,
        list: ListId,
        before: HashSet<String>,
    },
    NewEpic {
        key: String,
    },
    Row(Box<IssueRow>),
    Issue(Box<IssueRow>),
}

impl AppModel {
    pub(super) fn hand_before(&self, msg: &Msg) -> Option<Handing> {
        self.kept_copy.keeping()?;
        match msg {
            Msg::ListPage {
                epoch,
                project,
                list,
                generation,
                token,
                result: Ok((rows, _)),
                ..
            } if self.in_main(*epoch) => {
                self.answering(project, *list)
                    .filter(|held| held.awaits(*generation, token.as_deref()))?;
                Some(Handing::Page {
                    project: project.clone(),
                    list: *list,
                    generation: *generation,
                    keys: rows.iter().map(|row| row.key.clone()).collect(),
                })
            }
            Msg::Intent(Intent::LoadMore { list }) => {
                let project = self.current.clone()?;
                let before = self
                    .answering(&project, *list)?
                    .all_held()
                    .into_iter()
                    .map(|row| row.key.clone())
                    .collect();
                Some(Handing::More {
                    project,
                    list: *list,
                    before,
                })
            }
            Msg::NewRowRead {
                epoch,
                key,
                of,
                result: Ok(row),
                ..
            } if self.in_main(*epoch) => Some(match of {
                NewRow::Epic => Handing::NewEpic { key: key.clone() },
                NewRow::Child { .. } => Handing::Row(Box::new(row.clone())),
            }),
            Msg::MembershipRead {
                epoch,
                key,
                result: Ok(read),
            } if self.in_main(*epoch) => {
                let moving = self
                    .parent_moves
                    .get(key)
                    .filter(|moving| moving.to.is_some())?;
                Some(Handing::Row(Box::new(moved_as_read(&moving.row, read))))
            }
            Msg::IssueRead {
                epoch,
                generation,
                result: Ok(detail),
            } if self.in_main(*epoch) => {
                self.pane
                    .as_ref()
                    .filter(|pane| pane.generation == *generation)?;
                Some(Handing::Issue(Box::new(detail_row(detail))))
            }
            _ => None,
        }
    }

    pub(super) fn hand_after(&mut self, handing: Option<Handing>, heard: &[Refile]) -> Vec<Cmd> {
        let (handed, epics_view) =
            handing.map_or_else(|| (Vec::new(), false), |handing| self.handed(handing));
        let mut shown = self.refiled(heard, &handed);
        shown.extend(handed);
        self.hand_over(shown, epics_view)
    }

    fn handed(&self, handing: Handing) -> (Vec<Shown>, bool) {
        match handing {
            Handing::Page {
                project,
                list,
                generation,
                keys,
            } => {
                let Some(held) = self.answering(&project, list) else {
                    return (Vec::new(), false);
                };
                let rows = held
                    .held(generation)
                    .into_iter()
                    .filter(|row| keys.contains(&row.key));
                (
                    self.shown_rows(rows, Some(list)),
                    matches!(list, ListId::Epics(_)),
                )
            }
            Handing::More {
                project,
                list,
                before,
            } => {
                let Some(held) = self.answering(&project, list) else {
                    return (Vec::new(), false);
                };
                let rows = held
                    .all_held()
                    .into_iter()
                    .filter(|row| !before.contains(&row.key));
                (
                    self.shown_rows(rows, Some(list)),
                    matches!(list, ListId::Epics(_)),
                )
            }
            Handing::NewEpic { key } => (self.shown_new_epic(&key), true),
            Handing::Row(row) => (self.shown_rows([&*row], None), false),
            Handing::Issue(row) => {
                let open_epic = self.pane_shows(&row.key);
                let description = self.filed_description(&row.key).and_then(description_text);
                let shown = self
                    .shown_rows([&*row], None)
                    .into_iter()
                    .map(|shown| Shown {
                        kin: match shown.kin {
                            Kin::Epic if open_epic => Kin::OpenEpic,
                            Kin::Epic
                            | Kin::OpenEpic
                            | Kin::Of(_)
                            | Kin::SubTask(_)
                            | Kin::Alone => shown.kin,
                        },
                        description: description.clone(),
                        ..shown
                    });
                (shown.collect(), false)
            }
        }
    }

    fn refiled(&self, heard: &[Refile], handed: &[Shown]) -> Vec<Shown> {
        let Some(keeping) = self.kept_copy.keeping() else {
            return Vec::new();
        };
        heard
            .iter()
            .filter(|read| handed.iter().all(|shown| shown.row.key != read.key))
            .filter_map(|Refile { key, described }| {
                let held = keeping.held(key)?;
                let row = self.filed(&held.row)?;
                let kin = match &held.kin {
                    Kin::Epic | Kin::OpenEpic if self.is_epic_row(&row) => held.kin.clone(),
                    Kin::Of(_) | Kin::SubTask(_) | Kin::Alone | Kin::Epic | Kin::OpenEpic
                        if self.parent_read(key) =>
                    {
                        self.kin_of(&row, None)
                    }
                    Kin::Of(_) | Kin::SubTask(_) | Kin::Alone | Kin::Epic | Kin::OpenEpic => {
                        held.kin.clone()
                    }
                };
                Some(Shown {
                    parent_as_of: self.parent_read_at(key),
                    row,
                    kin,
                    description: self
                        .filed_description(key)
                        .filter(|_| *described)
                        .and_then(description_text),
                })
            })
            .collect()
    }

    fn shown_new_epic(&self, key: &str) -> Vec<Shown> {
        let rows = self
            .current
            .as_ref()
            .and_then(|project| self.epic_memories.get(project))
            .into_iter()
            .flat_map(|memory| {
                [ListKind::Open, ListKind::Done]
                    .into_iter()
                    .flat_map(|kind| memory.rows(kind))
            })
            .filter(|row| row.key == key);
        self.shown_rows(rows, Some(ListId::Epics(ListKind::Open)))
    }

    pub(super) fn hand_over(&mut self, shown: Vec<Shown>, epics_view: bool) -> Vec<Cmd> {
        if shown.is_empty() && !epics_view {
            return Vec::new();
        }
        let epic_types = self.epic_type_ids();
        let Some(keeping) = self.kept_copy.keeping_mut() else {
            return Vec::new();
        };
        let steps = keeping.shown(Answer {
            shown,
            epics_view,
            epic_types,
        });
        self.copy_steps(steps)
    }

    pub(super) fn view_answer(&self) -> Answer {
        let mut shown = Vec::new();
        let epics_view = self.view == ViewKind::Epics;
        if let Some(project) = self.current.as_deref() {
            match self.view {
                ViewKind::Issues => {
                    if let Some(memory) = self.memories.get(project) {
                        shown.extend(
                            self.shown_rows(
                                memory.lists.rows(),
                                Some(ListId::Issues(ListKind::Open)),
                            ),
                        );
                    }
                }
                ViewKind::Epics => {
                    shown.extend(
                        self.shown_rows(&self.listed_epics(), Some(ListId::Epics(ListKind::Open))),
                    );
                }
                ViewKind::Board => {
                    if let Some((_, board)) = self.shown_board_ids()
                        && let Some(memory) = self.board_memories.get(project)
                    {
                        if self.on_backlog() {
                            if let Some(backlog) = memory.backlogs.get(&board) {
                                shown.extend(self.shown_rows(
                                    backlog.loaded_rows(),
                                    Some(ListId::KanbanBacklog),
                                ));
                            }
                        } else if let Some(cards) = memory.list(board, ListId::Board) {
                            shown.extend(self.shown_rows(cards.on_screen(), Some(ListId::Board)));
                        }
                    }
                }
            }
        }
        if let Some(pane) = &self.epic_pane {
            shown.extend(self.shown_rows(pane.children.on_screen(), Some(ListId::Children)));
        }
        if let Some(list) = self.picker().and_then(|picker| picker.list.as_ref()) {
            shown.extend(self.shown_rows(list.on_screen(), Some(ListId::AddExisting)));
        }
        Answer {
            shown,
            epics_view,
            epic_types: self.epic_type_ids(),
        }
    }

    fn shown_rows<'a>(
        &self,
        rows: impl IntoIterator<Item = &'a IssueRow>,
        list: Option<ListId>,
    ) -> Vec<Shown> {
        rows.into_iter()
            .filter_map(|row| {
                let filed = self.filed(row)?;
                let kin = self.kin_of(&filed, list);
                Some(Shown {
                    parent_as_of: self.parent_read_at(&filed.key),
                    row: filed,
                    kin,
                    description: None,
                })
            })
            .collect()
    }

    fn kin_of(&self, row: &IssueRow, list: Option<ListId>) -> Kin {
        if self.is_epic_row(row) {
            return Kin::Epic;
        }
        let parent = row.fields.parent.as_ref().map(|parent| parent.key.clone());
        let sub_task = row.fields.issuetype.as_ref().is_some_and(|kind| {
            kind.subtask || kind.hierarchy_level.is_some_and(|level| level < 0)
        });
        match parent {
            Some(parent) if sub_task => Kin::SubTask(parent),
            Some(parent) => Kin::Of(parent),
            None => self
                .epic_pane
                .as_ref()
                .filter(|_| list == Some(ListId::Children) && !self.parent_read(&row.key))
                .map_or(Kin::Alone, |pane| Kin::Of(pane.key.clone())),
        }
    }

    pub(super) fn answering(&self, project: &str, list: ListId) -> Option<&dyn AnsweredList> {
        match list {
            ListId::Issues(kind) => self
                .memories
                .get(project)?
                .lists
                .kept(kind)
                .map(|kept| kept as &dyn AnsweredList),
            ListId::Epics(kind) => self
                .epic_memories
                .get(project)?
                .kept(kind)
                .map(|kept| kept as &dyn AnsweredList),
            ListId::Children => self
                .epic_pane
                .as_ref()
                .map(|pane| &pane.children as &dyn AnsweredList),
            ListId::AddExisting => self
                .picker()?
                .list
                .as_ref()
                .map(|kept| kept as &dyn AnsweredList),
            ListId::Board | ListId::Section(_) | ListId::KanbanBacklog => {
                let (shown, board) = self.shown_board_ids()?;
                if shown != project {
                    return None;
                }
                self.board_memories
                    .get(project)?
                    .list(board, list)
                    .map(|kept| kept as &dyn AnsweredList)
            }
        }
    }
}
