use jira_api::{
    IssueContent, IssueDetail, IssueRow, IssueType, ParentRef, RowFields, Status, parse_jira_millis,
};
use serde_json::{Map, Value};

use super::navigate::typed_epic;
use super::{AppModel, Msg, NewRow};
use crate::snapshot::ListId;
use crate::state::detail_pane::{DESCRIPTION_ID, PARENT_ID, UPDATED_ID};
use crate::state::filter::is_epic_type;
use crate::state::issue_list::read_as;
use crate::state::membership::read_parent;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ReadAt {
    time: i64,
    asked: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Word<T> {
    value: T,
    at: ReadAt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Held<T>(Option<Word<T>>);

impl<T> Default for Held<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> Held<T> {
    fn value(&self) -> Option<&T> {
        self.0.as_ref().map(|word| &word.value)
    }

    fn time(&self) -> Option<i64> {
        self.0.as_ref().map(|word| word.at.time)
    }

    fn hear(&mut self, value: Option<T>, at: ReadAt) {
        let Some(value) = value else {
            return;
        };
        if self.0.as_ref().is_none_or(|word| at >= word.at) {
            self.0 = Some(Word { value, at });
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HeardTime {
    millis: i64,
    text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Heard {
    updated: Option<HeardTime>,
    summary: Held<String>,
    status: Held<Status>,
    issuetype: Held<IssueType>,
    typed_epic: Held<bool>,
    listed_epic: Held<()>,
    parent: Held<Option<ParentRef>>,
    description: Held<Option<Value>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Refile {
    pub(super) key: String,
    pub(super) described: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Carried<T>(Option<T>);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Told {
    updated: String,
    summary: Option<String>,
    status: Option<Status>,
    issuetype: Option<IssueType>,
    typed_epic: Option<bool>,
    listed_epic: Option<()>,
    parent: Option<Carried<ParentRef>>,
    description: Option<Carried<Value>>,
}

impl Told {
    fn at(updated: &str) -> Self {
        Self {
            updated: updated.to_owned(),
            ..Self::default()
        }
    }

    fn titled(mut self, summary: &str) -> Self {
        self.summary = Some(summary.to_owned()).filter(|summary| !summary.is_empty());
        self
    }

    fn listed_as_epic(mut self) -> Self {
        self.listed_epic = Some(());
        self
    }

    fn row(row: &IssueRow, parent: Option<Carried<ParentRef>>) -> Self {
        Self {
            status: Some(row.fields.status.clone()),
            issuetype: row.fields.issuetype.clone(),
            typed_epic: typed_epic(row),
            parent,
            ..Self::at(&row.fields.updated).titled(&row.fields.summary)
        }
    }
}

impl Heard {
    fn hear(&mut self, told: Told, asked: u64) {
        let Some(time) = parse_jira_millis(&told.updated) else {
            return;
        };
        let at = ReadAt { time, asked };
        self.summary.hear(told.summary, at);
        self.status.hear(told.status, at);
        self.issuetype.hear(told.issuetype, at);
        self.typed_epic.hear(told.typed_epic, at);
        self.listed_epic.hear(told.listed_epic, at);
        self.parent
            .hear(told.parent.map(|Carried(parent)| parent), at);
        self.description
            .hear(told.description.map(|Carried(doc)| doc), at);
        if self.updated.as_ref().is_none_or(|held| time > held.millis) {
            self.updated = Some(HeardTime {
                millis: time,
                text: told.updated,
            });
        }
    }

    fn epic(&self) -> Option<bool> {
        match (&self.typed_epic.0, &self.listed_epic.0) {
            (Some(typed), Some(listed)) if listed.at.time > typed.at.time => Some(true),
            (Some(typed), _) => Some(typed.value),
            (None, listed) => listed.as_ref().map(|_| true),
        }
    }

    fn time(&self) -> Option<i64> {
        self.updated.as_ref().map(|held| held.millis)
    }

    fn onto(&self, row: &IssueRow) -> Option<IssueRow> {
        let mut filed = row.clone();
        let fields = &mut filed.fields;
        fields.updated.clone_from(&self.updated.as_ref()?.text);
        if let Some(summary) = self.summary.value() {
            fields.summary.clone_from(summary);
        }
        if let Some(status) = self.status.value() {
            fields.status.clone_from(status);
        }
        if let Some(issuetype) = self.issuetype.value() {
            fields.issuetype = Some(issuetype.clone());
        }
        if self.epic() == Some(true) {
            fields.issuetype.take_if(|kind| !is_epic_type(kind));
        }
        if let Some(parent) = self.parent.value() {
            fields.parent.clone_from(parent);
        }
        Some(filed)
    }

    fn description(&self) -> Option<&Value> {
        (self.description.time() == self.time())
            .then(|| self.description.value())?
            .and_then(Option::as_ref)
    }
}

impl AppModel {
    pub(super) fn learn_jira_reads(&mut self, msg: &Msg, asked: u64) -> Vec<Refile> {
        let mut refiles = Vec::new();
        let Some(Reads {
            epoch,
            read,
            filing,
        }) = self.reads_in(msg)
        else {
            return refiles;
        };
        if !self.in_main(epoch) {
            return refiles;
        }
        for (answered, told) in read {
            let described = told.description.is_some();
            self.jira_reads
                .entry(answered.clone())
                .or_default()
                .hear(told, asked);
            match filing {
                Filing::Refiles => refiles.push(Refile {
                    key: answered,
                    described,
                }),
                Filing::WaitsForTheOpen => {}
            }
        }
        refiles
    }

    pub(super) fn filed(&self, row: &IssueRow) -> Option<IssueRow> {
        self.jira_reads.get(&row.key)?.onto(row)
    }

    pub(super) fn heard_epic(&self, key: &str) -> Option<bool> {
        self.jira_reads.get(key)?.epic()
    }

    pub(super) fn filed_description(&self, key: &str) -> Option<&Value> {
        self.jira_reads.get(key)?.description()
    }

    pub(super) fn note_parent_write(&mut self, key: &str, confirmed: bool) {
        if confirmed {
            self.unread_parents.remove(key);
        } else {
            let read_at = self.parent_read_at(key);
            self.unread_parents.insert(key.to_owned(), read_at);
        }
    }

    pub(super) fn parent_write_unread(&self, key: &str) -> bool {
        self.unread_parents
            .get(key)
            .is_some_and(|read_at| *read_at == self.parent_read_at(key))
    }

    pub(super) fn parent_read(&self, key: &str) -> bool {
        self.parent_read_at(key).is_some()
    }

    pub(super) fn parent_read_at(&self, key: &str) -> Option<i64> {
        self.jira_reads.get(key)?.parent.time()
    }

    fn listed_under(&self, project: &str, list: ListId) -> Option<ParentRef> {
        self.epic_pane
            .as_ref()
            .filter(|_| list == ListId::Children && self.current.as_deref() == Some(project))
            .map(|pane| ParentRef {
                key: pane.key.clone(),
                fields: None,
            })
    }

    fn reads_in(&self, msg: &Msg) -> Option<Reads> {
        Some(match msg {
            Msg::ListPage {
                epoch,
                project,
                list,
                generation,
                token,
                result,
                ..
            } => {
                let under = self.listed_under(project, *list).filter(|_| {
                    self.answering(project, *list)
                        .is_some_and(|held| held.awaits(*generation, token.as_deref()))
                });
                Reads {
                    epoch: *epoch,
                    read: page_heard(*list, under.as_ref(), &result.as_ref().ok()?.0),
                    filing: Filing::Refiles,
                }
            }
            Msg::PaletteSearched { epoch, result, .. } => Reads {
                epoch: *epoch,
                read: result.as_ref().ok()?.iter().map(asked_row).collect(),
                filing: Filing::WaitsForTheOpen,
            },
            Msg::NewRowRead {
                epoch, of, result, ..
            } => {
                let row = result.as_ref().ok()?;
                let read = match of {
                    NewRow::Epic => (row.key.clone(), Told::row(row, None)),
                    NewRow::Child { .. } => asked_row(row),
                };
                Reads {
                    epoch: *epoch,
                    read: vec![read],
                    filing: Filing::Refiles,
                }
            }
            Msg::IssueLookedUp { epoch, result, .. } => Reads {
                epoch: *epoch,
                read: vec![asked_row(result.as_ref().ok()?)],
                filing: Filing::WaitsForTheOpen,
            },
            Msg::MembershipRead { epoch, result, .. } => Reads {
                epoch: *epoch,
                read: vec![asked_row(result.as_ref().ok()?)],
                filing: Filing::Refiles,
            },
            Msg::IssueRead { epoch, result, .. } => {
                let detail = result.as_ref().ok()?;
                let (key, mut told) = asked_row(&detail_row(detail));
                told.description = Some(Carried(detail.fields.description.clone()));
                Reads {
                    epoch: *epoch,
                    read: vec![(key, told)],
                    filing: Filing::Refiles,
                }
            }
            other => return field_reads(other),
        })
    }
}

fn page_heard(list: ListId, under: Option<&ParentRef>, rows: &[IssueRow]) -> Vec<(String, Told)> {
    rows.iter()
        .map(|row| {
            let told = match list {
                ListId::Epics(_) => Told::row(row, None).listed_as_epic(),
                ListId::Children => Told::row(row, under.map(|under| Carried(Some(under.clone())))),
                ListId::Issues(_)
                | ListId::Board
                | ListId::Section(_)
                | ListId::KanbanBacklog
                | ListId::AddExisting => Told::row(row, Some(Carried(row.fields.parent.clone()))),
            };
            (row.key.clone(), told)
        })
        .collect()
}

fn content_heard(content: &IssueContent, asked_for_the_parent: bool) -> Option<(String, Told)> {
    let fields = &content.fields;
    let told = Told {
        description: fields
            .get(DESCRIPTION_ID)
            .map(|doc| Carried(Some(doc.clone()).filter(|doc| !doc.is_null()))),
        parent: (asked_for_the_parent || fields.contains_key(PARENT_ID))
            .then(|| read_parent(content).ok().map(Carried))
            .flatten(),
        ..Told::at(updated_in(fields)?)
    };
    Some((content.key.clone(), told))
}

fn field_reads(msg: &Msg) -> Option<Reads> {
    Some(match msg {
        Msg::ContentRead { epoch, result, .. } => {
            Reads::read_back(*epoch, content_heard(result.as_ref().ok()?, false))
        }
        Msg::PropertyRead {
            epoch,
            field,
            result,
            ..
        } => {
            let content = result.as_ref().ok()?;
            Reads::read_back(*epoch, content_heard(content, field == PARENT_ID))
        }
        Msg::RemovalRead { epoch, result, .. } => {
            Reads::read_back(*epoch, content_heard(result.as_ref().ok()?, true))
        }
        Msg::TitleRead { epoch, result, .. } => {
            let title = result.as_ref().ok()?;
            let heard = Told::at(&title.fields.updated)
                .titled(title.fields.summary.as_deref().unwrap_or_default());
            Reads::read_back(*epoch, Some((title.key.clone(), heard)))
        }
        Msg::StatusRead { epoch, result, .. } => {
            let read = result.as_ref().ok()?;
            let heard = Told {
                status: Some(read.fields.status.clone()),
                ..Told::at(&read.fields.updated)
            };
            Reads::read_back(*epoch, Some((read.key.clone(), heard)))
        }
        Msg::ListPage { .. }
        | Msg::PaletteSearched { .. }
        | Msg::NewRowRead { .. }
        | Msg::IssueLookedUp { .. }
        | Msg::MembershipRead { .. }
        | Msg::IssueRead { .. }
        | Msg::Boot
        | Msg::FolderJudged { .. }
        | Msg::CopyWritten { .. }
        | Msg::CopyDeleted { .. }
        | Msg::EpicsRanked { .. }
        | Msg::StoriesRead { .. }
        | Msg::Intent(_)
        | Msg::ConfigLoaded(_)
        | Msg::TokenRead(_)
        | Msg::AccountChecked { .. }
        | Msg::SignInSaved(_)
        | Msg::TokenDeleted { .. }
        | Msg::ProjectsLoaded { .. }
        | Msg::IssuesOpened { .. }
        | Msg::CommentsRead { .. }
        | Msg::TransitionsLoaded { .. }
        | Msg::TransitionRan { .. }
        | Msg::MoveOfferRead { .. }
        | Msg::TitleSent { .. }
        | Msg::ContentSent { .. }
        | Msg::Timer { .. }
        | Msg::CreateTypesLoaded { .. }
        | Msg::CreateFieldsLoaded { .. }
        | Msg::PropertySent { .. }
        | Msg::IssuesMoved { .. }
        | Msg::PicksLoaded { .. }
        | Msg::PeopleRead { .. }
        | Msg::ValuesRead { .. }
        | Msg::LandingLoaded { .. }
        | Msg::IssueCreated { .. }
        | Msg::EpicsOpened { .. }
        | Msg::ProgressCounted { .. }
        | Msg::EpicTypesRead { .. }
        | Msg::CandidateTypesRead { .. }
        | Msg::AttachSent { .. }
        | Msg::ParentCleared { .. }
        | Msg::ChildScreensLoaded { .. }
        | Msg::BoardListed { .. }
        | Msg::BoardSprintRead { .. }
        | Msg::BoardLoaded { .. }
        | Msg::BoardProjectRead { .. }
        | Msg::BoardFilterRead { .. }
        | Msg::BoardConfigured { .. }
        | Msg::BacklogListed { .. }
        | Msg::BacklogSprintsRead { .. }
        | Msg::BacklogLoaded { .. } => return None,
    })
}

#[derive(Debug, Clone, Copy)]
enum Filing {
    Refiles,
    WaitsForTheOpen,
}

struct Reads {
    epoch: u64,
    read: Vec<(String, Told)>,
    filing: Filing,
}

impl Reads {
    fn read_back(epoch: u64, read: Option<(String, Told)>) -> Self {
        Self {
            epoch,
            read: read.into_iter().collect(),
            filing: Filing::Refiles,
        }
    }
}

pub(super) fn detail_row(detail: &IssueDetail) -> IssueRow {
    let values = &detail.fields.values;
    IssueRow {
        key: detail.key.clone(),
        fields: RowFields {
            summary: detail.fields.summary.clone(),
            status: detail.fields.status.clone(),
            issuetype: values.get("issuetype").and_then(read_as),
            priority: None,
            assignee: None,
            parent: values.get(PARENT_ID).and_then(read_as),
            labels: Vec::new(),
            updated: updated_in(values).unwrap_or_default().to_owned(),
            project: None,
        },
    }
}

fn asked_row(row: &IssueRow) -> (String, Told) {
    let parent = Some(Carried(row.fields.parent.clone()));
    (row.key.clone(), Told::row(row, parent))
}

fn updated_in(fields: &Map<String, Value>) -> Option<&str> {
    fields.get(UPDATED_ID).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(updated: &str, epic: bool) -> Told {
        Told {
            typed_epic: Some(epic),
            ..Told::at(updated)
        }
    }

    #[test]
    fn a_listing_at_the_time_of_a_typed_answer_leaves_the_kind_the_answer_named() {
        let first = "2026-01-01T00:00:00.000+0000";
        let later = "2026-01-01T00:00:01.000+0000";
        let mut heard = Heard::default();

        heard.hear(typed(first, false), 1);
        heard.hear(Told::at(first).listed_as_epic(), 2);
        assert_eq!(heard.epic(), Some(false));

        heard.hear(Told::at(later).listed_as_epic(), 3);
        assert_eq!(heard.epic(), Some(true));

        heard.hear(typed(later, false), 4);
        assert_eq!(heard.epic(), Some(false));
    }
}
