use jira_api::{CreateField, FieldSchema, IssueRow, IssueType, RowFields, Status};

pub fn status(name: &str) -> Status {
    Status {
        id: name.to_string(),
        name: name.to_string(),
        status_category: None,
    }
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
        },
    }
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
        allowed_values: options
            .iter()
            .map(|(id, label)| jira_api::AllowedValue {
                id: (*id).to_string(),
                name: Some((*label).to_string()),
                value: Some((*label).to_string()),
            })
            .collect(),
        default_value: default.map(|id| serde_json::json!({ "id": id })),
        ..create_field(id, name, required)
    }
}
