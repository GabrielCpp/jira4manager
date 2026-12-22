#![allow(clippy::unwrap_used)]

use j4m_core::copy;
use j4m_core::snapshot::{Added, ChildrenView, Indicator, ListId, ViewKind};
use j4m_core::test_support::{CoreHarness, epics_open};
use jira_api::local_jira::{Call, FakeGroup, FakeJira};
use jira_api::scenario::{self, EpicShape};
use support::epics::{
    DONE, OPEN, await_children_end, await_epics_end, await_listed, child_rows, children,
    children_added, children_end, choose_epic, count_text, cut_counted, epic_keys, epic_row,
    epics_added, epics_end, epics_ends, groups, label, more, page_failed, press_end, progress,
    refresh, show, sync, toggle_done, whole_counted,
};
use support::requests_to;

mod support;

const INTAKE: &str = "Intake form v3";

fn large(open: usize, done: usize) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    scenario::large_epics(&fake, "CASE", open, done);
    let harness = epics_open(&fake, "CASE");
    (fake, harness)
}

fn with_intake(children: usize, done_first: usize, done_all: usize) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    scenario::large_epics(&fake, "CASE", 3, 2);
    scenario::large_epic(
        &fake,
        "CASE",
        INTAKE,
        EpicShape {
            children,
            done_first,
            done_all,
        },
    );
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    (fake, harness)
}

fn intake_key(harness: &CoreHarness) -> String {
    support::epics::epic_rows(harness)
        .into_iter()
        .find(|row| row.summary == INTAKE)
        .unwrap()
        .key
}

fn group_counts(harness: &CoreHarness) -> Vec<String> {
    groups(harness)
        .into_iter()
        .map(|group| group.head.count_text)
        .collect()
}

#[test]
fn open_and_done_epics_each_end_at_their_own_first_thousand() {
    let (_fake, harness) = large(2300, 2100);
    await_listed(&harness, 1000);

    toggle_done(&harness);
    await_listed(&harness, 2000);

    assert_eq!(epics_end(&harness, OPEN), Some(more(OPEN, 1000)));
    assert_eq!(epics_end(&harness, DONE), Some(more(DONE, 1000)));
    assert_eq!(count_text(&harness).as_deref(), Some("2,000+ epics"));
    assert!(
        group_counts(&harness)
            .iter()
            .all(|text| text.ends_with('+')),
        "{:?}",
        group_counts(&harness)
    );
}

#[test]
fn pressing_load_more_shows_loading_and_adds_the_next_thousand_to_its_own_list() {
    let (fake, harness) = large(2300, 2100);
    await_listed(&harness, 1000);
    toggle_done(&harness);
    await_listed(&harness, 2000);
    let held = fake.hold_group_page(FakeGroup::OpenEpics, "CASE", 11);

    press_end(&harness, OPEN);

    assert_eq!(epics_end(&harness, OPEN), Some(support::epics::busy(1000)));
    assert_eq!(epics_end(&harness, DONE), Some(more(DONE, 1000)));
    held.release();
    await_listed(&harness, 3000);
    assert_eq!(epics_end(&harness, OPEN), Some(more(OPEN, 2000)));
    assert_eq!(epics_end(&harness, DONE), Some(more(DONE, 1000)));
}

#[test]
fn a_press_while_the_list_loads_sends_nothing_more() {
    let (fake, harness) = large(2300, 0);
    await_listed(&harness, 1000);
    let held = fake.hold_group_page(FakeGroup::OpenEpics, "CASE", 11);
    press_end(&harness, OPEN);
    let sent = requests_to(&fake, Call::SearchEpicRows).len();

    press_end(&harness, OPEN);
    press_end(&harness, OPEN);

    assert_eq!(requests_to(&fake, Call::SearchEpicRows).len(), sent);
    held.release();
    await_listed(&harness, 2000);
}

#[test]
fn the_last_press_ends_the_list_with_exact_counts_and_the_first_added_row() {
    let (_fake, harness) = large(1300, 0);
    await_listed(&harness, 1000);
    assert_eq!(epics_added(&harness), Vec::new());
    let before = epic_keys(&harness);

    press_end(&harness, OPEN);
    await_listed(&harness, 1300);

    assert_eq!(epics_end(&harness, OPEN), None);
    assert_eq!(count_text(&harness).as_deref(), Some("1,300 epics"));
    let keys = epic_keys(&harness);
    let first_added = keys.iter().find(|key| !before.contains(key)).unwrap();
    assert_eq!(
        epics_added(&harness),
        vec![Added {
            list: OPEN,
            key: first_added.clone()
        }]
    );
}

#[test]
fn a_refresh_leaves_no_added_row_to_move_focus_to() {
    let (_fake, harness) = large(1300, 0);
    await_listed(&harness, 1000);
    press_end(&harness, OPEN);
    await_listed(&harness, 1300);

    refresh(&harness);
    harness.settle();

    assert_eq!(epics_added(&harness), Vec::new());
}

#[test]
fn a_refresh_brings_back_the_end_of_a_list_pressed_to_its_last_page() {
    let (_fake, harness) = large(1300, 0);
    await_listed(&harness, 1000);
    press_end(&harness, OPEN);
    await_listed(&harness, 1300);

    refresh(&harness);
    harness.settle();

    await_listed(&harness, 1000);
    assert_eq!(epics_end(&harness, OPEN), Some(more(OPEN, 1000)));
    assert_eq!(count_text(&harness).as_deref(), Some("1,000+ epics"));
}

#[test]
fn a_refresh_keeps_the_rows_on_screen_until_the_first_page_lands() {
    let (fake, harness) = large(1300, 0);
    await_listed(&harness, 1000);
    press_end(&harness, OPEN);
    await_listed(&harness, 1300);
    let held = fake.hold_group_page(FakeGroup::OpenEpics, "CASE", 1);

    refresh(&harness);

    assert_eq!(epic_keys(&harness).len(), 1300);
    assert_eq!(count_text(&harness).as_deref(), Some("1,300 epics"));
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    held.release();
    await_listed(&harness, 1000);
}

#[test]
fn a_refresh_during_the_first_run_of_the_open_list_does_nothing() {
    let fake = FakeJira::mockup_world();
    scenario::large_epics(&fake, "CASE", 2300, 0);
    let held = fake.hold_group_page(FakeGroup::OpenEpics, "CASE", 3);
    let harness = epics_open(&fake, "CASE");
    let sent = requests_to(&fake, Call::SearchEpicRows).len();

    refresh(&harness);

    assert_eq!(requests_to(&fake, Call::SearchEpicRows).len(), sent);
    held.release();
    await_listed(&harness, 1000);
}

#[test]
fn a_failed_first_page_reads_zero_shown_with_try_again_and_no_count() {
    let fake = FakeJira::mockup_world();
    scenario::large_epics(&fake, "CASE", 1300, 0);
    fake.refuse_next(Call::SearchEpicRows, 500);
    let harness = epics_open(&fake, "CASE");
    harness.settle();

    assert_eq!(epics_end(&harness, OPEN), Some(page_failed(OPEN, 0)));
    assert_eq!(count_text(&harness).as_deref(), Some(copy::NO_COUNT));
    assert_eq!(epic_keys(&harness), Vec::<String>::new());

    press_end(&harness, OPEN);
    await_listed(&harness, 1000);

    assert_eq!(epics_end(&harness, OPEN), Some(more(OPEN, 1000)));
}

#[test]
fn a_later_failed_page_keeps_the_rows_and_the_plus_and_try_again_loads_the_rest() {
    let (fake, harness) = large(2300, 0);
    await_listed(&harness, 1000);
    fake.refuse_next(Call::SearchEpicRows, 500);

    press_end(&harness, OPEN);
    harness.settle_until(|_| epics_end(&harness, OPEN) == Some(page_failed(OPEN, 1000)));

    assert_eq!(epic_keys(&harness).len(), 1000);
    assert_eq!(count_text(&harness).as_deref(), Some("1,000+ epics"));
    press_end(&harness, OPEN);
    await_listed(&harness, 2000);
    assert_eq!(epics_end(&harness, OPEN), Some(more(OPEN, 2000)));
}

#[test]
fn a_failed_done_page_leaves_the_open_list_as_it_was() {
    let (fake, harness) = large(1300, 2100);
    await_listed(&harness, 1000);
    fake.refuse_next(Call::SearchDoneEpics, 500);

    toggle_done(&harness);
    await_epics_end(&harness, DONE, &page_failed(DONE, 0));

    assert_eq!(epics_end(&harness, OPEN), Some(more(OPEN, 1000)));
    assert_eq!(epic_keys(&harness).len(), 1000);
}

#[test]
fn the_open_list_ending_exactly_at_a_page_boundary_shows_no_end() {
    let (_fake, harness) = large(1000, 0);
    await_listed(&harness, 1000);

    assert_eq!(epics_ends(&harness), Vec::new());
    assert_eq!(count_text(&harness).as_deref(), Some("1,000 epics"));
}

#[test]
fn an_open_epic_over_a_thousand_children_ends_the_same_way_and_counts_a_thousand_plus() {
    let (_fake, harness) = with_intake(1300, 412, 538);
    let key = intake_key(&harness);
    assert_eq!(progress(&harness, &key), cut_counted(412, 0, 1000));
    assert_eq!(epic_row(&harness, &key).progress, cut_counted(412, 0, 1000));

    choose_epic(&harness, &key);
    await_children_end(&harness, Some(&more(ListId::Children, 1000)));

    assert_eq!(child_rows(&harness).len(), 1000);
    assert_eq!(label(&harness), copy::children_label(412, 1000, true));
    assert_eq!(label(&harness), "412 of 1,000+ done");
}

#[test]
fn the_last_children_press_gives_the_exact_label_and_lends_it_to_the_epics_row() {
    let (_fake, harness) = with_intake(1300, 412, 538);
    let key = intake_key(&harness);
    choose_epic(&harness, &key);
    await_children_end(&harness, Some(&more(ListId::Children, 1000)));
    let before: Vec<String> = child_rows(&harness)
        .into_iter()
        .map(|row| row.key)
        .collect();

    press_end(&harness, ListId::Children);
    await_children_end(&harness, None);

    assert_eq!(child_rows(&harness).len(), 1300);
    assert_eq!(label(&harness), "538 of 1,300 done");
    assert_eq!(progress(&harness, &key), whole_counted(538, 0, 1300));
    let added = children_added(&harness).unwrap();
    assert_eq!(added.list, ListId::Children);
    assert!(!before.contains(&added.key));
    assert!(child_rows(&harness).iter().any(|row| row.key == added.key));
}

#[test]
fn a_refresh_returns_the_plus_to_a_count_that_had_become_exact() {
    let (_fake, harness) = with_intake(1300, 412, 538);
    let key = intake_key(&harness);
    choose_epic(&harness, &key);
    await_children_end(&harness, Some(&more(ListId::Children, 1000)));
    press_end(&harness, ListId::Children);
    await_children_end(&harness, None);

    refresh(&harness);
    harness.settle();
    await_children_end(&harness, Some(&more(ListId::Children, 1000)));

    assert_eq!(progress(&harness, &key), cut_counted(412, 0, 1000));
    assert_eq!(label(&harness), "412 of 1,000+ done");
}

#[test]
fn the_children_first_load_reads_loading_with_a_loading_label() {
    let fake = FakeJira::mockup_world();
    scenario::large_epics(&fake, "CASE", 3, 2);
    scenario::large_epic(
        &fake,
        "CASE",
        INTAKE,
        EpicShape {
            children: 1300,
            done_first: 412,
            done_all: 538,
        },
    );
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    let key = intake_key(&harness);
    let held = fake.hold_group_page(FakeGroup::Children, "CASE", 1);

    choose_epic(&harness, &key);

    assert_eq!(children(&harness), ChildrenView::Loading);
    assert_eq!(label(&harness), copy::PROGRESS_LOADING);
    held.release();
    await_children_end(&harness, Some(&more(ListId::Children, 1000)));
}

#[test]
fn a_later_failed_children_page_keeps_the_rows_and_the_plus() {
    let (fake, harness) = with_intake(2300, 412, 538);
    let key = intake_key(&harness);
    choose_epic(&harness, &key);
    await_children_end(&harness, Some(&more(ListId::Children, 1000)));
    fake.refuse_next(Call::SearchChildren, 500);

    press_end(&harness, ListId::Children);
    harness.settle_until(|_| children_end(&harness) == Some(page_failed(ListId::Children, 1000)));

    assert_eq!(child_rows(&harness).len(), 1000);
    assert_eq!(label(&harness), "412 of 1,000+ done");
    press_end(&harness, ListId::Children);
    harness.settle_until(|_| child_rows(&harness).len() == 2000);
    assert_eq!(children_end(&harness), Some(more(ListId::Children, 2000)));
}

#[test]
fn a_press_on_a_list_that_is_not_shown_does_nothing() {
    let (fake, harness) = large(2300, 2100);
    await_listed(&harness, 1000);
    let sent = fake.requests().len();

    press_end(&harness, DONE);
    press_end(&harness, ListId::Children);

    assert_eq!(fake.requests().len(), sent);
}

#[test]
fn leaving_the_epics_view_stops_nothing_that_came_back_and_returning_shows_the_rows() {
    let (_fake, harness) = large(1300, 0);
    await_listed(&harness, 1000);
    show(&harness, ViewKind::Issues);
    harness.settle();

    show(&harness, ViewKind::Epics);
    harness.settle();

    assert_eq!(epic_keys(&harness).len(), 1000);
    assert_eq!(epics_end(&harness, OPEN), Some(more(OPEN, 1000)));
}

#[test]
fn a_refresh_while_done_is_hidden_reads_the_done_epics_again_when_they_show() {
    let (fake, harness) = large(3, 2);
    await_listed(&harness, 3);
    toggle_done(&harness);
    await_listed(&harness, 5);
    toggle_done(&harness);
    fake.with_world(|world| {
        world.add_issue("CASE", "Epic", "Closed late", "Done", "Medium");
    });

    refresh(&harness);
    harness.settle();
    toggle_done(&harness);
    await_listed(&harness, 6);

    assert_eq!(count_text(&harness).as_deref(), Some("6 epics"));
}
