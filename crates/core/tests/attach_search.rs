#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::copy;
use j4m_core::snapshot::{CandidatesView, Intent, ListEnd, ListId};
use j4m_core::test_support::CoreHarness;
use jira_api::local_jira::{Call, FakeGroup, FakeJira};
use jira_api::scenario::{self, apply};
use support::epics::{epic_parts, open_epic, refresh};
use support::requests_to;

const EPIC: &str = "Claimant portal refresh";
const LARGE: &str = "large-candidates=CASE:Claimant portal refresh:2812";

fn site(settings: &[&str]) -> (FakeJira, String) {
    let fake = FakeJira::mockup_world();
    for setting in settings {
        apply(&fake, setting).unwrap();
    }
    let epic = scenario::key_of(&fake, EPIC);
    (fake, epic)
}

fn opened(settings: &[&str]) -> (FakeJira, CoreHarness) {
    let (fake, epic) = site(settings);
    let harness = open_epic(&fake, "CASE", &epic);
    harness.send(Intent::OpenAttachPicker);
    harness.settle_until(|_| {
        view(&harness).is_some_and(|view| view.end.is_none_or(|end| end.end != ListEnd::Loading))
    });
    harness.settle();
    fake.clear_requests();
    (fake, harness)
}

fn view(harness: &CoreHarness) -> Option<CandidatesView> {
    epic_parts(harness).picker.map(|view| *view)
}

fn picker(harness: &CoreHarness) -> CandidatesView {
    view(harness).unwrap()
}

fn type_in(harness: &CoreHarness, text: &str) {
    harness.send(Intent::SetCandidateText {
        text: text.to_owned(),
    });
    harness.settle();
    harness.advance(j4m_core::PAUSE);
    harness.settle();
}

fn more(rows: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(rows),
        name: copy::load_more_in(copy::ListPlace::AddExisting, rows),
        busy: false,
    }
}

fn searches(fake: &FakeJira) -> usize {
    requests_to(fake, Call::SearchCandidates).len()
}

#[test]
fn a_text_lists_the_candidates_that_match_past_the_first_thousand() {
    let (fake, harness) = opened(&[
        LARGE,
        "section-matches=CASE:Candidates:audit:30",
        "section-matches=CASE:Candidates:refund:1200",
    ]);

    type_in(&harness, "audit");

    let shown = picker(&harness);
    assert_eq!(shown.rows.len(), 30);
    assert_eq!(shown.count, "30 issues");
    assert_eq!(shown.end, None);
    assert_eq!(searches(&fake), 1);

    type_in(&harness, "refund");

    let shown = picker(&harness);
    assert_eq!(shown.rows.len(), 1_000);
    assert_eq!(shown.count, "1,000+ issues");
    assert_eq!(shown.end.map(|end| end.end), Some(more(1_000)));

    harness.send(Intent::LoadMore {
        list: ListId::AddExisting,
    });
    harness.settle();

    let shown = picker(&harness);
    assert_eq!(shown.count, "1,200 issues");
    assert_eq!(shown.end, None);
}

#[test]
fn a_text_with_nothing_to_search_lists_the_same_rows_and_a_reopened_picker_is_empty() {
    let (fake, harness) = opened(&[LARGE]);
    let before = picker(&harness).rows;
    let asked = searches(&fake);

    type_in(&harness, "\"");

    let shown = picker(&harness);
    assert_eq!(shown.rows, before);
    assert_eq!(shown.no_match, None);
    let detail = requests_to(&fake, Call::SearchCandidates)
        .into_iter()
        .map(|request| request.detail)
        .collect::<Vec<_>>();
    assert!(
        detail.iter().all(|jql| !jql.contains("text ~")),
        "{detail:?}"
    );
    assert_eq!(searches(&fake), asked);

    harness.send(Intent::CloseAttachPicker);
    harness.send(Intent::OpenAttachPicker);
    harness.settle();

    assert_eq!(picker(&harness).text.text, "");
}

#[test]
fn no_match_reads_so_and_clear_filters_lists_the_first_thousand_again() {
    let (_, harness) = opened(&[LARGE]);

    type_in(&harness, "nothing like it");

    let shown = picker(&harness);
    assert_eq!(shown.rows, []);
    assert_eq!(shown.count, "0 issues");
    assert_eq!(shown.no_match.as_deref(), Some(copy::NO_MATCH));
    assert_eq!(shown.nothing, None);

    harness.send(Intent::ClearCandidateText);
    harness.settle();

    let shown = picker(&harness);
    assert_eq!(shown.text.text, "");
    assert_eq!(shown.rows.len(), 1_000);
    assert_eq!(shown.no_match, None);
}

#[test]
fn the_list_dims_while_jira_answers_and_an_old_answer_never_reaches_it() {
    let (fake, harness) = opened(&[
        LARGE,
        "section-matches=CASE:Candidates:audit:30",
        "section-matches=CASE:Candidates:refund:1200",
    ]);
    let old = fake.hold_group_page(FakeGroup::Candidates, "CASE", 1);

    type_in(&harness, "audit");

    let waiting = picker(&harness);
    assert!(waiting.dimmed);
    assert_eq!(waiting.count, copy::FILTERING);
    assert_eq!(waiting.rows.len(), 1_000);

    old.release();
    harness.settle();
    assert!(!picker(&harness).dimmed);

    let held = fake.hold_group_page(FakeGroup::Candidates, "CASE", 1);
    type_in(&harness, "refund");
    harness.send(Intent::SetCandidateText {
        text: "audit".to_owned(),
    });
    harness.advance(j4m_core::PAUSE);
    harness.settle();
    held.release();
    harness.settle();

    let shown = picker(&harness);
    assert_eq!(shown.text.text, "audit");
    assert_eq!(shown.rows.len(), 30);
}

#[test]
fn a_refused_text_keeps_the_rows_raises_jiras_line_and_try_again_asks_once() {
    let (fake, harness) = opened(&[
        LARGE,
        "section-matches=CASE:Candidates:audit:30",
        "section-filter-refused=CASE:Candidates:broken:The text is not valid.",
    ]);
    type_in(&harness, "audit");
    let before = picker(&harness).rows;

    type_in(&harness, "broken");

    let shown = picker(&harness);
    assert_eq!(shown.rows, before);
    assert!(!shown.dimmed);
    assert_eq!(shown.count, "30 issues");
    assert!(
        shown
            .refused
            .unwrap()
            .message
            .contains("The text is not valid.")
    );
    fake.clear_requests();

    harness.send(Intent::TryCandidatesAgain);
    harness.settle();

    assert!(searches(&fake) >= 1);
}

#[test]
fn a_pick_under_a_text_drops_the_row_and_a_refresh_keeps_the_text_and_the_rows() {
    let (fake, harness) = opened(&[LARGE, "section-matches=CASE:Candidates:audit:30"]);
    type_in(&harness, "audit");
    let first = picker(&harness).rows[0].key.clone();

    harness.send(Intent::ChooseAttachRow {
        token: first.clone(),
    });
    harness.settle();

    let shown = picker(&harness);
    assert_eq!(shown.count, "29 issues");
    assert!(shown.rows.iter().all(|row| row.key != first));

    fake.clear_requests();
    refresh(&harness);
    harness.settle();

    let shown = picker(&harness);
    assert_eq!(shown.text.text, "audit");
    assert!(!shown.dimmed);
    assert!(searches(&fake) >= 1);
}

fn retyped(harness: &CoreHarness) {
    for text in ["a", ""] {
        harness.send(Intent::SetCandidateText {
            text: text.to_owned(),
        });
    }
}

#[test]
fn a_text_typed_and_taken_back_during_a_restart_still_lands_the_restart() {
    let (fake, harness) = opened(&[LARGE]);
    let held = fake.hold_group_page(FakeGroup::Candidates, "CASE", 1);
    refresh(&harness);
    retyped(&harness);
    held.release();
    harness.settle();
    let asked = searches(&fake);

    harness.advance(j4m_core::PAUSE);
    harness.settle();

    let shown = picker(&harness);
    assert!(!shown.dimmed);
    assert_eq!(shown.count, "1,000+ issues");
    assert_eq!(shown.rows.len(), 1_000);
    assert_eq!(shown.end.map(|end| end.end), Some(more(1_000)));
    assert_eq!(searches(&fake), asked);
}

#[test]
fn a_text_taken_back_while_the_restart_is_in_flight_keeps_the_list_undimmed_and_asks_nothing_more()
{
    let (fake, harness) = opened(&[LARGE]);
    let held = fake.hold_group_page(FakeGroup::Candidates, "CASE", 1);
    refresh(&harness);
    let asked = searches(&fake);
    retyped(&harness);

    harness.advance(j4m_core::PAUSE);
    harness.settle();

    let waiting = picker(&harness);
    assert!(!waiting.dimmed);
    assert_eq!(waiting.count, "1,000+ issues");
    assert_eq!(waiting.rows.len(), 1_000);
    assert_eq!(searches(&fake), asked);

    held.release();
    harness.settle();

    let landed = picker(&harness);
    assert!(!landed.dimmed);
    assert_eq!(landed.rows.len(), 1_000);
    assert_eq!(landed.end.map(|end| end.end), Some(more(1_000)));
}
