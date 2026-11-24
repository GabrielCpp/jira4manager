use jira_api::{CreateField, Person, civil_from_days, days_from_civil};
use serde_json::{Number, Value};

use super::field_kind::FieldKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub token: String,
    pub label: String,
    pub detail: Option<String>,
}

impl Pick {
    #[must_use]
    pub fn person(person: &Person) -> Self {
        Self {
            token: person.account_id.clone(),
            label: if person.display_name.is_empty() {
                person.account_id.clone()
            } else {
                person.display_name.clone()
            },
            detail: Some(person.second_line()),
        }
    }

    #[must_use]
    pub fn label(text: &str) -> Self {
        Self {
            token: text.to_owned(),
            label: text.to_owned(),
            detail: None,
        }
    }

    #[must_use]
    pub fn epic(key: &str, summary: &str) -> Self {
        let summary = summary.trim();
        Self {
            token: key.to_owned(),
            label: if summary.is_empty() {
                key.to_owned()
            } else {
                format!("{key} {summary}")
            },
            detail: None,
        }
    }

    #[must_use]
    pub fn summary(&self) -> &str {
        self.label
            .strip_prefix(self.token.as_str())
            .unwrap_or(&self.label)
            .trim()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Choice(Option<String>),
    Set(Vec<String>),
    Text(String),
    One(Option<Pick>),
    Many(Vec<Pick>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub kind: FieldKind,
    pub entry: Entry,
    pub touched: bool,
}

impl Held {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match &self.entry {
            Entry::Text(text) => text.trim().is_empty(),
            Entry::Choice(choice) => choice.is_none(),
            Entry::One(pick) => pick.is_none(),
            Entry::Set(ids) => ids.is_empty(),
            Entry::Many(picks) => picks.is_empty(),
        }
    }

    #[must_use]
    pub fn text(&self) -> &str {
        match &self.entry {
            Entry::Text(text) => text,
            Entry::Choice(_) | Entry::Set(_) | Entry::One(_) | Entry::Many(_) => "",
        }
    }

    #[must_use]
    pub fn ticked(&self) -> &[String] {
        match &self.entry {
            Entry::Set(ids) => ids,
            Entry::Choice(_) | Entry::Text(_) | Entry::One(_) | Entry::Many(_) => &[],
        }
    }

    #[must_use]
    pub fn picked(&self) -> Vec<&Pick> {
        match &self.entry {
            Entry::One(Some(pick)) => vec![pick],
            Entry::Many(picks) => picks.iter().collect(),
            Entry::Choice(_) | Entry::Set(_) | Entry::Text(_) | Entry::One(None) => Vec::new(),
        }
    }
}

fn pick_from_default(kind: FieldKind, value: &Value) -> Option<Pick> {
    match kind {
        FieldKind::Person | FieldKind::People => {
            let account = value.get("accountId")?.as_str()?;
            let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
            Some(Pick::person(&Person {
                account_id: account.to_owned(),
                display_name: text("displayName").unwrap_or_default(),
                email_address: text("emailAddress"),
            }))
        }
        FieldKind::Labels => value.as_str().map(Pick::label),
        FieldKind::Parent => {
            let key = value.get("key")?.as_str()?;
            let summary = value
                .pointer("/fields/summary")
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some(Pick::epic(key, summary))
        }
        FieldKind::Sprint => {
            let id = value
                .as_u64()
                .or_else(|| value.get("id").and_then(Value::as_u64))?;
            let name = value
                .get("name")
                .and_then(Value::as_str)
                .map_or_else(|| format!("Sprint {id}"), str::to_owned);
            Some(Pick {
                token: id.to_string(),
                label: name,
                detail: None,
            })
        }
        _ => None,
    }
}

fn offered(field: &CreateField, id: &str) -> bool {
    field.allowed_values.iter().any(|value| value.id == id)
}

fn default_id(value: &Value) -> Option<String> {
    match value {
        Value::Object(map) => map.get("id").and_then(Value::as_str).map(str::to_owned),
        Value::String(id) => Some(id.clone()),
        _ => None,
    }
}

fn blocks_text(value: &Value, lines: &mut Vec<String>) {
    match value.get("type").and_then(Value::as_str) {
        Some("text") => {
            if let (Some(text), Some(line)) =
                (value.get("text").and_then(Value::as_str), lines.last_mut())
            {
                line.push_str(text);
            }
        }
        Some("paragraph" | "heading" | "codeBlock") => {
            lines.push(String::new());
            for child in value
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                blocks_text(child, lines);
            }
        }
        _ => {
            for child in value
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                blocks_text(child, lines);
            }
        }
    }
}

fn default_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Object(_) => {
            let mut lines = Vec::new();
            blocks_text(value, &mut lines);
            lines.join("\n")
        }
        _ => String::new(),
    }
}

#[must_use]
pub fn start(field: &CreateField, kind: FieldKind) -> Held {
    let default = field.default_value.as_ref();
    let entry = if kind.is_single() {
        Entry::Choice(default.and_then(default_id).filter(|id| offered(field, id)))
    } else if kind.is_set() {
        let ids = match default {
            Some(Value::Array(list)) => list
                .iter()
                .filter_map(default_id)
                .filter(|id| offered(field, id))
                .collect(),
            _ => Vec::new(),
        };
        Entry::Set(ids)
    } else if kind.is_one() {
        Entry::One(default.and_then(|value| pick_from_default(kind, value)))
    } else if kind.is_many() {
        Entry::Many(match default {
            Some(Value::Array(list)) => list
                .iter()
                .filter_map(|value| pick_from_default(kind, value))
                .collect(),
            _ => Vec::new(),
        })
    } else {
        Entry::Text(default.map(default_text).unwrap_or_default())
    };
    Held {
        kind,
        entry,
        touched: false,
    }
}

#[must_use]
pub fn reconcile(held: Option<&Held>, field: &CreateField, kind: FieldKind) -> Held {
    let Some(held) = held.filter(|held| held.kind == kind && held.touched) else {
        return start(field, kind);
    };
    match &held.entry {
        Entry::Choice(Some(id)) if !offered(field, id) => start(field, kind),
        Entry::Set(ids) => {
            let kept: Vec<String> = ids
                .iter()
                .filter(|id| offered(field, id))
                .cloned()
                .collect();
            if kept.len() == ids.len() {
                held.clone()
            } else if kept.is_empty() {
                start(field, kind)
            } else {
                Held {
                    kind,
                    entry: Entry::Set(kept),
                    touched: true,
                }
            }
        }
        Entry::Choice(_) | Entry::Text(_) | Entry::One(_) | Entry::Many(_) => held.clone(),
    }
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

#[must_use]
pub fn valid_number(text: &str) -> bool {
    let trimmed = text.trim();
    let unsigned = trimmed.strip_prefix('-').unwrap_or(trimmed);
    let shaped = match unsigned.split_once('.') {
        Some((whole, fraction)) => all_digits(whole) && all_digits(fraction),
        None => all_digits(unsigned),
    };
    shaped && number_json(trimmed).is_some()
}

#[must_use]
pub fn number_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    trimmed.parse::<i64>().ok().map(Value::from).or_else(|| {
        trimmed
            .parse::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map(Value::Number)
    })
}

#[must_use]
pub fn valid_date(text: &str) -> bool {
    let trimmed = text.trim();
    let parts: Vec<&str> = trimmed.split('-').collect();
    let [year, month, day] = parts[..] else {
        return false;
    };
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return false;
    }
    if ![year, month, day].into_iter().all(all_digits) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        year.parse::<i64>(),
        month.parse::<i64>(),
        day.parse::<i64>(),
    ) else {
        return false;
    };
    (1..=12).contains(&month)
        && day >= 1
        && civil_from_days(days_from_civil(year, month, day)) == (year, month, day)
}

fn has_default_list(field: &CreateField) -> bool {
    matches!(&field.default_value, Some(Value::Array(list)) if !list.is_empty())
}

impl Held {
    #[must_use]
    pub fn json(&self, field: &CreateField) -> Option<Value> {
        let label = |id: &str| {
            field
                .allowed_values
                .iter()
                .find(|value| value.id == id)
                .map(|value| value.label().to_owned())
        };
        match (&self.entry, self.kind) {
            (Entry::One(pick), FieldKind::Person) => match pick {
                Some(pick) => Some(serde_json::json!({ "accountId": pick.token })),
                None => (!field.required).then_some(Value::Null),
            },
            (Entry::One(Some(pick)), FieldKind::Parent) => {
                Some(serde_json::json!({ "key": pick.token }))
            }
            (Entry::One(Some(pick)), FieldKind::Sprint) => {
                pick.token.parse::<u64>().ok().map(Value::from)
            }
            (Entry::Many(picks), FieldKind::People) => {
                if picks.is_empty() {
                    (self.touched && has_default_list(field)).then(|| Value::Array(Vec::new()))
                } else {
                    Some(Value::Array(
                        picks
                            .iter()
                            .map(|pick| serde_json::json!({ "accountId": pick.token }))
                            .collect(),
                    ))
                }
            }
            (Entry::Many(picks), FieldKind::Labels) => (!picks.is_empty()).then(|| {
                Value::Array(
                    picks
                        .iter()
                        .map(|pick| Value::String(pick.token.clone()))
                        .collect(),
                )
            }),
            (Entry::Set(ids), FieldKind::Components | FieldKind::Versions) => {
                let values: Vec<Value> = ids
                    .iter()
                    .filter(|id| offered(field, id))
                    .map(|id| serde_json::json!({ "id": id }))
                    .collect();
                (!values.is_empty()).then_some(Value::Array(values))
            }
            (Entry::Choice(Some(id)), FieldKind::Priority) => Some(serde_json::json!({ "id": id })),
            (Entry::Choice(Some(id)), _) => {
                label(id).map(|value| serde_json::json!({ "value": value }))
            }
            (Entry::Set(ids), _) if !ids.is_empty() => {
                let values: Vec<Value> = field
                    .allowed_values
                    .iter()
                    .filter(|value| ids.contains(&value.id))
                    .map(|value| serde_json::json!({ "value": value.label() }))
                    .collect();
                (!values.is_empty()).then_some(Value::Array(values))
            }
            (Entry::Text(text), FieldKind::Number) => (!text.trim().is_empty())
                .then(|| number_json(text))
                .flatten(),
            (Entry::Text(text), FieldKind::Date) => {
                (!text.trim().is_empty()).then(|| Value::String(text.trim().to_owned()))
            }
            (Entry::Text(text), FieldKind::Text | FieldKind::Url) => {
                (!text.trim().is_empty()).then(|| Value::String(text.clone()))
            }
            (Entry::Text(text), FieldKind::Paragraph) => adf::from_markdown(text),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::{choice_field, scalar_field};

    fn severity(required: bool, default: Option<&str>) -> CreateField {
        choice_field(
            "customfield_10005",
            "Severity",
            required,
            "select",
            "option",
            &[("1", "S1 Critical"), ("2", "S2 Major"), ("3", "S3 Minor")],
            default,
        )
    }

    fn regions() -> CreateField {
        choice_field(
            "customfield_10011",
            "Regions",
            false,
            "multiselect",
            "array",
            &[("1", "EMEA"), ("2", "APAC"), ("3", "Nordics")],
            None,
        )
    }

    fn assert_untouched_at_two(held: &Held) {
        let after = reconcile(Some(held), &severity(false, Some("2")), FieldKind::Select);
        assert_eq!(after.entry, Entry::Choice(Some("2".to_owned())));
        assert!(!after.touched);
    }

    fn touched(kind: FieldKind, entry: Entry) -> Held {
        Held {
            kind,
            entry,
            touched: true,
        }
    }

    #[test]
    fn the_number_syntax_table_holds() {
        for text in ["42", "-7", "0.5", "  3.25  ", "0", "1000000", "007"] {
            assert!(valid_number(text), "{text}");
        }
        for text in [
            "1e5", "1,5", "1 000", "+5", ".5", "5.", "NaN", "0x10", "-", "-.5", "1.2.3", "abc",
        ] {
            assert!(!valid_number(text), "{text}");
        }
    }

    #[test]
    fn a_number_too_large_to_send_is_refused_and_never_dropped_in_silence() {
        let huge = "9".repeat(400);
        assert!(!valid_number(&huge));
        assert!(valid_number(&"9".repeat(15)));
        assert_eq!(number_json(&huge), None);
    }

    #[test]
    fn a_number_is_sent_as_a_json_number_of_either_sign() {
        assert_eq!(number_json("8"), Some(serde_json::json!(8)));
        assert_eq!(number_json("007"), Some(serde_json::json!(7)));
        assert_eq!(number_json("-7"), Some(serde_json::json!(-7)));
        assert_eq!(number_json("  3.25  "), Some(serde_json::json!(3.25)));
        assert_eq!(number_json("0.5"), Some(serde_json::json!(0.5)));
    }

    #[test]
    fn the_date_syntax_table_holds() {
        for text in ["2024-02-29", "  2026-12-01  ", "2000-02-29"] {
            assert!(valid_date(text), "{text}");
        }
        for text in [
            "2023-02-29",
            "2026-13-01",
            "12/01/2026",
            "20261201",
            "2026-1-1",
            "2026-00-10",
            "2026-04-31",
            "2100-02-29",
            "",
            "abcd-ef-gh",
        ] {
            assert!(!valid_date(text), "{text}");
        }
    }

    #[test]
    fn a_field_starts_at_the_default_the_screen_gives_else_empty() {
        let with = severity(false, Some("2"));
        assert_eq!(
            start(&with, FieldKind::Select),
            Held {
                kind: FieldKind::Select,
                entry: Entry::Choice(Some("2".to_owned())),
                touched: false
            }
        );
        let without = severity(true, None);
        assert_eq!(
            start(&without, FieldKind::Select).entry,
            Entry::Choice(None)
        );
        let unoffered = severity(false, Some("9"));
        assert_eq!(
            start(&unoffered, FieldKind::Select).entry,
            Entry::Choice(None)
        );
        let mut set = regions();
        set.default_value = Some(serde_json::json!([{"id": "1"}, {"id": "3"}]));
        assert_eq!(
            start(&set, FieldKind::MultiSelect).entry,
            Entry::Set(vec!["1".to_owned(), "3".to_owned()])
        );
        let mut text = scalar_field("customfield_1", "Ticket ref", "textfield", "string");
        text.default_value = Some(serde_json::json!("OPS-1"));
        assert_eq!(
            start(&text, FieldKind::Text).entry,
            Entry::Text("OPS-1".to_owned())
        );
    }

    #[test]
    fn a_paragraph_default_given_as_a_document_starts_as_its_text() {
        let mut field = scalar_field("customfield_2", "Acceptance criteria", "textarea", "string");
        field.default_value = Some(serde_json::json!({"type": "doc", "version": 1, "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "one"}]},
            {"type": "paragraph", "content": [{"type": "text", "text": "two"}]}
        ]}));
        assert_eq!(
            start(&field, FieldKind::Paragraph).entry,
            Entry::Text("one\ntwo".to_owned())
        );
    }

    #[test]
    fn an_untouched_value_takes_the_default_of_the_screen_that_answers() {
        let before = start(&severity(false, Some("1")), FieldKind::Select);
        assert_untouched_at_two(&before);
    }

    #[test]
    fn a_touched_value_and_a_cleared_one_are_kept() {
        let field = severity(false, Some("1"));
        let chosen = touched(FieldKind::Select, Entry::Choice(Some("3".to_owned())));
        assert_eq!(reconcile(Some(&chosen), &field, FieldKind::Select), chosen);
        let cleared = touched(FieldKind::Select, Entry::Choice(None));
        assert_eq!(
            reconcile(Some(&cleared), &field, FieldKind::Select),
            cleared
        );
        let typed = touched(FieldKind::Text, Entry::Text("x".to_owned()));
        let text = scalar_field("customfield_1", "Ticket ref", "textfield", "string");
        assert_eq!(reconcile(Some(&typed), &text, FieldKind::Text), typed);
    }

    #[test]
    fn a_choice_the_new_screen_does_not_offer_is_removed() {
        let chosen = touched(FieldKind::Select, Entry::Choice(Some("9".to_owned())));
        assert_untouched_at_two(&chosen);
    }

    #[test]
    fn a_set_loses_only_the_values_not_offered() {
        let held = touched(
            FieldKind::MultiSelect,
            Entry::Set(vec!["1".to_owned(), "9".to_owned()]),
        );
        let some = reconcile(Some(&held), &regions(), FieldKind::MultiSelect);
        assert_eq!(some.entry, Entry::Set(vec!["1".to_owned()]));
        assert!(some.touched);
        let none = touched(
            FieldKind::MultiSelect,
            Entry::Set(vec!["8".to_owned(), "9".to_owned()]),
        );
        let reset = reconcile(Some(&none), &regions(), FieldKind::MultiSelect);
        assert_eq!(reset.entry, Entry::Set(Vec::new()));
        assert!(!reset.touched);
        let emptied = touched(FieldKind::MultiSelect, Entry::Set(Vec::new()));
        assert_eq!(
            reconcile(Some(&emptied), &regions(), FieldKind::MultiSelect),
            emptied
        );
    }

    #[test]
    fn a_kind_change_starts_again() {
        let held = touched(FieldKind::Text, Entry::Text("x".to_owned()));
        let after = reconcile(Some(&held), &severity(false, None), FieldKind::Select);
        assert_eq!(after.kind, FieldKind::Select);
        assert!(!after.touched);
    }

    #[test]
    fn each_kind_is_sent_in_the_shape_jira_takes() {
        let priority = choice_field(
            "priority",
            "Priority",
            false,
            "",
            "priority",
            &[("2", "High"), ("3", "Medium")],
            None,
        );
        let held = touched(FieldKind::Priority, Entry::Choice(Some("2".to_owned())));
        assert_eq!(held.json(&priority), Some(serde_json::json!({"id": "2"})));
        let held = touched(FieldKind::Select, Entry::Choice(Some("3".to_owned())));
        assert_eq!(
            held.json(&severity(false, None)),
            Some(serde_json::json!({"value": "S3 Minor"}))
        );
        let held = touched(
            FieldKind::MultiSelect,
            Entry::Set(vec!["3".to_owned(), "1".to_owned()]),
        );
        assert_eq!(
            held.json(&regions()),
            Some(serde_json::json!([{"value": "EMEA"}, {"value": "Nordics"}]))
        );
        let number = scalar_field("customfield_3", "Story Points", "float", "number");
        let held = touched(FieldKind::Number, Entry::Text(" -7 ".to_owned()));
        assert_eq!(held.json(&number), Some(serde_json::json!(-7)));
        let date = scalar_field("duedate", "Due date", "datepicker", "date");
        let held = touched(FieldKind::Date, Entry::Text("  2026-12-01 ".to_owned()));
        assert_eq!(held.json(&date), Some(serde_json::json!("2026-12-01")));
        let text = scalar_field("customfield_4", "Ticket ref", "textfield", "string");
        let held = touched(FieldKind::Text, Entry::Text(" OPS-1 ".to_owned()));
        assert_eq!(held.json(&text), Some(serde_json::json!(" OPS-1 ")));
    }

    #[test]
    fn an_empty_choice_set_or_blank_text_is_left_out() {
        let empty = [
            (
                touched(FieldKind::Select, Entry::Choice(None)),
                severity(false, None),
            ),
            (
                touched(FieldKind::MultiSelect, Entry::Set(Vec::new())),
                regions(),
            ),
            (
                touched(FieldKind::Number, Entry::Text("   ".to_owned())),
                scalar_field("customfield_3", "Story Points", "float", "number"),
            ),
            (
                touched(FieldKind::Date, Entry::Text(String::new())),
                scalar_field("duedate", "Due date", "datepicker", "date"),
            ),
            (
                touched(FieldKind::Url, Entry::Text("  ".to_owned())),
                scalar_field("customfield_5", "Runbook", "url", "string"),
            ),
            (
                touched(FieldKind::Paragraph, Entry::Text("  \n".to_owned())),
                scalar_field("customfield_6", "Criteria", "textarea", "string"),
            ),
        ];
        for (held, field) in empty {
            assert_eq!(held.json(&field), None, "{:?}", held.kind);
        }
    }

    #[test]
    fn a_paragraph_is_sent_as_a_document_and_a_table_as_its_literal_text() {
        let field = scalar_field("customfield_6", "Criteria", "textarea", "string");
        let held = touched(
            FieldKind::Paragraph,
            Entry::Text("# Title\n\n- a\n- b".to_owned()),
        );
        let doc = held.json(&field).unwrap();
        assert_eq!(doc["type"], "doc");
        assert_eq!(doc["content"][0]["type"], "heading");
        let table = "| a | b |\n|---|---|\n| 1 | 2 |";
        let held = touched(FieldKind::Paragraph, Entry::Text(table.to_owned()));
        let doc = held.json(&field).unwrap();
        assert_eq!(doc["content"][0]["type"], "paragraph");
        assert!(doc.to_string().contains("| a | b |"));
    }
}
