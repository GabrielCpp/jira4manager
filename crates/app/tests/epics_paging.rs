#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_app::views::child_row::HEADING_ID;
use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::ListKind;
use jira_api::local_jira::{Call, FakeGroup};
use support::epics::{
    CHILDREN, DONE, OPEN, await_children_shown, await_epics_shown, child_keys, children_end,
    children_held, children_shown, end_text, epics_end, first_added, focus_end, focus_is,
    intake_key, intake_world, label, large_world, more_button, row,
};
use support::{Ui, none, some};

mod support;

fn epics_of_large<'c>(
    cx: &'c mut TestAppContext,
    fake: &jira_api::local_jira::FakeJira,
    shown: usize,
) -> Ui<'c> {
    let mut ui = Ui::signed_in_to_epics(cx, fake);
    await_epics_shown(&mut ui, shown);
    ui
}

#[gpui::test]
fn two_lists_over_a_thousand_each_show_both_ends_and_a_count_of_two_thousand_plus(
    cx: &mut TestAppContext,
) {
    let fake = large_world(2300, 2100);
    let mut ui = epics_of_large(cx, &fake, 1000);

    ui.click("epics-show-done");
    await_epics_shown(&mut ui, 2000);

    assert_eq!(epics_end(&mut ui, OPEN), Some(end_text(OPEN, 1000, true)));
    assert_eq!(epics_end(&mut ui, DONE), Some(end_text(DONE, 1000, true)));
    assert_eq!(ui.label("epics-count"), "2,000+ epics");
    assert_eq!(ui.label("epics-show-done"), copy::SHOW_DONE_EPICS);
    assert_eq!(more_button(&mut ui, OPEN).role, Role::Button);
    assert_eq!(
        more_button(&mut ui, OPEN).label,
        copy::load_more_in(ListPlace::Epics(ListKind::Open), 1000)
    );
}

#[gpui::test]
fn two_cut_off_epic_lists_give_their_end_buttons_different_names(cx: &mut TestAppContext) {
    let fake = large_world(1300, 1300);
    let mut ui = epics_of_large(cx, &fake, 1000);
    ui.click("epics-show-done");
    await_epics_shown(&mut ui, 2000);

    let open = more_button(&mut ui, OPEN).label;
    let done = more_button(&mut ui, DONE).label;

    assert_ne!(open, done);
}

#[gpui::test]
fn pressing_the_open_end_reads_loading_keeps_focus_then_grows_the_open_list_alone(
    cx: &mut TestAppContext,
) {
    let fake = large_world(2300, 2100);
    let mut ui = epics_of_large(cx, &fake, 1000);
    ui.click("epics-show-done");
    await_epics_shown(&mut ui, 2000);
    let held = fake.hold_group_page(FakeGroup::OpenEpics, "CASE", 11);
    focus_end(&mut ui, OPEN);

    ui.activate("enter");

    let busy = more_button(&mut ui, OPEN);
    assert_eq!(busy.label, copy::LOADING);
    assert!(busy.pending);
    assert_eq!(
        epics_end(&mut ui, OPEN).unwrap().0,
        copy::cut_off_line(1000)
    );
    assert_eq!(epics_end(&mut ui, DONE), Some(end_text(DONE, 1000, true)));
    focus_is(&mut ui, "epics-open-more");
    held.release();
    await_epics_shown(&mut ui, 3000);

    assert_eq!(epics_end(&mut ui, OPEN), Some(end_text(OPEN, 2000, true)));
    assert_eq!(epics_end(&mut ui, DONE), Some(end_text(DONE, 1000, true)));
    assert_eq!(ui.label("epics-count"), "3,000+ epics");
}

#[gpui::test]
fn the_last_page_removes_the_end_and_moves_focus_to_the_first_added_row(cx: &mut TestAppContext) {
    let fake = large_world(1300, 0);
    let mut ui = epics_of_large(cx, &fake, 1000);
    focus_end(&mut ui, OPEN);

    ui.activate("enter");
    await_epics_shown(&mut ui, 1300);
    ui.settle();

    none(ui.find("epics-open-more"));
    none(ui.find("epics-open-end"));
    assert_eq!(ui.label("epics-count"), "1,300 epics");
    let added = first_added(&ui).unwrap();
    focus_is(&mut ui, &row(&added));
}

#[gpui::test]
fn try_again_on_a_failed_first_page_loads_the_list_and_focuses_the_list(cx: &mut TestAppContext) {
    let fake = large_world(1300, 0);
    fake.refuse_next(Call::SearchEpicRows, 500);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    assert_eq!(epics_end(&mut ui, OPEN), Some(end_text(OPEN, 0, false)));
    assert_eq!(ui.label("epics-count"), copy::NO_COUNT);
    ui.focus_node("epic-list");
    ui.tab_to("epics-open-more");

    ui.activate("enter");
    await_epics_shown(&mut ui, 1000);

    assert_eq!(epics_end(&mut ui, OPEN), Some(end_text(OPEN, 1000, true)));
    assert_eq!(ui.label("epics-count"), "1,000+ epics");
    focus_is(&mut ui, "epic-list");
}

#[gpui::test]
fn show_done_off_hides_the_done_list_and_on_shows_it_again_with_no_new_search(
    cx: &mut TestAppContext,
) {
    let fake = large_world(1300, 1300);
    let mut ui = epics_of_large(cx, &fake, 1000);
    ui.click("epics-show-done");
    await_epics_shown(&mut ui, 2000);
    let sent = ui.rig.requests_of(Call::SearchDoneEpics).len();

    ui.click("epics-show-done");

    assert_eq!(epics_end(&mut ui, DONE), None);
    assert_eq!(ui.label("epics-count"), "1,000+ epics");
    assert_eq!(ui.label("epics-show-done"), copy::SHOW_DONE_EPICS);
    ui.click("epics-show-done");
    await_epics_shown(&mut ui, 2000);
    assert_eq!(epics_end(&mut ui, DONE), Some(end_text(DONE, 1000, true)));
    assert_eq!(ui.rig.requests_of(Call::SearchDoneEpics).len(), sent);
}

#[gpui::test]
fn a_large_epic_reads_a_plus_in_its_pane_and_row_until_the_last_page_makes_both_exact(
    cx: &mut TestAppContext,
) {
    let fake = intake_world(1300, 412, 538);
    let key = intake_key(&fake);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let words = format!("{}-progress-text", row(&key));
    ui.await_has(&words);
    assert_eq!(ui.label(&words), "412 of 1,000+");
    ui.click(&row(&key));
    ui.await_has("epic-children-end");
    assert_eq!(label(&mut ui), "412 of 1,000+ done");
    assert_eq!(children_end(&mut ui), Some(end_text(CHILDREN, 1000, true)));
    focus_end(&mut ui, CHILDREN);

    ui.activate("enter");
    await_children_shown(&mut ui, 1300);

    assert_eq!(label(&mut ui), "538 of 1,300 done");
    assert_eq!(ui.label(&words), "538 of 1,300");
    assert_eq!(
        ui.label(&format!("{}-progress", row(&key))),
        "538 of 1,300 children done"
    );
    none(ui.find("epic-children-more"));
    none(ui.find("epic-children-end"));
}

#[gpui::test]
fn the_children_first_load_reads_loading_with_a_loading_label_and_an_empty_track(
    cx: &mut TestAppContext,
) {
    let fake = intake_world(1300, 412, 538);
    let key = intake_key(&fake);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let held = fake.hold_group_page(FakeGroup::Children, "CASE", 1);

    ui.click(&row(&key));

    assert_eq!(ui.label("epic-children-loading"), strings::LOADING_CHILDREN);
    assert_eq!(label(&mut ui), copy::PROGRESS_LOADING);
    assert_eq!(ui.label("epic-children-progress"), copy::PROGRESS_LOADING);
    assert!(ui.shown("epic-children-progress-track"));
    none(ui.find("epic-children-end"));
    held.release();
    ui.await_has("epic-children-end");
    none(ui.find("epic-children-loading"));
    assert_eq!(children_shown(&ui), 1000);
}

#[gpui::test]
fn a_later_failed_children_page_keeps_the_rows_and_the_plus_and_try_again_loads_the_rest(
    cx: &mut TestAppContext,
) {
    let fake = intake_world(1300, 412, 538);
    let key = intake_key(&fake);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.click(&row(&key));
    ui.await_has("epic-children-end");
    fake.refuse_next(Call::SearchChildren, 500);
    focus_end(&mut ui, CHILDREN);

    ui.activate("enter");

    assert_eq!(children_end(&mut ui), Some(end_text(CHILDREN, 1000, false)));
    assert_eq!(ui.node("epic-children-end").role, Role::Alert);
    assert_eq!(label(&mut ui), "412 of 1,000+ done");
    assert_eq!(children_shown(&ui), 1000);

    ui.activate("enter");
    await_children_shown(&mut ui, 1300);

    assert_eq!(label(&mut ui), "538 of 1,300 done");
    none(ui.find("epic-children-end"));
}

#[gpui::test]
fn a_failed_first_children_page_of_a_large_epic_reads_progress_unavailable_and_try_again_loads_it(
    cx: &mut TestAppContext,
) {
    let fake = intake_world(1300, 412, 538);
    let key = intake_key(&fake);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    fake.refuse_next(Call::SearchChildren, 500);

    ui.click(&row(&key));

    assert_eq!(label(&mut ui), copy::PROGRESS_UNAVAILABLE);
    assert!(ui.shown("epic-children-progress-track"));
    assert_eq!(children_end(&mut ui), Some(end_text(CHILDREN, 0, false)));
    focus_end(&mut ui, CHILDREN);
    ui.activate("enter");
    await_children_shown(&mut ui, 1000);
    assert_eq!(label(&mut ui), "412 of 1,000+ done");
    focus_is(&mut ui, HEADING_ID);
    some(ui.find("epic-children-more"));
}

#[gpui::test]
fn a_pane_with_a_thousand_children_draws_the_rows_near_its_view_and_both_ends(
    cx: &mut TestAppContext,
) {
    let fake = intake_world(1300, 412, 538);
    let key = intake_key(&fake);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.await_has(&format!("{}-progress-text", row(&key)));
    ui.click(&row(&key));
    ui.await_has("epic-children-end");
    ui.settle();

    let held = children_held(&ui);
    let drawn = child_keys(&mut ui);

    assert_eq!(held.len(), 1000);
    assert!(drawn.len() < 200, "{} rows drawn", drawn.len());
    assert!(drawn.contains(&held[0]));
    assert!(drawn.contains(held.last().unwrap()));
}
