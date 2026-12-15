#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::snapshot::{ListKind, PeopleView};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, LineSource, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::large::{answered, refused, summaries, view_count};
use support::search::{self, done_jqls, open_jqls};
use support::{
    after_pause, group_views, issues_view, requests_to, tick_type, toolbar_view, type_text,
};

const PEOPLE: &str = "assignable-people=CASE:120:40";
const ORDER: &str = " ORDER BY priority DESC, updated DESC";

fn site(settings: &[&str]) -> (FakeJira, CoreHarness) {
    let mut all = vec![PEOPLE];
    all.extend_from_slice(settings);
    search::site(&all)
}

fn people_reads(fake: &FakeJira) -> Vec<String> {
    requests_to(fake, Call::AssignablePeople)
        .into_iter()
        .map(|request| request.detail)
        .collect()
}

fn listed(harness: &CoreHarness) -> Vec<(String, String, bool)> {
    match toolbar_view(harness).filters.assignee.list {
        PeopleView::Listed { people, .. } => people
            .into_iter()
            .map(|person| (person.id, person.name, person.ticked))
            .collect(),
        other => panic!("expected a list, found {other:?}"),
    }
}

fn names(harness: &CoreHarness) -> Vec<String> {
    listed(harness)
        .into_iter()
        .map(|(_, name, _)| name)
        .collect()
}

fn open_assignee(harness: &CoreHarness) {
    if toolbar_view(harness).filters.assignee.list == PeopleView::Closed {
        harness.send(Intent::ToggleAssigneeList);
        harness.settle();
    }
}

fn tick_person(harness: &CoreHarness, name: &str) {
    open_assignee(harness);
    let id = listed(harness)
        .into_iter()
        .find(|(_, option, _)| option == name)
        .unwrap_or_else(|| panic!("no person named {name}"))
        .0;
    harness.send(Intent::TickPerson { id });
}

fn pick(harness: &CoreHarness, name: &str) {
    tick_person(harness, name);
    after_pause(harness);
    answered(harness);
}

fn summaries_shown(harness: &CoreHarness) -> Vec<String> {
    group_views(harness).iter().flat_map(summaries).collect()
}

#[test]
fn the_first_open_reads_every_page_and_shows_none_of_them_early() {
    let (fake, harness) = site(&[]);
    let searches = open_jqls(&fake).len();
    let held = fake.hold_where(Call::AssignablePeople, "startAt=80");

    harness.send(Intent::ToggleAssigneeList);
    harness.settle();

    assert_eq!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Loading
    );
    assert!(!issues_view(&harness).dimmed);
    assert_eq!(open_jqls(&fake).len(), searches);

    held.release();
    harness.settle();

    let reads = people_reads(&fake);
    assert_eq!(reads[..3], ["", "startAt=40", "startAt=80"]);
    assert!(reads.len() >= 4, "{reads:?}");
    let shown = names(&harness);
    assert_eq!(shown[0], copy::UNASSIGNED);
    assert!(shown.len() > 120, "{}", shown.len());
}

#[test]
fn a_later_open_sends_nothing_and_a_refresh_makes_the_next_open_read_from_the_start() {
    let (fake, harness) = site(&[]);
    open_assignee(&harness);
    let reads = people_reads(&fake).len();

    harness.send(Intent::CloseAssigneeList);
    harness.send(Intent::ToggleAssigneeList);
    harness.settle();
    assert_eq!(people_reads(&fake).len(), reads);
    assert!(matches!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Listed { .. }
    ));

    harness.send(Intent::CloseAssigneeList);
    harness.send(Intent::Refresh);
    harness.settle();
    answered(&harness);
    harness.send(Intent::ToggleAssigneeList);
    harness.settle();
    let after = people_reads(&fake);
    assert_eq!(after.len(), reads * 2);
    assert_eq!(after[reads], "");
}

#[test]
fn a_held_read_is_not_started_twice_and_a_refresh_starts_over() {
    let (fake, harness) = site(&[]);
    let held = fake.hold_where(Call::AssignablePeople, "startAt=40");
    harness.send(Intent::ToggleAssigneeList);
    harness.settle();
    let reads = people_reads(&fake);

    harness.send(Intent::CloseAssigneeList);
    harness.send(Intent::ToggleAssigneeList);
    harness.settle();
    assert_eq!(people_reads(&fake), reads);
    assert_eq!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Loading
    );

    harness.send(Intent::Refresh);
    harness.settle();
    held.release();
    harness.settle();
    answered(&harness);

    let after = people_reads(&fake);
    assert!(after.iter().filter(|detail| detail.is_empty()).count() >= 2);
    assert!(matches!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Listed { .. }
    ));
}

#[test]
fn a_page_that_fails_closes_the_picker_raises_a_people_line_and_leaves_a_running_pause() {
    let (fake, harness) = site(&["people-page-fail=CASE:2"]);
    let before = view_count(&harness);
    let searches = open_jqls(&fake).len();
    type_text(&harness, "export");
    harness.settle();

    harness.send(Intent::ToggleAssigneeList);
    harness.settle();

    assert_eq!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Closed
    );
    let line = refused(&harness).unwrap();
    assert_eq!(line.source, LineSource::People);
    assert_eq!(line.message, "Jira did not answer in time.");
    assert!(line.retry_enabled);
    assert!(!issues_view(&harness).dimmed);
    assert_eq!(view_count(&harness), before);
    assert_eq!(open_jqls(&fake).len(), searches);

    after_pause(&harness);
    answered(&harness);
    assert!(
        open_jqls(&fake)
            .pop()
            .unwrap()
            .contains("text ~ \"export*\"")
    );
    assert_eq!(refused(&harness).unwrap().source, LineSource::People);
}

#[test]
fn a_list_longer_than_the_page_limit_is_a_failure_and_never_a_partial_list() {
    let (fake, harness) = site(&["assignable-people=CASE:400:1"]);

    harness.send(Intent::ToggleAssigneeList);
    harness.settle();

    assert_eq!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Closed
    );
    let line = refused(&harness).unwrap();
    assert_eq!(line.source, LineSource::People);
    assert_eq!(line.message, copy::PEOPLE_PAST_THE_LIMIT);
    assert!(line.retry_enabled);
    assert_eq!(people_reads(&fake).len(), 401);
}

#[test]
fn a_list_of_exactly_the_page_limit_is_listed_whole() {
    let (fake, harness) = site(&["assignable-people=CASE:399:1"]);

    open_assignee(&harness);

    assert!(refused(&harness).is_none());
    assert_eq!(listed(&harness).len(), 401);
    assert_eq!(people_reads(&fake).len(), 401);
}

#[test]
fn the_button_keeps_naming_the_ticked_person_while_the_people_reload_and_after_a_failed_read() {
    let (fake, harness) = site(&[]);
    pick(&harness, "Carol Diaz");
    let named = || toolbar_view(&harness).filters.assignee.name;
    assert_eq!(named(), "Assignee: Carol Diaz");

    harness.send(Intent::Refresh);
    harness.settle();
    answered(&harness);
    harness.send(Intent::CloseAssigneeList);
    let held = fake.hold_where(Call::AssignablePeople, "startAt=40");
    harness.send(Intent::ToggleAssigneeList);
    harness.settle();

    assert_eq!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Loading
    );
    assert_eq!(named(), "Assignee: Carol Diaz");
    held.release();
    harness.settle();
    assert_eq!(named(), "Assignee: Carol Diaz");

    harness.send(Intent::CloseAssigneeList);
    harness.send(Intent::Refresh);
    harness.settle();
    answered(&harness);
    fake.fail_where(Call::AssignablePeople, "startAt=40", JiraError::Unreachable);
    harness.send(Intent::ToggleAssigneeList);
    harness.settle();

    assert_eq!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Closed
    );
    assert_eq!(refused(&harness).unwrap().source, LineSource::People);
    assert_eq!(named(), "Assignee: Carol Diaz");
}

#[test]
fn try_again_reads_the_people_and_nothing_else_and_drops_the_line_when_the_list_shows() {
    let (fake, harness) = site(&["people-page-fail=CASE:2"]);
    tick_type(&harness, "Bug");
    after_pause(&harness);
    answered(&harness);
    harness.send(Intent::ToggleAssigneeList);
    harness.settle();
    assert_eq!(refused(&harness).unwrap().source, LineSource::People);
    let searches = open_jqls(&fake).len();
    let reads = people_reads(&fake).len();
    let held = fake.hold_where(Call::AssignablePeople, "startAt=40");

    harness.send(Intent::TryFilterAgain);
    harness.settle();

    assert_eq!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Loading
    );
    let line = refused(&harness).unwrap();
    assert_eq!(line.source, LineSource::People);
    assert!(!line.retry_enabled);

    held.release();
    harness.settle();

    assert_eq!(open_jqls(&fake).len(), searches);
    assert!(people_reads(&fake).len() > reads);
    assert_eq!(refused(&harness), None);
    assert!(matches!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Listed { .. }
    ));
}

#[test]
fn a_throttled_page_reads_its_status_and_a_lost_connection_reads_the_plain_line() {
    let (fake, harness) = site(&[]);
    for _ in 0..4 {
        fake.fail_where(
            Call::AssignablePeople,
            "startAt=40",
            JiraError::rate_limited(Some(1)),
        );
    }
    harness.send(Intent::ToggleAssigneeList);
    for _ in 0..8 {
        harness.settle();
        harness.advance(std::time::Duration::from_secs(60));
    }
    harness.settle();
    assert_eq!(refused(&harness).unwrap().message, "Jira answered 429.");
    let attempts = people_reads(&fake)
        .iter()
        .filter(|detail| *detail == "startAt=40")
        .count();
    assert_eq!(attempts, 4);

    fake.fail_next(Call::AssignablePeople, JiraError::Unreachable);
    harness.send(Intent::TryFilterAgain);
    harness.settle();
    assert_eq!(refused(&harness).unwrap().message, copy::PEOPLE_NOT_LISTED);
}

#[test]
fn a_person_past_the_first_thousand_is_found_in_both_lists() {
    let (fake, harness) = site(&[]);
    harness.send(Intent::ToggleShowDone);
    harness.settle();

    tick_person(&harness, scenario::CAROL_NAME);
    let held = fake.hold(Call::SearchOpen);
    after_pause(&harness);
    harness.settle();
    assert!(issues_view(&harness).dimmed);
    held.release();
    answered(&harness);

    let account = scenario::CAROL_ACCOUNT;
    assert!(
        open_jqls(&fake)
            .pop()
            .unwrap()
            .contains(&format!("assignee in (\"{account}\")")),
    );
    assert!(
        done_jqls(&fake)
            .pop()
            .unwrap()
            .contains(&format!("assignee in (\"{account}\")")),
    );
    assert!(summaries_shown(&harness).contains(&scenario::CAROL_OPEN.to_owned()));
    assert!(summaries_shown(&harness).contains(&scenario::CAROL_DONE.to_owned()));
}

#[test]
fn unassigned_ends_at_a_thousand_with_load_more_on_the_same_filter() {
    let (fake, harness) = site(&[]);
    pick(&harness, copy::UNASSIGNED);

    let open = group_views(&harness)
        .into_iter()
        .filter(|group| group.list == j4m_core::snapshot::ListId::Issues(ListKind::Open))
        .map(|group| group.rows.len())
        .sum::<usize>();
    assert_eq!(open, 1_000);
    assert!(
        open_jqls(&fake)
            .pop()
            .unwrap()
            .contains("assignee is EMPTY")
    );
}

#[test]
fn two_people_and_unassigned_make_one_clause_and_the_cross_clears_at_once() {
    let (fake, harness) = site(&[]);
    type_text(&harness, "export");
    tick_type(&harness, "Bug");
    tick_person(&harness, scenario::CAROL_NAME);
    tick_person(&harness, "Ana Ruiz");
    tick_person(&harness, copy::UNASSIGNED);
    after_pause(&harness);
    answered(&harness);

    let assignee = toolbar_view(&harness).filters.assignee;
    assert!(assignee.ticked);
    assert_eq!(assignee.name, "Assignee: Unassigned, Ana Ruiz, Carol Diaz");
    let sent = open_jqls(&fake).pop().unwrap();
    assert!(sent.contains("(assignee in ("), "{sent}");
    assert!(sent.contains(" OR assignee is EMPTY)"), "{sent}");
    let before = open_jqls(&fake).len();

    harness.send(Intent::ClearPeople);
    harness.settle();

    assert!(!toolbar_view(&harness).filters.assignee.ticked);
    assert!(open_jqls(&fake).len() > before);
    answered(&harness);
    let sent = open_jqls(&fake).pop().unwrap();
    assert!(!sent.contains("assignee"), "{sent}");
    assert!(sent.contains("text ~ \"export*\""), "{sent}");
    assert!(sent.contains("issuetype in ("), "{sent}");
    assert_eq!(toolbar_view(&harness).filters.text.text, "export");
}

#[test]
fn an_answer_with_no_issue_reads_no_match_and_clear_filters_sends_one_unfiltered_search() {
    let (fake, harness) = site(&[]);
    type_text(&harness, "zzzzqqqq");
    tick_type(&harness, "Bug");
    pick(&harness, "Ana Ruiz");

    assert_eq!(view_count(&harness).as_deref(), Some("0 issues"));
    assert!(matches!(
        issues_view(&harness).state,
        j4m_core::snapshot::IssuesState::NoMatch { .. }
    ));
    let reads = people_reads(&fake).len();
    let before = open_jqls(&fake).len();

    harness.send(Intent::ClearFilters);
    harness.settle();
    answered(&harness);

    assert_eq!(people_reads(&fake).len(), reads);
    let sent = open_jqls(&fake);
    assert!(sent.len() > before);
    for jql in &sent[before..] {
        assert!(
            !jql.contains("assignee") && !jql.contains("text ~"),
            "{jql}"
        );
        assert!(!jql.contains("issuetype in (10100)"), "{jql}");
    }
    assert_eq!(toolbar_view(&harness).filters.text.text, "");
    assert!(!toolbar_view(&harness).filters.assignee.ticked);
    assert!(!toolbar_view(&harness).filters.types.ticked);
    assert!(summaries_shown(&harness).len() > 1);
}

#[test]
fn text_people_and_types_are_one_search_per_shown_list() {
    let (fake, harness) = site(&[]);
    harness.send(Intent::ToggleShowDone);
    harness.settle();
    let open = open_jqls(&fake).len();
    let done = done_jqls(&fake).len();

    type_text(&harness, "export");
    tick_type(&harness, "Bug");
    tick_person(&harness, "Ana Ruiz");
    after_pause(&harness);
    answered(&harness);

    assert_eq!(open_jqls(&fake).len(), open + 1);
    assert_eq!(done_jqls(&fake).len(), done + 1);
    for jql in [
        open_jqls(&fake).pop().unwrap(),
        done_jqls(&fake).pop().unwrap(),
    ] {
        assert!(jql.contains("issuetype in ("), "{jql}");
        assert!(jql.contains("assignee in ("), "{jql}");
        assert!(jql.contains("text ~ \"export*\""), "{jql}");
        assert!(jql.ends_with(ORDER), "{jql}");
    }
}

#[test]
fn refresh_keeps_the_text_and_the_person_and_sends_one_search_per_shown_list() {
    let (fake, harness) = site(&[]);
    type_text(&harness, "export");
    pick(&harness, "Ana Ruiz");
    let before = open_jqls(&fake).len();

    harness.send(Intent::Refresh);
    harness.settle();
    answered(&harness);

    assert_eq!(open_jqls(&fake).len(), before + 1);
    let sent = open_jqls(&fake).pop().unwrap();
    assert!(sent.contains("assignee in ("), "{sent}");
    assert!(sent.contains("text ~ \"export*\""), "{sent}");
    assert_eq!(toolbar_view(&harness).filters.text.text, "export");
    assert!(toolbar_view(&harness).filters.assignee.ticked);

    type_text(&harness, "export t");
    harness.send(Intent::Refresh);
    harness.settle();
    answered(&harness);
    let sent = open_jqls(&fake).pop().unwrap();
    assert!(
        sent.contains("text ~ \"export\" AND text ~ \"t*\""),
        "{sent}"
    );
    assert!(sent.contains("assignee in ("), "{sent}");
}

#[test]
fn a_project_switch_forgets_the_people_and_the_picker() {
    let (fake, harness) = site(&[]);
    pick(&harness, "Ana Ruiz");
    support::select_project(&harness, "CASE1");
    harness.settle();

    assert_eq!(
        toolbar_view(&harness).filters.assignee.list,
        PeopleView::Closed
    );
    assert!(!toolbar_view(&harness).filters.assignee.ticked);
    let reads = people_reads(&fake).len();
    harness.send(Intent::ToggleAssigneeList);
    harness.settle();
    assert!(people_reads(&fake).len() > reads);
}
