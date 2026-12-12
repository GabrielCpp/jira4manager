use serde_json::Value;

pub const NAMES: [&str; 28] = [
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
    "one_paragraph_changed",
    "written_anew",
    "mention_moved",
    "mention_copied",
    "mention_relabelled",
    "mention_broken",
    "mention_forms_as_text",
    "outside_the_subset_as_text",
    "empty_containers",
    "twenty_thousand_characters",
    "with_a_panel",
    "criteria",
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
        "one_paragraph_changed" => {
            include_str!("../../fixtures/jira/descriptions/one_paragraph_changed.json")
        }
        "written_anew" => include_str!("../../fixtures/jira/descriptions/written_anew.json"),
        "mention_moved" => include_str!("../../fixtures/jira/descriptions/mention_moved.json"),
        "mention_copied" => include_str!("../../fixtures/jira/descriptions/mention_copied.json"),
        "mention_relabelled" => {
            include_str!("../../fixtures/jira/descriptions/mention_relabelled.json")
        }
        "mention_broken" => include_str!("../../fixtures/jira/descriptions/mention_broken.json"),
        "mention_forms_as_text" => {
            include_str!("../../fixtures/jira/descriptions/mention_forms_as_text.json")
        }
        "outside_the_subset_as_text" => {
            include_str!("../../fixtures/jira/descriptions/outside_the_subset_as_text.json")
        }
        "empty_containers" => {
            include_str!("../../fixtures/jira/descriptions/empty_containers.json")
        }
        "twenty_thousand_characters" => {
            include_str!("../../fixtures/jira/descriptions/twenty_thousand_characters.json")
        }
        "with_a_panel" => include_str!("../../fixtures/jira/descriptions/with_a_panel.json"),
        "criteria" => include_str!("../../fixtures/jira/descriptions/criteria.json"),
        _ => return None,
    };
    serde_json::from_str(text).ok()
}
