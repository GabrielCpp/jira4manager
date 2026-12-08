use crate::state::paged_list::Ask;
use crate::state::value_filters::ValueKey;
use jira_api::{
    CreateField, FieldSchema, IssueRow, IssueType, ParentRef, RowFields, Sprint, Status,
};

pub fn sprint(id: u64, name: &str, state: &str) -> Sprint {
    Sprint {
        id,
        name: name.to_owned(),
        state: state.to_owned(),
        ..Sprint::default()
    }
}

pub fn dated_sprint(id: u64, name: &str, state: &str, start: &str, end: &str) -> Sprint {
    Sprint {
        start_date: Some(start.to_owned()),
        end_date: Some(end.to_owned()),
        ..sprint(id, name, state)
    }
}

pub fn status(name: &str) -> Status {
    Status {
        id: name.to_string(),
        name: name.to_string(),
        status_category: None,
    }
}

pub fn to_do_rows(from: usize, to: usize) -> Vec<IssueRow> {
    (from..to)
        .map(|n| row_with(&format!("ACME-{n}"), "s", "To Do"))
        .collect()
}

pub fn row_with(key: &str, summary: &str, status_name: &str) -> IssueRow {
    IssueRow {
        key: key.to_string(),
        fields: RowFields {
            summary: summary.to_string(),
            status: status(status_name),
            issuetype: Some(IssueType {
                id: "1".to_string(),
                name: "Task".to_string(),
                hierarchy_level: None,
                subtask: false,
            }),
            priority: None,
            assignee: None,
            parent: None,
            labels: Vec::new(),
            updated: String::new(),
            project: None,
        },
    }
}

pub fn parent_ref(key: &str) -> ParentRef {
    ParentRef {
        key: key.to_owned(),
        fields: None,
    }
}

pub fn row_under(key: &str, parent: Option<&str>) -> IssueRow {
    let mut row = row_with(key, &format!("Summary of {key}"), "To Do");
    row.fields.parent = parent.map(parent_ref);
    row
}

pub fn create_field(id: &str, name: &str, required: bool) -> CreateField {
    CreateField {
        field_id: id.to_string(),
        name: name.to_string(),
        required,
        ..CreateField::default()
    }
}

pub fn rank_field(id: &str, name: &str, custom: &str) -> CreateField {
    CreateField {
        schema: FieldSchema {
            custom: Some(custom.to_string()),
            ..FieldSchema::default()
        },
        ..create_field(id, name, false)
    }
}

fn allowed(options: &[(&str, &str)], with_value: bool) -> Vec<jira_api::AllowedValue> {
    options
        .iter()
        .map(|(id, label)| jira_api::AllowedValue {
            id: (*id).to_string(),
            name: Some((*label).to_string()),
            value: with_value.then(|| (*label).to_string()),
        })
        .collect()
}

const CFT: &str = "com.atlassian.jira.plugin.system.customfieldtypes:";

fn schema_of(id: &str, suffix: &str, kind: &str) -> FieldSchema {
    let named = Some(kind.to_string());
    if id == "duedate" || suffix.is_empty() {
        FieldSchema {
            system: Some(id.to_string()),
            kind: named,
            ..FieldSchema::default()
        }
    } else {
        FieldSchema {
            custom: Some(format!("{CFT}{suffix}")),
            kind: named,
            ..FieldSchema::default()
        }
    }
}

pub fn scalar_field(id: &str, name: &str, suffix: &str, kind: &str) -> CreateField {
    CreateField {
        schema: schema_of(id, suffix, kind),
        ..create_field(id, name, false)
    }
}

pub fn choice_field(
    id: &str,
    name: &str,
    required: bool,
    suffix: &str,
    kind: &str,
    options: &[(&str, &str)],
    default: Option<&str>,
) -> CreateField {
    CreateField {
        schema: schema_of(id, suffix, kind),
        required,
        has_default_value: default.is_some(),
        allowed_values: allowed(options, true),
        default_value: default.map(|id| serde_json::json!({ "id": id })),
        ..create_field(id, name, required)
    }
}

fn typed_field(
    id: &str,
    name: &str,
    required: bool,
    schema: FieldSchema,
    options: &[(&str, &str)],
) -> CreateField {
    CreateField {
        schema,
        allowed_values: allowed(options, false),
        ..create_field(id, name, required)
    }
}

pub fn assignee_field(required: bool) -> CreateField {
    let schema = FieldSchema {
        system: Some("assignee".to_string()),
        kind: Some("user".to_string()),
        ..FieldSchema::default()
    };
    typed_field("assignee", "Assignee", required, schema, &[])
}

pub fn person_field(id: &str, name: &str, required: bool) -> CreateField {
    let schema = FieldSchema {
        custom: Some(format!("{CFT}userpicker")),
        kind: Some("user".to_string()),
        ..FieldSchema::default()
    };
    typed_field(id, name, required, schema, &[])
}

pub fn people_field(id: &str, name: &str) -> CreateField {
    let schema = FieldSchema {
        custom: Some(format!("{CFT}multiuserpicker")),
        kind: Some("array".to_string()),
        items: Some("user".to_string()),
        ..FieldSchema::default()
    };
    typed_field(id, name, false, schema, &[])
}

pub fn labels_field() -> CreateField {
    let schema = FieldSchema {
        system: Some("labels".to_string()),
        kind: Some("array".to_string()),
        items: Some("string".to_string()),
        ..FieldSchema::default()
    };
    typed_field("labels", "Labels", false, schema, &[])
}

pub fn options_field(
    system: &str,
    name: &str,
    items: &str,
    options: &[(&str, &str)],
) -> CreateField {
    let schema = FieldSchema {
        system: Some(system.to_string()),
        kind: Some("array".to_string()),
        items: Some(items.to_string()),
        ..FieldSchema::default()
    };
    typed_field(system, name, false, schema, options)
}

pub fn parent_field(required: bool) -> CreateField {
    let schema = FieldSchema {
        system: Some("parent".to_string()),
        kind: Some("issuelink".to_string()),
        ..FieldSchema::default()
    };
    typed_field("parent", "Parent", required, schema, &[])
}

pub fn sprint_field(required: bool) -> CreateField {
    let schema = FieldSchema {
        custom: Some("com.pyxis.greenhopper.jira:gh-sprint".to_string()),
        kind: Some("array".to_string()),
        items: Some("json".to_string()),
        ..FieldSchema::default()
    };
    typed_field("customfield_10000", "Sprint", required, schema, &[])
}

pub fn epic(key: &str, summary: &str) -> ValueKey {
    ValueKey::Epic {
        key: key.to_owned(),
        summary: summary.to_owned(),
    }
}

pub fn person(id: &str, name: &str) -> ValueKey {
    ValueKey::Person {
        account_id: id.to_owned(),
        name: name.to_owned(),
    }
}

pub fn priority(id: &str, name: &str) -> ValueKey {
    ValueKey::Priority {
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

pub fn token_of(asks: &[Ask]) -> Option<String> {
    asks.iter().find_map(|ask| match ask {
        Ask::Page { token, .. } => token.clone(),
        Ask::Count { .. } => None,
    })
}
