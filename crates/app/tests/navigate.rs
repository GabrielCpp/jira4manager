#![allow(clippy::unwrap_used)]

use gpui::TestAppContext;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::{Field, Setup, Ui, none};

mod support;

fn searches(ui: &Ui<'_>) -> usize {
    ui.rig.requests_of(Call::Search).len()
}

fn clear_log(ui: &Ui<'_>) {
    ui.rig.jira.clear_requests();
}

fn assert_highlight_in_view(ui: &mut Ui<'_>) {
    let (list, row) = ui.list_probe().unwrap();
    assert!(
        row.top() >= list.top() - gpui::px(1.0) && row.bottom() <= list.bottom() + gpui::px(1.0),
        "{row:?} outside {list:?}"
    );
}

#[gpui::test]
fn the_first_key_highlights_the_first_visible_row_with_no_read(cx: &mut TestAppContext) {
    for key in ["j", "k", "down", "up"] {
        let mut ui = Ui::signed_in(cx);
        let first = ui.rows()[0].clone();
        none(ui.selected_rows());
        clear_log(&ui);
        ui.press(key);
        assert_eq!(ui.selected_rows(), [first], "key {key}");
        assert!(!ui.has("issue-pane"));
        assert_eq!(ui.read_count(), 0);
    }
}

#[gpui::test]
fn moves_cross_groups_and_clamp_at_both_ends(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let rows = ui.rows();
    ui.press("j");
    for expected in &rows[1..] {
        ui.press("j");
        assert_eq!(ui.selected_rows(), std::slice::from_ref(expected));
    }
    ui.press("j");
    ui.press("down");
    assert_eq!(ui.selected_rows(), [rows.last().unwrap().clone()]);
    for expected in rows[..rows.len() - 1].iter().rev() {
        ui.press("k");
        assert_eq!(ui.selected_rows(), std::slice::from_ref(expected));
    }
    ui.press("k");
    ui.press("up");
    assert_eq!(ui.selected_rows(), [rows[0].clone()]);
}

#[gpui::test]
fn a_collapsed_group_is_skipped_by_the_keys(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let groups = ui.groups();
    let hidden = ui.rows_in(&groups[0]);
    ui.click(&groups[0]);
    let rows = ui.rows();
    assert!(hidden.iter().all(|key| !rows.contains(key)));
    ui.press("j");
    assert_eq!(ui.selected_rows(), [rows[0].clone()]);
    for _ in 0..rows.len() {
        ui.press("j");
        let now = ui.selected_rows();
        assert!(!hidden.contains(&now[0]));
    }
}

#[gpui::test]
fn one_row_is_selected_and_the_next_key_moves_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let rows = ui.rows();
    ui.press("j");
    ui.press("j");
    assert_eq!(ui.selected_rows(), [rows[1].clone()]);
    ui.press("j");
    assert_eq!(ui.selected_rows(), [rows[2].clone()]);
}

#[gpui::test]
fn a_row_click_highlights_and_opens_and_a_chip_click_leaves_the_highlight_and_the_pane(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        let epic = world.add_issue("CASE", "Epic", "Case intake overhaul", "To Do", "Medium");
        let issue = world.issue_mut("CASE-5").unwrap();
        issue.labels = vec!["alpha".into()];
        issue.parent = Some(epic);
        world.issue_mut("CASE-3").unwrap().labels = vec!["alpha".into()];
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    clear_log(&ui);
    ui.open_issue("CASE-3");
    assert_eq!(ui.selected_rows(), ["CASE-3"]);
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-3"));
    assert_eq!(ui.read_count(), 1);
    for chip in ["issue-CASE-5-label-0", "issue-CASE-5-epic"] {
        assert!(ui.has(chip), "{chip}");
    }
    ui.pointer_click("issue-CASE-5-label-0");
    assert_eq!(ui.selected_rows(), ["CASE-3"]);
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-3"));
    assert_eq!(ui.read_count(), 1);
}

#[gpui::test]
fn collapsing_the_highlighted_rows_group_clears_the_highlight_and_another_group_keeps_it(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    let groups = ui.groups();
    ui.press("j");
    let other = groups
        .iter()
        .find(|group| !ui.rows_in(group).contains(&ui.selected_rows()[0]))
        .cloned()
        .unwrap();
    ui.click(&other);
    assert_eq!(ui.selected_rows().len(), 1);
    let first_group = groups
        .iter()
        .find(|group| ui.rows_in(group).contains(&ui.selected_rows()[0]))
        .cloned()
        .unwrap();
    ui.click(&first_group);
    none(ui.selected_rows());
}

#[gpui::test]
fn keys_do_nothing_on_an_empty_list_and_work_once_it_has_rows(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_no_open_issues_in(&fake, "CASE");
    let mut ui = Ui::signed_in_with(cx, &fake);
    none(ui.rows());
    clear_log(&ui);
    for key in ["j", "k", "up", "down", "enter"] {
        ui.press(key);
    }
    none(ui.selected_rows());
    assert!(!ui.has("issue-pane"));
    assert_eq!(ui.read_count(), 0);
    assert_eq!(searches(&ui), 0);
}

#[gpui::test]
fn enter_opens_the_highlighted_issue_and_leaves_the_list_as_it_was(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        let initial = world.initial_status("CASE");
        for at in 1..=40 {
            world.add_issue("CASE", "Task", &format!("Extra {at}"), initial, "Medium");
        }
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    let groups = ui.groups();
    ui.press("enter");
    assert!(!ui.has("issue-pane"));
    for _ in 0..4 {
        ui.press("j");
    }
    let collapsed = groups
        .iter()
        .find(|group| !ui.rows_in(group).contains(&ui.selected_rows()[0]))
        .cloned()
        .unwrap();
    ui.click(&collapsed);
    for _ in 0..30 {
        ui.press("j");
    }
    let key = ui.selected_rows()[0].clone();
    let rows = ui.rows();
    let in_view = ui.groups();
    let labels = ui.group_labels();
    assert!(ui.scroll_offset().y < gpui::px(-100.0));
    let top = ui.scroll_top();
    none(ui.rows_in(&collapsed));
    clear_log(&ui);
    ui.press("enter");
    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
    assert_eq!(ui.read_count(), 1);
    assert_eq!(ui.rows(), rows);
    assert_eq!(ui.groups(), in_view);
    assert_eq!(ui.group_labels(), labels);
    assert_eq!(ui.selected_rows(), std::slice::from_ref(&key));
    assert_eq!(ui.scroll_top(), top);
    ui.press("j");
    let next = ui.selected_rows()[0].clone();
    assert_ne!(next, key);
    assert_eq!(ui.pane_key().as_deref(), Some(next.as_str()));
    assert_eq!(ui.read_count(), 2);
}

#[gpui::test]
fn the_pane_follows_the_highlight_with_one_read_per_move(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let rows = ui.rows();
    clear_log(&ui);
    ui.press("j");
    ui.press("enter");
    ui.press("j");
    ui.press("j");
    assert_eq!(ui.pane_key().as_deref(), Some(rows[2].as_str()));
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
    assert_eq!(ui.selected_rows(), [rows[2].clone()]);
    ui.press("enter");
    assert_eq!(ui.pane_key().as_deref(), Some(rows[2].as_str()));
    let got = ui.read_keys();
    assert_eq!(got.len(), 4, "{got:?}");
    for (target, key) in got.iter().zip([&rows[0], &rows[1], &rows[2], &rows[2]]) {
        assert!(target.contains(key.as_str()), "{target} for {key}");
    }
    assert_eq!(searches(&ui), 0);
}

#[gpui::test]
fn a_held_read_keeps_the_list_responsive_and_a_stale_answer_changes_nothing(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::ReadIssue);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let rows = ui.rows();
    ui.press("j");
    ui.press("enter");
    ui.press("j");
    ui.press("j");
    ui.press("k");
    assert_eq!(ui.selected_rows(), [rows[1].clone()]);
    assert_eq!(ui.pane_key().as_deref(), Some(rows[1].as_str()));
    assert!(ui.has("pane-title-loading"));
    ui.click("pane-close");
    assert!(!ui.has("issue-pane"));
    held.release();
    ui.settle();
    assert!(!ui.has("issue-pane"));
    assert_eq!(ui.selected_rows(), [rows[1].clone()]);
}

#[gpui::test]
fn the_pane_shows_the_current_summary_and_the_row_keeps_its_text(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let row = ui.row_label("CASE-3");
    fake.with_world(|world| {
        world.issue_mut("CASE-3").unwrap().summary = "New summary".to_string();
    });
    ui.open_issue("CASE-3");
    assert_eq!(ui.label("pane-title"), "New summary");
    assert_eq!(ui.row_label("CASE-3"), row);
}

#[gpui::test]
fn a_pane_whose_issue_left_the_list_stays_and_the_next_key_follows_the_first_row(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    let groups = ui.groups();
    ui.open_issue("CASE-3");
    let group = groups
        .iter()
        .find(|group| ui.rows_in(group).contains(&"CASE-3".to_string()))
        .cloned()
        .unwrap();
    clear_log(&ui);
    ui.click(&group);
    none(ui.selected_rows());
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-3"));
    assert_eq!(ui.read_count(), 0);
    let first = ui.rows()[0].clone();
    ui.press("j");
    assert_eq!(ui.selected_rows(), std::slice::from_ref(&first));
    assert_eq!(ui.pane_key().as_deref(), Some(first.as_str()));
    assert_eq!(ui.read_count(), 1);
    ui.click(&group);
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
}

#[gpui::test]
fn enter_or_a_click_on_the_open_issue_sends_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    clear_log(&ui);
    ui.press("enter");
    ui.open_issue("CASE-3");
    assert_eq!(ui.read_count(), 0);
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-3"));
    ui.open_issue("CASE-4");
    assert_eq!(ui.read_count(), 1);
}

#[gpui::test]
fn a_pane_with_every_group_collapsed_ignores_the_keys_and_closes_on_escape(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    for group in ui.groups() {
        ui.click(&group);
    }
    none(ui.rows());
    clear_log(&ui);
    for key in ["j", "k", "up", "down", "enter"] {
        ui.press(key);
    }
    none(ui.selected_rows());
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-3"));
    assert_eq!(ui.read_count(), 0);
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
}

#[gpui::test]
fn a_project_switch_and_sign_out_clear_the_highlight_and_the_pane(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    let other = ui.projects().into_iter().find(|key| key != "CASE").unwrap();
    ui.click(&format!("project-{other}"));
    ui.click("project-CASE");
    assert!(!ui.has("issue-pane"));
    none(ui.selected_rows());
    let first = ui.rows()[0].clone();
    clear_log(&ui);
    ui.press("j");
    assert_eq!(ui.selected_rows(), [first]);
    assert_eq!(ui.read_count(), 0);
}

#[gpui::test]
fn the_list_scrolls_the_highlighted_row_into_view(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_open_issues(&fake, "CASE", 102);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1440., 800.);
    ui.press("j");
    for _ in 0..25 {
        ui.press("j");
        assert_highlight_in_view(&mut ui);
    }
    assert!(ui.scroll_offset().y < gpui::px(-100.0));
    for _ in 0..26 {
        ui.press("k");
    }
    assert_highlight_in_view(&mut ui);
}

#[gpui::test]
fn the_keys_are_suspended_while_the_status_picker_has_focus(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press("j");
    ui.press("enter");
    let key = ui.selected_rows()[0].clone();
    let option = ui.options().first().unwrap().id.clone();
    ui.tab_to(&option);
    clear_log(&ui);
    for key in ["j", "k", "down", "up"] {
        ui.press(key);
    }
    assert_eq!(ui.selected_rows(), std::slice::from_ref(&key));
    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
    assert_eq!(ui.read_count(), 0);
    ui.tab_to(&format!("issue-{key}"));
    ui.press("j");
    assert_ne!(ui.selected_rows(), [key]);
}

#[gpui::test]
fn enter_on_a_focused_pane_button_operates_it_and_the_keys_work_after(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.press("j");
    ui.press("enter");
    let key = ui.selected_rows()[0].clone();
    ui.tab_to("pane-close");
    ui.activate("enter");
    assert!(!ui.has("issue-pane"));
    assert_eq!(ui.selected_rows(), std::slice::from_ref(&key));
    ui.press("j");
    assert_ne!(ui.selected_rows(), std::slice::from_ref(&key));
    ui.press("enter");
    assert!(ui.has("issue-pane"));
    ui.tab_to("pane-open-in-browser");
    ui.activate("space");
    assert!(ui.has("issue-pane"));
    ui.press("j");
    assert!(ui.has("issue-pane"));
}

#[gpui::test]
fn the_keys_work_right_after_signing_in_from_the_token_field(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);
    ui.fill_valid();
    ui.focus(Field::Token);
    ui.press("enter");
    ui.await_has("issue-list");
    ui.await_rows(7);
    let rows = ui.rows();
    ui.press("j");
    assert_eq!(ui.selected_rows(), [rows[0].clone()]);
    ui.press("enter");
    assert_eq!(ui.pane_key().as_deref(), Some(rows[0].as_str()));
}

#[gpui::test]
fn a_long_summary_stays_on_the_rows_one_line(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| {
        let issue = world.issue_mut("CASE-3").unwrap();
        issue.summary = "Archive every closed case of the intake queue ".repeat(6);
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    let short = ui.bounds("issue-CASE-4").size.height;
    for open in [false, true] {
        if open {
            ui.open_issue("CASE-3");
        }
        let row = ui.bounds("issue-CASE-3");
        let age = ui.bounds("issue-CASE-3-age");
        assert_eq!(row.size.height, short);
        assert!(age.right() <= row.right(), "{age:?} past {row:?}");
    }
    ui.resize(1100., 720.);
    let avatar = ui.bounds("issue-CASE-3-assignee");
    assert_eq!(avatar.size.width, avatar.size.height, "{avatar:?}");
}

#[gpui::test]
fn the_highlighted_row_stays_in_view_when_the_pane_opens(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::with_open_issues(&fake, "CASE", 40);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1280., 800.);
    for _ in 0..30 {
        ui.press("j");
    }
    ui.press("enter");
    assert_highlight_in_view(&mut ui);
}
