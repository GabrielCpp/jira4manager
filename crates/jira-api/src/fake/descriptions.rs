use serde_json::Value;

pub const NAMES: [&str; 16] = [
    "supported_only",
    "panel_table_image",
    "two_images",
    "nested",
    "unsupported_marks",
    "mixed",
    "inline_nodes",
    "other_kinds",
    "empty_document",
    "contentless_document",
    "large",
    "every_named_kind",
    "formatting_outside_the_subset",
    "links_and_mentions",
    "blank_paragraph",
    "deeply_nested",
];

#[must_use]
pub fn document(name: &str) -> Option<Value> {
    let text = match name {
        "supported_only" => include_str!("../../fixtures/jira/descriptions/supported_only.json"),
        "panel_table_image" => {
            include_str!("../../fixtures/jira/descriptions/panel_table_image.json")
        }
        "two_images" => include_str!("../../fixtures/jira/descriptions/two_images.json"),
        "nested" => include_str!("../../fixtures/jira/descriptions/nested.json"),
        "unsupported_marks" => {
            include_str!("../../fixtures/jira/descriptions/unsupported_marks.json")
        }
        "mixed" => include_str!("../../fixtures/jira/descriptions/mixed.json"),
        "inline_nodes" => include_str!("../../fixtures/jira/descriptions/inline_nodes.json"),
        "other_kinds" => include_str!("../../fixtures/jira/descriptions/other_kinds.json"),
        "empty_document" => include_str!("../../fixtures/jira/descriptions/empty_document.json"),
        "contentless_document" => {
            include_str!("../../fixtures/jira/descriptions/contentless_document.json")
        }
        "large" => include_str!("../../fixtures/jira/descriptions/large.json"),
        "every_named_kind" => {
            include_str!("../../fixtures/jira/descriptions/every_named_kind.json")
        }
        "formatting_outside_the_subset" => {
            include_str!("../../fixtures/jira/descriptions/formatting_outside_the_subset.json")
        }
        "links_and_mentions" => {
            include_str!("../../fixtures/jira/descriptions/links_and_mentions.json")
        }
        "blank_paragraph" => include_str!("../../fixtures/jira/descriptions/blank_paragraph.json"),
        "deeply_nested" => include_str!("../../fixtures/jira/descriptions/deeply_nested.json"),
        _ => return None,
    };
    serde_json::from_str(text).ok()
}
