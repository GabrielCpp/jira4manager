#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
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
        .find(|node| node.id.starts_with(&prefix) && node.label == text)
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
        .map(|node| (node.label, node.selected))
        .collect()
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
    assert_eq!(ui.focused_id().as_deref(), Some("issues-pill-epic"));
    open(&mut ui, "label");
    assert!(!listed(&mut ui, "epic"));
    assert!(listed(&mut ui, "label"));
    assert_eq!(ui.node(&pill("epic")).expanded, Some(false));
    assert_eq!(ui.node(&pill("label")).expanded, Some(true));
}

#[gpui::test]
fn value_filters_the_footer_counts_every_tick_and_clear_keeps_the_list_open_on_the_first_value(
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
    assert_eq!(
        ui.focused_id().as_deref(),
        Some("issues-pill-label-value-none")
    );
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
fn value_filters_clear_under_has_all_of_focuses_the_value_the_restored_list_leads_with(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    ui.click("issues-pill-label-mode-all");
    assert!(!ui.has("issues-pill-label-value-none"));
    ui.click("issues-pill-label-clear");
    assert!(ui.has("issues-pill-label-value-none"));
    assert_eq!(
        ui.focused_id().as_deref(),
        Some("issues-pill-label-value-none")
    );
}

#[gpui::test]
fn value_filters_a_tick_narrows_at_once_and_an_untick_restores(cx: &mut TestAppContext) {
    let mut ui = mixed(cx);
    let all = summaries(&mut ui);
    open(&mut ui, "priority");
    tick(&mut ui, "priority", "High");
    let narrowed = summaries(&mut ui);
    assert!(narrowed.len() < all.len());
    let draft = key_of(&mut ui, "Draft the welcome mail");
    let offsite = key_of(&mut ui, "Plan the offsite");
    assert!(narrowed.contains(&draft) && narrowed.contains(&offsite));
    assert!(listed(&mut ui, "priority"));
    tick(&mut ui, "priority", "High");
    assert_eq!(summaries(&mut ui), all);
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
fn value_filters_tab_walks_pill_remove_mode_values_clear_then_the_next_pill_and_back(
    cx: &mut TestAppContext,
) {
    let mut ui = mixed(cx);
    open(&mut ui, "label");
    tick(&mut ui, "label", "backend");
    let mut expected = vec![
        "issues-pill-label".to_string(),
        "issues-pill-label-remove".to_string(),
        "issues-pill-label-mode-any".to_string(),
        "issues-pill-label-mode-all".to_string(),
    ];
    let listed_values: Vec<String> = ui
        .within("issues-filters")
        .into_iter()
        .filter(|node| node.id.starts_with("issues-pill-label-value-"))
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
    let mut ids: Vec<String> = ui.nodes().into_iter().map(|node| node.id).collect();
    let total = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), total);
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
