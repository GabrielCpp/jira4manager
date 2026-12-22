#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::snapshot::{ListKind, ViewKind};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, FakeJira, FilterFault, Held};
use support::large::{
    LARGE, answered, cut_off_large, line, open_end, open_groups, open_rows, open_searches, refused,
    try_again, view_count,
};
use support::{
    filter_type, more_end, picker_type_id, select_project, tick_type, ticked_types, toolbar_view,
};

const TYPE_INVALID: &str = "The issue type selected is invalid.";

fn fault(fake: &FakeJira, make: impl Fn(String, String) -> FilterFault) {
    fake.with_world(|world| {
        let id = world.type_id_of(LARGE, "Bug").unwrap();
        world.add_filter_fault(make(LARGE.to_owned(), id));
    });
}

fn refused_large() -> (FakeJira, CoreHarness) {
    let (fake, harness) = cut_off_large();
    fault(&fake, |project, type_id| FilterFault::Refused {
        project,
        type_id,
    });
    filter_type(&harness, "Bug");
    answered(&harness);
    (fake, harness)
}

fn held_retry(fake: &FakeJira, harness: &CoreHarness) -> Held {
    let held = fake.hold(Call::SearchOpen);
    try_again(harness);
    held
}

#[test]
fn a_refused_type_keeps_the_rows_the_tick_and_the_count_and_raises_jiras_message() {
    let (fake, harness) = cut_off_large();
    fault(&fake, |project, type_id| FilterFault::Refused {
        project,
        type_id,
    });
    let before = open_searches(&fake).len();

    filter_type(&harness, "Bug");
    answered(&harness);

    assert_eq!(open_rows(&harness), 1_000);
    assert_eq!(open_end(&harness), Some(more_end(ListKind::Open, 1_000)));
    assert_eq!(view_count(&harness).as_deref(), Some("1,000+ issues"));
    assert_eq!(ticked_types(&harness), ["Bug"]);
    assert_eq!(refused(&harness), Some(line(TYPE_INVALID, true, 1)));
    let searches = open_searches(&fake);
    assert_eq!(searches.len(), before + 1);
    assert!(searches[before].detail.contains("issuetype in ("));
}

#[test]
fn a_corrected_selection_lists_the_far_match_and_the_line_is_gone() {
    let (_fake, harness) = refused_large();

    tick_type(&harness, "Bug");
    tick_type(&harness, "Task");
    answered(&harness);

    assert_eq!(ticked_types(&harness), ["Task"]);
    assert_eq!(refused(&harness), None);
    let groups = open_groups(&harness);
    assert!(
        groups
            .iter()
            .flat_map(|group| &group.rows)
            .all(|row| row.issue_type.as_deref() == Some("Task"))
    );
    assert!(open_rows(&harness) > 0);
}

#[test]
fn a_change_keeps_the_line_and_its_message_until_its_search_answers() {
    let (fake, harness) = refused_large();
    let held = fake.hold(Call::SearchOpen);

    tick_type(&harness, "Bug");
    tick_type(&harness, "Task");
    harness.settle();
    harness.advance(j4m_core::PAUSE);
    harness.settle();

    assert_eq!(refused(&harness), Some(line(TYPE_INVALID, false, 1)));
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
    held.release();
    answered(&harness);
    assert_eq!(refused(&harness), None);
}

#[test]
fn try_again_sends_one_search_keeps_the_line_disabled_then_announces_the_same_message_again() {
    let (fake, harness) = refused_large();
    let before = open_searches(&fake).len();

    let held = held_retry(&fake, &harness);
    try_again(&harness);
    harness.settle();

    assert_eq!(open_searches(&fake).len(), before + 1);
    assert_eq!(refused(&harness), Some(line(TYPE_INVALID, false, 1)));
    assert_eq!(open_rows(&harness), 1_000);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));

    held.release();
    answered(&harness);

    assert_eq!(refused(&harness), Some(line(TYPE_INVALID, true, 2)));
    assert_eq!(open_rows(&harness), 1_000);
    assert_eq!(open_searches(&fake).len(), before + 1);
}

#[test]
fn a_refusal_resumes_the_shown_chain_so_load_more_still_reads_the_next_run() {
    let (fake, harness) = refused_large();
    let before = open_searches(&fake).len();

    support::load_more_of(&harness, ListKind::Open);
    harness.settle_until(|_| open_rows(&harness) > 1_000);
    harness.settle();

    assert!(open_rows(&harness) > 1_000);
    assert!(open_searches(&fake).len() > before);
    assert_eq!(ticked_types(&harness), ["Bug"]);
}

#[test]
fn a_failed_filter_search_raises_a_line_and_keeps_the_rows() {
    let (fake, harness) = cut_off_large();
    fault(&fake, |project, type_id| FilterFault::Failed {
        project,
        type_id,
    });

    filter_type(&harness, "Bug");
    answered(&harness);

    assert_eq!(open_rows(&harness), 1_000);
    assert!(refused(&harness).is_some());
}

#[test]
fn a_throttled_filter_search_ends_in_the_429_line_after_its_silent_retries() {
    let (fake, harness) = cut_off_large();
    fault(&fake, |project, type_id| FilterFault::Limited {
        project,
        type_id,
    });

    filter_type(&harness, "Bug");
    for _ in 0..10 {
        harness.settle();
        harness.advance(Duration::from_secs(1));
    }
    harness.settle();

    assert_eq!(open_rows(&harness), 1_000);
    let shown = refused(&harness).unwrap();
    assert_eq!(shown.message, copy::FILTER_THROTTLED);
}

#[test]
fn leaving_and_returning_keeps_the_ticks_and_switching_project_clears_the_line_with_them() {
    let (_fake, harness) = refused_large();

    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness.settle();
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle();
    assert_eq!(ticked_types(&harness), ["Bug"]);
    assert!(refused(&harness).is_some());

    select_project(&harness, "CASE");
    assert_eq!(refused(&harness), None);
    assert_eq!(ticked_types(&harness), Vec::<String>::new());
}

#[test]
fn the_picker_offers_each_standard_type_and_ids_come_from_jira() {
    let (_fake, harness) = cut_off_large();
    let picker = toolbar_view(&harness).filters.types;
    let names: Vec<&str> = picker
        .options
        .iter()
        .map(|option| option.name.as_str())
        .collect();
    assert_eq!(names, ["Bug", "Story", "Task"]);
    assert_ne!(picker_type_id(&picker, "Bug"), "");
}
