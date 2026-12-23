#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::copy::{self, ListPlace};
use jira_api::local_jira::{Call, FakeGroup, ListFault, PageAnswer};
use jira_api::scenario;
use jira_api::scenario::parent_of;
use support::epics::{await_gone, child_keys, focus_is, row};
use support::picker::{
    CASE, COUNT, END, LOADING, MORE, NONE, OPTIONS, PICKER, SEARCH, candidate, count, end,
    highlighted, hold_page, is_closed, large, listed, more, open_large, open_read, open_unanswered,
    option,
};
use support::{Ui, none, some};

mod support;

const LOAD_MORE: &str = "Load more in Add existing: ";

fn load_more_name(shown: &str) -> String {
    format!("{LOAD_MORE}{shown} shown, Jira has more")
}

fn settle_until(ui: &mut Ui<'_>, reached: impl Fn(&mut Ui<'_>) -> bool) {
    for _ in 0..200 {
        if reached(ui) {
            return;
        }
        ui.settle();
    }
    panic!("the picker never reached the state");
}

fn shows(text: &'static str) -> impl Fn(&mut Ui<'_>) -> bool {
    move |ui| end(ui).as_deref() == Some(text)
}

fn press_to_the_end(ui: &mut Ui<'_>) {
    for _ in 0..40 {
        if !ui.has(MORE) {
            return;
        }
        if ui.focused_id().as_deref() != Some(MORE) {
            ui.tab_to(MORE);
        }
        ui.activate("enter");
        ui.settle();
    }
}

#[gpui::test]
fn a_large_list_opens_on_a_thousand_in_one_listbox_with_no_group_or_search(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = open_large(cx, 2812);

    open_read(&mut ui);

    assert_eq!(count(&mut ui), "1,000+ issues");
    assert_eq!(end(&mut ui).as_deref(), Some("1,000 shown. Jira has more."));
    let button = more(&mut ui).unwrap();
    assert_eq!(button.0, load_more_name("1,000"));
    assert!(!button.1);
    let expected: Vec<String> = (1..=7).map(|at| candidate(&fake, at)).collect();
    assert_eq!(listed(&mut ui), expected);
    let third = ui.node(&option(&candidate(&fake, 3)));
    assert_eq!(
        third.label,
        format!("{} Candidate 3, in Audit trail", candidate(&fake, 3))
    );
    some(ui.find("epic-add-existing-search"));
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("epic-add-existing-group-")),
    );
    focus_is(&mut ui, SEARCH);
    assert_eq!(highlighted(&mut ui), Some(candidate(&fake, 1)));
    let options = ui.bounds(OPTIONS);
    let end = ui.bounds(END);
    assert!(end.top() >= options.bottom(), "{end:?} {options:?}");
    assert!(options.size.height <= gpui::px(234.));
}

#[gpui::test]
fn the_tree_holds_seven_rows_whatever_the_list_holds(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 2812);
    open_read(&mut ui);
    assert_eq!(listed(&mut ui).len(), 7);

    for at in [1, 3] {
        ui.click(&option(&candidate(&fake, at)));
        ui.settle();
        assert_eq!(listed(&mut ui).len(), 7);
    }

    assert_eq!(count(&mut ui), "998+ issues");
    assert_eq!(
        listed(&mut ui)[0],
        candidate(&fake, 2),
        "the top row is the first still offered"
    );
}

#[gpui::test]
fn a_list_that_fits_has_no_end(cx: &mut TestAppContext) {
    for (total, text) in [(7, "7 issues"), (1, "1 issue")] {
        let (_, mut ui) = open_large(cx, total);

        open_read(&mut ui);

        assert_eq!(count(&mut ui), text);
        none(ui.find(END));
        none(ui.find(MORE));
        none(ui.find(NONE));
        assert_eq!(listed(&mut ui).len(), total);
        ui.relaunch();
    }
}

#[gpui::test]
fn load_more_reads_a_page_at_a_time_and_keeps_focus_on_the_button(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 2812);
    open_read(&mut ui);
    let held = hold_page(&fake, 14);
    ui.tab_to(MORE);

    ui.activate("enter");

    assert_eq!(end(&mut ui).as_deref(), Some("1,300 shown. Jira has more."));
    assert_eq!(count(&mut ui), "1,300+ issues");
    let busy = more(&mut ui).unwrap();
    assert_eq!(busy.0, copy::LOADING);
    assert!(busy.1);
    focus_is(&mut ui, MORE);
    let asked = ui.rig.requests_of(Call::SearchCandidates).len();
    ui.activate("enter");
    assert_eq!(ui.rig.requests_of(Call::SearchCandidates).len(), asked);
    held.release();
    settle_until(&mut ui, shows("2,000 shown. Jira has more."));

    assert_eq!(count(&mut ui), "2,000+ issues");
    assert_eq!(more(&mut ui).unwrap().0, load_more_name("2,000"));
    focus_is(&mut ui, MORE);
}

#[gpui::test]
fn the_press_that_ends_the_list_moves_focus_to_the_listbox_and_its_first_new_row(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = open_large(cx, 2812);
    open_read(&mut ui);
    press_to_the_end(&mut ui);

    none(ui.find(END));
    none(ui.find(MORE));
    assert_eq!(count(&mut ui), "2,812 issues");
    focus_is(&mut ui, OPTIONS);
    assert_eq!(highlighted(&mut ui), Some(candidate(&fake, 2001)));
    let listed = listed(&mut ui);
    assert!(listed.contains(&candidate(&fake, 2001)), "{listed:?}");
    let options = ui.bounds(OPTIONS);
    let first = ui.bounds(&option(&candidate(&fake, 2001)));
    assert!(first.top() >= options.top() && first.bottom() <= options.bottom());
}

#[gpui::test]
fn a_pick_leaves_the_picker_open_and_one_row_fewer(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 2812);
    let epic = scenario::key_of(&fake, "Claimant portal refresh");
    open_read(&mut ui);
    let third = candidate(&fake, 3);
    let held = fake.hold(Call::EditIssue);

    ui.click(&option(&third));

    none(ui.find(&option(&third)));
    some(ui.find(PICKER));
    assert_eq!(end(&mut ui).as_deref(), Some("999 shown. Jira has more."));
    assert_eq!(count(&mut ui), "999+ issues");
    assert_eq!(highlighted(&mut ui), Some(candidate(&fake, 4)));
    held.release();
    ui.settle();
    assert_eq!(parent_of(&fake, &third), Some(epic));
    some(child_keys(&mut ui).into_iter().filter(|key| *key == third));

    ui.click(MORE);
    settle_until(&mut ui, shows("1,999 shown. Jira has more."));
    assert_eq!(count(&mut ui), "1,999+ issues");
    none(ui.find(&option(&third)));
}

#[gpui::test]
fn the_last_candidate_leaves_the_empty_text_with_the_keyboard_in_the_picker(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = open_large(cx, 1);
    open_read(&mut ui);

    ui.click(&option(&candidate(&fake, 1)));
    ui.settle();

    assert_eq!(ui.label(NONE), copy::NO_OPEN_ISSUE_TO_ADD);
    assert_eq!(ui.node(NONE).role, Role::Status);
    assert_eq!(count(&mut ui), "0 issues");
    none(listed(&mut ui));
    none(ui.find(END));
    none(ui.find(MORE));
    some(ui.find(PICKER));
    focus_is(&mut ui, SEARCH);
}

#[gpui::test]
fn the_first_page_on_its_way_reads_loading_and_holds_the_keyboard(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 2812);
    let held = hold_page(&fake, 1);

    open_unanswered(&mut ui);

    assert_eq!(ui.label(LOADING), copy::LOADING_ISSUES);
    assert_eq!(ui.node(LOADING).role, Role::Status);
    assert_eq!(count(&mut ui), copy::LOADING);
    none(listed(&mut ui));
    none(ui.find(MORE));
    none(ui.find(END));
    focus_is(&mut ui, SEARCH);
    held.release();
    await_gone(&mut ui, LOADING);
    assert_eq!(count(&mut ui), "1,000+ issues");
    focus_is(&mut ui, SEARCH);
}

#[gpui::test]
fn a_failed_first_page_says_so_and_try_again_reads_it(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 2812);
    fake.refuse_next(Call::SearchCandidates, 500);

    open_read(&mut ui);

    let line = ui.node(END);
    assert_eq!(line.label, "0 shown. A page did not load.");
    assert_eq!(line.role, Role::Alert);
    assert_eq!(count(&mut ui), copy::NO_COUNT);
    assert_eq!(more(&mut ui).map(|button| button.1), Some(false));
    none(listed(&mut ui));
    let held = hold_page(&fake, 1);
    ui.tab_to(MORE);

    ui.activate("enter");

    assert_eq!(ui.label(LOADING), copy::LOADING_ISSUES);
    assert_eq!(count(&mut ui), copy::LOADING);
    held.release();
    await_gone(&mut ui, LOADING);
    assert_eq!(count(&mut ui), "1,000+ issues");
    focus_is(&mut ui, SEARCH);
    assert_eq!(listed(&mut ui).len(), 7);
}

#[gpui::test]
fn a_later_page_that_fails_keeps_the_rows_and_try_again_reads_the_rest(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 2812);
    fake.list_fault(ListFault::PageAnswers {
        group: FakeGroup::Candidates,
        project: CASE.to_owned(),
        page: 22,
        answer: PageAnswer::Failed,
    });
    open_read(&mut ui);
    ui.click(MORE);
    settle_until(&mut ui, shows("2,000 shown. Jira has more."));

    ui.click(MORE);
    settle_until(&mut ui, shows("2,100 shown. A page did not load."));

    assert_eq!(ui.node(END).role, Role::Alert);
    assert_eq!(count(&mut ui), "2,100+ issues");
    assert_eq!(more(&mut ui).map(|button| button.1), Some(false));
    assert_eq!(listed(&mut ui).len(), 7);
    let held = hold_page(&fake, 23);

    ui.click(MORE);

    let busy = more(&mut ui).unwrap();
    assert_eq!(busy.0, copy::LOADING);
    assert!(busy.1);
    held.release();
    settle_until(&mut ui, |ui| !ui.has(MORE));
    assert_eq!(count(&mut ui), "2,812 issues");
    none(ui.find(END));
}

#[gpui::test]
fn the_count_is_a_status_only_once_the_press_has_settled(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 2812);
    open_read(&mut ui);
    assert_eq!(ui.node(COUNT).role, Role::Status);
    let held = hold_page(&fake, 12);

    ui.click(MORE);

    assert_eq!(ui.node(COUNT).role, Role::Label);
    assert_eq!(more(&mut ui).unwrap().0, copy::LOADING);
    held.release();
    settle_until(&mut ui, shows("2,000 shown. Jira has more."));
    assert_eq!(ui.node(COUNT).role, Role::Status);
}

#[gpui::test]
fn refresh_starts_the_picker_over_and_keeps_it_open(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 2812);
    open_read(&mut ui);
    ui.click(MORE);
    settle_until(&mut ui, shows("2,000 shown. Jira has more."));
    for _ in 0..30 {
        ui.press("down");
    }
    let held = hold_page(&fake, 1);

    ui.click("refresh");

    some(ui.find(PICKER));
    assert_eq!(count(&mut ui), "2,000+ issues");
    assert_eq!(end(&mut ui).as_deref(), Some("2,000 shown. Jira has more."));
    let busy = more(&mut ui).unwrap();
    assert!(busy.1);
    held.release();
    settle_until(&mut ui, shows("1,000 shown. Jira has more."));

    assert_eq!(count(&mut ui), "1,000+ issues");
    assert_eq!(listed(&mut ui)[0], candidate(&fake, 1));
    assert_eq!(highlighted(&mut ui), Some(candidate(&fake, 1)));
}

#[gpui::test]
fn a_failed_first_page_of_a_refresh_keeps_the_rows_and_try_again_starts_over(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = open_large(cx, 2812);
    open_read(&mut ui);
    ui.click(MORE);
    settle_until(&mut ui, shows("2,000 shown. Jira has more."));
    let before = listed(&mut ui);
    fake.refuse_next(Call::SearchCandidates, 500);

    ui.click("refresh");
    settle_until(&mut ui, shows("2,000 shown. A page did not load."));

    assert_eq!(listed(&mut ui), before);
    assert_eq!(count(&mut ui), "2,000+ issues");
    assert_eq!(
        more(&mut ui),
        Some((copy::try_again_in(ListPlace::AddExisting, 2000), false))
    );
    ui.click(MORE);
    settle_until(&mut ui, shows("1,000 shown. Jira has more."));
    assert_eq!(count(&mut ui), "1,000+ issues");
    assert_eq!(listed(&mut ui)[0], candidate(&fake, 1));
}

#[gpui::test]
fn the_keyboard_reaches_the_end_and_back(cx: &mut TestAppContext) {
    let (_, mut ui) = open_large(cx, 2812);
    open_read(&mut ui);
    focus_is(&mut ui, SEARCH);

    ui.press("tab");
    focus_is(&mut ui, OPTIONS);
    ui.press("tab");

    focus_is(&mut ui, MORE);
    let options = ui.bounds(OPTIONS);
    let button = ui.bounds(MORE);
    assert!(button.top() >= options.bottom());
    ui.press("shift-tab");
    focus_is(&mut ui, OPTIONS);
    ui.press("shift-tab");
    focus_is(&mut ui, SEARCH);
    ui.press("tab");
    ui.press("tab");
    ui.activate("enter");
    settle_until(&mut ui, shows("2,000 shown. Jira has more."));
    focus_is(&mut ui, MORE);
}

#[gpui::test]
fn escape_from_refresh_closes_only_the_picker(cx: &mut TestAppContext) {
    let (_, mut ui) = open_large(cx, 2812);
    open_read(&mut ui);

    ui.focus_node("refresh");
    ui.settle();
    some(ui.find(PICKER));
    ui.press("escape");

    assert!(is_closed(&mut ui));
    some(ui.find("epic-pane"));
    focus_is(&mut ui, "refresh");
}

#[gpui::test]
fn a_press_on_refresh_does_not_close_the_picker(cx: &mut TestAppContext) {
    let (_, mut ui) = open_large(cx, 2812);
    open_read(&mut ui);

    ui.pointer_click_id("refresh");
    ui.settle();

    some(ui.find(PICKER));
    assert_eq!(count(&mut ui), "1,000+ issues");
}

#[gpui::test]
fn a_closed_picker_takes_no_answer_and_opens_again_at_the_first_page(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 2812);
    let held = hold_page(&fake, 1);
    open_unanswered(&mut ui);
    ui.press("escape");
    assert!(is_closed(&mut ui));

    held.release();
    ui.settle();

    assert!(is_closed(&mut ui));
    open_read(&mut ui);
    assert_eq!(count(&mut ui), "1,000+ issues");
    assert_eq!(listed(&mut ui).len(), 7);
}

#[gpui::test]
fn the_picker_is_restarted_by_refresh_beside_the_issues(cx: &mut TestAppContext) {
    let (fake, epic) = large(2812);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE-epics");
    ui.settle();
    ui.click(&row(&epic));
    open_read(&mut ui);
    let before = ui.rig.requests_of(Call::SearchCandidates).len();

    ui.click("refresh");
    ui.settle();

    some(ui.find(PICKER));
    assert!(ui.rig.requests_of(Call::SearchCandidates).len() > before);
    assert_eq!(count(&mut ui), "1,000+ issues");
}

#[gpui::test]
fn the_arrows_bring_each_highlighted_row_fully_into_the_listbox(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_large(cx, 8);
    open_read(&mut ui);
    for at in 2..=8 {
        ui.press("down");

        let key = candidate(&fake, at);
        assert_eq!(highlighted(&mut ui), Some(key.clone()));
        let options = ui.bounds(OPTIONS);
        let row = ui.bounds(&option(&key));
        assert!(
            row.top() >= options.top() && row.bottom() <= options.bottom(),
            "{key} at {row:?} is outside {options:?}"
        );
    }
}
