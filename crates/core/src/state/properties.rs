use std::collections::HashMap;

use jira_api::{FieldSchema, IssueDetail};
use serde_json::Value;

use super::content_edit::is_empty_paragraph;
use super::detail_pane::PaneKind;
use super::field_kind::{
    FieldKind, LEFT_OUT_FIELD_IDS, RANK_SCHEMA, SPRINT_SCHEMA, is_assignee, kind_of, system_is,
};
use super::field_value::pick_of;
use super::when::{Zone, date_text, date_time_text, number_text};
use crate::copy;

const DROPPED: [&str; 3] = ["summary", "description", "status"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lead {
    Priority,
    Assignee,
    Epic,
    Sprint,
    Labels,
}

impl Lead {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Priority => "Priority",
            Self::Assignee => "Assignee",
            Self::Epic => "Epic",
            Self::Sprint => "Sprint",
            Self::Labels => "Labels",
        }
    }

    #[must_use]
    pub const fn empty_text(self) -> &'static str {
        match self {
            Self::Priority | Self::Epic | Self::Labels => copy::NONE,
            Self::Assignee => copy::UNASSIGNED,
            Self::Sprint => copy::BACKLOG,
        }
    }

    fn of(schema: &FieldSchema) -> Option<Self> {
        if system_is(schema, "priority") {
            Some(Self::Priority)
        } else if is_assignee(schema) {
            Some(Self::Assignee)
        } else if system_is(schema, "parent") {
            Some(Self::Epic)
        } else if schema.custom.as_deref() == Some(SPRINT_SCHEMA) {
            Some(Self::Sprint)
        } else if system_is(schema, "labels") {
            Some(Self::Labels)
        } else {
            None
        }
    }

    const ORDER: [Self; 5] = [
        Self::Priority,
        Self::Assignee,
        Self::Epic,
        Self::Sprint,
        Self::Labels,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    Text(String),
    Chips(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub kind: FieldKind,
    pub schema: FieldSchema,
    pub value: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Screen {
    pub leading: Vec<(Lead, Entry)>,
    pub others: Vec<Entry>,
    pub paragraphs: Vec<Entry>,
}

#[derive(Debug, Default)]
pub struct Split<'a> {
    pub filled: Vec<(&'a Entry, Reading)>,
    pub empty: Vec<&'a Entry>,
    pub empty_count: usize,
}

#[derive(Debug, Default)]
pub struct KeptScreens {
    leads: HashMap<(String, String), Vec<Lead>>,
}

impl KeptScreens {
    pub fn keep(&mut self, project: &str, kind: &str, leads: Vec<Lead>) {
        self.leads
            .insert((project.to_owned(), kind.to_owned()), leads);
    }

    #[must_use]
    pub fn leads(&self, project: &str, kind: &str) -> Option<&[Lead]> {
        self.leads
            .get(&(project.to_owned(), kind.to_owned()))
            .map(Vec::as_slice)
    }

    pub fn clear(&mut self) {
        self.leads.clear();
    }
}

impl Screen {
    #[must_use]
    pub fn leads(&self) -> Vec<Lead> {
        self.leading.iter().map(|(lead, _)| *lead).collect()
    }

    #[must_use]
    pub fn entry(&self, id: &str) -> Option<(Option<Lead>, &Entry)> {
        self.leading
            .iter()
            .map(|(lead, entry)| (Some(*lead), entry))
            .chain(self.others.iter().map(|entry| (None, entry)))
            .find(|(_, entry)| entry.id == id)
    }

    #[must_use]
    pub fn sprint_field(&self) -> Option<&Entry> {
        self.leading
            .iter()
            .map(|(_, entry)| entry)
            .chain(&self.others)
            .find(|entry| entry.kind == FieldKind::Sprint)
    }

    pub fn set_value(&mut self, id: &str, value: Value) {
        if let Some(entry) = self
            .leading
            .iter_mut()
            .map(|(_, entry)| entry)
            .chain(&mut self.others)
            .find(|entry| entry.id == id)
        {
            entry.value = value;
        }
    }

    #[must_use]
    pub fn split(&self, now: i64, zone: &Zone, counted: impl Fn(&Entry) -> bool) -> Split<'_> {
        let mut split = Split::default();
        for entry in &self.others {
            match entry.reading(now, zone) {
                Some(reading) => split.filled.push((entry, reading)),
                None => split.empty.push(entry),
            }
        }
        let paragraphs = self.paragraphs.iter().filter(|entry| counted(entry));
        split.empty_count = split.empty.len() + paragraphs.count();
        split
    }

    #[must_use]
    pub fn read(detail: &IssueDetail, kind: PaneKind) -> Self {
        let mut found: Vec<(Lead, Entry)> = Vec::new();
        let mut screen = Self::default();
        for field in &detail.editmeta.fields {
            if DROPPED.contains(&field.id.as_str())
                || LEFT_OUT_FIELD_IDS.contains(&field.id.as_str())
                || field.schema.custom.as_deref() == Some(RANK_SCHEMA)
            {
                continue;
            }
            let name = detail
                .names
                .get(&field.id)
                .and_then(Option::as_deref)
                .filter(|name| !name.trim().is_empty())
                .or_else(|| Some(field.name.as_str()).filter(|name| !name.trim().is_empty()));
            let Some(name) = name else {
                continue;
            };
            let entry = Entry {
                id: field.id.clone(),
                name: name.to_owned(),
                kind: kind_of(&field.schema),
                schema: field.schema.clone(),
                value: detail
                    .fields
                    .values
                    .get(&field.id)
                    .cloned()
                    .unwrap_or(Value::Null),
            };
            let lead = Lead::of(&field.schema);
            if lead == Some(Lead::Epic) && kind == PaneKind::Epic {
                continue;
            }
            if let Some(lead) = lead.filter(|lead| kind.leads_with(*lead)) {
                found.push((lead, entry));
            } else if entry.kind == FieldKind::Paragraph {
                screen.paragraphs.push(entry);
            } else {
                screen.others.push(entry);
            }
        }
        for lead in Lead::ORDER {
            if let Some(at) = found.iter().position(|(held, _)| *held == lead) {
                screen.leading.push(found.remove(at));
            }
        }
        screen
    }
}

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

fn is_document(value: &Value) -> bool {
    value.get("type").and_then(Value::as_str) == Some("doc")
}

#[must_use]
pub fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => blank(text),
        Value::Array(list) => list.is_empty(),
        Value::Object(_) if is_document(value) => adf::plain_lines(value).is_empty(),
        Value::Bool(_) | Value::Number(_) | Value::Object(_) => false,
    }
}

pub(crate) fn text_of(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !blank(text))
        .map(str::to_owned)
}

pub(crate) fn object_text(value: &Value) -> Option<String> {
    ["name", "value", "displayName", "title"]
        .iter()
        .find_map(|key| text_of(value, key))
}

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !blank(text) => Some(text.clone()),
        Value::Number(number) => Some(number_text(number)),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Object(_) => object_text(value),
        Value::Null | Value::String(_) | Value::Array(_) => None,
    }
}

#[must_use]
pub fn locked_text(value: &Value, schema: &FieldSchema, now: i64, zone: &Zone) -> String {
    let kind = schema.kind.as_deref();
    if kind == Some("option-with-child")
        && let Some(parent) = text_of(value, "value")
    {
        return match value.get("child").and_then(|child| text_of(child, "value")) {
            Some(child) => format!("{parent} > {child}"),
            None => parent,
        };
    }
    if kind == Some("datetime")
        && let Some(text) = value.as_str()
    {
        return date_time_text(text, now, zone).unwrap_or_else(|| text.to_owned());
    }
    let text = match value {
        Value::Array(list) => {
            let parts: Vec<String> = list.iter().filter_map(scalar_text).collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        other => scalar_text(other),
    };
    text.unwrap_or_else(|| copy::SEE_IN_JIRA.to_owned())
}

fn chips(value: &Value, text: impl Fn(&Value) -> Option<String>) -> Option<Reading> {
    let list = value.as_array()?;
    let parts: Vec<String> = list.iter().filter_map(text).collect();
    (!parts.is_empty()).then_some(Reading::Chips(parts))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShownSprint<'a> {
    pub id: u64,
    pub name: &'a str,
    pub active: bool,
}

#[must_use]
pub fn shown_sprint(value: &Value) -> Option<ShownSprint<'_>> {
    let list = value.as_array()?;
    let state = |wanted: &str, active: bool| {
        list.iter()
            .filter(|sprint| sprint.get("state").and_then(Value::as_str) == Some(wanted))
            .find_map(|sprint| {
                Some(ShownSprint {
                    id: sprint.get("id")?.as_u64()?,
                    name: sprint
                        .get("name")?
                        .as_str()
                        .filter(|name| !name.is_empty())?,
                    active,
                })
            })
    };
    state("active", true).or_else(|| state("future", false))
}

fn pick_label(kind: FieldKind, value: &Value) -> Option<String> {
    pick_of(kind, value).map(|pick| pick.label)
}

fn supported_reading(entry: &Entry, now: i64, zone: &Zone) -> Option<Reading> {
    let value = &entry.value;
    match entry.kind {
        FieldKind::Priority | FieldKind::Select | FieldKind::Radio => {
            object_text(value).map(Reading::Text)
        }
        FieldKind::Person | FieldKind::Parent => pick_label(entry.kind, value).map(Reading::Text),
        FieldKind::People => chips(value, |person| pick_label(FieldKind::Person, person)),
        FieldKind::Labels => chips(value, |label| label.as_str().map(str::to_owned)),
        FieldKind::MultiSelect
        | FieldKind::Checkbox
        | FieldKind::Components
        | FieldKind::Versions => chips(value, scalar_text),
        FieldKind::Number => value
            .as_number()
            .map(|number| Reading::Text(number_text(number))),
        FieldKind::Date => value
            .as_str()
            .map(|day| Reading::Text(date_text(day, now, zone).unwrap_or_else(|| day.to_owned()))),
        FieldKind::Text | FieldKind::Url => {
            value.as_str().map(|text| Reading::Text(text.to_owned()))
        }
        FieldKind::Sprint => {
            shown_sprint(value).map(|sprint| Reading::Text(sprint.name.to_owned()))
        }
        FieldKind::Paragraph => Some(Reading::Text(paragraph_lines(value).join("\n"))),
        FieldKind::Locked => None,
    }
}

#[must_use]
pub fn paragraph_lines(value: &Value) -> Vec<String> {
    match value {
        Value::String(text) => text
            .lines()
            .filter(|line| !blank(line))
            .map(str::to_owned)
            .collect(),
        other if is_document(other) => adf::plain_lines(other),
        _ => Vec::new(),
    }
}

impl Entry {
    #[must_use]
    pub fn locked(&self) -> bool {
        !self.kind.supported()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        if self.kind == FieldKind::Paragraph {
            return is_empty_paragraph(&self.value);
        }
        is_empty(&self.value)
    }

    #[must_use]
    pub fn reading(&self, now: i64, zone: &Zone) -> Option<Reading> {
        if self.is_empty() {
            return None;
        }
        if self.locked() {
            return Some(Reading::Text(locked_text(
                &self.value,
                &self.schema,
                now,
                zone,
            )));
        }
        let read = supported_reading(self, now, zone);
        if self.kind == FieldKind::Sprint {
            return read;
        }
        read.or_else(|| {
            Some(Reading::Text(locked_text(
                &self.value,
                &self.schema,
                now,
                zone,
            )))
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOW: i64 = 1_790_000_000;
    const SPRINT: &str = "com.pyxis.greenhopper.jira:gh-sprint";
    const CFT: &str = "com.atlassian.jira.plugin.system.customfieldtypes:";

    fn detail(editmeta: &Value, values: &Value, names: &Value) -> IssueDetail {
        serde_json::from_value(json!({
            "key": "CASE-1",
            "fields": values.as_object().unwrap().iter().fold(
                json!({"summary": "s", "status": {"id": "1", "name": "To Do"}}),
                |mut all, (id, value)| { all[id.as_str()] = value.clone(); all }),
            "names": names,
            "editmeta": {"fields": editmeta},
        }))
        .unwrap()
    }

    fn field(name: &str, schema: &Value) -> Value {
        json!({"name": name, "schema": schema, "required": false, "operations": ["set"]})
    }

    fn custom(suffix: &str, kind: &str) -> Value {
        json!({"type": kind, "custom": format!("{CFT}{suffix}")})
    }

    fn entry(kind_schema: &Value, value: &Value) -> Entry {
        let schema: FieldSchema = serde_json::from_value(kind_schema.clone()).unwrap();
        Entry {
            id: "f".to_owned(),
            name: "F".to_owned(),
            kind: kind_of(&schema),
            schema,
            value: value.clone(),
        }
    }

    fn read(kind_schema: &Value, value: &Value) -> Option<Reading> {
        entry(kind_schema, value).reading(NOW, &Zone::default())
    }

    #[allow(clippy::unnecessary_wraps)]
    fn text(shown: &str) -> Option<Reading> {
        Some(Reading::Text(shown.to_owned()))
    }

    #[allow(clippy::unnecessary_wraps)]
    fn chips_of(shown: &[&str]) -> Option<Reading> {
        Some(Reading::Chips(
            shown.iter().map(|chip| (*chip).to_owned()).collect(),
        ))
    }

    fn sandbox_detail() -> IssueDetail {
        serde_json::from_str(include_str!(
            "../../../jira-api/fixtures/jira/issues/read-issue-editmeta-sandbox.json"
        ))
        .unwrap()
    }

    #[test]
    fn the_sandbox_screen_keeps_the_left_out_fields_and_rank_out_and_holds_team_locked() {
        let screen = Screen::read(&sandbox_detail(), PaneKind::Issue);

        let held: Vec<&Entry> = screen
            .leading
            .iter()
            .map(|(_, entry)| entry)
            .chain(&screen.others)
            .chain(&screen.paragraphs)
            .collect();
        let ids: Vec<&str> = held.iter().map(|entry| entry.id.as_str()).collect();
        for left_out in [
            "attachment",
            "issuelinks",
            "comment",
            "issuerestriction",
            "customfield_10019",
        ] {
            assert!(!ids.contains(&left_out), "{left_out} is listed");
        }
        let team = held
            .iter()
            .find(|entry| entry.id == "customfield_10001")
            .unwrap();
        assert!(team.locked());
        assert_eq!(team.kind, FieldKind::Locked);
    }

    #[test]
    fn a_field_is_found_by_its_schema_and_never_by_its_name() {
        let editmeta = json!({
            "summary": field("Summary", &json!({"type": "string", "system": "summary"})),
            "customfield_10020": field("Iteration", &json!({"type": "array", "items": "json", "custom": SPRINT})),
            "customfield_10050": field("Sprint", &custom("select", "option")),
            "parent": field("Epic Link", &json!({"type": "issuelink", "system": "parent"})),
            "customfield_10051": field("Assignee", &custom("userpicker", "user")),
            "priority": field("Priority", &json!({"type": "option", "custom": format!("{CFT}select")})),
        });

        let screen = Screen::read(&detail(&editmeta, &json!({}), &json!({})), PaneKind::Issue);

        let lead: Vec<(Lead, &str)> = screen
            .leading
            .iter()
            .map(|(lead, entry)| (*lead, entry.name.as_str()))
            .collect();
        assert_eq!(
            lead,
            [(Lead::Epic, "Epic Link"), (Lead::Sprint, "Iteration")]
        );
        let others: Vec<&str> = screen
            .others
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(others, ["Sprint", "Assignee", "Priority"]);
    }

    #[test]
    fn the_leading_fields_come_in_their_fixed_order_whatever_the_screen_order() {
        let editmeta = json!({
            "labels": field("Labels", &json!({"type": "array", "items": "string", "system": "labels"})),
            "customfield_10020": field("Sprint", &json!({"type": "array", "custom": SPRINT})),
            "assignee": field("Assignee", &json!({"type": "user", "system": "assignee"})),
            "priority": field("Priority", &json!({"type": "priority", "system": "priority"})),
            "parent": field("Parent", &json!({"type": "issuelink", "system": "parent"})),
        });

        let screen = Screen::read(&detail(&editmeta, &json!({}), &json!({})), PaneKind::Issue);

        let order: Vec<Lead> = screen.leading.iter().map(|(lead, _)| *lead).collect();
        assert_eq!(
            order,
            [
                Lead::Priority,
                Lead::Assignee,
                Lead::Epic,
                Lead::Sprint,
                Lead::Labels
            ]
        );
    }

    #[test]
    fn a_screen_with_nothing_to_draw_holds_no_entry() {
        let rank = json!({"type": "any", "custom": "com.pyxis.greenhopper.jira:gh-lexo-rank"});
        let cases = [
            json!({}),
            json!({
                "summary": field("Summary", &json!({"type": "string", "system": "summary"})),
                "description": field("Description", &json!({"type": "string", "system": "description"})),
                "customfield_10019": field("Rank", &rank),
            }),
        ];
        for editmeta in cases {
            let screen = Screen::read(
                &detail(
                    &editmeta,
                    &json!({"customfield_10019": "0|i0:"}),
                    &json!({}),
                ),
                PaneKind::Issue,
            );

            assert_eq!(screen, Screen::default());
        }
    }

    #[test]
    fn a_type_or_project_the_screen_lists_is_a_locked_row_under_its_jira_name() {
        let editmeta = json!({
            "issuetype": field("Issue Type", &json!({"type": "issuetype", "system": "issuetype"})),
            "project": field("Project", &json!({"type": "project", "system": "project"})),
        });
        let values = json!({
            "issuetype": {"id": "1", "name": "Bug"},
            "project": {"id": "2", "key": "CASE", "name": "Case Platform"},
        });

        let screen = Screen::read(&detail(&editmeta, &values, &json!({})), PaneKind::Issue);

        let rows: Vec<(&str, bool, Option<Reading>)> = screen
            .others
            .iter()
            .map(|entry| {
                (
                    entry.name.as_str(),
                    entry.locked(),
                    entry.reading(NOW, &Zone::default()),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Issue Type", true, text("Bug")),
                ("Project", true, text("Case Platform")),
            ]
        );
    }

    #[test]
    fn a_row_is_named_from_names_then_the_screens_own_name_and_never_its_id() {
        let schema = custom("textfield", "string");
        let editmeta = json!({
            "customfield_1": field("Edit name", &schema),
            "customfield_2": field("Edit only", &schema),
            "customfield_3": field("", &schema),
            "customfield_4": field("Fallback", &schema),
        });
        let names =
            json!({"customfield_1": "Names win", "customfield_3": "  ", "customfield_4": null});

        let screen = Screen::read(&detail(&editmeta, &json!({}), &names), PaneKind::Issue);

        let shown: Vec<&str> = screen
            .others
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(shown, ["Names win", "Edit only", "Fallback"]);
    }

    #[test]
    fn the_other_fields_keep_the_screens_order_and_paragraphs_sit_apart() {
        let editmeta = json!({
            "customfield_3": field("Third", &custom("textfield", "string")),
            "environment": field("Environment", &json!({"type": "string", "system": "environment"})),
            "customfield_1": field("First", &custom("textarea", "string")),
            "customfield_2": field("Second", &custom("float", "number")),
        });

        let screen = Screen::read(&detail(&editmeta, &json!({}), &json!({})), PaneKind::Issue);

        let others: Vec<&str> = screen
            .others
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        let paragraphs: Vec<&str> = screen
            .paragraphs
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(others, ["Third", "Second"]);
        assert_eq!(paragraphs, ["Environment", "First"]);
    }

    #[test]
    fn a_value_the_screen_omits_is_never_read() {
        let editmeta = json!({"priority": field("Priority", &json!({"type": "priority", "system": "priority"}))});
        let values = json!({"customfield_9": "hidden", "reporter": {"displayName": "Ana"}});

        let screen = Screen::read(&detail(&editmeta, &values, &json!({})), PaneKind::Issue);

        assert_eq!(screen.others, []);
        assert_eq!(screen.paragraphs, []);
        assert_eq!(screen.leading.len(), 1);
    }

    #[test]
    fn the_sprint_rule_picks_the_active_then_the_first_future_and_else_backlog() {
        let sprint = json!({"type": "array", "items": "json", "custom": SPRINT});
        let one = |name: &str, state: &str| json!({"id": 1, "name": name, "state": state});
        let cases = [
            (json!(null), None),
            (json!([]), None),
            (json!([one("A", "active")]), text("A")),
            (json!([one("F", "future")]), text("F")),
            (json!([one("C", "closed")]), None),
            (json!([one("C", "closed"), one("A", "active")]), text("A")),
            (
                json!([one("F1", "future"), one("F2", "future")]),
                text("F1"),
            ),
            (
                json!([one("F", "future"), one("A1", "active"), one("A2", "active")]),
                text("A1"),
            ),
            (json!([one("C1", "closed"), one("C2", "closed")]), None),
        ];
        for (value, shown) in cases {
            assert_eq!(read(&sprint, &value), shown, "{value}");
        }
    }

    #[test]
    fn the_shown_sprint_skips_a_sprint_without_an_id_or_a_name_and_says_if_it_is_active() {
        let cases = [
            (json!(null), None),
            (json!([{"id": 1, "state": "closed", "name": "C"}]), None),
            (json!([{"id": 1, "state": "active", "name": ""}]), None),
            (
                json!([
                    {"state": "active", "name": "No id"},
                    {"id": 2, "state": "future", "name": "F"},
                ]),
                Some((2, "F", false)),
            ),
            (
                json!([
                    {"id": 3, "state": "future", "name": "F"},
                    {"id": 4, "state": "active", "name": "A"},
                ]),
                Some((4, "A", true)),
            ),
        ];
        for (value, shown) in cases {
            let read = shown_sprint(&value).map(|sprint| (sprint.id, sprint.name, sprint.active));
            assert_eq!(read, shown, "{value}");
        }
    }

    #[test]
    fn each_supported_kind_reads_as_a_person_would() {
        let user = |name: &str| json!({"accountId": "acc-1", "displayName": name});
        let cases = [
            (
                json!({"type": "user", "system": "assignee"}),
                user("Ana Ruiz"),
                text("Ana Ruiz"),
            ),
            (
                json!({"type": "user", "system": "assignee"}),
                user(""),
                text("acc-1"),
            ),
            (custom("userpicker", "user"), user("Ben"), text("Ben")),
            (
                json!({"type": "array", "items": "user", "custom": format!("{CFT}multiuserpicker")}),
                json!([user("Ana"), user("Ben")]),
                chips_of(&["Ana", "Ben"]),
            ),
            (
                json!({"type": "priority", "system": "priority"}),
                json!({"id": "2", "name": "High"}),
                text("High"),
            ),
            (
                custom("select", "option"),
                json!({"value": "S2 Major", "id": "1"}),
                text("S2 Major"),
            ),
            (
                custom("radiobuttons", "option"),
                json!({"value": "Urgent"}),
                text("Urgent"),
            ),
            (
                json!({"type": "array", "items": "option", "custom": format!("{CFT}multiselect")}),
                json!([{"value": "EMEA"}, {"value": "Nordics"}]),
                chips_of(&["EMEA", "Nordics"]),
            ),
            (
                json!({"type": "array", "items": "option", "custom": format!("{CFT}multicheckboxes")}),
                json!([{"value": "Chrome"}]),
                chips_of(&["Chrome"]),
            ),
            (
                json!({"type": "array", "items": "component", "system": "components"}),
                json!([{"name": "Intake"}, {"name": "Audit"}]),
                chips_of(&["Intake", "Audit"]),
            ),
            (
                json!({"type": "array", "items": "version", "system": "fixVersions"}),
                json!([{"name": "2026.12"}]),
                chips_of(&["2026.12"]),
            ),
            (
                json!({"type": "array", "items": "string", "system": "labels"}),
                json!(["a", "b"]),
                chips_of(&["a", "b"]),
            ),
            (custom("float", "number"), json!(5), text("5")),
            (custom("float", "number"), json!(5.0), text("5")),
            (custom("float", "number"), json!(2.5), text("2.5")),
            (custom("float", "number"), json!(0), text("0")),
            (custom("float", "number"), json!(-7), text("-7")),
            (
                custom("textfield", "string"),
                json!("OPS-4412"),
                text("OPS-4412"),
            ),
            (
                custom("url", "string"),
                json!("https://wiki.example.com/x"),
                text("https://wiki.example.com/x"),
            ),
            (
                json!({"type": "date", "system": "duedate"}),
                json!("2026-11-27"),
                text("Nov 27"),
            ),
            (
                custom("datepicker", "date"),
                json!("2025-11-27"),
                text("Nov 27, 2025"),
            ),
            (
                json!({"type": "issuelink", "system": "parent"}),
                json!({"key": "CASE-3", "fields": {"summary": "Checkout revamp"}}),
                text("CASE-3 Checkout revamp"),
            ),
            (
                json!({"type": "issuelink", "system": "parent"}),
                json!({"key": "CASE-3"}),
                text("CASE-3"),
            ),
        ];
        for (schema, value, shown) in cases {
            assert_eq!(read(&schema, &value), shown, "{schema} {value}");
        }
    }

    #[test]
    fn a_supported_value_of_an_unexpected_shape_reads_like_a_locked_one_and_shows_no_lock() {
        let number = custom("float", "number");
        let entry = entry(&number, &json!({"name": "five"}));

        assert!(!entry.locked());
        assert_eq!(entry.reading(NOW, &Zone::default()), text("five"));
    }

    #[test]
    fn a_person_with_a_blank_name_reads_as_the_account_like_a_picked_person() {
        let schema = custom("userpicker", "user");
        let value = json!({"accountId": "acc-7", "displayName": "  "});

        assert_eq!(read(&schema, &value), text("acc-7"));
    }

    #[test]
    fn emptiness_follows_the_table() {
        let doc = |content: &Value| json!({"type": "doc", "version": 1, "content": content});
        let paragraph = json!([{"type": "paragraph", "content": [{"type": "text", "text": "hi"}]}]);
        let empty = [
            Value::Null,
            json!(""),
            json!("   "),
            json!([]),
            doc(&json!([])),
            doc(&json!([{"type": "rule"}])),
            doc(&json!([{"type": "paragraph", "content": [{"type": "text", "text": "  "}]}])),
        ];
        let filled = [
            json!(0),
            json!(-7),
            json!(2.5),
            json!([{"value": "x"}]),
            json!("a"),
            doc(&paragraph),
            json!({"name": "x"}),
        ];
        for value in empty {
            assert!(is_empty(&value), "{value}");
        }
        for value in filled {
            assert!(!is_empty(&value), "{value}");
        }
    }

    #[test]
    fn a_paragraph_field_is_empty_when_its_document_holds_no_text() {
        let schema = custom("textarea", "string");
        let rule = json!({"type": "doc", "version": 1, "content": [{"type": "rule"}]});

        assert!(entry(&schema, &rule).is_empty());
        assert!(entry(&schema, &Value::Null).is_empty());
        assert!(!entry(&schema, &json!("plain text")).is_empty());
        assert_eq!(paragraph_lines(&json!("a\n\nb")), ["a", "b"]);
    }

    #[test]
    fn locked_values_read_as_text() {
        let cascade =
            json!({"type": "option-with-child", "custom": format!("{CFT}cascadingselect")});
        let datetime = json!({"type": "datetime", "custom": format!("{CFT}datetime")});
        let other = json!({"type": "any", "custom": "com.example:app-field"});
        let at = |schema: &Value, value: &Value, offset: i64| {
            let schema: FieldSchema = serde_json::from_value(schema.clone()).unwrap();
            locked_text(value, &schema, NOW, &Zone::fixed(offset))
        };
        let cases = [
            (
                &cascade,
                json!({"value": "Backend", "child": {"value": "Database"}}),
                0,
                "Backend > Database",
            ),
            (&cascade, json!({"value": "Frontend"}), 0, "Frontend"),
            (
                &datetime,
                json!("2026-11-27T14:30:00.000+0000"),
                0,
                "Nov 27, 14:30",
            ),
            (
                &datetime,
                json!("2025-11-27T14:30:00.000+0000"),
                0,
                "Nov 27, 2025, 14:30",
            ),
            (
                &datetime,
                json!("2026-11-26T23:30:00.000+0000"),
                7_200,
                "Nov 27, 01:30",
            ),
            (&datetime, json!("not a time"), 0, "not a time"),
            (&other, json!("as written"), 0, "as written"),
            (&other, json!(42), 0, "42"),
            (&other, json!(false), 0, "false"),
            (&other, json!({"title": "Only a title"}), 0, "Only a title"),
            (
                &other,
                json!({"name": "N", "value": "V", "title": "T"}),
                0,
                "N",
            ),
            (&other, json!({"displayName": "D", "title": "T"}), 0, "D"),
            (
                &other,
                json!([{"name": "a"}, {"value": "b"}, "c"]),
                0,
                "a, b, c",
            ),
            (
                &other,
                json!([{"id": "10001", "filename": "x.png"}]),
                0,
                "See in Jira",
            ),
            (
                &other,
                json!({"comments": [], "total": 0}),
                0,
                "See in Jira",
            ),
        ];
        for (schema, value, offset, shown) in cases {
            assert_eq!(at(schema, &value, offset), shown, "{value}");
        }
    }

    #[test]
    fn the_milestones_kinds_are_supported_and_the_rest_are_locked() {
        let supported = [
            json!({"type": "user", "system": "reporter"}),
            json!({"type": "string", "system": "environment"}),
            json!({"type": "number", "custom": "com.pyxis.greenhopper.jira:jsw-story-points"}),
            json!({"type": "array", "custom": SPRINT}),
        ];
        let locked = [
            custom("cascadingselect", "option-with-child"),
            custom("datetime", "datetime"),
            custom("atlassian-team", "team"),
            json!({"type": "array", "items": "issuelinks", "system": "issuelinks"}),
            json!({"type": "array", "items": "attachment", "system": "attachment"}),
            json!({"type": "timetracking", "system": "timetracking"}),
            json!({"type": "any", "custom": "com.example:app-field"}),
            json!({"type": "user", "custom": "com.example:app-user"}),
            json!({"type": "array", "items": "user", "custom": "com.atlassian.servicedesk:sd-request-participants"}),
        ];
        for schema in supported {
            assert!(!entry(&schema, &Value::Null).locked(), "{schema}");
        }
        for schema in locked {
            assert!(entry(&schema, &Value::Null).locked(), "{schema}");
        }
    }
}
