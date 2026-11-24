#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use jira_api::fake::{Call, FakeJira, scenarios, status_400};
use support::{
    THEMES, Ui, choose, click_option, created_key, creates, open_list, picker, pill_id,
    stored_issue, theme, tick_value,
};

mod support;

const ALPHA: &str = "Alpha launch";
const RETIRED: &str = "Retired rollout";

fn world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenarios::with_value_mix(&fake, "CASE");
    fake
}

fn tick_epic(ui: &mut Ui<'_>, summary: &str) {
    ui.click(&pill_id("epic"));
    let id = ui
        .by_role("issues-filters", Role::CheckBox)
        .into_iter()
        .find(|node| node.id.starts_with("issues-pill-epic-value-") && node.label.contains(summary))
        .unwrap_or_else(|| panic!("no epic value named {summary}"))
        .id;
    ui.click(&id);
    ui.press("escape");
}

fn open_dialog(ui: &mut Ui<'_>, kind: &str) {
    ui.click("issues-new-issue");
    ui.await_has("create-submit");
    choose(ui, kind);
    ui.await_has("create-fields");
    ui.settle();
}

fn parent(ui: &mut Ui<'_>) -> String {
    let id = picker(ui, "Parent");
    ui.label(&id)
}

fn summary(ui: &mut Ui<'_>, text: &str) {
    ui.focus_node("create-summary");
    ui.type_text(text);
}

fn parent_key(stored: &serde_json::Value) -> Option<String> {
    stored["fields"]["parent"]["key"]
        .as_str()
        .map(str::to_owned)
}

fn no_epic() -> String {
    copy::field_value_label("Parent", copy::NO_EPIC)
}

#[gpui::test]
fn c_and_the_button_open_the_dialog_with_the_ticked_epic_in_both_themes(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &world());
    tick_epic(&mut ui, ALPHA);
    for mode in THEMES {
        theme(&mut ui, mode);
        ui.press("c");
        ui.await_has("create-submit");
        choose(&mut ui, "Task");
        ui.await_has("create-fields");
        ui.settle();
        let shown = parent(&mut ui);
        assert!(shown.starts_with("Parent: CASE-"), "{shown}");
        assert!(shown.ends_with(ALPHA), "{shown}");
        let id = picker(&mut ui, "Parent");
        assert_eq!(ui.node(&id).role, Role::ComboBox);
        ui.press("escape");
        assert!(!ui.has("create-dialog"));
        ui.click("issues-new-issue");
        ui.await_has("create-submit");
        choose(&mut ui, "Task");
        ui.await_has("create-fields");
        ui.settle();
        assert_eq!(parent(&mut ui), shown);
        ui.press("escape");
    }
}

#[gpui::test]
fn every_other_epic_state_leaves_parent_empty(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &world());
    open_dialog(&mut ui, "Task");
    assert_eq!(parent(&mut ui), no_epic());
    ui.press("escape");

    ui.click(&pill_id("epic"));
    tick_value(&mut ui, "epic", "No epic");
    ui.press("escape");
    open_dialog(&mut ui, "Task");
    assert_eq!(parent(&mut ui), no_epic());
    ui.press("escape");

    tick_epic(&mut ui, ALPHA);
    open_dialog(&mut ui, "Task");
    assert_eq!(parent(&mut ui), no_epic());
    ui.press("escape");

    tick_epic(&mut ui, RETIRED);
    open_dialog(&mut ui, "Task");
    assert_eq!(parent(&mut ui), no_epic());
}

#[gpui::test]
fn a_story_and_a_task_are_stored_under_the_epic_and_shown_under_its_chip(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    tick_epic(&mut ui, ALPHA);
    let epic = ui
        .rows()
        .into_iter()
        .next()
        .expect("the filtered list holds a row");
    for kind in ["Story", "Task"] {
        open_dialog(&mut ui, kind);
        summary(&mut ui, &format!("A new {kind}"));
        ui.press("ctrl-enter");
        assert!(!ui.has("create-dialog"));
        let key = created_key(&mut ui);
        let toast = ui.message().unwrap();
        assert_eq!(toast, copy::created_toast(&key));
        assert!(ui.rows().contains(&key), "{key} is not listed");
        assert_eq!(ui.label(&format!("issue-{key}-epic")), ALPHA);
        let stored = stored_issue(&fake, &key);
        let sibling = stored_issue(&fake, &epic);
        assert_eq!(parent_key(&stored), parent_key(&sibling));
        assert!(parent_key(&stored).is_some());
    }
    assert_eq!(creates(&ui), 2);
    assert!(ui.node(&pill_id("epic")).selected);
}

#[gpui::test]
fn a_done_epic_is_preselected_sent_and_still_clearable(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    tick_epic(&mut ui, RETIRED);
    open_dialog(&mut ui, "Story");
    assert!(parent(&mut ui).ends_with(RETIRED));
    summary(&mut ui, "Archive the fax queue");
    ui.press("ctrl-enter");
    let key = created_key(&mut ui);
    let stored = stored_issue(&fake, &key);
    assert_eq!(stored["fields"]["parent"]["fields"]["summary"], RETIRED);
    assert_eq!(
        stored["fields"]["parent"]["fields"]["status"]["statusCategory"]["key"],
        "done"
    );

    open_dialog(&mut ui, "Story");
    let id = open_list(&mut ui, "Parent");
    click_option(&mut ui, copy::NO_EPIC);
    assert_eq!(ui.label(&id), no_epic());
}

#[gpui::test]
fn a_type_filter_that_hides_the_task_gives_the_hidden_toast(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    tick_epic(&mut ui, ALPHA);
    let bug = ui.chip("Bug");
    ui.click(&bug);
    open_dialog(&mut ui, "Task");
    summary(&mut ui, "Hidden by the type filter");
    ui.press("ctrl-enter");
    let key = created_key(&mut ui);
    assert_eq!(ui.message().unwrap(), copy::created_hidden(&key));
    assert!(!ui.rows().contains(&key));
    assert!(ui.node(&bug).selected);
    assert!(ui.node(&pill_id("epic")).selected);
    assert!(parent_key(&stored_issue(&fake, &key)).is_some());
}

#[gpui::test]
fn a_cleared_or_changed_parent_gives_the_hidden_toast_and_the_chosen_parent(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    tick_epic(&mut ui, ALPHA);

    open_dialog(&mut ui, "Task");
    open_list(&mut ui, "Parent");
    click_option(&mut ui, copy::NO_EPIC);
    summary(&mut ui, "Without an epic");
    ui.press("ctrl-enter");
    let key = created_key(&mut ui);
    assert_eq!(ui.message().unwrap(), copy::created_hidden(&key));
    assert!(!ui.rows().contains(&key));
    assert_eq!(parent_key(&stored_issue(&fake, &key)), None);

    open_dialog(&mut ui, "Task");
    let id = open_list(&mut ui, "Parent");
    let other = ui
        .option_nodes()
        .into_iter()
        .map(|node| node.label)
        .find(|label| label != copy::NO_EPIC && !label.ends_with(ALPHA))
        .expect("another epic is offered");
    click_option(&mut ui, &other);
    assert_eq!(ui.label(&id), format!("Parent: {other}"));
    summary(&mut ui, "Under another epic");
    ui.press("ctrl-enter");
    let key = created_key(&mut ui);
    assert_eq!(ui.message().unwrap(), copy::created_hidden(&key));
    let chosen = other.split_whitespace().next().unwrap().to_owned();
    assert_eq!(parent_key(&stored_issue(&fake, &key)), Some(chosen));
}

#[gpui::test]
fn a_refused_create_keeps_the_preselected_epic_and_every_value(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    tick_epic(&mut ui, ALPHA);
    open_dialog(&mut ui, "Task");
    let before = parent(&mut ui);
    assert!(before.ends_with(ALPHA), "{before}");
    summary(&mut ui, "Refused once");
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[("summary", "Jira says no.")]),
    );

    ui.press("ctrl-enter");

    assert_eq!(creates(&ui), 1);
    assert!(ui.has("create-dialog"));
    assert_eq!(parent(&mut ui), before);
    assert_eq!(ui.create_summary_value(), "Refused once");
    assert!(!ui.message().unwrap_or_default().starts_with("Created"));

    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 2);
    assert!(!ui.has("create-dialog"));
}

#[gpui::test]
fn esc_and_cancel_send_nothing_and_the_next_open_starts_again(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &world());
    tick_epic(&mut ui, ALPHA);
    open_dialog(&mut ui, "Task");
    let before = parent(&mut ui);
    assert!(before.ends_with(ALPHA), "{before}");
    summary(&mut ui, "Typed then dropped");
    ui.press("escape");
    assert!(!ui.has("create-dialog"));
    assert_eq!(creates(&ui), 0);

    open_dialog(&mut ui, "Task");
    assert_eq!(parent(&mut ui), before);
    assert_eq!(ui.create_summary_value(), "");
    open_list(&mut ui, "Parent");
    click_option(&mut ui, copy::NO_EPIC);
    ui.click("create-cancel");
    assert!(!ui.has("create-dialog"));
    assert_eq!(creates(&ui), 0);

    open_dialog(&mut ui, "Task");
    assert_eq!(parent(&mut ui), before);
    assert!(ui.node(&pill_id("epic")).selected);
}

#[gpui::test]
fn removing_the_pill_or_clearing_the_filters_ends_the_preselect(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &world());
    tick_epic(&mut ui, ALPHA);
    ui.click(&format!("{}-remove", pill_id("epic")));
    open_dialog(&mut ui, "Task");
    assert_eq!(parent(&mut ui), no_epic());
    ui.press("escape");

    tick_epic(&mut ui, ALPHA);
    ui.click("issues-clear-filters");
    open_dialog(&mut ui, "Task");
    assert_eq!(parent(&mut ui), no_epic());
}

#[gpui::test]
fn opening_with_an_epic_adds_no_search_and_keeps_every_filter(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &world());
    tick_epic(&mut ui, ALPHA);
    let task = ui.chip("Task");
    ui.click(&task);
    let searches = ui.rig.requests_of(Call::Search).len();
    let epics = ui.rig.requests_of(Call::SearchEpics).len();
    let types = ui.rig.requests_of(Call::CreatableTypes).len();

    open_dialog(&mut ui, "Task");

    assert_eq!(ui.rig.requests_of(Call::Search).len(), searches);
    assert_eq!(ui.rig.requests_of(Call::SearchEpics).len(), epics);
    assert_eq!(ui.rig.requests_of(Call::CreatableTypes).len(), types + 1);
    ui.press("escape");
    assert!(ui.node(&task).selected);
    assert!(ui.node(&pill_id("epic")).selected);
}
