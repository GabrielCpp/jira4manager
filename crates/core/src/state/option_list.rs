use jira_api::AllowedValue;

use crate::copy;
use crate::state::field_kind::FieldKind;
use crate::state::field_value::{Entry, Held, Pick};
use crate::state::highlight;
use crate::state::pick_list::{
    PickAnswer, PickRead, PickWhat, Rows, Source, label_rows, narrow, sprint_picks,
};

pub const NONE_TOKEN: &str = "none";
pub const NEW_LABEL_TOKEN: &str = " new label";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clearing {
    Create,
    Edit,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadScope {
    pub project: String,
    pub issue: Option<String>,
    pub epic_types: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy)]
pub struct ListField<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub kind: FieldKind,
    pub assignee: bool,
    pub required: bool,
    pub allowed: &'a [AllowedValue],
    pub held: Option<&'a Held>,
    pub clearing: Clearing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionList {
    pub field: String,
    pub search: String,
    pub highlight: Option<String>,
    pub serial: u64,
    pub moved: bool,
    pub rows: Rows,
    spaces_left: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRow {
    pub token: String,
    pub label: String,
    pub detail: Option<String>,
    pub pick: Option<Pick>,
}

impl ListRow {
    #[must_use]
    pub fn followed(&self) -> &str {
        self.pick.as_ref().map_or(&self.token, |pick| &pick.token)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListState {
    Rows,
    Loading,
    Failed(String),
    Empty,
    NoMatches,
    Hint,
    NoBoard,
    Spaces,
}

#[must_use]
pub fn clearing_label(field: &ListField<'_>) -> Option<&'static str> {
    if field.required {
        return None;
    }
    let creating = field.clearing == Clearing::Create;
    match field.kind {
        FieldKind::Person if field.assignee => Some(copy::UNASSIGNED),
        FieldKind::Select | FieldKind::Person => Some(copy::NONE),
        FieldKind::Priority if creating => Some(copy::NONE),
        FieldKind::Parent => Some(copy::NO_EPIC),
        FieldKind::Sprint if creating => Some(copy::BACKLOG),
        _ => None,
    }
}

impl ListField<'_> {
    fn source(&self) -> Source {
        Source::of(self.kind, self.assignee)
    }

    fn screen_rows(&self, needle: &str) -> Vec<ListRow> {
        let mut rows: Vec<ListRow> = self
            .allowed
            .iter()
            .map(|value| ListRow {
                token: value.id.clone(),
                label: value.label().to_owned(),
                detail: None,
                pick: None,
            })
            .collect();
        if self.kind == FieldKind::Components {
            rows.sort_by_key(|row| row.label.to_lowercase());
        }
        let needle = needle.to_lowercase();
        rows.retain(|row| row.label.to_lowercase().contains(&needle));
        rows
    }

    fn chosen_rows(&self) -> Vec<ListRow> {
        let Some(held) = self.held else {
            return Vec::new();
        };
        if self.kind.is_set() {
            return self
                .screen_rows("")
                .into_iter()
                .filter(|row| held.ticked().contains(&row.token))
                .collect();
        }
        held.picked().into_iter().map(pick_row).collect()
    }

    fn ticked_picks(&self) -> Vec<Pick> {
        self.held
            .map(|held| held.picked().into_iter().cloned().collect())
            .unwrap_or_default()
    }

    fn current_token(&self) -> Option<String> {
        match &self.held?.entry {
            Entry::Choice(Some(token)) => Some(token.clone()),
            Entry::Set(ids) => self
                .allowed
                .iter()
                .find(|value| ids.contains(&value.id))
                .map(|value| value.id.clone()),
            Entry::One(Some(pick)) => Some(pick.token.clone()),
            Entry::Many(picks) => picks.first().map(|pick| pick.token.clone()),
            Entry::Choice(None) | Entry::Text(_) | Entry::One(None) => None,
        }
    }

    fn plan_read(&self, scope: &ReadScope, text: &str) -> (Rows, Option<PickWhat>) {
        let project = scope.project.clone();
        match self.source() {
            Source::Screen => (Rows::Screen, None),
            Source::Assignable => (
                Rows::Loading,
                Some(PickWhat::Assignable {
                    project,
                    issue: scope.issue.clone(),
                    text: (!text.is_empty()).then(|| text.to_owned()),
                }),
            ),
            Source::People if text.is_empty() => (Rows::Hint, None),
            Source::People => (
                Rows::Loading,
                Some(PickWhat::People {
                    text: text.to_owned(),
                }),
            ),
            Source::Labels if text.contains(char::is_whitespace) => (Rows::Ready(Vec::new()), None),
            Source::Labels => (
                Rows::Loading,
                Some(PickWhat::Labels {
                    prefix: (!text.is_empty()).then(|| text.to_owned()),
                }),
            ),
            Source::Epics if scope.epic_types.as_ref().is_some_and(Vec::is_empty) => {
                (Rows::Ready(Vec::new()), None)
            }
            Source::Epics => (
                Rows::Loading,
                Some(PickWhat::Epics {
                    project,
                    types: scope.epic_types.clone(),
                }),
            ),
            Source::Sprints => (Rows::Loading, Some(PickWhat::Sprints { project })),
        }
    }
}

pub(crate) fn clearing_row(label: &str) -> ListRow {
    ListRow {
        token: NONE_TOKEN.to_owned(),
        label: label.to_owned(),
        detail: None,
        pick: None,
    }
}

pub(crate) fn pick_row(pick: &Pick) -> ListRow {
    ListRow {
        token: pick.token.clone(),
        label: pick.label.clone(),
        detail: pick.detail.clone(),
        pick: Some(pick.clone()),
    }
}

fn create_row(text: &str) -> ListRow {
    ListRow {
        token: NEW_LABEL_TOKEN.to_owned(),
        label: copy::create_label(text),
        detail: None,
        pick: Some(Pick::label(text)),
    }
}

impl OptionList {
    #[must_use]
    pub fn open(field: &ListField<'_>, scope: &ReadScope, serial: u64) -> (Self, Option<PickRead>) {
        let (rows, what) = field.plan_read(scope, "");
        let mut list = Self {
            field: field.id.to_owned(),
            search: String::new(),
            highlight: None,
            serial,
            moved: false,
            rows,
            spaces_left: false,
        };
        list.settle_highlight(field, true);
        (list, what.map(|what| PickRead { serial, what }))
    }

    fn body_rows(&self, field: &ListField<'_>) -> Vec<ListRow> {
        match &self.rows {
            Rows::Loading if self.spaces_left => self.waiting_create(field),
            Rows::Loading | Rows::Hint | Rows::NoBoard => Vec::new(),
            Rows::Failed(_) => field.chosen_rows(),
            Rows::Screen => field.screen_rows(&self.search),
            Rows::Ready(picks) => match field.kind {
                FieldKind::Labels => {
                    let found = label_rows(picks, &field.ticked_picks(), &self.search);
                    let mut rows: Vec<ListRow> = found.rows.iter().map(pick_row).collect();
                    if let Some(text) = found.create {
                        rows.push(create_row(&text));
                    }
                    rows
                }
                FieldKind::Parent | FieldKind::Sprint => {
                    narrow(picks, &self.search).iter().map(pick_row).collect()
                }
                _ => picks.iter().map(pick_row).collect(),
            },
        }
    }

    fn waiting_create(&self, field: &ListField<'_>) -> Vec<ListRow> {
        let offered = !self.search.is_empty()
            && !field
                .ticked_picks()
                .iter()
                .any(|pick| pick.token == self.search);
        if offered {
            vec![create_row(&self.search)]
        } else {
            Vec::new()
        }
    }

    #[must_use]
    pub fn rows(&self, field: &ListField<'_>) -> Vec<ListRow> {
        let mut rows = Vec::new();
        if self.search.is_empty()
            && let Some(label) = clearing_label(field)
        {
            rows.push(clearing_row(label));
        }
        rows.extend(self.body_rows(field));
        rows
    }

    fn tokens(&self, field: &ListField<'_>) -> Vec<String> {
        self.rows(field).into_iter().map(|row| row.token).collect()
    }

    #[must_use]
    pub fn state(&self, field: &ListField<'_>) -> ListState {
        match &self.rows {
            Rows::Loading => ListState::Loading,
            Rows::Failed(text) => ListState::Failed(text.clone()),
            Rows::Hint => ListState::Hint,
            Rows::NoBoard => ListState::NoBoard,
            Rows::Screen | Rows::Ready(_) => {
                if field.kind == FieldKind::Labels && self.search.contains(char::is_whitespace) {
                    return ListState::Spaces;
                }
                let found = self
                    .body_rows(field)
                    .iter()
                    .any(|row| field.clearing == Clearing::Create || row.token != NEW_LABEL_TOKEN);
                if found {
                    ListState::Rows
                } else if self.search.is_empty() {
                    ListState::Empty
                } else {
                    ListState::NoMatches
                }
            }
        }
    }

    pub fn settle_highlight(&mut self, field: &ListField<'_>, prefer_current: bool) {
        let current = if prefer_current {
            field.current_token()
        } else {
            self.highlight.clone()
        };
        let tokens = self.tokens(field);
        let kept = current.filter(|token| tokens.contains(token));
        let lone_create = field.clearing == Clearing::Edit
            && tokens.first().is_some_and(|token| token == NEW_LABEL_TOKEN);
        self.highlight = match kept {
            Some(token) => Some(token),
            None if lone_create => None,
            None => highlight::settle(&tokens, None),
        };
    }

    fn restart(
        &mut self,
        field: &ListField<'_>,
        scope: &ReadScope,
        serial: &mut u64,
    ) -> Option<PickRead> {
        let (rows, what) = field.plan_read(scope, &self.search);
        *serial += 1;
        self.rows = rows;
        self.serial = *serial;
        self.settle_highlight(field, false);
        what.map(|what| PickRead {
            serial: *serial,
            what,
        })
    }

    pub fn set_search(
        &mut self,
        field: &ListField<'_>,
        scope: &ReadScope,
        text: &str,
        serial: &mut u64,
    ) -> Option<PickRead> {
        let had_space = self.search.contains(char::is_whitespace);
        self.spaces_left = field.kind == FieldKind::Labels
            && !text.contains(char::is_whitespace)
            && (had_space || self.spaces_left);
        text.clone_into(&mut self.search);
        self.moved = false;
        if field.source().reads_by_text() || matches!(self.rows, Rows::Failed(_)) {
            return self.restart(field, scope, serial);
        }
        self.settle_highlight(field, false);
        None
    }

    pub fn retry(
        &mut self,
        field: &ListField<'_>,
        scope: &ReadScope,
        serial: &mut u64,
    ) -> Option<PickRead> {
        if !matches!(self.rows, Rows::Failed(_)) {
            return None;
        }
        self.restart(field, scope, serial)
    }

    pub fn hold(&mut self, field: &ListField<'_>, serial: u64, answer: Result<PickAnswer, String>) {
        if self.serial != serial {
            return;
        }
        self.rows = match answer {
            Ok(PickAnswer::Picks(picks)) => Rows::Ready(picks),
            Ok(PickAnswer::Sprints(sprints)) => Rows::Ready(sprint_picks(&sprints)),
            Ok(PickAnswer::NoBoard) => Rows::NoBoard,
            Err(text) => Rows::Failed(text),
        };
        self.spaces_left = false;
        let prefer = !self.moved;
        self.settle_highlight(field, prefer);
    }

    pub fn move_highlight(&mut self, field: &ListField<'_>, down: bool) {
        let tokens = self.tokens(field);
        if let Some(token) = highlight::moved(&tokens, self.highlight.as_deref(), down) {
            self.highlight = Some(token);
            self.moved = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices() -> Vec<AllowedValue> {
        ["Alpha", "Beta", "Gamma"]
            .iter()
            .enumerate()
            .map(|(at, name)| AllowedValue {
                id: (at + 1).to_string(),
                name: Some((*name).to_owned()),
                value: None,
            })
            .collect()
    }

    fn held(kind: FieldKind, entry: Entry) -> Held {
        Held {
            kind,
            entry,
            touched: false,
        }
    }

    fn labels_held(labels: &[&str]) -> Held {
        let picks = labels.iter().map(|label| Pick::label(label)).collect();
        held(FieldKind::Labels, Entry::Many(picks))
    }

    fn field<'a>(
        kind: FieldKind,
        held: &'a Held,
        allowed: &'a [AllowedValue],
        required: bool,
    ) -> ListField<'a> {
        ListField {
            id: "customfield_1",
            name: "Field",
            kind,
            assignee: false,
            required,
            allowed,
            held: Some(held),
            clearing: Clearing::Edit,
        }
    }

    fn assignee(held: &Held, required: bool) -> ListField<'_> {
        ListField {
            assignee: true,
            ..field(FieldKind::Person, held, &[], required)
        }
    }

    fn labels(held: &Held) -> ListField<'_> {
        field(FieldKind::Labels, held, &[], false)
    }

    fn scope() -> ReadScope {
        ReadScope {
            project: "CASE".to_owned(),
            issue: Some("CASE-2".to_owned()),
            epic_types: Some(vec!["10000".to_owned()]),
        }
    }

    struct Open {
        list: OptionList,
        serial: u64,
    }

    impl Open {
        fn new(field: &ListField<'_>) -> (Self, Option<PickRead>) {
            let (list, read) = OptionList::open(field, &scope(), 1);
            (Self { list, serial: 1 }, read)
        }

        fn search(&mut self, field: &ListField<'_>, text: &str) -> Option<PickRead> {
            self.list
                .set_search(field, &scope(), text, &mut self.serial)
        }

        fn retry(&mut self, field: &ListField<'_>) -> Option<PickRead> {
            self.list.retry(field, &scope(), &mut self.serial)
        }

        fn answer(&mut self, field: &ListField<'_>, picks: Vec<Pick>) {
            let serial = self.list.serial;
            self.list.hold(field, serial, Ok(PickAnswer::Picks(picks)));
        }

        fn labels_answer(&mut self, field: &ListField<'_>, labels: &[&str]) {
            let picks = labels.iter().map(|label| Pick::label(label)).collect();
            self.answer(field, picks);
        }

        fn fail(&mut self, field: &ListField<'_>) {
            let serial = self.list.serial;
            self.list.hold(field, serial, Err("down".to_owned()));
        }

        fn shown(&self, field: &ListField<'_>) -> Vec<String> {
            self.list
                .rows(field)
                .into_iter()
                .map(|row| row.label)
                .collect()
        }

        fn highlighted(&self) -> Option<&str> {
            self.list.highlight.as_deref()
        }
    }

    fn what(read: Option<PickRead>) -> PickWhat {
        read.unwrap().what
    }

    #[test]
    fn an_optional_person_select_or_epic_list_leads_with_its_clearing_row() {
        let nobody = held(FieldKind::Person, Entry::One(None));
        let no_option = held(FieldKind::Select, Entry::Choice(None));
        let no_epic = held(FieldKind::Parent, Entry::One(None));
        let allowed = choices();
        let cases = [
            (assignee(&nobody, false), "Unassigned"),
            (field(FieldKind::Person, &nobody, &[], false), "None"),
            (
                field(FieldKind::Select, &no_option, &allowed, false),
                "None",
            ),
            (field(FieldKind::Parent, &no_epic, &[], false), "No epic"),
        ];
        for (list_field, clearing) in cases {
            let (open, _) = Open::new(&list_field);

            assert_eq!(open.shown(&list_field)[0], clearing);
            assert_eq!(open.list.rows(&list_field)[0].token, NONE_TOKEN);
        }
    }

    #[test]
    fn a_required_field_and_the_other_kinds_offer_no_clearing_row() {
        let nobody = held(FieldKind::Person, Entry::One(None));
        for required_field in [
            assignee(&nobody, true),
            field(FieldKind::Person, &nobody, &[], true),
            field(FieldKind::Select, &nobody, &[], true),
            field(FieldKind::Parent, &nobody, &[], true),
        ] {
            assert_eq!(
                clearing_label(&required_field),
                None,
                "{:?}",
                required_field.kind
            );
        }
        for kind in [
            FieldKind::Priority,
            FieldKind::Radio,
            FieldKind::Checkbox,
            FieldKind::MultiSelect,
            FieldKind::Components,
            FieldKind::Versions,
            FieldKind::People,
            FieldKind::Labels,
        ] {
            for required in [false, true] {
                let list_field = field(kind, &nobody, &[], required);
                assert_eq!(clearing_label(&list_field), None, "{kind:?}");
            }
        }
    }

    #[test]
    fn the_clearing_row_shows_only_while_the_search_is_empty() {
        let none = held(FieldKind::Select, Entry::Choice(None));
        let allowed = choices();
        let list_field = field(FieldKind::Select, &none, &allowed, false);
        let (mut open, _) = Open::new(&list_field);

        open.search(&list_field, "bet");
        assert_eq!(open.shown(&list_field), ["Beta"]);
        open.search(&list_field, "");

        assert_eq!(open.shown(&list_field)[0], "None");
    }

    #[test]
    fn a_list_of_the_edit_screens_choices_opens_on_the_held_one_with_no_read() {
        let beta = held(FieldKind::Priority, Entry::Choice(Some("2".to_owned())));
        let allowed = choices();
        let list_field = field(FieldKind::Priority, &beta, &allowed, false);

        let (open, read) = Open::new(&list_field);

        assert_eq!(read, None);
        assert_eq!(open.shown(&list_field), ["Alpha", "Beta", "Gamma"]);
        assert_eq!(open.highlighted(), Some("2"));
        assert_eq!(open.list.state(&list_field), ListState::Rows);
    }

    #[test]
    fn a_list_with_nothing_held_highlights_its_first_row() {
        let none = held(FieldKind::Checkbox, Entry::Set(Vec::new()));
        let allowed = choices();
        let list_field = field(FieldKind::Checkbox, &none, &allowed, false);

        let (open, _) = Open::new(&list_field);

        assert_eq!(open.highlighted(), Some("1"));
    }

    #[test]
    fn local_choices_narrow_ignoring_case_without_a_read_and_say_empty_or_no_match() {
        let none = held(FieldKind::MultiSelect, Entry::Set(Vec::new()));
        let allowed = choices();
        let list_field = field(FieldKind::MultiSelect, &none, &allowed, false);
        let (mut open, _) = Open::new(&list_field);

        assert_eq!(open.search(&list_field, "AL"), None);
        assert_eq!(open.shown(&list_field), ["Alpha"]);
        assert_eq!(open.search(&list_field, "zzz"), None);
        assert_eq!(open.list.state(&list_field), ListState::NoMatches);
        assert_eq!(open.highlighted(), None);

        let nothing = field(FieldKind::MultiSelect, &none, &[], false);
        let (mut empty, _) = Open::new(&nothing);
        assert_eq!(empty.list.state(&nothing), ListState::Empty);
        empty.search(&nothing, "a");
        assert_eq!(empty.list.state(&nothing), ListState::NoMatches);
    }

    #[test]
    fn assignee_labels_and_epic_open_loading_with_one_read_and_other_users_with_a_hint() {
        let nobody = held(FieldKind::Person, Entry::One(None));
        let none = labels_held(&[]);
        let no_epic = held(FieldKind::Parent, Entry::One(None));
        let cases = [
            (
                assignee(&nobody, false),
                PickWhat::Assignable {
                    project: "CASE".to_owned(),
                    issue: Some("CASE-2".to_owned()),
                    text: None,
                },
            ),
            (labels(&none), PickWhat::Labels { prefix: None }),
            (
                field(FieldKind::Parent, &no_epic, &[], false),
                PickWhat::Epics {
                    project: "CASE".to_owned(),
                    types: Some(vec!["10000".to_owned()]),
                },
            ),
        ];
        for (list_field, expected) in cases {
            let (open, read) = Open::new(&list_field);

            assert_eq!(what(read), expected);
            assert_eq!(open.list.state(&list_field), ListState::Loading);
        }
        for kind in [FieldKind::Person, FieldKind::People] {
            let list_field = field(kind, &nobody, &[], false);

            let (open, read) = Open::new(&list_field);

            assert_eq!(read, None, "{kind:?}");
            assert_eq!(open.list.state(&list_field), ListState::Hint, "{kind:?}");
        }
    }

    #[test]
    fn no_held_row_shows_while_a_read_is_out_and_the_clearing_row_stays() {
        let ana = held(FieldKind::Person, Entry::One(Some(Pick::label("acc-1"))));
        let list_field = assignee(&ana, false);
        let (mut open, _) = Open::new(&list_field);

        assert_eq!(open.shown(&list_field), ["Unassigned"]);
        assert_eq!(open.highlighted(), Some(NONE_TOKEN));
        open.answer(
            &list_field,
            vec![Pick::label("acc-2"), Pick::label("acc-1")],
        );

        assert_eq!(open.shown(&list_field), ["Unassigned", "acc-2", "acc-1"]);
        assert_eq!(open.highlighted(), Some("acc-1"));

        let carried = labels_held(&["triaged"]);
        let label_field = labels(&carried);
        let (labels_open, _) = Open::new(&label_field);
        assert_eq!(labels_open.shown(&label_field), Vec::<String>::new());
        assert_eq!(labels_open.highlighted(), None);
    }

    #[test]
    fn a_failed_read_shows_the_clearing_and_ticked_rows_and_try_again_reads_the_same() {
        let ana = held(FieldKind::Person, Entry::One(Some(Pick::label("acc-1"))));
        let list_field = assignee(&ana, false);
        let (mut open, first) = Open::new(&list_field);

        open.fail(&list_field);

        assert_eq!(
            open.list.state(&list_field),
            ListState::Failed("down".to_owned())
        );
        assert_eq!(open.shown(&list_field), ["Unassigned", "acc-1"]);
        let again = open.retry(&list_field);
        assert_eq!(what(again), what(first));
        assert_eq!(open.list.state(&list_field), ListState::Loading);
        assert_eq!(open.retry(&list_field), None);
    }

    #[test]
    fn typing_after_a_failure_reads_again() {
        let none = labels_held(&["triaged"]);
        let list_field = labels(&none);
        let (mut open, _) = Open::new(&list_field);
        open.fail(&list_field);

        let read = open.search(&list_field, "bu");

        assert_eq!(
            what(read),
            PickWhat::Labels {
                prefix: Some("bu".to_owned())
            }
        );
        assert_eq!(open.list.state(&list_field), ListState::Loading);
    }

    #[test]
    fn a_search_kind_reads_each_text_and_drops_the_older_answer() {
        let nobody = held(FieldKind::Person, Entry::One(None));
        let list_field = field(FieldKind::Person, &nobody, &[], false);
        let (mut open, _) = Open::new(&list_field);
        let older = open.search(&list_field, "a").unwrap();
        let newer = open.search(&list_field, "an").unwrap();
        assert_ne!(older.serial, newer.serial);

        open.list.hold(
            &list_field,
            older.serial,
            Ok(PickAnswer::Picks(vec![Pick::label("old")])),
        );
        assert_eq!(open.list.state(&list_field), ListState::Loading);
        open.answer(&list_field, vec![Pick::label("new")]);

        assert_eq!(open.shown(&list_field), ["new"]);
    }

    #[test]
    fn an_emptied_other_user_search_returns_to_the_hint_with_no_read() {
        let nobody = held(FieldKind::People, Entry::Many(Vec::new()));
        let list_field = field(FieldKind::People, &nobody, &[], false);
        let (mut open, _) = Open::new(&list_field);
        open.search(&list_field, "a");

        let read = open.search(&list_field, "");

        assert_eq!(read, None);
        assert_eq!(open.list.state(&list_field), ListState::Hint);
    }

    #[test]
    fn epics_narrow_on_arrival_and_never_read_again() {
        let no_epic = held(FieldKind::Parent, Entry::One(None));
        let list_field = field(FieldKind::Parent, &no_epic, &[], false);
        let (mut open, _) = Open::new(&list_field);

        assert_eq!(open.search(&list_field, "AUD"), None);
        assert_eq!(open.list.state(&list_field), ListState::Loading);
        open.answer(
            &list_field,
            vec![
                Pick::epic("CASE-9", "Audit trail"),
                Pick::epic("CASE-10", "Intake"),
            ],
        );

        assert_eq!(open.shown(&list_field), ["CASE-9 Audit trail"]);
        assert_eq!(open.search(&list_field, "case-10"), None);
        assert_eq!(open.shown(&list_field), ["CASE-10 Intake"]);
        assert_eq!(open.search(&list_field, "zzz"), None);
        assert_eq!(open.list.state(&list_field), ListState::NoMatches);
        assert_eq!(open.shown(&list_field), Vec::<String>::new());
    }

    #[test]
    fn a_done_epic_the_issue_holds_is_not_a_row() {
        let done = held(
            FieldKind::Parent,
            Entry::One(Some(Pick::epic("CASE-11", "Retired"))),
        );
        let list_field = field(FieldKind::Parent, &done, &[], false);
        let (mut open, _) = Open::new(&list_field);

        open.answer(&list_field, vec![Pick::epic("CASE-9", "Audit")]);

        assert_eq!(open.shown(&list_field), ["No epic", "CASE-9 Audit"]);
        assert_eq!(open.highlighted(), Some(NONE_TOKEN));
    }

    #[test]
    fn an_empty_answer_is_empty_without_text_and_no_match_with_it() {
        let nobody = held(FieldKind::Person, Entry::One(None));
        let list_field = assignee(&nobody, false);
        let (mut open, _) = Open::new(&list_field);

        open.answer(&list_field, Vec::new());
        assert_eq!(open.list.state(&list_field), ListState::Empty);
        assert_eq!(open.shown(&list_field), ["Unassigned"]);
        open.search(&list_field, "zz");
        open.answer(&list_field, Vec::new());

        assert_eq!(open.list.state(&list_field), ListState::NoMatches);
        assert_eq!(open.highlighted(), None);
    }

    fn label_list(held: &Held, text: &str) -> (Vec<String>, ListState, Option<String>) {
        let list_field = labels(held);
        let (mut open, _) = Open::new(&list_field);
        open.labels_answer(&list_field, &["bug"]);
        if !text.is_empty() {
            open.search(&list_field, text);
            let found: &[&str] = if "bug".starts_with(&text.to_lowercase()) {
                &["bug"]
            } else {
                &[]
            };
            open.labels_answer(&list_field, found);
        }
        (
            open.shown(&list_field),
            open.list.state(&list_field),
            open.list.highlight.clone(),
        )
    }

    #[test]
    fn an_empty_label_search_lists_the_labels_with_no_create_row() {
        let carried = labels_held(&["triaged"]);

        let (rows, state, _) = label_list(&carried, "");

        assert_eq!(rows, ["triaged", "bug"]);
        assert_eq!(state, ListState::Rows);
    }

    #[test]
    fn an_exact_label_has_no_create_row_and_is_highlighted() {
        let carried = labels_held(&["triaged"]);

        let (bug, _, bug_highlight) = label_list(&carried, "bug");
        let (triaged, _, triaged_highlight) = label_list(&carried, "triaged");

        assert_eq!(bug, ["bug"]);
        assert_eq!(bug_highlight.as_deref(), Some("bug"));
        assert_eq!(triaged, ["triaged"]);
        assert_eq!(triaged_highlight.as_deref(), Some("triaged"));
    }

    #[test]
    fn a_case_variant_or_a_part_of_a_label_offers_create_after_it() {
        let carried = labels_held(&["triaged"]);
        for (text, create) in [("Bug", "Create Bug"), ("bu", "Create bu")] {
            let (rows, state, highlight) = label_list(&carried, text);

            assert_eq!(rows, ["bug", create]);
            assert_eq!(state, ListState::Rows);
            assert_eq!(highlight.as_deref(), Some("bug"));
        }
    }

    #[test]
    fn a_lone_create_row_says_no_matches_and_is_highlighted_only_by_a_move() {
        let carried = labels_held(&["triaged"]);
        let list_field = labels(&carried);
        let (mut open, _) = Open::new(&list_field);
        open.labels_answer(&list_field, &["bug"]);
        open.search(&list_field, "zzz");
        open.labels_answer(&list_field, &[]);

        assert_eq!(open.shown(&list_field), ["Create zzz"]);
        assert_eq!(open.list.state(&list_field), ListState::NoMatches);
        assert_eq!(open.highlighted(), None);
        open.list.settle_highlight(&list_field, false);
        assert_eq!(open.highlighted(), None);
        open.list.move_highlight(&list_field, true);

        assert_eq!(open.highlighted(), Some(NEW_LABEL_TOKEN));
    }

    #[test]
    fn a_text_with_whitespace_shows_only_the_spaces_state_and_reads_nothing() {
        let carried = labels_held(&["triaged"]);
        for text in ["two words", " bug", "bug ", "bug\tx"] {
            let list_field = labels(&carried);
            let (mut open, _) = Open::new(&list_field);
            open.labels_answer(&list_field, &["bug"]);

            assert_eq!(open.search(&list_field, text), None, "{text:?}");

            assert_eq!(open.list.state(&list_field), ListState::Spaces);
            assert_eq!(open.shown(&list_field), Vec::<String>::new());
            assert_eq!(open.highlighted(), None);
            assert_eq!(open.search(&list_field, "still two"), None);
            assert_eq!(open.list.state(&list_field), ListState::Spaces);
        }
    }

    fn after_a_removed_space(list_field: &ListField<'_>) -> (Open, Option<PickRead>) {
        let (mut open, _) = Open::new(list_field);
        open.labels_answer(list_field, &["bug"]);
        open.search(list_field, "bug ");
        let read = open.search(list_field, "bug");
        (open, read)
    }

    #[test]
    fn a_removed_space_brings_the_create_row_back_at_once_beside_loading() {
        let carried = labels_held(&["triaged"]);
        let list_field = labels(&carried);

        let (open, read) = after_a_removed_space(&list_field);

        assert_eq!(
            what(read),
            PickWhat::Labels {
                prefix: Some("bug".to_owned())
            }
        );
        assert_eq!(open.list.state(&list_field), ListState::Loading);
        assert_eq!(open.shown(&list_field), ["Create bug"]);
        assert_eq!(open.highlighted(), None);
    }

    #[test]
    fn an_answer_that_lists_the_exact_text_takes_the_returned_create_row_away() {
        let carried = labels_held(&["triaged"]);
        let list_field = labels(&carried);
        let (mut open, _) = after_a_removed_space(&list_field);

        open.labels_answer(&list_field, &["bug"]);

        assert_eq!(open.shown(&list_field), ["bug"]);
        open.search(&list_field, "bu");
        assert_eq!(open.shown(&list_field), Vec::<String>::new());
    }

    #[test]
    fn a_removed_space_offers_no_create_row_for_a_carried_label() {
        let carried = labels_held(&["bug"]);
        let list_field = labels(&carried);

        let (open, _) = after_a_removed_space(&list_field);

        assert_eq!(open.shown(&list_field), Vec::<String>::new());
    }

    #[test]
    fn a_reopened_list_has_no_returned_create_row() {
        let carried = labels_held(&["triaged"]);
        let list_field = labels(&carried);
        let _ = after_a_removed_space(&list_field);

        let (reopened, _) = Open::new(&list_field);

        assert_eq!(reopened.shown(&list_field), Vec::<String>::new());
        assert_eq!(reopened.list.search, "");
    }

    #[test]
    fn a_failed_label_search_offers_no_create_row() {
        let carried = labels_held(&["triaged"]);
        let list_field = labels(&carried);
        let (mut open, _) = after_a_removed_space(&list_field);

        open.fail(&list_field);

        assert_eq!(open.shown(&list_field), ["triaged"]);
        assert_eq!(
            open.list.state(&list_field),
            ListState::Failed("down".to_owned())
        );
    }
}
