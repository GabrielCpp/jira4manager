use jira_api::FieldSchema;

const CFT: &str = "com.atlassian.jira.plugin.system.customfieldtypes:";
const STORY_POINTS_KEY: &str = "com.pyxis.greenhopper.jira:jsw-story-points";
pub const SPRINT_SCHEMA: &str = "com.pyxis.greenhopper.jira:gh-sprint";
pub const RANK_SCHEMA: &str = "com.pyxis.greenhopper.jira:gh-lexo-rank";
pub const EPIC_NAME_SCHEMA: &str = "com.pyxis.greenhopper.jira:gh-epic-label";
pub const LEFT_OUT_FIELD_IDS: [&str; 4] =
    ["attachment", "issuelinks", "comment", "issuerestriction"];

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
    Person,
    People,
    Labels,
    Components,
    Versions,
    Parent,
    Sprint,
    Locked,
}

impl FieldKind {
    #[must_use]
    pub const fn supported(self) -> bool {
        !matches!(self, Self::Locked)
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
        matches!(
            self,
            Self::MultiSelect | Self::Checkbox | Self::Components | Self::Versions
        )
    }

    #[must_use]
    pub const fn is_one(self) -> bool {
        matches!(self, Self::Person | Self::Parent | Self::Sprint)
    }

    #[must_use]
    pub const fn is_many(self) -> bool {
        matches!(self, Self::People | Self::Labels)
    }

    #[must_use]
    pub const fn has_list(self) -> bool {
        !matches!(
            self,
            Self::Radio
                | Self::Checkbox
                | Self::Number
                | Self::Date
                | Self::Text
                | Self::Url
                | Self::Paragraph
                | Self::Locked
        )
    }

    #[must_use]
    pub const fn multiple(self) -> bool {
        self.is_set() || self.is_many()
    }

    #[must_use]
    pub const fn multi_list(self) -> bool {
        self.has_list() && self.multiple()
    }
}

fn custom_is(schema: &FieldSchema, suffix: &str) -> bool {
    schema
        .custom
        .as_deref()
        .and_then(|custom| custom.strip_prefix(CFT))
        == Some(suffix)
}

pub(crate) fn system_is(schema: &FieldSchema, system: &str) -> bool {
    schema.system.as_deref() == Some(system)
}

#[must_use]
pub fn is_assignee(schema: &FieldSchema) -> bool {
    system_is(schema, "assignee")
}

fn jiras_own(schema: &FieldSchema) -> bool {
    schema
        .custom
        .as_deref()
        .is_none_or(|custom| custom.starts_with(CFT))
}

#[must_use]
pub fn kind_of(schema: &FieldSchema) -> FieldKind {
    let number = schema.kind.as_deref() == Some("number")
        && (custom_is(schema, NUMBER_KEY) || schema.custom.as_deref() == Some(STORY_POINTS_KEY));
    let person = jiras_own(schema) && schema.kind.as_deref() == Some("user");
    let people = jiras_own(schema)
        && schema.kind.as_deref() == Some("array")
        && schema.items.as_deref() == Some("user");
    let table: [(bool, FieldKind); 17] = [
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
        (
            system_is(schema, "labels") || custom_is(schema, LABELS_KEY),
            FieldKind::Labels,
        ),
        (system_is(schema, "components"), FieldKind::Components),
        (
            system_is(schema, "fixVersions") || system_is(schema, "versions"),
            FieldKind::Versions,
        ),
        (system_is(schema, "parent"), FieldKind::Parent),
        (
            schema.custom.as_deref() == Some(SPRINT_SCHEMA),
            FieldKind::Sprint,
        ),
        (person, FieldKind::Person),
        (people, FieldKind::People),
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
            custom: Some(SPRINT_SCHEMA.to_owned()),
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
            (custom("userpicker", "user"), FieldKind::Person),
            (system("assignee", "user"), FieldKind::Person),
            (system("reporter", "user"), FieldKind::Person),
            (user_list, FieldKind::People),
            (system("labels", "array"), FieldKind::Labels),
            (system("components", "array"), FieldKind::Components),
            (system("fixVersions", "array"), FieldKind::Versions),
            (system("versions", "array"), FieldKind::Versions),
            (system("parent", "issuelink"), FieldKind::Parent),
            (custom("labels", "array"), FieldKind::Labels),
            (sprint, FieldKind::Sprint),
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
    fn a_field_an_app_made_is_locked_whatever_type_it_holds() {
        let shapes = [
            ("user", None),
            ("array", Some("user")),
            ("option", None),
            ("array", Some("option")),
            ("number", None),
            ("date", None),
            ("string", None),
            ("array", Some("string")),
            ("priority", None),
            ("array", Some("component")),
            ("array", Some("version")),
            ("issuelink", None),
        ];
        let keys = [
            "com.example.app:picker",
            "com.atlassian.servicedesk:sd-request-participants",
        ];
        for key in keys {
            for (kind, items) in shapes {
                let schema = FieldSchema {
                    custom: Some(key.to_owned()),
                    kind: Some(kind.to_owned()),
                    items: items.map(str::to_owned),
                    ..FieldSchema::default()
                };
                assert_eq!(kind_of(&schema), FieldKind::Locked, "{schema:?}");
            }
        }
    }

    #[test]
    fn jiras_own_user_pickers_are_people_to_pick() {
        let team_managed = FieldSchema {
            items: Some("user".to_owned()),
            ..custom("people", "array")
        };
        let multiple = FieldSchema {
            items: Some("user".to_owned()),
            ..custom("multiuserpicker", "array")
        };
        assert_eq!(kind_of(&team_managed), FieldKind::People);
        assert_eq!(kind_of(&multiple), FieldKind::People);
        assert_eq!(kind_of(&custom("userpicker", "user")), FieldKind::Person);
    }

    #[test]
    fn the_key_decides_and_never_the_name() {
        let select = custom("select", "option");
        assert_eq!(kind_of(&select), FieldKind::Select);
        assert!(FieldKind::Select.supported());
        assert!(!FieldKind::Locked.supported());
    }

    #[test]
    fn only_the_assignee_system_key_reads_the_assignable_people() {
        let assignee = system("assignee", "user");
        let reviewer_named_assignee = FieldSchema {
            custom: Some(format!("{CFT}userpicker")),
            kind: Some("user".to_owned()),
            ..FieldSchema::default()
        };
        assert!(is_assignee(&assignee));
        assert!(!is_assignee(&reviewer_named_assignee));
        assert_eq!(kind_of(&reviewer_named_assignee), FieldKind::Person);
    }

    #[test]
    fn a_list_is_multi_for_sets_and_picks_and_single_for_the_rest() {
        let multi = [
            FieldKind::MultiSelect,
            FieldKind::Components,
            FieldKind::Versions,
            FieldKind::People,
            FieldKind::Labels,
        ];
        for kind in multi {
            assert!(kind.multi_list(), "{kind:?}");
        }
        let single = [
            FieldKind::Priority,
            FieldKind::Select,
            FieldKind::Person,
            FieldKind::Parent,
            FieldKind::Sprint,
        ];
        for kind in single {
            assert!(kind.has_list() && !kind.multi_list(), "{kind:?}");
        }
        assert!(!FieldKind::Checkbox.multi_list() && !FieldKind::Radio.has_list());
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
        assert_eq!(kind_at("labels"), FieldKind::Labels);
        assert_eq!(kind_at("parent"), FieldKind::Parent);
        assert_eq!(kind_at("customfield_10020"), FieldKind::Sprint);
    }
}
