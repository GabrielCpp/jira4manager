use jira_api::{AllowedValue, EditField, IssueEdit};
use serde_json::{Map, Value, json};

use super::field_kind::{FieldKind, system_is};
use super::field_value::{self, Held, Pick, flipped, number_json, pick_of};
use super::in_flight::Confirm;
use super::option_list::{ListRow, NONE_TOKEN, OptionList};
use super::properties::{Entry, is_empty, object_text, text_of};
use super::when::number_text;
use crate::copy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertySave {
    pub name: String,
    pub kind: FieldKind,
    pub pending: Value,
    pub confirmed_at: Option<i64>,
}

impl Confirm for PropertySave {
    fn confirm(&mut self, at: i64) {
        self.confirmed_at = Some(at);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyInput {
    pub field: String,
    pub revision: u64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneControl {
    List(OptionList),
    Input(PropertyInput),
}

impl PaneControl {
    #[must_use]
    pub fn field(&self) -> &str {
        match self {
            Self::List(list) => &list.field,
            Self::Input(input) => &input.field,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    Unchanged,
    Invalid(String),
    Send(Held),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub pending: Value,
    pub edit: IssueEdit,
}

#[must_use]
pub fn editable(entry: &Entry, field: Option<&EditField>) -> bool {
    let Some(field) = field else {
        return false;
    };
    if matches!(
        entry.kind,
        FieldKind::Locked | FieldKind::Sprint | FieldKind::Paragraph
    ) || system_is(&entry.schema, "reporter")
    {
        return false;
    }
    let allows = |operation: &str| field.operations.iter().any(|own| own == operation);
    if entry.kind == FieldKind::Labels {
        allows("add") && allows("remove")
    } else {
        allows("set")
    }
}

fn held_items(value: &Value) -> Vec<&Value> {
    match value {
        Value::Null => Vec::new(),
        Value::Array(list) => list.iter().collect(),
        other => vec![other],
    }
}

fn matched<'a>(item: &Value, choices: &'a [AllowedValue]) -> Option<&'a AllowedValue> {
    let id = item.get("id").and_then(Value::as_str);
    let label = object_text(item);
    choices
        .iter()
        .find(|choice| Some(choice.id.as_str()) == id)
        .or_else(|| {
            choices
                .iter()
                .find(|choice| Some(choice.label()) == label.as_deref())
        })
}

#[must_use]
pub fn choices_of(kind: FieldKind, value: &Value, allowed: &[AllowedValue]) -> Vec<AllowedValue> {
    let mut choices = allowed.to_vec();
    if !kind.is_single() && !kind.is_set() {
        return choices;
    }
    for item in held_items(value) {
        if matched(item, &choices).is_some() {
            continue;
        }
        let Some(label) = object_text(item) else {
            continue;
        };
        choices.push(AllowedValue {
            id: text_of(item, "id").unwrap_or_else(|| label.clone()),
            name: text_of(item, "name"),
            value: text_of(item, "value"),
        });
    }
    choices
}

#[must_use]
pub fn held_of(kind: FieldKind, value: &Value, choices: &[AllowedValue]) -> Held {
    let ids = || {
        held_items(value)
            .into_iter()
            .filter_map(|item| matched(item, choices).map(|choice| choice.id.clone()))
    };
    let picks = || {
        held_items(value)
            .into_iter()
            .filter_map(|item| pick_of(kind, item))
    };
    let entry = if kind.is_single() {
        field_value::Entry::Choice(ids().next())
    } else if kind.is_set() {
        field_value::Entry::Set(ids().collect())
    } else if kind.is_one() {
        field_value::Entry::One(picks().next())
    } else if kind.is_many() {
        field_value::Entry::Many(picks().collect())
    } else {
        field_value::Entry::Text(input_text(value))
    };
    Held {
        kind,
        entry,
        touched: false,
    }
}

#[must_use]
pub fn input_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number_text(number),
        _ => String::new(),
    }
}

fn person_value(pick: &Pick) -> Value {
    let mut person = Map::new();
    person.insert("accountId".to_owned(), json!(pick.token));
    person.insert("displayName".to_owned(), json!(pick.label));
    if let Some(detail) = pick.detail.as_ref().filter(|detail| detail.contains('@')) {
        person.insert("emailAddress".to_owned(), json!(detail));
    }
    Value::Object(person)
}

fn choice_value(kind: FieldKind, choice: &AllowedValue) -> Value {
    match kind {
        FieldKind::Priority | FieldKind::Components | FieldKind::Versions => {
            json!({ "id": choice.id, "name": choice.label() })
        }
        FieldKind::Select
        | FieldKind::MultiSelect
        | FieldKind::Radio
        | FieldKind::Checkbox
        | FieldKind::Number
        | FieldKind::Date
        | FieldKind::Text
        | FieldKind::Url
        | FieldKind::Paragraph
        | FieldKind::Person
        | FieldKind::People
        | FieldKind::Labels
        | FieldKind::Parent
        | FieldKind::Sprint
        | FieldKind::Locked => {
            json!({ "id": choice.id, "value": choice.label() })
        }
    }
}

#[must_use]
pub fn value_of(held: &Held, choices: &[AllowedValue]) -> Value {
    let kind = held.kind;
    match &held.entry {
        field_value::Entry::Choice(chosen) => choices
            .iter()
            .find(|choice| Some(&choice.id) == chosen.as_ref())
            .map_or(Value::Null, |choice| choice_value(kind, choice)),
        field_value::Entry::Set(ids) => choices
            .iter()
            .filter(|choice| ids.contains(&choice.id))
            .map(|choice| choice_value(kind, choice))
            .collect(),
        field_value::Entry::One(None) => Value::Null,
        field_value::Entry::One(Some(pick)) if kind == FieldKind::Parent => {
            json!({ "key": pick.token, "fields": { "summary": pick.summary() } })
        }
        field_value::Entry::One(Some(pick)) => person_value(pick),
        field_value::Entry::Many(picks) if kind == FieldKind::Labels => {
            picks.iter().map(|pick| json!(pick.token)).collect()
        }
        field_value::Entry::Many(picks) => picks.iter().map(person_value).collect(),
        field_value::Entry::Text(text) if text.trim().is_empty() => Value::Null,
        field_value::Entry::Text(text) => match kind {
            FieldKind::Number => number_json(text).unwrap_or(Value::Null),
            FieldKind::Date | FieldKind::Url => json!(text.trim()),
            FieldKind::Priority
            | FieldKind::Select
            | FieldKind::MultiSelect
            | FieldKind::Radio
            | FieldKind::Checkbox
            | FieldKind::Text
            | FieldKind::Paragraph
            | FieldKind::Person
            | FieldKind::People
            | FieldKind::Labels
            | FieldKind::Components
            | FieldKind::Versions
            | FieldKind::Parent
            | FieldKind::Sprint
            | FieldKind::Locked => json!(text),
        },
    }
}

#[must_use]
pub fn change_of(field: &str, after: &Held, choices: &[AllowedValue]) -> Change {
    let sent = after.wire(choices).unwrap_or_else(|| {
        if after.kind.multiple() {
            Value::Array(Vec::new())
        } else {
            Value::Null
        }
    });
    Change {
        pending: value_of(after, choices),
        edit: IssueEdit::field(field, sent),
    }
}

#[must_use]
pub fn choose(
    field: &str,
    held: &Held,
    row: &ListRow,
    required: bool,
    choices: &[AllowedValue],
) -> Option<Change> {
    let kind = held.kind;
    let entry = if kind.is_one() {
        field_value::Entry::One(row.pick.clone())
    } else if kind.is_many() {
        let picks: Vec<Pick> = held.picked().into_iter().cloned().collect();
        let pick = row
            .pick
            .clone()
            .or_else(|| picks.iter().find(|pick| pick.token == row.token).cloned())?;
        field_value::Entry::Many(flipped(&picks, pick, |own, other| own.token == other.token))
    } else if kind.is_set() {
        field_value::Entry::Set(flipped(held.ticked(), row.token.clone(), String::eq))
    } else {
        let token = Some(row.token.clone()).filter(|token| token != NONE_TOKEN);
        field_value::Entry::Choice(token)
    };
    let after = Held {
        kind,
        entry,
        touched: true,
    };
    if required && kind.multiple() && after.is_empty() {
        return None;
    }
    if kind != FieldKind::Labels {
        return Some(change_of(field, &after, choices));
    }
    let label = row.followed();
    let edit = if after.picked().iter().any(|pick| pick.token == label) {
        IssueEdit::add_label(label)
    } else {
        IssueEdit::remove_label(label)
    };
    Some(Change {
        pending: value_of(&after, choices),
        edit,
    })
}

fn same_number(typed: &str, held: &Value) -> bool {
    field_value::valid_number(typed)
        && number_json(typed)
            .as_ref()
            .and_then(Value::as_number)
            .map(number_text)
            == held.as_number().map(number_text)
}

#[must_use]
pub fn judge_input(
    kind: FieldKind,
    typed: &str,
    held: &Value,
    required: bool,
    name: &str,
) -> Typed {
    let line = typed.replace(['\r', '\n'], "");
    let trimmed = line.trim();
    let held_text = input_text(held);
    let held_empty = is_empty(held);
    let unchanged = match kind {
        FieldKind::Number => same_number(trimmed, held),
        FieldKind::Date => trimmed == held_text,
        FieldKind::Url => trimmed == held_text.trim(),
        FieldKind::Priority
        | FieldKind::Select
        | FieldKind::MultiSelect
        | FieldKind::Radio
        | FieldKind::Checkbox
        | FieldKind::Text
        | FieldKind::Paragraph
        | FieldKind::Person
        | FieldKind::People
        | FieldKind::Labels
        | FieldKind::Components
        | FieldKind::Versions
        | FieldKind::Parent
        | FieldKind::Sprint
        | FieldKind::Locked => line == held_text,
    };
    if unchanged || (trimmed.is_empty() && held_empty) {
        return Typed::Unchanged;
    }
    if trimmed.is_empty() && required {
        return Typed::Invalid(copy::field_required(name));
    }
    let refusal = match kind {
        FieldKind::Number if !field_value::valid_number(trimmed) => Some(copy::ENTER_A_NUMBER),
        FieldKind::Date if !field_value::valid_date(trimmed) => Some(copy::ENTER_A_DATE),
        FieldKind::Url if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) => {
            Some(copy::ENTER_A_WEB_ADDRESS)
        }
        FieldKind::Priority
        | FieldKind::Select
        | FieldKind::MultiSelect
        | FieldKind::Radio
        | FieldKind::Checkbox
        | FieldKind::Number
        | FieldKind::Date
        | FieldKind::Text
        | FieldKind::Url
        | FieldKind::Paragraph
        | FieldKind::Person
        | FieldKind::People
        | FieldKind::Labels
        | FieldKind::Components
        | FieldKind::Versions
        | FieldKind::Parent
        | FieldKind::Sprint
        | FieldKind::Locked => None,
    };
    if let Some(refusal) = refusal.filter(|_| !trimmed.is_empty()) {
        return Typed::Invalid(refusal.to_owned());
    }
    let after = Held {
        kind,
        entry: field_value::Entry::Text(line),
        touched: true,
    };
    Typed::Send(after)
}

#[must_use]
pub fn readable(kind: FieldKind, value: &Value) -> bool {
    if is_empty(value) {
        return true;
    }
    let every = |reads: &dyn Fn(&Value) -> bool| {
        value.as_array().is_some_and(|list| list.iter().all(reads))
    };
    match kind {
        FieldKind::Number => value.is_number(),
        FieldKind::Date | FieldKind::Text | FieldKind::Url => value.is_string(),
        FieldKind::Priority | FieldKind::Select | FieldKind::Radio => object_text(value).is_some(),
        FieldKind::Person | FieldKind::Parent => pick_of(kind, value).is_some(),
        FieldKind::People | FieldKind::Labels => every(&|item| pick_of(kind, item).is_some()),
        FieldKind::MultiSelect
        | FieldKind::Checkbox
        | FieldKind::Components
        | FieldKind::Versions => every(&|item| object_text(item).is_some()),
        FieldKind::Sprint | FieldKind::Paragraph | FieldKind::Locked => true,
    }
}

#[cfg(test)]
mod tests {
    use jira_api::FieldSchema;

    use super::*;

    const FIELD: &str = "customfield_1";

    fn choice(id: &str, label: &str) -> AllowedValue {
        AllowedValue {
            id: id.to_owned(),
            name: Some(label.to_owned()),
            value: None,
        }
    }

    fn two_choices() -> Vec<AllowedValue> {
        vec![choice("1", "Alpha"), choice("2", "Beta")]
    }

    fn picked_row(pick: Pick) -> ListRow {
        ListRow {
            token: pick.token.clone(),
            label: pick.label.clone(),
            detail: pick.detail.clone(),
            pick: Some(pick),
        }
    }

    fn listed_row(token: &str) -> ListRow {
        ListRow {
            token: token.to_owned(),
            label: token.to_owned(),
            detail: None,
            pick: None,
        }
    }

    fn person_row(account: &str, name: &str) -> ListRow {
        picked_row(Pick {
            token: account.to_owned(),
            label: name.to_owned(),
            detail: None,
        })
    }

    fn picked(
        kind: FieldKind,
        field: &str,
        value: &Value,
        row: &ListRow,
        required: bool,
    ) -> Option<Change> {
        let choices = choices_of(kind, value, &two_choices());
        let held = held_of(kind, value, &choices);
        choose(field, &held, row, required, &choices)
    }

    fn body(kind: FieldKind, field: &str, value: &Value, row: &ListRow) -> Value {
        picked(kind, field, value, row, false).unwrap().edit.body()
    }

    fn typed(kind: FieldKind, text: &str, held: &Value, required: bool) -> Typed {
        judge_input(kind, text, held, required, "Field")
    }

    fn sends(typed: Typed) -> (Value, Value) {
        let Typed::Send(after) = typed else {
            panic!("expected a send, got {typed:?}");
        };
        let change = change_of(FIELD, &after, &[]);
        (change.pending, change.edit.body())
    }

    fn assert_unchanged(kind: FieldKind, held: &Value, texts: &[&str]) {
        for text in texts {
            for required in [false, true] {
                assert_eq!(
                    typed(kind, text, held, required),
                    Typed::Unchanged,
                    "{kind:?} {text:?} over {held}"
                );
            }
        }
    }

    fn assert_sends(kind: FieldKind, held: &Value, cases: &[(&str, Value)]) {
        for (text, sent) in cases {
            assert_eq!(
                sends(typed(kind, text, held, false)),
                (sent.clone(), json!({"fields": {FIELD: sent}})),
                "{kind:?} {text:?} over {held}"
            );
        }
    }

    fn assert_invalid(kind: FieldKind, held: &Value, texts: &[&str], message: &str) {
        for text in texts {
            assert_eq!(
                typed(kind, text, held, false),
                Typed::Invalid(message.to_owned()),
                "{kind:?} {text:?} over {held}"
            );
        }
    }

    #[test]
    fn a_typed_number_equal_to_the_held_one_is_unchanged() {
        assert_unchanged(FieldKind::Number, &json!(5), &["5", " 5 ", "5.0"]);
        assert_unchanged(FieldKind::Number, &json!(5.0), &["5"]);
        assert_unchanged(FieldKind::Number, &json!(7), &["007"]);
    }

    #[test]
    fn a_changed_number_is_sent_as_a_json_number_and_zero_is_a_value() {
        assert_sends(
            FieldKind::Number,
            &json!(5),
            &[
                ("8", json!(8)),
                ("-7", json!(-7)),
                ("0.5", json!(0.5)),
                ("0", json!(0)),
                (" 8 ", json!(8)),
            ],
        );
        assert_sends(
            FieldKind::Number,
            &Value::Null,
            &[("007", json!(7)), ("0", json!(0))],
        );
    }

    #[test]
    fn a_text_that_is_no_number_asks_for_a_number() {
        let huge = "9".repeat(400);
        for held in [json!(5), Value::Null] {
            assert_invalid(
                FieldKind::Number,
                &held,
                &[
                    "+5", ".5", "5.", "1e5", "NaN", "inf", "1,5", "1 000", "abc", "-", &huge,
                ],
                "Enter a number",
            );
        }
    }

    #[test]
    fn a_date_equal_to_the_held_one_with_outer_spaces_is_unchanged() {
        assert_unchanged(
            FieldKind::Date,
            &json!("2026-11-25"),
            &["2026-11-25", "  2026-11-25  "],
        );
    }

    #[test]
    fn a_changed_calendar_day_is_sent_trimmed_a_leap_day_included() {
        assert_sends(
            FieldKind::Date,
            &json!("2026-11-25"),
            &[
                ("2026-12-15", json!("2026-12-15")),
                (" 2026-12-15 ", json!("2026-12-15")),
                ("2024-02-29", json!("2024-02-29")),
            ],
        );
    }

    #[test]
    fn a_text_that_is_no_calendar_day_asks_for_a_date() {
        assert_invalid(
            FieldKind::Date,
            &json!("2026-11-25"),
            &[
                "2023-02-29",
                "2026-13-01",
                "2026-1-5",
                "15/12/2026",
                "tomorrow",
            ],
            "Enter a date as YYYY-MM-DD",
        );
    }

    #[test]
    fn the_held_text_exactly_and_blanks_on_an_empty_field_are_unchanged() {
        assert_unchanged(FieldKind::Text, &json!("Ops 1"), &["Ops 1"]);
        assert_unchanged(FieldKind::Text, &json!(" Ops 1 "), &[" Ops 1 "]);
        assert_unchanged(FieldKind::Text, &Value::Null, &["", "   "]);
    }

    #[test]
    fn any_other_text_is_sent_as_typed_spaces_case_and_length_included() {
        let long = "x".repeat(300);
        assert_sends(
            FieldKind::Text,
            &json!("Ops 1"),
            &[
                (" Ops 1", json!(" Ops 1")),
                ("Ops 1 ", json!("Ops 1 ")),
                ("ops 1", json!("ops 1")),
                ("+5", json!("+5")),
                (&long, json!(long)),
            ],
        );
    }

    #[test]
    fn the_line_breaks_of_a_paste_are_dropped() {
        assert_sends(
            FieldKind::Text,
            &Value::Null,
            &[("one\r\ntwo\n", json!("onetwo"))],
        );
        assert_sends(FieldKind::Number, &Value::Null, &[("8\n", json!(8))]);
        assert_unchanged(FieldKind::Text, &json!("onetwo"), &["one\ntwo"]);
    }

    #[test]
    fn the_held_address_with_outer_spaces_is_unchanged() {
        assert_unchanged(
            FieldKind::Url,
            &json!("https://a.test/run"),
            &["https://a.test/run", "  https://a.test/run "],
        );
    }

    #[test]
    fn a_changed_web_address_is_sent_trimmed() {
        assert_sends(
            FieldKind::Url,
            &json!("https://a.test/run"),
            &[
                ("http://b.test", json!("http://b.test")),
                ("  https://b.test  ", json!("https://b.test")),
                ("http://", json!("http://")),
            ],
        );
    }

    #[test]
    fn an_address_without_a_lower_case_web_prefix_asks_for_a_full_one() {
        assert_invalid(
            FieldKind::Url,
            &Value::Null,
            &[
                "www.example.com",
                "ftp://x",
                "mailto:a@b.c",
                "HTTP://X",
                "http:/x",
            ],
            "Enter a full web address",
        );
    }

    #[test]
    fn an_unchanged_value_that_fails_the_apps_own_check_closes_without_a_message() {
        assert_unchanged(FieldKind::Url, &json!("www.a.test"), &["www.a.test"]);
        assert_unchanged(FieldKind::Date, &json!("someday"), &["someday"]);
    }

    fn held_values() -> [(FieldKind, Value); 4] {
        [
            (FieldKind::Number, json!(3)),
            (FieldKind::Date, json!("2026-11-25")),
            (FieldKind::Text, json!("Ops 1")),
            (FieldKind::Url, json!("https://a.test")),
        ]
    }

    #[test]
    fn emptying_an_optional_value_sends_null() {
        for (kind, held) in held_values() {
            for text in ["", "   ", "\n"] {
                assert_eq!(
                    sends(typed(kind, text, &held, false)),
                    (Value::Null, json!({"fields": {FIELD: null}})),
                    "{kind:?} {text:?}"
                );
            }
        }
    }

    #[test]
    fn emptying_a_required_value_names_the_field() {
        for (kind, held) in held_values() {
            for text in ["", "   "] {
                assert_eq!(
                    judge_input(kind, text, &held, true, "Ticket ref"),
                    Typed::Invalid("Ticket ref is required".to_owned()),
                    "{kind:?} {text:?}"
                );
            }
        }
    }

    #[test]
    fn blanks_on_an_empty_field_close_it_whether_required_or_not() {
        for (kind, _) in held_values() {
            assert_unchanged(kind, &Value::Null, &["", "   "]);
        }
    }

    #[test]
    fn a_priority_pick_sends_its_id_alone_the_held_one_included() {
        let held = json!({"id": "1", "name": "Alpha"});
        for (token, id) in [("2", "2"), ("1", "1")] {
            assert_eq!(
                body(FieldKind::Priority, "priority", &held, &listed_row(token)),
                json!({"fields": {"priority": {"id": id}}})
            );
        }
    }

    #[test]
    fn a_person_pick_sends_the_account_id_and_the_clearing_row_sends_null() {
        let held = json!({"accountId": "acc-1", "displayName": "Ana"});
        for field in ["assignee", FIELD] {
            assert_eq!(
                body(FieldKind::Person, field, &held, &person_row("acc-2", "Ben")),
                json!({"fields": {field: {"accountId": "acc-2"}}})
            );
            assert_eq!(
                body(FieldKind::Person, field, &held, &listed_row(NONE_TOKEN)),
                json!({"fields": {field: null}})
            );
        }
    }

    #[test]
    fn each_tick_of_a_multi_user_field_sends_the_new_set() {
        let held = json!([{"accountId": "acc-1", "displayName": "Ana"}]);
        let ben = person_row("acc-2", "Ben");

        assert_eq!(
            body(FieldKind::People, FIELD, &held, &ben),
            json!({"fields": {FIELD: [{"accountId": "acc-1"}, {"accountId": "acc-2"}]}})
        );
        assert_eq!(
            body(FieldKind::People, FIELD, &held, &person_row("acc-1", "Ana")),
            json!({"fields": {FIELD: []}})
        );
    }

    #[test]
    fn a_select_and_a_radio_send_the_option_text_and_a_cleared_select_sends_null() {
        let held = json!({"id": "1", "value": "Alpha"});
        for kind in [FieldKind::Select, FieldKind::Radio] {
            assert_eq!(
                body(kind, FIELD, &held, &listed_row("2")),
                json!({"fields": {FIELD: {"value": "Beta"}}})
            );
        }
        assert_eq!(
            body(FieldKind::Select, FIELD, &held, &listed_row(NONE_TOKEN)),
            json!({"fields": {FIELD: null}})
        );
    }

    #[test]
    fn option_sets_send_every_ticked_value_and_the_empty_set() {
        let held = json!([{"id": "1", "value": "Alpha"}]);
        for kind in [FieldKind::MultiSelect, FieldKind::Checkbox] {
            assert_eq!(
                body(kind, FIELD, &held, &listed_row("2")),
                json!({"fields": {FIELD: [{"value": "Alpha"}, {"value": "Beta"}]}})
            );
            assert_eq!(
                body(kind, FIELD, &held, &listed_row("1")),
                json!({"fields": {FIELD: []}})
            );
        }
    }

    #[test]
    fn components_and_versions_send_ids_and_the_empty_set() {
        let held = json!([{"id": "1", "name": "Alpha"}]);
        for (kind, field) in [
            (FieldKind::Components, "components"),
            (FieldKind::Versions, "fixVersions"),
            (FieldKind::Versions, "versions"),
        ] {
            assert_eq!(
                body(kind, field, &held, &listed_row("2")),
                json!({"fields": {field: [{"id": "1"}, {"id": "2"}]}})
            );
            assert_eq!(
                body(kind, field, &held, &listed_row("1")),
                json!({"fields": {field: []}})
            );
        }
    }

    #[test]
    fn a_label_change_is_one_add_or_one_remove_the_last_one_included() {
        let held = json!(["triaged"]);
        let row = |label: &str| picked_row(Pick::label(label));

        assert_eq!(
            body(FieldKind::Labels, "labels", &held, &row("bug")),
            json!({"update": {"labels": [{"add": "bug"}]}})
        );
        assert_eq!(
            body(FieldKind::Labels, "labels", &held, &row("triaged")),
            json!({"update": {"labels": [{"remove": "triaged"}]}})
        );
    }

    #[test]
    fn the_create_row_adds_the_typed_label() {
        let create = ListRow {
            token: " new label".to_owned(),
            label: "Create zzz".to_owned(),
            detail: None,
            pick: Some(Pick::label("zzz")),
        };

        let change = picked(
            FieldKind::Labels,
            "labels",
            &json!(["triaged"]),
            &create,
            false,
        )
        .unwrap();

        assert_eq!(
            change.edit.body(),
            json!({"update": {"labels": [{"add": "zzz"}]}})
        );
        assert_eq!(change.pending, json!(["triaged", "zzz"]));
    }

    #[test]
    fn an_epic_pick_sends_its_key_and_no_epic_sends_a_parent_clear() {
        let held = json!({"key": "A-1", "fields": {"summary": "Old"}});
        let row = picked_row(Pick::epic("A-2", "New"));

        let chosen = picked(FieldKind::Parent, "parent", &held, &row, false).unwrap();
        assert_eq!(
            chosen.edit.body(),
            json!({"fields": {"parent": {"key": "A-2"}}})
        );
        assert_eq!(
            chosen.pending,
            json!({"key": "A-2", "fields": {"summary": "New"}})
        );
        assert_eq!(
            body(FieldKind::Parent, "parent", &held, &listed_row(NONE_TOKEN)),
            json!({"fields": {"parent": null}})
        );
    }

    #[test]
    fn a_required_multi_value_field_ignores_the_untick_of_its_last_value() {
        let cases = [
            (
                FieldKind::MultiSelect,
                json!([{"id": "1", "value": "Alpha"}]),
                listed_row("1"),
            ),
            (
                FieldKind::Checkbox,
                json!([{"id": "1", "value": "Alpha"}]),
                listed_row("1"),
            ),
            (
                FieldKind::Components,
                json!([{"id": "1", "name": "Alpha"}]),
                listed_row("1"),
            ),
            (
                FieldKind::Versions,
                json!([{"id": "1", "name": "Alpha"}]),
                listed_row("1"),
            ),
            (
                FieldKind::People,
                json!([{"accountId": "acc-1", "displayName": "Ana"}]),
                person_row("acc-1", "Ana"),
            ),
            (
                FieldKind::Labels,
                json!(["triaged"]),
                picked_row(Pick::label("triaged")),
            ),
        ];
        for (kind, held, row) in cases {
            assert_eq!(picked(kind, FIELD, &held, &row, true), None, "{kind:?}");
        }
    }

    #[test]
    fn a_required_multi_value_field_still_unticks_one_of_two() {
        let held = json!([{"id": "1", "value": "Alpha"}, {"id": "2", "value": "Beta"}]);

        let change = picked(FieldKind::MultiSelect, FIELD, &held, &listed_row("1"), true).unwrap();

        assert_eq!(
            change.edit.body(),
            json!({"fields": {FIELD: [{"value": "Beta"}]}})
        );
    }

    #[test]
    fn a_held_value_the_list_lacks_stays_in_every_set_sent() {
        let held = json!([{"id": "9", "value": "Retired"}]);

        let choices = choices_of(FieldKind::MultiSelect, &held, &two_choices());
        let change = choose(
            FIELD,
            &held_of(FieldKind::MultiSelect, &held, &choices),
            &listed_row("2"),
            false,
            &choices,
        )
        .unwrap();

        assert_eq!(
            choices.iter().map(AllowedValue::label).collect::<Vec<_>>(),
            ["Alpha", "Beta", "Retired"]
        );
        assert_eq!(
            change.edit.body(),
            json!({"fields": {FIELD: [{"value": "Beta"}, {"value": "Retired"}]}})
        );
    }

    #[test]
    fn a_pending_value_has_jiras_read_shape() {
        let pick = |kind, value: &Value, row: &ListRow| {
            picked(kind, FIELD, value, row, false).unwrap().pending
        };
        assert_eq!(
            pick(FieldKind::Priority, &Value::Null, &listed_row("2")),
            json!({"id": "2", "name": "Beta"})
        );
        assert_eq!(
            pick(FieldKind::Select, &Value::Null, &listed_row("2")),
            json!({"id": "2", "value": "Beta"})
        );
        assert_eq!(
            pick(FieldKind::Components, &json!([]), &listed_row("2")),
            json!([{"id": "2", "name": "Beta"}])
        );
        assert_eq!(
            pick(FieldKind::Person, &Value::Null, &person_row("acc-2", "Ben")),
            json!({"accountId": "acc-2", "displayName": "Ben"})
        );
        assert_eq!(
            pick(
                FieldKind::Labels,
                &json!([]),
                &picked_row(Pick::label("bug"))
            ),
            json!(["bug"])
        );
    }

    fn entry(kind: FieldKind, system: Option<&str>) -> Entry {
        Entry {
            id: FIELD.to_owned(),
            name: "Field".to_owned(),
            kind,
            schema: FieldSchema {
                system: system.map(str::to_owned),
                ..FieldSchema::default()
            },
            value: Value::Null,
        }
    }

    fn allowing(operations: &[&str]) -> EditField {
        EditField {
            operations: operations.iter().map(|own| (*own).to_owned()).collect(),
            ..EditField::default()
        }
    }

    #[test]
    fn every_supported_kind_that_allows_set_has_a_control() {
        for kind in [
            FieldKind::Priority,
            FieldKind::Select,
            FieldKind::MultiSelect,
            FieldKind::Radio,
            FieldKind::Checkbox,
            FieldKind::Number,
            FieldKind::Date,
            FieldKind::Text,
            FieldKind::Url,
            FieldKind::Person,
            FieldKind::People,
            FieldKind::Components,
            FieldKind::Versions,
            FieldKind::Parent,
        ] {
            let field = allowing(&["set"]);
            assert!(editable(&entry(kind, None), Some(&field)), "{kind:?}");
            let without = allowing(&["add", "remove"]);
            assert!(!editable(&entry(kind, None), Some(&without)), "{kind:?}");
        }
    }

    #[test]
    fn labels_need_add_and_remove() {
        let labels = entry(FieldKind::Labels, Some("labels"));
        assert!(editable(&labels, Some(&allowing(&["add", "remove"]))));
        for operations in [&["set"][..], &["add"], &["remove"], &[]] {
            assert!(
                !editable(&labels, Some(&allowing(operations))),
                "{operations:?}"
            );
        }
    }

    #[test]
    fn reporter_sprint_paragraph_locked_and_off_screen_fields_have_no_control() {
        let all = allowing(&["set", "add", "remove"]);
        for read_only in [
            entry(FieldKind::Person, Some("reporter")),
            entry(FieldKind::Sprint, None),
            entry(FieldKind::Paragraph, None),
            entry(FieldKind::Locked, None),
        ] {
            assert!(!editable(&read_only, Some(&all)), "{:?}", read_only.kind);
        }
        assert!(!editable(&entry(FieldKind::Number, None), None));
    }

    #[test]
    fn an_empty_answer_is_readable_for_every_kind() {
        for kind in [
            FieldKind::Priority,
            FieldKind::Number,
            FieldKind::Person,
            FieldKind::Parent,
            FieldKind::Labels,
            FieldKind::Components,
        ] {
            assert!(readable(kind, &Value::Null), "{kind:?}");
            assert!(readable(kind, &json!([])), "{kind:?}");
        }
    }

    #[test]
    fn a_value_of_the_wrong_shape_cannot_be_read() {
        let cases = [
            (FieldKind::Number, json!("8")),
            (FieldKind::Date, json!(8)),
            (FieldKind::Text, json!({"value": "x"})),
            (FieldKind::Url, json!(false)),
            (FieldKind::Priority, json!("High")),
            (FieldKind::Select, json!({})),
            (FieldKind::Radio, json!(3)),
            (FieldKind::Person, json!({"displayName": "Ana"})),
            (FieldKind::Parent, json!({"id": "1"})),
            (FieldKind::People, json!([{"displayName": "Ana"}])),
            (FieldKind::Labels, json!("bug")),
            (FieldKind::Labels, json!([1])),
            (FieldKind::MultiSelect, json!({"value": "x"})),
            (FieldKind::Components, json!([{}])),
        ];
        for (kind, value) in cases {
            assert!(!readable(kind, &value), "{kind:?} {value}");
        }
    }
}
