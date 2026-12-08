#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext, px};
use j4m_app::strings;
use j4m_app::views::SUMMARY_MIN_WIDTH;
use j4m_core::copy;
use j4m_core::test_support::move_to_review;
use jira_api::fake::scenarios::{self, RemovalProject, parent_of};
use jira_api::fake::{Call, FakeJira};
use support::epics::{
    assert_role, await_gone, child_keys, counted, focus_is, open_epic, progress, row, row_mark,
};
use support::{Ui, assert_named, assert_toast_clears_at_four_seconds, none, some, tick_epic};

mod support;

const HEADING: &str = "epic-children-heading";

fn removal_world() -> (FakeJira, RemovalProject) {
    let fake = FakeJira::mockup_world();
    let records = scenarios::removal_records(&fake);
    (fake, records.case)
}

fn open_pair(cx: &mut TestAppContext) -> (FakeJira, RemovalProject, Ui<'_>) {
    let (fake, records) = removal_world();
    let ui = open_epic(cx, &fake, &records.pair);
    (fake, records, ui)
}

fn open_full(cx: &mut TestAppContext) -> (FakeJira, RemovalProject, Ui<'_>) {
    let (fake, records) = removal_world();
    let mut ui = open_epic(cx, &fake, &records.full);
    ui.resize(1720., 800.);
    (fake, records, ui)
}

fn child(key: &str) -> String {
    format!("epic-child-{key}")
}

fn action(key: &str) -> String {
    format!("{}-remove", child(key))
}

fn drawn(ui: &mut Ui<'_>, key: &str) -> bool {
    ui.shown(&format!("{}-drawn", action(key)))
}

fn dimmed(ui: &mut Ui<'_>, epic: &str) -> bool {
    ui.shown(&format!("{}-dimmed", row(epic)))
}

fn actions(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .map(|node| node.id)
        .filter(|id| id.starts_with("epic-child-") && id.ends_with("-remove"))
        .collect()
}

fn removed_toast(key: &str, epic: &str) -> String {
    format!("{key} removed from {epic}")
}

fn refused_toast(key: &str, epic: &str, reason: &str) -> String {
    format!("Couldn't remove {key} from {epic}: {reason} Your change was undone.")
}

fn remove_by_key(ui: &mut Ui<'_>, key: &str, keystroke: &'static str) {
    ui.tab_to(&action(key));
    ui.activate(keystroke);
}

#[gpui::test]
fn each_listed_child_offers_a_labelled_action_and_a_loading_or_failed_section_none(
    cx: &mut TestAppContext,
) {
    let (fake, records) = removal_world();
    let held = fake.hold(Call::SearchChildren);
    fake.refuse_next(Call::SearchChildren, 500);
    let mut ui = open_epic(cx, &fake, &records.full);

    some(ui.find("epic-children-loading"));
    none(actions(&mut ui));
    held.release();
    ui.await_has("epic-children-retry");
    none(actions(&mut ui));
    ui.click("epic-children-retry");
    await_gone(&mut ui, "epic-children-loading");

    let mut keys = records.full_children.to_vec();
    keys.sort();
    let mut offered = actions(&mut ui);
    offered.sort();
    assert_eq!(
        offered,
        keys.iter().map(|key| action(key)).collect::<Vec<_>>()
    );
    for key in &keys {
        let label = copy::remove_child_label(key, &records.full);
        assert_role(&mut ui, &action(key), Role::Button, &label);
        assert_eq!(ui.node(&action(key)).description, Some(label));
    }
    assert_named(&mut ui);
}

#[gpui::test]
fn the_action_draws_on_hover_and_focus_and_always_when_narrow(cx: &mut TestAppContext) {
    let (_, records, mut ui) = open_full(cx);
    let [first, second, ..] = records.full_children.clone();
    ui.leave();
    assert!(!drawn(&mut ui, &first) && !drawn(&mut ui, &second));

    ui.hover(Box::leak(
        format!("{}-line", child(&first)).into_boxed_str(),
    ));
    assert!(drawn(&mut ui, &first) && !drawn(&mut ui, &second));
    ui.leave();
    assert!(!drawn(&mut ui, &first));

    ui.tab_to(&child(&first));
    assert!(drawn(&mut ui, &first) && !drawn(&mut ui, &second));
    ui.press("tab");
    focus_is(&mut ui, &action(&first));
    assert!(drawn(&mut ui, &first));
    ui.press("tab");
    assert!(!drawn(&mut ui, &first));

    for width in [999., 700.] {
        ui.resize(width, 800.);
        for key in &records.full_children {
            assert!(drawn(&mut ui, key), "{width} {key}");
        }
    }
    ui.resize(1000., 800.);
    ui.leave();
    ui.click("project-CASE-epics");
    assert!(!drawn(&mut ui, &second));
}

#[gpui::test]
fn a_click_on_the_action_removes_the_child_and_keeps_the_pane_on_the_epic(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_full(cx);
    let key = records.full_children[1].clone();
    let sent = fake.hold(Call::EditIssue);
    fake.clear_requests();
    ui.hover(Box::leak(format!("{}-line", child(&key)).into_boxed_str()));

    ui.pointer_click_id(&action(&key));

    assert!(!child_keys(&mut ui).contains(&key));
    assert_eq!(ui.rig.requests_of(Call::EditIssue).len(), 1);
    assert_eq!(ui.rig.requests_of(Call::ReadIssue), []);
    assert!(ui.node("epic-pane").label.ends_with(&records.full));
    assert_eq!(ui.message(), None);
    assert_eq!(progress(&mut ui, "epic-children"), counted(1, 0, 4));
    assert_eq!(progress(&mut ui, &row(&records.full)), counted(1, 0, 4));
    let focused = ui.focused_id().unwrap_or_default();
    assert!(!focused.starts_with("epic-child-"), "{focused}");
    assert_ne!(focused, HEADING);
    sent.release();
    ui.settle();
    assert_eq!(ui.message(), Some(removed_toast(&key, &records.full)));
    assert_eq!(parent_of(&fake, &key), None);
}

#[gpui::test]
fn enter_and_space_remove_with_no_question_and_move_focus_to_the_next_place(
    cx: &mut TestAppContext,
) {
    let (fake, records, mut ui) = open_pair(cx);
    let [first, second] = records.pair_children.clone();

    remove_by_key(&mut ui, &first, "enter");

    assert_eq!(child_keys(&mut ui), std::slice::from_ref(&second));
    none(ui.find("create-dialog"));
    focus_is(&mut ui, &action(&second));
    assert!(drawn(&mut ui, &second));

    ui.activate("space");

    assert_eq!(ui.label("epic-children-empty"), copy::NO_CHILDREN);
    focus_is(&mut ui, HEADING);
    assert_role(&mut ui, HEADING, Role::Heading, copy::CHILD_ISSUES);
    assert_eq!(ui.rig.requests_of(Call::EditIssue).len(), 2);
    assert_eq!(parent_of(&fake, &first), None);
    assert_eq!(parent_of(&fake, &second), None);
    ui.press("tab");
    ui.press("shift-tab");
    assert_ne!(ui.focused_id().as_deref(), Some(HEADING));
}

#[gpui::test]
fn removing_the_last_row_by_key_focuses_the_row_before_it(cx: &mut TestAppContext) {
    let (_, records, mut ui) = open_pair(cx);
    let [first, second] = records.pair_children.clone();

    remove_by_key(&mut ui, &second, "enter");

    focus_is(&mut ui, &action(&first));
}

#[gpui::test]
fn a_returned_row_takes_focus_only_from_where_the_removal_put_it(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_pair(cx);
    let [first, second] = records.pair_children.clone();
    for moved_on in [false, true] {
        let sent = fake.hold_on(Call::EditIssue, &first);
        fake.refuse_next_on(Call::EditIssue, &first, 500);
        remove_by_key(&mut ui, &first, "enter");
        focus_is(&mut ui, &action(&second));
        if moved_on {
            ui.press("shift-tab");
        }
        let held = ui.focused_id();

        sent.release();
        ui.settle();

        some(ui.find(&action(&first)));
        let expected = if moved_on { held } else { Some(action(&first)) };
        assert_eq!(ui.focused_id(), expected, "{moved_on}");
    }
}

#[gpui::test]
fn a_returned_only_child_takes_focus_back_from_the_heading(cx: &mut TestAppContext) {
    let (fake, records) = removal_world();
    let only = records.single_child.clone();
    let mut ui = open_epic(cx, &fake, &records.single);
    let before = progress(&mut ui, "epic-children");
    let sent = fake.hold(Call::EditIssue);
    fake.refuse_next_on(Call::EditIssue, &only, 500);

    remove_by_key(&mut ui, &only, "enter");

    focus_is(&mut ui, HEADING);
    assert_eq!(ui.label("epic-children-empty"), copy::NO_CHILDREN);
    assert_eq!(
        ui.label(&format!("{}-progress", row(&records.single))),
        copy::NO_ISSUES
    );
    none(ui.find("epic-children-progress"));
    some(ui.find("epic-add-existing"));
    some(ui.find("epic-new-child"));
    sent.release();
    ui.settle();

    focus_is(&mut ui, &action(&only));
    assert_eq!(progress(&mut ui, "epic-children"), before);
    assert_eq!(progress(&mut ui, &row(&records.single)), before);
    some(ui.find("epic-add-existing"));
    some(ui.find("epic-new-child"));
}

#[gpui::test]
fn the_mark_shows_on_the_epic_row_and_the_issues_row_and_on_no_child_row(cx: &mut TestAppContext) {
    let (fake, records) = removal_world();
    let [gone, stays] = records.pair_children.clone();
    move_to_review(&fake, &records.pair_children);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.advance(std::time::Duration::from_secs(5));
    assert!(
        ui.label(&format!("issue-{gone}-epic"))
            .contains(&records.pair)
    );
    ui.show_epics("CASE");
    ui.click(&row(&records.pair));
    let sent = fake.hold(Call::EditIssue);

    ui.click(&action(&gone));

    assert_role(
        &mut ui,
        &row_mark(&records.pair),
        Role::Status,
        strings::SAVING,
    );
    none(ui.find(&format!("{}-saving", child(&stays))));
    assert!(dimmed(&mut ui, &records.pair));
    assert!(!dimmed(&mut ui, &records.single));
    let reload = fake.hold(Call::Search);
    ui.click("project-CASE-issues");
    assert_role(
        &mut ui,
        &format!("issue-{gone}-saving"),
        Role::Status,
        strings::SAVING,
    );
    none(ui.find(&format!("issue-{gone}-epic")));
    some(ui.find(&format!("issue-{stays}-epic")));
    sent.release();
    ui.settle();
    none(ui.find(&format!("issue-{gone}-saving")));
    none(ui.find(&format!("issue-{gone}-epic")));
    reload.release();
    ui.settle();

    none(ui.find(&format!("issue-{gone}-epic")));
    tick_epic(&mut ui, "Review queue");
    some(ui.find(&format!("issue-{stays}")));
    none(ui.find(&format!("issue-{gone}")));
    ui.show_epics("CASE");
    none(ui.find(&row_mark(&records.pair)));
    assert!(!dimmed(&mut ui, &records.pair));
}

#[gpui::test]
fn the_removal_survives_a_relaunch(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_pair(cx);
    let [gone, stays] = records.pair_children.clone();

    ui.click(&action(&gone));

    assert_eq!(ui.message(), Some(removed_toast(&gone, &records.pair)));
    assert_eq!(progress(&mut ui, "epic-children"), counted(0, 0, 1));
    ui.click("project-CASE-issues");
    some(ui.find(&format!("issue-{gone}")));
    none(ui.find(&format!("issue-{gone}-epic")));

    let mut ui = ui.relaunch().open(cx);
    some(ui.find(&format!("issue-{gone}")));
    none(ui.find(&format!("issue-{gone}-epic")));
    ui.show_epics("CASE");
    ui.click(&row(&records.pair));

    assert_eq!(child_keys(&mut ui), std::slice::from_ref(&stays));
    assert_eq!(progress(&mut ui, &row(&records.pair)), counted(0, 0, 1));
    assert_eq!(parent_of(&fake, &gone), None);
}

#[gpui::test]
fn a_refusal_brings_the_row_back_with_jiras_words_and_the_next_removal_goes_through(
    cx: &mut TestAppContext,
) {
    let (fake, records, mut ui) = open_full(cx);
    let [to_do, _, shipped, ..] = records.full_children.clone();
    let before = (child_keys(&mut ui), progress(&mut ui, "epic-children"));
    scenarios::forget_issue(&fake, &shipped);

    ui.click(&action(&shipped));

    assert_eq!(
        ui.message(),
        Some(refused_toast(
            &shipped,
            &records.full,
            "Issue does not exist or you do not have permission to see it."
        ))
    );
    assert_eq!(
        (child_keys(&mut ui), progress(&mut ui, "epic-children")),
        before
    );
    assert_role(&mut ui, "message-dismiss", Role::Button, strings::DISMISS);
    assert_toast_clears_at_four_seconds(&mut ui, "epic-pane");

    fake.refuse_next_on(Call::EditIssue, &to_do, 500);
    ui.click(&action(&to_do));
    some(ui.find(&action(&to_do)));
    ui.tab_to("message-dismiss");
    ui.activate("enter");
    assert_eq!(ui.message(), None);

    ui.click(&action(&to_do));

    assert_eq!(parent_of(&fake, &to_do), None);
    assert_eq!(ui.message(), Some(removed_toast(&to_do, &records.full)));
    assert_eq!(ui.rig.requests_of(Call::EditIssue).len(), 3);
}

#[gpui::test]
fn a_long_summary_ends_before_the_action_in_a_narrow_window(cx: &mut TestAppContext) {
    let (fake, records) = removal_world();
    let key = records.full_children[0].clone();
    fake.with_world(|world| {
        world.issue_mut(&key).unwrap().summary = "A very long summary ".repeat(10);
    });
    let mut ui = open_epic(cx, &fake, &records.full);
    for width in [860., 700.] {
        ui.resize(width, 800.);
        ui.leave();

        assert!(drawn(&mut ui, &key), "{width}");
        let button = ui.bounds(&action(&key));
        let summary = ui.bounds(&format!("{}-summary", child(&key)));
        let pane = ui.bounds("epic-pane-main");
        assert!(summary.size.width >= px(SUMMARY_MIN_WIDTH), "{width}");
        assert!(summary.right() <= button.left(), "{width}");
        assert!(button.right() <= pane.right(), "{width}");
        assert!(button.right() <= px(width), "{width}");
        assert_eq!(button.size.width, button.size.height, "{width}");
        assert!(button.size.width >= px(24.), "{width}");
    }
}

#[gpui::test]
fn the_window_takes_input_while_a_removal_waits_for_jira(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_pair(cx);
    let [gone, _] = records.pair_children.clone();
    let edit = fake.hold(Call::EditIssue);
    let read = fake.hold(Call::ReadContent);
    ui.click(&action(&gone));

    for (held, release) in [(Call::EditIssue, edit), (Call::ReadContent, read)] {
        let before = ui.focused_id();
        ui.press("tab");
        assert_ne!(ui.focused_id(), before, "{held:?}");
        ui.click(&row(&records.single));
        assert!(ui.node("epic-pane").label.ends_with(&records.single));
        ui.click(&row(&records.pair));
        assert_eq!(ui.message(), None, "{held:?}");
        release.release();
        ui.settle();
    }

    assert_eq!(ui.message(), Some(removed_toast(&gone, &records.pair)));
}
