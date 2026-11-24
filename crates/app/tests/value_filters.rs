#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_app::a11y::Node;
use j4m_core::copy;
use jira_api::fake::{Call, FakeJira, scenarios};
use support::Ui;

mod support;

const PILLS: [(&str, &str); 5] = [
    ("epic", "Epic"),
    ("label", "Label"),
    ("assignee", "Assignee"),
    ("priority", "Priority"),
    ("status", "Status"),
];

fn mixed(cx: &mut TestAppContext) -> Ui<'_> {
    let fake = FakeJira::mockup_world();
    scenarios::with_value_mix(&fake, "CASE");
    Ui::signed_in_with(cx, &fake)
}

fn pill(slug: &str) -> String {
    format!("issues-pill-{slug}")
}

fn open(ui: &mut Ui<'_>, slug: &str) {
    ui.click(&pill(slug));
}

fn value_id(ui: &mut Ui<'_>, slug: &str, text: &str) -> String {
    let prefix = format!("issues-pill-{slug}-value-");
    ui.within("issues-filters")
        .into_iter()
        .find(|node| node.id.starts_with(&prefix) && node.label.starts_with(&format!("{text}, ")))
        .unwrap_or_else(|| panic!("expected a {slug} value named {text}"))
        .id
}

fn tick(ui: &mut Ui<'_>, slug: &str, text: &str) {
    let id = value_id(ui, slug, text);
    ui.click(&id);
}

fn values(ui: &mut Ui<'_>, slug: &str) -> Vec<(String, bool)> {
    let prefix = format!("issues-pill-{slug}-value-");
    ui.by_role("issues-filters", Role::CheckBox)
        .into_iter()
        .filter(|node| node.id.starts_with(&prefix))
        .map(|node| (shown_text(&node.label), node.selected))
        .collect()
}

fn shown_text(label: &str) -> String {
    label
        .rsplit_once(", ")
        .map_or(label, |(text, _)| text)
        .to_string()
}

fn ticked(ui: &mut Ui<'_>, slug: &str) -> Vec<String> {
    values(ui, slug)
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(text, _)| text)
        .collect()
}

fn listed(ui: &mut Ui<'_>, slug: &str) -> bool {
    ui.has(&format!("{}-list", pill(slug)))
}

fn key_of(ui: &mut Ui<'_>, summary: &str) -> String {
    ui.by_role("issues", Role::ListItem)
        .into_iter()
        .find(|node| node.label.contains(summary))
        .unwrap_or_else(|| panic!("no row shows {summary}"))
        .id
        .trim_start_matches("issue-")
        .to_string()
}

fn summaries(ui: &mut Ui<'_>) -> Vec<String> {
    let mut found = ui.rows();
    found.sort();
    found
}

fn loaded(ui: &mut Ui<'_>) -> Vec<String> {
    let mut found = ui.loaded_rows();
    found.sort();
    found
}

fn counts(ui: &Ui<'_>) -> Vec<usize> {
    Call::ALL
        .iter()
        .map(|call| ui.rig.requests_of(*call).len())
        .collect()
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

#[gpui::test]
fn value_filters_five_pills_follow_the_type_chips_with_bare_names(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    let ids: Vec<String> = ui
        .within("issues-filters")
        .into_iter()
        .map(|node| node.id)
        .collect();
    let at = |id: &str| ids.iter().position(|found| found == id).unwrap();
    let last_chip = at("issues-type-all").max(
        ids.iter()
            .rposition(|id| id.starts_with("issues-type-"))
            .unwrap(),
    );
    let pill_at: Vec<usize> = PILLS.iter().map(|(slug, _)| at(&pill(slug))).collect();
    assert!(pill_at.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(pill_at[0] > last_chip);
    for (slug, name) in PILLS {
        let node = ui.node(&pill(slug));
        assert_eq!(node.role, Role::Button);
        assert_eq!(node.label, name);
        assert!(!node.selected);
        assert_eq!(node.expanded, Some(false));
    }
}

#[gpui::test]
fn value_filters_a_pill_opens_and_closes_by_click_enter_and_space_one_list_at_a_time(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "epic");
    assert!(listed(&mut ui, "epic"));
    assert_eq!(ui.node(&pill("epic")).expanded, Some(true));
    ui.tab_to(&pill("epic"));
    ui.activate("enter");
    assert!(!listed(&mut ui, "epic"));
    assert_eq!(ui.node(&pill("epic")).expanded, Some(false));
    ui.activate("space");
    assert!(listed(&mut ui, "epic"));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-pill-epic-search"));
    open(&mut ui, "label");
    assert!(!listed(&mut ui, "epic"));
    assert!(listed(&mut ui, "label"));
    assert_eq!(ui.node(&pill("epic")).expanded, Some(false));
    assert_eq!(ui.node(&pill("label")).expanded, Some(true));
}

#[gpui::test]
fn value_filters_the_footer_counts_every_tick_and_clear_keeps_the_list_open_on_the_search_box(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    assert_eq!(ui.label("issues-pill-label-footer"), copy::PICK_ONE_OR_MORE);
    assert!(!ui.has("issues-pill-label-clear"));
    tick(&mut ui, "label", "No label");
    tick(&mut ui, "label", "backend");
    tick(&mut ui, "label", "urgent");
    assert_eq!(ui.label("issues-pill-label-footer"), "3 selected");
    ui.click("issues-pill-label-clear");
    assert_eq!(ticked(&mut ui, "label"), Vec::<String>::new());
    assert!(listed(&mut ui, "label"));
    assert_eq!(ui.label("issues-pill-label-footer"), copy::PICK_ONE_OR_MORE);
    assert!(ui.node("issues-pill-label-mode-any").selected);
    assert_eq!(ui.focused_id().as_deref(), Some("issues-pill-label-search"));
    assert!(!ui.has("issues-pill-label-clear"));
}

#[gpui::test]
fn value_filters_clear_in_the_footer_resets_the_mode_to_any(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    ui.click("issues-pill-label-mode-all");
    assert!(ui.node("issues-pill-label-mode-all").selected);
    ui.click("issues-pill-label-clear");
    assert!(ui.node("issues-pill-label-mode-any").selected);
    assert!(!ui.node("issues-pill-label-mode-all").selected);
}

#[gpui::test]
fn value_filters_clear_under_has_all_of_focuses_the_search_box_and_restores_the_none_value(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    ui.click("issues-pill-label-mode-all");
    assert!(!ui.has("issues-pill-label-value-none"));
    ui.click("issues-pill-label-clear");
    assert!(ui.has("issues-pill-label-value-none"));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-pill-label-search"));
}

#[gpui::test]
fn value_filters_a_tick_narrows_at_once_and_an_untick_restores(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    let all = loaded(&mut ui);
    open(&mut ui, "priority");
    tick(&mut ui, "priority", "High");
    let narrowed = loaded(&mut ui);
    assert!(narrowed.len() < all.len());
    let draft = key_of(&mut ui, "Draft the welcome mail");
    let offsite = key_of(&mut ui, "Plan the offsite");
    assert!(narrowed.contains(&draft) && narrowed.contains(&offsite));
    assert!(listed(&mut ui, "priority"));
    tick(&mut ui, "priority", "High");
    assert_eq!(loaded(&mut ui), all);
    assert!(listed(&mut ui, "priority"));
}

#[gpui::test]
fn value_filters_a_row_label_ticks_it_and_leaves_the_highlight_and_the_pane_alone(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    let other = key_of(&mut ui, "Draft the welcome mail");
    ui.open_issue(&other);
    let selected = ui.selected_rows();
    let pane = ui.pane_key();
    let wired = key_of(&mut ui, "Wire the intake form");
    let chip = leak(format!("issue-{wired}-label-0"));
    let before = summaries(&mut ui);
    ui.pointer_click(chip);
    assert_eq!(ticked(&mut ui, "label"), Vec::<String>::new());
    assert_eq!(ui.node("issues-pill-label").label, "Label: backend");
    assert!(ui.node("issues-pill-label").selected);
    assert!(summaries(&mut ui).len() < before.len());
    assert!(ui.has("issues-clear-filters"));
    assert_eq!(ui.pane_key(), pane);
    assert_eq!(ui.selected_rows(), selected);
    assert_eq!(selected, vec![other.clone()]);
    assert!(!listed(&mut ui, "label"));
}

#[gpui::test]
fn value_filters_a_row_label_click_shows_in_an_open_list(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    let wired = key_of(&mut ui, "Wire the intake form");
    ui.pointer_click(leak(format!("issue-{wired}-label-1")));
    assert!(listed(&mut ui, "label"));
    assert_eq!(ticked(&mut ui, "label"), ["urgent"]);
}

#[gpui::test]
fn value_filters_clicking_a_ticked_row_label_never_unticks_it(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    let wired = key_of(&mut ui, "Wire the intake form");
    let before = summaries(&mut ui);
    ui.pointer_click(leak(format!("issue-{wired}-label-0")));
    assert_eq!(ticked(&mut ui, "label"), ["backend"]);
    assert_eq!(ui.node("issues-pill-label").label, "Label: backend");
    assert_eq!(summaries(&mut ui), before);
}

#[gpui::test]
fn value_filters_a_row_shows_two_label_buttons_and_no_node_for_the_third(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::with_value_mix(&fake, "CASE");
    let key = fake.with_world(|world| {
        let key = world.add_issue("CASE", "Task", "Carries three labels", "Backlog", "Low");
        if let Some(issue) = world.issue_mut(&key) {
            issue.labels = ["aaa", "bbb", "ccc"].map(String::from).to_vec();
        }
        key
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_eq!(
        ui.label(&format!("issue-{key}-label-0")),
        "Filter by label aaa"
    );
    assert_eq!(
        ui.label(&format!("issue-{key}-label-1")),
        "Filter by label bbb"
    );
    assert_eq!(ui.node(&format!("issue-{key}-label-0")).role, Role::Button);
    assert!(!ui.has(&format!("issue-{key}-label-2")));
    assert_eq!(ui.ids_labelled("Filter by label ccc"), Vec::<String>::new());
}

#[gpui::test]
fn value_filters_the_pill_name_carries_its_value(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    open(&mut ui, "priority");
    tick(&mut ui, "priority", "Medium");
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    tick(&mut ui, "label", "urgent");
    assert_eq!(ui.label("issues-pill-priority"), "Priority: Medium");
    assert_eq!(ui.label("issues-pill-label"), "Label: 2 labels, any");
    for (slug, name) in [
        ("epic", "Epic"),
        ("assignee", "Assignee"),
        ("status", "Status"),
    ] {
        assert_eq!(ui.label(&pill(slug)), name);
    }
}

#[gpui::test]
fn value_filters_remove_clears_the_pill_resets_the_mode_and_focuses_the_pill(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    tick(&mut ui, "label", "urgent");
    ui.click("issues-pill-label-mode-all");
    let node = ui.node("issues-pill-label");
    assert!(node.selected);
    assert_eq!(ui.label("issues-pill-label-remove"), "Remove Label filter");
    ui.click("issues-pill-label-remove");
    let node = ui.node("issues-pill-label");
    assert!(!node.selected);
    assert_eq!(node.label, "Label");
    assert!(!ui.has("issues-pill-label-remove"));
    assert!(!listed(&mut ui, "label"));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-pill-label"));
    open(&mut ui, "label");
    assert!(ui.node("issues-pill-label-mode-any").selected);
    assert_eq!(ticked(&mut ui, "label"), Vec::<String>::new());
}

#[gpui::test]
fn value_filters_clear_filters_clears_every_pill_and_focuses_the_epic_pill(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    tick(&mut ui, "label", "urgent");
    ui.click("issues-pill-label-mode-all");
    open(&mut ui, "priority");
    tick(&mut ui, "priority", "Highest");
    open(&mut ui, "status");
    assert!(listed(&mut ui, "status"));
    ui.click("issues-clear-filters");
    for (slug, name) in PILLS {
        let node = ui.node(&pill(slug));
        assert_eq!(node.label, name);
        assert!(!node.selected);
    }
    assert!(!listed(&mut ui, "status"));
    assert!(!ui.has("issues-clear-filters"));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-pill-epic"));
    open(&mut ui, "label");
    assert!(ui.node("issues-pill-label-mode-any").selected);
}

#[gpui::test]
fn value_filters_the_filtered_empty_clear_button_clears_the_pills_and_focuses_the_epic_pill(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "priority");
    tick(&mut ui, "priority", "Highest");
    open(&mut ui, "label");
    tick(&mut ui, "label", "a\"b\\c");
    assert_eq!(ui.label("issues-no-match"), copy::NO_MATCH);
    ui.click("issues-no-match-clear");
    assert!(!ui.has("issues-no-match"));
    assert_eq!(ui.node("issues-pill-priority").label, "Priority");
    assert_eq!(ui.node("issues-pill-label").label, "Label");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-pill-epic"));
}

#[gpui::test]
fn value_filters_tab_walks_pill_remove_search_mode_values_clear_then_the_next_pill_and_back(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    let mut expected = vec![
        "issues-pill-label".to_string(),
        "issues-pill-label-remove".to_string(),
        "issues-pill-label-search".to_string(),
        "issues-pill-label-mode-any".to_string(),
        "issues-pill-label-mode-all".to_string(),
    ];
    let listed_values: Vec<String> = ui
        .within("issues-filters")
        .into_iter()
        .filter(|node| {
            node.id.starts_with("issues-pill-label-value-") && !node.id.ends_with("-count")
        })
        .map(|node| node.id)
        .collect();
    assert_ne!(listed_values, Vec::<String>::new());
    expected.extend(listed_values);
    expected.push("issues-pill-label-clear".to_string());
    expected.push("issues-pill-assignee".to_string());
    ui.tab_to("issues-pill-label");
    let mut forward = vec![ui.focused_id().unwrap()];
    for _ in 1..expected.len() {
        ui.press("tab");
        forward.push(ui.focused_id().unwrap());
    }
    assert_eq!(forward, expected);
    let mut backward = vec![ui.focused_id().unwrap()];
    for _ in 1..expected.len() {
        ui.press("shift-tab");
        backward.push(ui.focused_id().unwrap());
    }
    expected.reverse();
    assert_eq!(backward, expected);
}

#[gpui::test]
fn value_filters_each_control_exposes_role_name_id_and_state(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    let node = ui.node("issues-pill-label");
    assert_eq!(node.role, Role::Button);
    assert_eq!(node.label, "Label: backend");
    assert_eq!(node.expanded, Some(true));
    assert!(node.selected);
    let backend_id = value_id(&mut ui, "label", "backend");
    let backend = ui.node(&backend_id);
    assert_eq!(backend.role, Role::CheckBox);
    assert!(backend.selected);
    assert_eq!(ui.node("issues-pill-label-mode").role, Role::RadioGroup);
    assert_eq!(
        ui.node("issues-pill-label-mode-any").role,
        Role::RadioButton
    );
    assert_eq!(
        ui.node("issues-pill-label-mode-all").role,
        Role::RadioButton
    );
    assert_eq!(ui.label("issues-pill-label-remove"), "Remove Label filter");
    assert_eq!(ui.label("issues-pill-label-clear"), copy::CLEAR_PILL);
    assert_eq!(ui.node("issues-pill-label-clear").role, Role::Link);
    ui.assert_unique_ids();
}

#[gpui::test]
fn value_filters_enter_on_a_row_label_ticks_it_and_does_not_open_the_issue(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    let wired = key_of(&mut ui, "Wire the intake form");
    let id = format!("issue-{wired}-label-0");
    ui.tab_to(&id);
    ui.activate("enter");
    assert_eq!(ui.node("issues-pill-label").label, "Label: backend");
    assert_eq!(ui.pane_key(), None);
}

#[gpui::test]
fn value_filters_the_manager_filters_by_value_end_to_end_without_a_request(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    let all = summaries(&mut ui);
    let before = counts(&ui);
    open(&mut ui, "epic");
    let epic = ui
        .by_role("issues-filters", Role::CheckBox)
        .into_iter()
        .find(|node| node.label.contains("Alpha launch"))
        .unwrap();
    ui.click(&epic.id);
    let by_epic = summaries(&mut ui);
    assert_eq!(by_epic.len(), 2);
    let wired = key_of(&mut ui, "Wire the intake form");
    ui.pointer_click(leak(format!("issue-{wired}-label-1")));
    assert_eq!(summaries(&mut ui), [wired]);
    open(&mut ui, "label");
    ui.click("issues-pill-label-mode-all");
    open(&mut ui, "priority");
    tick(&mut ui, "priority", "Highest");
    assert_eq!(summaries(&mut ui).len(), 1);
    ui.click("issues-pill-label-remove");
    assert_eq!(ui.node("issues-pill-label").label, "Label");
    ui.click("issues-clear-filters");
    assert_eq!(summaries(&mut ui), all);
    assert_eq!(ui.focused_id().as_deref(), Some("issues-pill-epic"));
    assert_eq!(counts(&ui), before);
}

#[gpui::test]
fn value_filters_every_stateful_control_hands_its_state_to_the_accessible_tree(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    assert_eq!(ui.node("issues-pill-label").toggled, Some(false));
    open(&mut ui, "label");
    assert_eq!(ui.node("issues-pill-label").toggled, Some(true));
    let backend = value_id(&mut ui, "label", "backend");
    assert_eq!(ui.node(&backend).toggled, Some(false));
    assert_eq!(ui.node("issues-pill-label-mode-any").toggled, Some(true));
    assert_eq!(ui.node("issues-pill-label-mode-all").toggled, Some(false));
    ui.click(&backend);
    assert_eq!(ui.node(&backend).toggled, Some(true));
    ui.click("issues-pill-label-mode-all");
    assert_eq!(ui.node("issues-pill-label-mode-any").toggled, Some(false));
    assert_eq!(ui.node("issues-pill-label-mode-all").toggled, Some(true));
    ui.click(&pill("label"));
    assert_eq!(ui.node("issues-pill-label").toggled, Some(false));
}

fn search_id(slug: &str) -> String {
    format!("{}-search", pill(slug))
}

fn list_id(slug: &str) -> String {
    format!("{}-list", pill(slug))
}

fn value_nodes(ui: &mut Ui<'_>, slug: &str) -> Vec<Node> {
    let prefix = format!("issues-pill-{slug}-value-");
    ui.by_role("issues-filters", Role::CheckBox)
        .into_iter()
        .filter(|node| node.id.starts_with(&prefix))
        .collect()
}

fn names(ui: &mut Ui<'_>, slug: &str) -> Vec<String> {
    value_nodes(ui, slug)
        .into_iter()
        .map(|node| node.label)
        .collect()
}

fn highlighted(ui: &mut Ui<'_>, slug: &str) -> Option<String> {
    let id = ui.find(&list_id(slug))?.active_descendant?;
    Some(shown_text(&ui.node(&id).label))
}

fn highlight_id(ui: &mut Ui<'_>, slug: &str) -> Option<String> {
    ui.find(&list_id(slug))?.active_descendant
}

fn epic_value(ui: &mut Ui<'_>, text: &str) -> Node {
    value_nodes(ui, "epic")
        .into_iter()
        .find(|node| node.label.contains(text))
        .unwrap_or_else(|| panic!("no epic value shows {text}"))
}

fn position(ui: &mut Ui<'_>, id: &str) -> usize {
    ui.within("issues-filters")
        .iter()
        .position(|node| node.id == id)
        .unwrap_or_else(|| panic!("{id} is not in the filter bar"))
}

fn erase(ui: &mut Ui<'_>, count: usize) {
    for _ in 0..count {
        ui.press("backspace");
    }
}

#[gpui::test]
fn value_filters_opening_a_list_focuses_an_empty_named_search_box_in_each_pill(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    let expected = [
        ("epic", "Find an epic by key or name"),
        ("label", "Find a label"),
        ("assignee", "Find a person"),
        ("priority", "Find a priority"),
        ("status", "Find a status"),
    ];
    for (slug, name) in expected {
        open(&mut ui, slug);
        assert_eq!(ui.focused_id(), Some(search_id(slug)));
        assert_eq!(ui.pill_search_value(), "");
        let node = ui.node(&search_id(slug));
        assert_eq!(node.role, Role::TextInput);
        assert_eq!(node.label, name);
    }
}

#[gpui::test]
fn value_filters_typing_narrows_the_list_and_a_hidden_tick_stays_ticked_and_counted(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    tick(&mut ui, "label", "urgent");
    ui.tab_to(&search_id("label"));
    ui.type_text("  BACK ");
    assert_eq!(names(&mut ui, "label"), ["backend, 3 issues"]);
    assert_eq!(ui.label("issues-pill-label-footer"), "2 selected");
    assert_eq!(ui.label("issues-pill-label"), "Label: 2 labels, any");
    assert_eq!(ui.pill_search_value(), "  BACK ");
    erase(&mut ui, 7);
    assert_eq!(ticked(&mut ui, "label"), ["backend", "urgent"]);
}

#[gpui::test]
fn value_filters_blank_text_keeps_every_value_and_the_box_keeps_the_blanks(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    let all = names(&mut ui, "label");
    ui.type_text("   ");
    assert_eq!(names(&mut ui, "label"), all);
    assert_eq!(ui.pill_search_value(), "   ");
    erase(&mut ui, 3);
    assert_eq!(names(&mut ui, "label"), all);
}

#[gpui::test]
fn value_filters_matching_nothing_shows_the_note_and_keeps_the_mode_footer_hint_and_clear(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    ui.type_text(" zzz ");
    assert_eq!(
        ui.label("issues-pill-label-nothing"),
        copy::nothing_matches("zzz")
    );
    assert_eq!(ui.node("issues-pill-label-nothing").role, Role::Status);
    assert!(!ui.has(&list_id("label")));
    assert_eq!(names(&mut ui, "label"), Vec::<String>::new());
    assert!(ui.node("issues-pill-label-mode-any").selected);
    assert!(ui.has("issues-pill-label-mode-all"));
    assert_eq!(ui.label("issues-pill-label-footer"), "1 selected");
    assert_eq!(ui.label("issues-pill-label-hint"), copy::PILL_KEY_HINT);
    assert!(ui.has("issues-pill-label-clear"));
    assert_eq!(highlight_id(&mut ui, "label"), None);
}

#[gpui::test]
fn value_filters_the_search_text_survives_ticks_and_clear_and_goes_when_the_list_closes(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    ui.type_text("ur");
    tick(&mut ui, "label", "urgent");
    assert_eq!(ui.pill_search_value(), "ur");
    tick(&mut ui, "label", "urgent");
    assert_eq!(ui.pill_search_value(), "ur");
    tick(&mut ui, "label", "urgent");
    ui.click("issues-pill-label-clear");
    assert_eq!(ui.pill_search_value(), "ur");
    assert_eq!(names(&mut ui, "label"), ["urgent, 3 issues"]);
    open(&mut ui, "label");
    assert!(!listed(&mut ui, "label"));
    open(&mut ui, "label");
    assert_eq!(ui.pill_search_value(), "");
    assert_eq!(names(&mut ui, "label").len(), 4);
    ui.type_text("x");
    open(&mut ui, "priority");
    open(&mut ui, "label");
    assert_eq!(ui.pill_search_value(), "");
}

#[gpui::test]
fn value_filters_the_mode_choice_sits_between_the_box_and_the_values_and_is_never_hidden(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    let order = |ui: &mut Ui<'_>, last: &str| {
        let at: Vec<usize> = [
            search_id("label"),
            "issues-pill-label-mode-any".to_string(),
            "issues-pill-label-mode-all".to_string(),
            last.to_string(),
        ]
        .iter()
        .map(|id| position(ui, id))
        .collect();
        assert!(at.windows(2).all(|pair| pair[0] < pair[1]), "{at:?}");
    };
    let first = value_nodes(&mut ui, "label")[0].id.clone();
    order(&mut ui, &first);
    ui.type_text("zzz");
    order(&mut ui, "issues-pill-label-nothing");
}

#[gpui::test]
fn value_filters_a_value_name_carries_its_count_and_a_zero_stays_listed_ticked(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    let shown = names(&mut ui, "label");
    assert_eq!(
        shown[1..],
        ["a\"b\\c, 1 issue", "backend, 3 issues", "urgent, 3 issues"]
    );
    let none_count = ui.label("issues-pill-label-value-none-count");
    assert_eq!(shown[0], format!("No label, {none_count} issues"));
    open(&mut ui, "assignee");
    let people = names(&mut ui, "assignee");
    assert!(people.iter().any(|name| name.starts_with("Unassigned, ")));
    assert!(
        people
            .iter()
            .any(|name| name.starts_with("Dana Lee") && name.ends_with(", 2 issues"))
    );
    open(&mut ui, "epic");
    assert!(
        epic_value(&mut ui, "Alpha launch")
            .label
            .ends_with("Alpha launch, 2 issues")
    );
    open(&mut ui, "priority");
    tick(&mut ui, "priority", "Highest");
    let bug = ui.chip("Bug");
    ui.click(&bug);
    let highest = value_id(&mut ui, "priority", "Highest");
    let node = ui.node(&highest);
    assert_eq!(node.label, "Highest, 0 issues");
    assert!(node.selected);
    assert_eq!(ui.label(&format!("{highest}-count")), "0");
    assert!(listed(&mut ui, "priority"));
}

#[gpui::test]
fn value_filters_the_first_shown_value_is_highlighted_at_open_and_after_each_text_change(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "epic");
    assert_eq!(highlighted(&mut ui, "epic").as_deref(), Some("No epic"));
    assert!(ui.node(&list_id("epic")).multiselectable);
    ui.type_text("alpha");
    let shown = names(&mut ui, "epic");
    assert_eq!(shown.len(), 1);
    assert_eq!(
        highlight_id(&mut ui, "epic"),
        Some(value_nodes(&mut ui, "epic")[0].id.clone())
    );
    erase(&mut ui, 5);
    assert_eq!(highlighted(&mut ui, "epic").as_deref(), Some("No epic"));
}

#[gpui::test]
fn value_filters_list_keys_never_reach_row_navigation_or_the_pane(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    let other = key_of(&mut ui, "Draft the welcome mail");
    ui.open_issue(&other);
    let pane = ui.pane_key();
    open(&mut ui, "epic");
    for keys in ["down", "up", "down"] {
        ui.press(keys);
        assert_eq!(ui.selected_rows(), vec![other.clone()]);
        assert_eq!(ui.pane_key(), pane);
    }
    ui.type_text("jk");
    assert_eq!(ui.pill_search_value(), "jk");
    erase(&mut ui, 2);
    let first = value_nodes(&mut ui, "epic")[0].id.clone();
    ui.tab_to(&first);
    for keys in ["down", "up", "j", "k", "/"] {
        ui.press(keys);
        assert_eq!(ui.selected_rows(), vec![other.clone()], "{keys}");
        assert_eq!(ui.pane_key(), pane, "{keys}");
        assert_ne!(ui.focused_id().as_deref(), Some("issues-filter-text"));
        assert!(listed(&mut ui, "epic"));
    }
}

#[gpui::test]
fn value_filters_down_and_up_step_without_wrapping_and_focus_follows_only_from_a_value(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    let ids: Vec<String> = value_nodes(&mut ui, "label")
        .into_iter()
        .map(|node| node.id)
        .collect();
    assert_eq!(highlight_id(&mut ui, "label"), Some(ids[0].clone()));
    ui.press("up");
    assert_eq!(highlight_id(&mut ui, "label"), Some(ids[0].clone()));
    for _ in 0..ids.len() + 2 {
        ui.press("down");
    }
    assert_eq!(
        highlight_id(&mut ui, "label"),
        Some(ids[ids.len() - 1].clone())
    );
    assert_eq!(ui.focused_id(), Some(search_id("label")));
    ui.press("up");
    assert_eq!(
        highlight_id(&mut ui, "label"),
        Some(ids[ids.len() - 2].clone())
    );
    ui.tab_to(&ids[0]);
    assert_eq!(highlight_id(&mut ui, "label"), Some(ids[0].clone()));
    ui.press("down");
    assert_eq!(highlight_id(&mut ui, "label"), Some(ids[1].clone()));
    assert_eq!(ui.focused_id(), Some(ids[1].clone()));
    ui.press("up");
    assert_eq!(ui.focused_id(), Some(ids[0].clone()));
    ui.press("up");
    assert_eq!(ui.focused_id(), Some(ids[0].clone()));
}

#[gpui::test]
fn value_filters_down_and_up_on_the_pill_move_the_highlight_and_keep_focus(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "epic");
    let ids: Vec<String> = value_nodes(&mut ui, "epic")
        .into_iter()
        .map(|node| node.id)
        .collect();
    ui.tab_to(&pill("epic"));
    for _ in 0..ids.len() {
        ui.press("up");
    }
    assert_eq!(highlight_id(&mut ui, "epic"), Some(ids[0].clone()));
    let at = 0;
    ui.press("down");
    assert_eq!(highlight_id(&mut ui, "epic"), Some(ids[at + 1].clone()));
    assert_eq!(ui.focused_id(), Some(pill("epic")));
    ui.press("up");
    assert_eq!(highlight_id(&mut ui, "epic"), Some(ids[at].clone()));
    assert_eq!(ui.focused_id(), Some(pill("epic")));
}

#[gpui::test]
fn value_filters_enter_in_the_search_box_toggles_the_highlighted_value_and_does_nothing_on_none(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "epic");
    ui.type_text("alpha");
    let id = value_nodes(&mut ui, "epic")[0].id.clone();
    let all = loaded(&mut ui);
    ui.press("enter");
    assert!(ui.node(&id).selected);
    assert!(loaded(&mut ui).len() < all.len());
    assert!(listed(&mut ui, "epic"));
    assert_eq!(ui.pill_search_value(), "alpha");
    assert_eq!(highlight_id(&mut ui, "epic"), Some(id.clone()));
    ui.press("enter");
    assert!(!ui.node(&id).selected);
    assert_eq!(loaded(&mut ui), all);
    ui.type_text("zzz");
    ui.press("enter");
    assert_eq!(ui.node("issues-pill-epic").label, "Epic");
    assert!(listed(&mut ui, "epic") || ui.has("issues-pill-epic-nothing"));
}

#[gpui::test]
fn value_filters_tab_onto_a_value_highlights_it_and_space_and_enter_toggle_it(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    let ids: Vec<String> = value_nodes(&mut ui, "label")
        .into_iter()
        .map(|node| node.id)
        .collect();
    ui.tab_to(&ids[2]);
    assert_eq!(highlight_id(&mut ui, "label"), Some(ids[2].clone()));
    ui.activate("space");
    assert!(ui.node(&ids[2]).selected);
    ui.activate("enter");
    assert!(!ui.node(&ids[2]).selected);
    ui.tab_to(&search_id("label"));
    ui.type_text("a b");
    assert_eq!(ui.pill_search_value(), "a b");
}

#[gpui::test]
fn value_filters_a_click_toggles_the_value_and_moves_the_highlight_to_it(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    open(&mut ui, "assignee");
    let ids: Vec<String> = value_nodes(&mut ui, "assignee")
        .into_iter()
        .map(|node| node.id)
        .collect();
    ui.click(&ids[2]);
    assert!(ui.node(&ids[2]).selected);
    assert_eq!(highlight_id(&mut ui, "assignee"), Some(ids[2].clone()));
}

#[gpui::test]
fn value_filters_clear_keeps_the_list_and_text_focuses_the_search_box_and_leaves_no_highlight(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    tick(&mut ui, "label", "urgent");
    ui.type_text("zzz");
    ui.click("issues-pill-label-clear");
    assert!(ui.has("issues-pill-label-nothing"));
    assert_eq!(ui.pill_search_value(), "zzz");
    assert_eq!(ui.node("issues-pill-label").label, "Label");
    assert_eq!(ui.focused_id(), Some(search_id("label")));
    assert_eq!(highlight_id(&mut ui, "label"), None);
}

#[gpui::test]
fn value_filters_tab_runs_through_the_search_box_and_skips_the_values_when_nothing_matches(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "status");
    let first = value_nodes(&mut ui, "status")[0].id.clone();
    ui.click(&first);
    ui.type_text("zzz");
    ui.tab_to(&pill("status"));
    let mut path = vec![ui.focused_id().unwrap()];
    for _ in 0..4 {
        ui.press("tab");
        path.push(ui.focused_id().unwrap());
    }
    assert_eq!(
        path,
        [
            pill("status"),
            "issues-pill-status-remove".to_string(),
            search_id("status"),
            "issues-pill-status-clear".to_string(),
            "issues-filter-text".to_string(),
        ]
    );
}

#[gpui::test]
fn value_filters_escape_closes_the_list_keeps_every_filter_and_focuses_the_pill(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    let draft = key_of(&mut ui, "Draft the welcome mail");
    ui.open_issue(&draft);
    let pane = ui.pane_key();
    open(&mut ui, "epic");
    ui.type_text("alpha");
    ui.press("enter");
    let narrowed = loaded(&mut ui);
    ui.press("escape");
    assert!(!listed(&mut ui, "epic"));
    assert!(!ui.has("issues-pill-epic-nothing"));
    assert_eq!(ui.focused_id(), Some(pill("epic")));
    assert!(ui.node("issues-pill-epic").selected);
    assert_eq!(loaded(&mut ui), narrowed);
    assert_eq!(ui.pane_key(), pane);
    assert_eq!(ui.selected_rows(), vec![draft]);
}

#[gpui::test]
fn value_filters_an_outside_click_closes_the_list_and_still_reaches_its_target(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    let draft = key_of(&mut ui, "Draft the welcome mail");
    let other = key_of(&mut ui, "Review the vendor list");
    ui.pointer_click_id(&format!("issue-{other}"));
    open(&mut ui, "epic");
    ui.pointer_click_id(&format!("issue-{draft}"));
    assert!(!listed(&mut ui, "epic"));
    assert_eq!(ui.selected_rows(), vec![draft]);
    open(&mut ui, "epic");
    let before = ui.node("issues-show-done").selected;
    ui.pointer_click_id("issues-show-done");
    assert!(!listed(&mut ui, "epic"));
    assert_ne!(ui.node("issues-show-done").selected, before);
    open(&mut ui, "epic");
    ui.pointer_click_id("issues-pill-label");
    assert!(!listed(&mut ui, "epic"));
    assert!(listed(&mut ui, "label"));
    assert_eq!(ui.focused_id(), Some(search_id("label")));
    ui.pointer_click_id("issues-pill-label");
    assert!(!listed(&mut ui, "label"));
    open(&mut ui, "label");
    ui.pointer_click_corner("issues-filters");
    assert!(!listed(&mut ui, "label"));
}

#[gpui::test]
fn value_filters_a_row_label_click_is_not_an_outside_click(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    ui.type_text("bac");
    let wired = key_of(&mut ui, "Wire the intake form");
    let before = highlight_id(&mut ui, "label");
    ui.pointer_click_id(&format!("issue-{wired}-label-0"));
    assert!(listed(&mut ui, "label"));
    assert_eq!(ui.pill_search_value(), "bac");
    assert_eq!(ui.focused_id(), Some(search_id("label")));
    assert_eq!(highlight_id(&mut ui, "label"), before);
    assert_eq!(ticked(&mut ui, "label"), ["backend"]);
    assert_eq!(names(&mut ui, "label"), ["backend, 3 issues"]);
}

#[gpui::test]
fn value_filters_every_open_list_shows_the_key_hint_beside_the_footer(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    for (slug, _) in PILLS {
        open(&mut ui, slug);
        assert_eq!(
            ui.label(&format!("issues-pill-{slug}-hint")),
            copy::PILL_KEY_HINT
        );
        assert_eq!(
            ui.node(&format!("issues-pill-{slug}-hint")).role,
            Role::Label
        );
    }
}

#[gpui::test]
fn value_filters_epics_group_as_no_epic_open_and_done_and_only_epic_has_headings(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "epic");
    let ids: Vec<String> = value_nodes(&mut ui, "epic")
        .into_iter()
        .map(|node| node.id)
        .collect();
    assert_eq!(ui.label("issues-pill-epic-group-open"), copy::OPEN_EPICS);
    assert_eq!(ui.label("issues-pill-epic-group-done"), copy::DONE_EPICS);
    assert_eq!(ui.node("issues-pill-epic-group-open").role, Role::Heading);
    let retired = epic_value(&mut ui, "Retired rollout").id;
    let alpha = epic_value(&mut ui, "Alpha launch").id;
    let at: Vec<usize> = [
        ids[0].clone(),
        "issues-pill-epic-group-open".to_string(),
        alpha,
        "issues-pill-epic-group-done".to_string(),
        retired,
    ]
    .iter()
    .map(|id| position(&mut ui, id))
    .collect();
    assert!(at.windows(2).all(|pair| pair[0] < pair[1]), "{at:?}");
    assert_eq!(ids[0], "issues-pill-epic-value-none");
    ui.type_text("alpha");
    assert!(ui.has("issues-pill-epic-group-open"));
    assert!(!ui.has("issues-pill-epic-group-done"));
    erase(&mut ui, 5);
    ui.type_text("retired");
    assert!(!ui.has("issues-pill-epic-group-open"));
    assert!(ui.has("issues-pill-epic-group-done"));
    erase(&mut ui, 7);
    for (slug, _) in PILLS.iter().filter(|(slug, _)| *slug != "epic") {
        open(&mut ui, slug);
        assert_eq!(
            ui.by_role("issues-filters", Role::Heading).len(),
            0,
            "{slug}"
        );
    }
}

#[gpui::test]
fn value_filters_searching_ticking_stepping_and_closing_send_no_request(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    let before = counts(&ui);
    open(&mut ui, "epic");
    ui.type_text("alp");
    ui.press("down");
    ui.press("up");
    ui.press("enter");
    ui.press("enter");
    ui.tab_to("issues-pill-epic-search");
    ui.press("escape");
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    ui.click("issues-pill-label-clear");
    ui.pointer_click_corner("issues-filters");
    assert_eq!(counts(&ui), before);
}

#[gpui::test]
fn value_filters_the_manager_journey_on_case_from_search_to_a_closing_click(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "epic");
    assert!(ui.has("issues-pill-epic-group-open"));
    assert!(
        epic_value(&mut ui, "Alpha launch")
            .label
            .ends_with("2 issues")
    );
    ui.type_text("alpha");
    let match_id = value_nodes(&mut ui, "epic")[0].id.clone();
    assert_eq!(highlight_id(&mut ui, "epic"), Some(match_id.clone()));
    ui.press("enter");
    let rows = loaded(&mut ui);
    assert_eq!(rows.len(), 2);
    assert!(ui.node("issues-pill-epic").label.starts_with("Epic: "));
    assert!(ui.node("issues-pill-epic").label.contains("Alpha launch"));
    ui.press("escape");
    assert_eq!(ui.focused_id(), Some(pill("epic")));
    assert!(!listed(&mut ui, "epic"));
    open(&mut ui, "assignee");
    let people = names(&mut ui, "assignee");
    assert!(
        people
            .iter()
            .all(|name| name.ends_with("1 issue") || name.ends_with("0 issues")),
        "{people:?}"
    );
    let dana = value_nodes(&mut ui, "assignee")
        .into_iter()
        .find(|node| node.label.starts_with("Dana Lee"))
        .unwrap();
    ui.click(&dana.id);
    assert_eq!(loaded(&mut ui).len(), 1);
    assert!(listed(&mut ui, "assignee"));
    ui.pointer_click_corner("issues-filters");
    assert!(!listed(&mut ui, "assignee"));
}

#[gpui::test]
fn value_filters_the_open_list_has_unique_ids_roles_and_a_multiselectable_active_descendant(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    for slug in ["epic", "label"] {
        open(&mut ui, slug);
        ui.assert_unique_ids();
        assert_eq!(ui.node(&search_id(slug)).role, Role::TextInput);
        let list = ui.node(&list_id(slug));
        assert!(list.multiselectable);
        assert!(list.active_descendant.is_some());
        for node in value_nodes(&mut ui, slug) {
            assert!(node.toggled.is_some());
            let count = ui.node(&format!("{}-count", node.id));
            assert_eq!(count.role, Role::Label);
        }
        assert_eq!(
            ui.node(&format!("issues-pill-{slug}-hint")).role,
            Role::Label
        );
    }
}

#[gpui::test]
fn value_filters_a_list_with_no_values_shows_its_note_under_the_box_and_no_footer_or_hint(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    scenarios::with_open_issues(&fake, "CASE", 0);
    let mut ui = Ui::signed_in_with(cx, &fake);
    for slug in ["status", "priority", "label"] {
        open(&mut ui, slug);
        if slug == "label" {
            ui.click("issues-pill-label-mode-all");
        }
        assert!(ui.has(&search_id(slug)));
        assert_eq!(
            ui.node(&format!("issues-pill-{slug}-empty")).role,
            Role::Status
        );
        assert!(!ui.has(&list_id(slug)));
        for part in ["footer", "hint", "clear"] {
            assert!(
                !ui.has(&format!("issues-pill-{slug}-{part}")),
                "{slug} shows its {part} beside the no-values note"
            );
        }
        open(&mut ui, slug);
    }
}

fn crowded(cx: &mut TestAppContext) -> Ui<'_> {
    let fake = FakeJira::mockup_world();
    scenarios::with_open_issues(&fake, "CASE", 0);
    fake.with_world(|world| {
        let initial = world.initial_status("CASE");
        let epics: Vec<String> = (1..=12)
            .map(|at| {
                let status = if at % 2 == 0 { "Done" } else { initial };
                world.add_issue("CASE", "Epic", &format!("Epic {at:02}"), status, "Low")
            })
            .collect();
        for at in 1..=24 {
            let key = world.add_issue("CASE", "Task", &format!("Task {at:02}"), initial, "Low");
            if let Some(issue) = world.issue_mut(&key) {
                issue.labels = vec![format!("tag-{at:02}")];
                issue.parent = Some(epics[(at - 1) % epics.len()].clone());
            }
        }
    });
    Ui::signed_in_with(cx, &fake)
}

#[gpui::test]
fn value_filters_the_highlighted_value_scrolls_into_view_in_a_long_list_with_group_headers(
    cx: &mut TestAppContext,
) {
    let mut ui = crowded(cx);
    for slug in ["label", "epic"] {
        open(&mut ui, slug);
        let first = highlight_id(&mut ui, slug).unwrap();
        let list = ui.bounds(&list_id(slug));
        for _ in 0..16 {
            ui.press("down");
            let at = highlight_id(&mut ui, slug).unwrap();
            let row = ui.bounds(&at);
            assert!(
                row.top() >= list.top() - gpui::px(1.0)
                    && row.bottom() <= list.bottom() + gpui::px(1.0),
                "{slug}: {at} at {row:?} is outside the list at {list:?}"
            );
        }
        assert!(
            ui.bounds(&first).top() < list.top(),
            "{slug}: the list never scrolled"
        );
        open(&mut ui, slug);
    }
}
