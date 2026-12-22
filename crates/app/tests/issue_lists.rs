#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::ListKind;
use j4m_core::test_support::jira_with_open_issues;
use jira_api::local_jira::{Call, FakeGroup, FakeJira};
use support::{Ui, failed_second_page, none};

mod support;

fn cut_off(cx: &mut TestAppContext) -> (FakeJira, Ui<'_>) {
    let fake = jira_with_open_issues("CASE", 1500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    ui.scroll_to_end();
    ui.await_has("issues-open-more");
    (fake, ui)
}

#[gpui::test]
fn a_cut_off_open_list_ends_in_a_line_and_a_load_more_button(cx: &mut TestAppContext) {
    let (_fake, mut ui) = cut_off(cx);

    let end = ui.node("issues-open-end");
    assert_eq!(end.role, Role::Label);
    assert_eq!(end.label, copy::cut_off_line(1000));
    let more = ui.node("issues-open-more");
    assert_eq!(more.role, Role::Button);
    assert_eq!(
        more.label,
        copy::load_more_in(ListPlace::Issues(ListKind::Open), 1000)
    );
    assert!(!more.disabled);
    assert!(!more.pending);
    none(ui.find("issues-done-end"));
    none(ui.find("issues-done-more"));
}

#[gpui::test]
fn load_more_names_itself_loading_marks_itself_busy_and_a_second_press_sends_nothing(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = cut_off(cx);
    let before = ui.rig.requests_of(Call::SearchOpen).len();
    let held = fake.hold(Call::SearchOpen);

    ui.click("issues-open-more");
    ui.scroll_to_end();

    let more = ui.node("issues-open-more");
    assert_eq!(more.label, copy::LOADING);
    assert!(more.pending);
    assert!(!more.disabled);
    ui.click("issues-open-more");
    assert_eq!(ui.rig.requests_of(Call::SearchOpen).len(), before + 1);
    held.release();
    ui.await_rows(1500);
    ui.scroll_to_end();
    none(ui.find("issues-open-more"));
    none(ui.find("issues-open-end"));
}

#[gpui::test]
fn a_group_heading_carries_its_count_as_a_label_note(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);

    let count = ui.node("issues-group-count-group-in-progress-in-progress");
    assert_eq!(count.role, Role::Label);
    assert_eq!(count.label, "2");
    assert_eq!(ui.label("issues-group-count-group-to-do-to-do"), "4");
}

#[gpui::test]
fn an_open_list_with_a_done_list_draws_each_end_after_its_own_groups(cx: &mut TestAppContext) {
    let fake = jira_with_open_issues("CASE", 1500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    let held = fake.hold_group_page(FakeGroup::Done, "CASE", 1);

    ui.click("issues-show-done");
    ui.scroll_to_end();

    assert!(ui.has("issues-open-more"));
    assert!(ui.has("issues-done-loading"));
    held.release();
    ui.settle();
    ui.scroll_to_end();
    assert!(!ui.has("issues-done-loading"));
}

#[gpui::test]
fn no_match_names_itself_and_clear_filters_restores_the_list_and_focuses_the_text_box(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.issues.retain(|issue| issue.issue_type != "Bug"));
    let mut ui = Ui::signed_in_with(cx, &fake);
    let all = ui.rows();

    ui.tick_type("Bug");

    let line = ui.node("issues-empty");
    assert_eq!(line.label, copy::NO_MATCH);
    assert_eq!(line.role, Role::Status);
    none(ui.rows());
    none(ui.find("issues-no-match-search"));
    assert!(ui.has("issues-lists"));
    ui.click("issues-clear-filters");
    ui.advance(j4m_core::PAUSE);
    ui.settle();

    assert_eq!(ui.rows(), all);
    assert_eq!(ui.label("issues-type"), copy::TYPE_BUTTON);
    assert_eq!(ui.focused_id().as_deref(), Some("issues-filter-text"));
}

#[gpui::test]
fn a_row_summary_is_a_label_note_and_a_label_on_a_row_is_a_plain_tag(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.issue_mut("CASE-2").unwrap().labels = vec!["alpha".into()]);
    let mut ui = Ui::signed_in_with(cx, &fake);

    let summary = ui.node("issue-CASE-2-summary");
    assert_eq!(summary.role, Role::Label);
    assert_ne!(summary.label, "");
    let tag = ui.node("issue-CASE-2-label-0");
    assert_eq!(tag.label, "alpha");
    assert_ne!(tag.role, Role::Button);
}

fn issue_keys(ui: &Ui<'_>) -> Vec<String> {
    let j4m_core::snapshot::IssuesState::Groups { groups, .. } = ui.issues_view().state else {
        return Vec::new();
    };
    groups
        .iter()
        .flat_map(|group| group.rows.iter().map(|row| row.key.clone()))
        .collect()
}

fn loaded_cut_off(cx: &mut TestAppContext) -> (FakeJira, Ui<'_>) {
    let fake = jira_with_open_issues("CASE", 1500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    (fake, ui)
}

#[gpui::test]
fn an_end_out_of_view_is_drawn_and_tab_reaches_it_and_scrolls_it_into_view(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = loaded_cut_off(cx);
    assert!(ui.has("issues-open-more"));
    let top = ui.top_item();
    ui.focus_node("issue-list");

    ui.tab_to("issues-open-more");

    assert!(ui.top_item() > top);
    let before = ui.rig.requests_of(Call::SearchOpen).len();
    let held = fake.hold(Call::SearchOpen);
    ui.activate("enter");
    assert_eq!(ui.rig.requests_of(Call::SearchOpen).len(), before + 1);
    held.release();
    ui.await_rows(1500);
}

#[gpui::test]
fn tab_reaches_try_again_on_a_failed_end_out_of_view(cx: &mut TestAppContext) {
    let (fake, mut ui) = failed_second_page(cx);
    assert_eq!(
        ui.label("issues-open-more"),
        copy::try_again_in(ListPlace::Issues(ListKind::Open), 100)
    );
    ui.focus_node("issue-list");

    ui.tab_to("issues-open-more");
    let before = ui.rig.requests_of(Call::SearchOpen).len();
    let held = fake.hold(Call::SearchOpen);
    ui.activate("enter");

    assert_eq!(ui.rig.requests_of(Call::SearchOpen).len(), before + 1);
    held.release();
    ui.await_rows(250);
}

#[gpui::test]
fn focus_stays_on_the_button_while_more_loads_and_a_second_enter_sends_nothing(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = loaded_cut_off(cx);
    ui.focus_node("issue-list");
    ui.tab_to("issues-open-more");
    let before = ui.rig.requests_of(Call::SearchOpen).len();
    let held = fake.hold(Call::SearchOpen);

    ui.activate("enter");
    ui.activate("enter");

    assert_eq!(ui.focused_id().as_deref(), Some("issues-open-more"));
    let more = ui.node("issues-open-more");
    assert_eq!(more.label, copy::LOADING);
    assert!(more.pending);
    assert_eq!(ui.rig.requests_of(Call::SearchOpen).len(), before + 1);
    held.release();
    ui.await_rows(1500);
}

#[gpui::test]
fn focus_lands_on_the_first_issue_the_press_added(cx: &mut TestAppContext) {
    let (_fake, mut ui) = loaded_cut_off(cx);
    let known = issue_keys(&ui);
    ui.focus_node("issue-list");
    ui.tab_to("issues-open-more");

    ui.activate("enter");
    ui.await_rows(1500);

    let focused = ui.focused_id().unwrap();
    let key = focused.strip_prefix("issue-").unwrap().to_owned();
    assert!(issue_keys(&ui).contains(&key));
    assert!(!known.contains(&key));
}

#[gpui::test]
fn pages_that_land_above_the_top_row_leave_that_row_where_it_was(cx: &mut TestAppContext) {
    let fake = jira_with_open_issues("CASE", 1500);
    fake.with_world(|world| {
        for at in 1001..=1500 {
            world.issue_mut(&format!("CASE-{at}")).unwrap().status = "In Progress".to_owned();
        }
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.await_rows(1000);
    ui.scroll_to_end();
    let held = fake.hold(Call::SearchOpen);
    ui.click("issues-open-more");
    ui.scroll_rows_by(gpui::px(-100.));
    let top = ui.top_entry().unwrap();

    held.release();
    ui.await_rows(1500);

    assert_eq!(ui.top_entry(), Some(top));
}
