use jira_api::FieldSchema;

const CFT: &str = "com.atlassian.jira.plugin.system.customfieldtypes:";
const STORY_POINTS_KEY: &str = "com.pyxis.greenhopper.jira:jsw-story-points";
const SPRINT_KEY: &str = "com.pyxis.greenhopper.jira:gh-sprint";
pub const RANK_SCHEMA: &str = "com.pyxis.greenhopper.jira:gh-lexo-rank";

const SELECT_KEY: &str = "select";
const MULTISELECT_KEY: &str = "multiselect";
const RADIO_KEY: &str = "radiobuttons";
const CHECKBOX_KEY: &str = "multicheckboxes";
const NUMBER_KEY: &str = "float";
const DATE_KEY: &str = "datepicker";
const TEXT_KEY: &str = "textfield";
const URL_KEY: &str = "url";
const PARAGRAPH_KEY: &str = "textarea";
const LABELS_KEY: &str = "labels";

const SIBLING_SYSTEMS: [&str; 5] = ["labels", "components", "fixVersions", "versions", "parent"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Priority,
    Select,
    MultiSelect,
    Radio,
    Checkbox,
    Number,
    Date,
    Text,
    Url,
    Paragraph,
    Sibling,
    Locked,
}

impl FieldKind {
    #[must_use]
    pub const fn supported(self) -> bool {
        !matches!(self, Self::Sibling | Self::Locked)
    }

    #[must_use]
    pub const fn is_text(self) -> bool {
        matches!(
            self,
            Self::Number | Self::Date | Self::Text | Self::Url | Self::Paragraph
        )
    }

    #[must_use]
    pub const fn is_single(self) -> bool {
        matches!(self, Self::Priority | Self::Select | Self::Radio)
    }

    #[must_use]
    pub const fn is_set(self) -> bool {
        matches!(self, Self::MultiSelect | Self::Checkbox)
    }

    #[must_use]
    pub const fn has_list(self) -> bool {
        matches!(self, Self::Priority | Self::Select | Self::MultiSelect)
    }
}

fn custom_is(schema: &FieldSchema, suffix: &str) -> bool {
    schema
        .custom
        .as_deref()
        .and_then(|custom| custom.strip_prefix(CFT))
        == Some(suffix)
}

fn system_is(schema: &FieldSchema, system: &str) -> bool {
    schema.system.as_deref() == Some(system)
}

fn is_sibling(schema: &FieldSchema) -> bool {
    schema.kind.as_deref() == Some("user")
        || schema.items.as_deref() == Some("user")
        || SIBLING_SYSTEMS.iter().any(|own| system_is(schema, own))
        || custom_is(schema, LABELS_KEY)
        || schema.custom.as_deref() == Some(SPRINT_KEY)
}

#[must_use]
pub fn kind_of(schema: &FieldSchema) -> FieldKind {
    let number = schema.kind.as_deref() == Some("number")
        && (custom_is(schema, NUMBER_KEY) || schema.custom.as_deref() == Some(STORY_POINTS_KEY));
    let table: [(bool, FieldKind); 11] = [
        (system_is(schema, "priority"), FieldKind::Priority),
        (custom_is(schema, SELECT_KEY), FieldKind::Select),
        (custom_is(schema, MULTISELECT_KEY), FieldKind::MultiSelect),
        (custom_is(schema, RADIO_KEY), FieldKind::Radio),
        (custom_is(schema, CHECKBOX_KEY), FieldKind::Checkbox),
        (number, FieldKind::Number),
        (
            custom_is(schema, DATE_KEY) || system_is(schema, "duedate"),
            FieldKind::Date,
        ),
        (custom_is(schema, TEXT_KEY), FieldKind::Text),
        (custom_is(schema, URL_KEY), FieldKind::Url),
        (
            custom_is(schema, PARAGRAPH_KEY) || system_is(schema, "environment"),
            FieldKind::Paragraph,
        ),
        (is_sibling(schema), FieldKind::Sibling),
    ];
    table
        .into_iter()
        .find_map(|(matched, kind)| matched.then_some(kind))
        .unwrap_or(FieldKind::Locked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(suffix: &str, kind: &str) -> FieldSchema {
        FieldSchema {
            custom: Some(format!("{CFT}{suffix}")),
            kind: Some(kind.to_owned()),
            ..FieldSchema::default()
        }
    }

    fn system(system: &str, kind: &str) -> FieldSchema {
        FieldSchema {
            system: Some(system.to_owned()),
            kind: Some(kind.to_owned()),
            ..FieldSchema::default()
        }
    }

    #[test]
    fn every_line_of_the_rule_gives_its_kind() {
        let story_points = FieldSchema {
            custom: Some(STORY_POINTS_KEY.to_owned()),
            kind: Some("number".to_owned()),
            ..FieldSchema::default()
        };
        let sprint = FieldSchema {
            custom: Some(SPRINT_KEY.to_owned()),
            kind: Some("array".to_owned()),
            ..FieldSchema::default()
        };
        let user_list = FieldSchema {
            kind: Some("array".to_owned()),
            items: Some("user".to_owned()),
            ..FieldSchema::default()
        };
        let cases = [
            (system("priority", "priority"), FieldKind::Priority),
            (custom("select", "option"), FieldKind::Select),
            (custom("multiselect", "array"), FieldKind::MultiSelect),
            (custom("radiobuttons", "option"), FieldKind::Radio),
            (custom("multicheckboxes", "array"), FieldKind::Checkbox),
            (custom("float", "number"), FieldKind::Number),
            (story_points, FieldKind::Number),
            (custom("datepicker", "date"), FieldKind::Date),
            (system("duedate", "date"), FieldKind::Date),
            (custom("textfield", "string"), FieldKind::Text),
            (custom("url", "string"), FieldKind::Url),
            (custom("textarea", "string"), FieldKind::Paragraph),
            (system("environment", "string"), FieldKind::Paragraph),
            (custom("userpicker", "user"), FieldKind::Sibling),
            (user_list, FieldKind::Sibling),
            (system("labels", "array"), FieldKind::Sibling),
            (system("components", "array"), FieldKind::Sibling),
            (system("fixVersions", "array"), FieldKind::Sibling),
            (system("versions", "array"), FieldKind::Sibling),
            (system("parent", "issuelink"), FieldKind::Sibling),
            (custom("labels", "array"), FieldKind::Sibling),
            (sprint, FieldKind::Sibling),
        ];
        for (schema, kind) in cases {
            assert_eq!(kind_of(&schema), kind, "{schema:?}");
        }
    }

    #[test]
    fn a_kind_the_rule_does_not_name_is_locked() {
        let team = FieldSchema {
            custom: Some(format!("{CFT}atlassian-team")),
            kind: Some("team".to_owned()),
            ..FieldSchema::default()
        };
        let other_number = FieldSchema {
            custom: Some("com.example:score".to_owned()),
            kind: Some("number".to_owned()),
            ..FieldSchema::default()
        };
        let cases = [
            custom("cascadingselect", "option-with-child"),
            custom("datetime", "datetime"),
            custom("float", "string"),
            team,
            other_number,
            FieldSchema::default(),
        ];
        for schema in cases {
            assert_eq!(kind_of(&schema), FieldKind::Locked, "{schema:?}");
        }
    }

    #[test]
    fn the_key_decides_and_never_the_name() {
        let select = custom("select", "option");
        assert_eq!(kind_of(&select), FieldKind::Select);
        assert!(FieldKind::Select.supported());
        assert!(!FieldKind::Sibling.supported() && !FieldKind::Locked.supported());
    }

    #[test]
    fn the_first_matching_line_wins() {
        let both = FieldSchema {
            system: Some("priority".to_owned()),
            custom: Some(format!("{CFT}select")),
            kind: Some("priority".to_owned()),
            ..FieldSchema::default()
        };
        assert_eq!(kind_of(&both), FieldKind::Priority);
    }

    #[test]
    fn the_sandbox_story_screen_gives_each_field_its_kind() {
        let page: serde_json::Value = serde_json::from_str(include_str!(
            "../../../jira-api/fixtures/jira/configuration/createmeta-sandbox-story.json"
        ))
        .unwrap();
        let fields: Vec<jira_api::CreateField> =
            serde_json::from_value(page["fields"].clone()).unwrap();

        let kind_at = |id: &str| {
            let field = fields.iter().find(|field| field.field_id == id).unwrap();
            kind_of(&field.schema)
        };

        assert_eq!(kind_at("priority"), FieldKind::Priority);
        assert_eq!(kind_at("customfield_10016"), FieldKind::Number);
        assert_eq!(kind_at("duedate"), FieldKind::Date);
        assert_eq!(kind_at("customfield_10015"), FieldKind::Date);
        assert_eq!(kind_at("customfield_10021"), FieldKind::Checkbox);
        assert_eq!(kind_at("labels"), FieldKind::Sibling);
        assert_eq!(kind_at("parent"), FieldKind::Sibling);
        assert_eq!(kind_at("customfield_10020"), FieldKind::Sibling);
    }
}
