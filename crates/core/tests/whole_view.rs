#![allow(clippy::unwrap_used)]

mod session_support;
mod support;

use j4m_core::jql::ListQuery;
use j4m_core::snapshot::{
    GroupFoot, GroupKind, GroupView, Indicator, IssuesState, ListId, Pill, ViewKind,
};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeGroup, FakeJira, ListFault};
use jira_api::scenario;
use jira_api::world::{IssueRec, MANAGER_ID, RILEY_ID, SAM_ID};
use support::create::{choose_create_type, submit, type_summary};
use support::large::{close_pills, counts_of, scope, shaped, tick, view_count};
use support::{
    after_pause, assert_token_stays_out, captured_log, choose_type, group_name, group_of,
    issues_view, select_project, shown_group, signed_in_to, toolbar_view, type_text,
};

const WHOLE: &str = "WHOLE";
const BIG: &str = "BIG";
const KINDS: [GroupKind; 3] = [GroupKind::InProgress, GroupKind::ToDo, GroupKind::Done];
const OPEN: [GroupKind; 2] = [GroupKind::InProgress, GroupKind::ToDo];

fn world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "whole-project=WHOLE").unwrap();
    fake
}

fn opened() -> (FakeJira, CoreHarness) {
    let fake = world();
    let harness = signed_in_to(&fake);
    select_project(&harness, WHOLE);
    await_count(&harness, &copy::exact_issues(300));
    (fake, harness)
}

fn await_count(harness: &CoreHarness, count: &str) {
    harness.settle_until(|_| count_now(harness).as_deref() == Some(count));
    harness.settle();
    assert_eq!(count_now(harness).as_deref(), Some(count));
}

fn count_now(harness: &CoreHarness) -> Option<String> {
    match harness.snapshot().screen {
        j4m_core::snapshot::Screen::Main(main) => {
            main.issues.and_then(|issues| issues.toolbar.count)
        }
        _ => None,
    }
}

fn kind_of(issue: &IssueRec) -> GroupKind {
    match issue.status.as_str() {
        "To Do" => GroupKind::ToDo,
        "Done" => GroupKind::Done,
        _ => GroupKind::InProgress,
    }
}

fn held(
    fake: &FakeJira,
    project: &str,
    kind: GroupKind,
    passes: impl Fn(&IssueRec) -> bool,
) -> Vec<String> {
    let mut keys: Vec<String> = fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| issue.project == project && issue.issue_type != "Epic")
            .filter(|issue| kind_of(issue) == kind && passes(issue))
            .map(|issue| issue.key.clone())
            .collect()
    });
    keys.sort();
    keys
}

fn keys_of(group: &GroupView) -> Vec<String> {
    let mut keys: Vec<String> = group.rows.iter().map(|row| row.key.clone()).collect();
    keys.sort();
    keys
}

fn listed(harness: &CoreHarness, kind: GroupKind) -> Vec<String> {
    shown_group(harness, kind).map_or_else(Vec::new, |group| keys_of(&group))
}

fn assert_shows(
    fake: &FakeJira,
    harness: &CoreHarness,
    kinds: &[GroupKind],
    passes: impl Fn(&IssueRec) -> bool,
) {
    let mut total = 0;
    for &kind in kinds {
        let expected = held(fake, WHOLE, kind, &passes);
        assert_eq!(listed(harness, kind), expected, "{kind:?}");
        total += expected.len();
        if !expected.is_empty() {
            let head = group_of(harness, kind).head;
            assert_eq!(head.count_text, copy::grouped(expected.len()), "{kind:?}");
        }
    }
    assert_eq!(count_now(harness), Some(copy::exact_issues(total)));
    assert_quiet(harness);
}

fn assert_quiet(harness: &CoreHarness) {
    let view = issues_view(harness);
    assert_eq!(view.throttle, None);
    assert_eq!(view.refused, None);
    if let IssuesState::Groups { groups, .. } = view.state {
        for group in groups {
            assert!(!group.dimmed, "{:?}", group.head);
            assert!(
                matches!(group.foot, None | Some(GroupFoot::NoMatch { .. })),
                "{:?}",
                group.foot
            );
            if group.headed() {
                assert!(
                    group
                        .head
                        .count_text
                        .chars()
                        .all(|at| at.is_ascii_digit() || at == ','),
                    "{:?}",
                    group.head
                );
            }
        }
    }
}

fn mine(issue: &IssueRec) -> bool {
    issue.assignee.as_deref() == Some(MANAGER_ID)
}

fn text_in(issue: &IssueRec, text: &str) -> bool {
    issue.summary.to_lowercase().contains(text) || issue.key.to_lowercase().contains(text)
}

fn pick(harness: &CoreHarness, pill: Pill, text: &str) {
    tick(harness, pill, text);
    close_pills(harness);
}

fn clear(harness: &CoreHarness) {
    harness.send(Intent::ClearFilters);
}

fn all_types(harness: &CoreHarness) {
    harness.send(Intent::ChooseType { id: None });
}

fn sent(fake: &FakeJira) -> usize {
    fake.requests().len()
}

fn unfiltered(harness: &CoreHarness, project: &str, kind: GroupKind) -> String {
    ListQuery::of(kind, project, &scope(harness), None, "").jql()
}

fn searches(fake: &FakeJira, project: &str, kind: GroupKind) -> Vec<String> {
    let done = kind == GroupKind::Done;
    fake.requests()
        .into_iter()
        .filter(|request| request.target == project)
        .filter(|request| match kind {
            GroupKind::ToDo => request.call == Call::SearchToDo,
            GroupKind::InProgress | GroupKind::Done => {
                request.call == Call::Search
                    && request.detail.contains("statusCategory = Done") == done
            }
        })
        .map(|request| request.detail)
        .collect()
}

fn page_of(
    fake: &FakeJira,
    kind: GroupKind,
    project: &str,
    page: u32,
) -> jira_api::local_jira::Held {
    let group = match kind {
        GroupKind::InProgress => FakeGroup::InProgress,
        GroupKind::ToDo => FakeGroup::ToDo,
        GroupKind::Done => FakeGroup::Done,
    };
    fake.hold_group_page(group, project, page)
}

#[test]
fn a_whole_view_narrows_by_text_type_and_assignee_and_clears_with_nothing_sent() {
    let (fake, harness) = opened();
    let before = sent(&fake);

    type_text(&harness, "issue 1");
    assert_shows(&fake, &harness, &OPEN, |issue| text_in(issue, "issue 1"));
    choose_type(&harness, "Task");
    assert_shows(&fake, &harness, &OPEN, |issue| {
        text_in(issue, "issue 1") && issue.issue_type == "Task"
    });
    pick(&harness, Pill::Assignee, "Ana Ruiz");
    assert_shows(&fake, &harness, &OPEN, |issue| {
        text_in(issue, "issue 1") && issue.issue_type == "Task" && mine(issue)
    });
    clear(&harness);
    assert_shows(&fake, &harness, &OPEN, |_| true);

    after_pause(&harness);
    assert_eq!(sent(&fake), before);
}

#[test]
fn each_control_alone_lists_the_issues_that_carry_its_value_and_pickers_combine() {
    let (fake, harness) = opened();
    let intake = fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.project == WHOLE && issue.summary == "Intake form v3")
            .map(|issue| issue.key.clone())
            .unwrap()
    });
    let before = sent(&fake);
    let check = |passes: &dyn Fn(&IssueRec) -> bool| {
        assert_shows(&fake, &harness, &OPEN, passes);
        clear(&harness);
    };

    type_text(&harness, "claims");
    check(&|issue| text_in(issue, "claims"));
    choose_type(&harness, "Bug");
    check(&|issue| issue.issue_type == "Bug");
    pick(&harness, Pill::Epic, "Intake form v3");
    check(&|issue| issue.parent.as_deref() == Some(intake.as_str()));
    pick(&harness, Pill::Assignee, "Riley Quinn");
    check(&|issue| issue.assignee.as_deref() == Some(RILEY_ID));
    pick(&harness, Pill::Label, "ui");
    check(&|issue| issue.labels.iter().any(|label| label == "ui"));
    pick(&harness, Pill::Priority, "High");
    check(&|issue| issue.priority.as_deref() == Some("High"));
    pick(&harness, Pill::Status, "In Review");
    check(&|issue| issue.status == "In Review");
    pick(&harness, Pill::Assignee, "Riley Quinn");
    pick(&harness, Pill::Assignee, "Sam Rivera");
    check(&|issue| matches!(issue.assignee.as_deref(), Some(RILEY_ID | SAM_ID)));
    pick(&harness, Pill::Label, "ui");
    pick(&harness, Pill::Priority, "High");
    check(&|issue| {
        issue.labels.iter().any(|label| label == "ui") && issue.priority.as_deref() == Some("High")
    });

    after_pause(&harness);
    assert_eq!(sent(&fake), before);
}

#[test]
fn every_widening_brings_back_the_held_rows_with_nothing_sent() {
    let (fake, harness) = opened();
    let before = sent(&fake);
    type_text(&harness, "issue 2");
    choose_type(&harness, "Bug");
    pick(&harness, Pill::Assignee, "Ana Ruiz");
    pick(&harness, Pill::Assignee, "Riley Quinn");
    let set = |issue: &IssueRec| text_in(issue, "issue 2") && issue.issue_type == "Bug";
    assert_shows(&fake, &harness, &OPEN, |issue| {
        set(issue) && matches!(issue.assignee.as_deref(), Some(MANAGER_ID | RILEY_ID))
    });

    pick(&harness, Pill::Assignee, "Riley Quinn");
    assert_shows(&fake, &harness, &OPEN, |issue| set(issue) && mine(issue));
    pick(&harness, Pill::Assignee, "Ana Ruiz");
    assert_shows(&fake, &harness, &OPEN, set);
    type_text(&harness, "");
    assert_shows(&fake, &harness, &OPEN, |issue| issue.issue_type == "Bug");
    all_types(&harness);
    assert_shows(&fake, &harness, &OPEN, |_| true);

    after_pause(&harness);
    assert_eq!(sent(&fake), before);
}

#[test]
fn a_whole_project_opens_counting_and_ends_exact_with_no_count_request() {
    let fake = world();
    let second = page_of(&fake, GroupKind::ToDo, WHOLE, 2);
    let harness = signed_in_to(&fake);

    select_project(&harness, WHOLE);
    harness.settle_until(|_| listed(&harness, GroupKind::ToDo).len() == 100);
    harness.settle();

    let todo = group_of(&harness, GroupKind::ToDo);
    assert_eq!(todo.foot, Some(GroupFoot::Loading));
    assert_eq!(todo.head.count_text, copy::COUNTING);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::COUNTING));
    assert!(toolbar_view(&harness).count_quiet);
    assert_eq!(counts_of(&fake, WHOLE), vec![]);

    second.release();
    await_count(&harness, &copy::exact_issues(300));

    assert_shows(&fake, &harness, &OPEN, |_| true);
    assert_eq!(group_of(&harness, GroupKind::ToDo).head.count_text, "260");
    assert_eq!(
        group_of(&harness, GroupKind::InProgress).head.count_text,
        "40"
    );
    assert_eq!(counts_of(&fake, WHOLE), vec![]);
}

#[test]
fn a_change_while_pages_arrive_narrows_on_screen_and_the_run_goes_on() {
    let fake = world();
    let second = page_of(&fake, GroupKind::ToDo, WHOLE, 2);
    let third = page_of(&fake, GroupKind::ToDo, WHOLE, 3);
    let harness = signed_in_to(&fake);
    select_project(&harness, WHOLE);
    harness.settle_until(|_| listed(&harness, GroupKind::ToDo).len() == 100);
    harness.settle();
    let landed = listed(&harness, GroupKind::ToDo);
    let passing = held(&fake, WHOLE, GroupKind::ToDo, mine);

    pick(&harness, Pill::Assignee, "Ana Ruiz");
    type_text(&harness, "issue");
    after_pause(&harness);

    let narrowed = listed(&harness, GroupKind::ToDo);
    assert!(!narrowed.is_empty() && narrowed.len() < 100, "{narrowed:?}");
    assert!(
        narrowed
            .iter()
            .all(|key| landed.contains(key) && passing.contains(key))
    );
    let todo = group_of(&harness, GroupKind::ToDo);
    assert!(!todo.dimmed);
    assert_eq!(todo.head.count_text, copy::COUNTING);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::COUNTING));

    second.release();
    harness.settle_until(|_| listed(&harness, GroupKind::ToDo).len() > narrowed.len());
    harness.settle();
    assert!(
        listed(&harness, GroupKind::ToDo)
            .iter()
            .all(|key| passing.contains(key))
    );
    assert_eq!(
        group_of(&harness, GroupKind::ToDo).head.count_text,
        copy::COUNTING
    );
    third.release();
    harness.settle_until(|_| view_count(&harness).as_deref() != Some(copy::COUNTING));
    harness.settle();

    assert_shows(&fake, &harness, &OPEN, mine);
    clear(&harness);
    assert_shows(&fake, &harness, &OPEN, |_| true);
    let open = unfiltered(&harness, WHOLE, GroupKind::ToDo);
    assert_eq!(
        searches(&fake, WHOLE, GroupKind::ToDo),
        [open.clone(), open.clone(), open]
    );
    assert_eq!(counts_of(&fake, WHOLE), vec![]);
}

fn long_run(to_do: usize, progress: usize) -> (FakeJira, CoreHarness) {
    let shape = scenario::LargeShape {
        progress,
        ..scenario::LargeShape::new(to_do + progress, to_do + progress)
    };
    shaped(BIG, shape)
}

fn assert_one_count_of_the_unfiltered(fake: &FakeJira, harness: &CoreHarness, kind: GroupKind) {
    let counted = counts_of(fake, BIG);
    assert_eq!(counted.len(), 1, "{counted:?}");
    let jql = unfiltered(harness, BIG, kind);
    assert!(jql.starts_with(&counted[0].detail), "{counted:?} {jql}");
}

fn type_clause(harness: &CoreHarness, kind: GroupKind, name: &str) -> String {
    let id = support::type_id(toolbar_view(harness).filters, name);
    ListQuery::of(kind, BIG, &scope(harness), id.as_deref(), "").jql()
}

#[test]
fn a_run_that_ends_with_a_token_counts_and_asks_jira_for_that_group_alone() {
    let (fake, harness) = long_run(1_001, 20);
    let tenth = page_of(&fake, GroupKind::ToDo, BIG, 10);
    let count = fake.hold(Call::CountIssues);
    select_project(&harness, BIG);
    harness.settle_until(|_| listed(&harness, GroupKind::ToDo).len() == 900);
    harness.settle();
    choose_type(&harness, "Task");
    after_pause(&harness);
    let filtered = type_clause(&harness, GroupKind::ToDo, "Task");
    let answer = fake.hold_where(Call::SearchToDo, &filtered);
    assert_eq!(counts_of(&fake, BIG), vec![]);
    assert!(!group_of(&harness, GroupKind::ToDo).dimmed);

    tenth.release();
    harness.settle_until(|_| group_of(&harness, GroupKind::ToDo).dimmed);
    after_pause(&harness);

    assert!(group_of(&harness, GroupKind::ToDo).dimmed);
    assert!(!group_of(&harness, GroupKind::InProgress).dimmed);
    let progress = group_of(&harness, GroupKind::InProgress);
    assert_eq!(progress.head.count_text, copy::grouped(progress.rows.len()));
    assert!(progress.rows.len() < 20);
    assert_one_count_of_the_unfiltered(&fake, &harness, GroupKind::ToDo);
    let asked = searches(&fake, BIG, GroupKind::ToDo)
        .into_iter()
        .filter(|jql| *jql == filtered)
        .count();
    assert_eq!(asked, 1);
    count.release();
    harness.settle_until(|_| group_of(&harness, GroupKind::ToDo).head.count_text != copy::COUNTING);
    assert_eq!(
        group_of(&harness, GroupKind::ToDo).head.count_text,
        copy::about(1_001)
    );
    answer.release();
    harness.settle_until(|_| !group_of(&harness, GroupKind::ToDo).dimmed);
}

#[test]
fn a_run_that_ends_with_a_token_reads_counting_then_about_n() {
    let (fake, harness) = long_run(1_001, 0);
    let count = fake.hold(Call::CountIssues);
    select_project(&harness, BIG);
    harness.settle_until(|_| listed(&harness, GroupKind::ToDo).len() == 1_000);
    harness.settle();

    assert_eq!(
        group_of(&harness, GroupKind::ToDo).head.count_text,
        copy::COUNTING
    );
    assert_eq!(counts_of(&fake, BIG).len(), 1);
    count.release();
    harness.settle_until(|_| view_count(&harness).as_deref() != Some(copy::COUNTING));
    harness.settle();

    assert_eq!(
        group_of(&harness, GroupKind::ToDo).head.count_text,
        copy::about(1_001)
    );
    assert_eq!(view_count(&harness), Some(copy::about_issues(1_001)));
}

#[test]
fn exactly_a_thousand_with_no_token_is_whole_and_one_more_is_cut_off() {
    let (fake, harness) = long_run(1_000, 0);
    select_project(&harness, BIG);
    await_count(&harness, &copy::exact_issues(1_000));
    let before = sent(&fake);

    choose_type(&harness, "Task");
    after_pause(&harness);

    assert_eq!(sent(&fake), before);
    let todo = group_of(&harness, GroupKind::ToDo);
    assert!(!todo.dimmed);
    assert_eq!(todo.head.count_text, copy::grouped(todo.rows.len()));

    let (fake, harness) = long_run(1_001, 0);
    select_project(&harness, BIG);
    await_count(&harness, &copy::about_issues(1_001));
    choose_type(&harness, "Task");
    after_pause(&harness);
    let filtered = type_clause(&harness, GroupKind::ToDo, "Task");
    assert!(searches(&fake, BIG, GroupKind::ToDo).contains(&filtered));
}

#[test]
fn a_cut_off_group_whose_load_more_ends_with_no_token_narrows_on_screen() {
    let (fake, harness) = long_run(1_001, 0);
    select_project(&harness, BIG);
    await_count(&harness, &copy::about_issues(1_001));

    harness.send(Intent::LoadMore {
        list: ListId::Issues(GroupKind::ToDo),
    });
    await_count(&harness, &copy::exact_issues(1_001));
    let before = sent(&fake);
    choose_type(&harness, "Task");
    after_pause(&harness);

    assert_eq!(sent(&fake), before);
    let todo = group_of(&harness, GroupKind::ToDo);
    assert!(!todo.dimmed);
    assert_eq!(todo.head.count_text, copy::grouped(todo.rows.len()));
}

#[test]
fn a_filter_never_draws_a_jira_state_and_a_group_with_no_row_leaves_or_says_so() {
    let (fake, harness) = opened();
    harness.send(Intent::ToggleShowDone);
    await_count(&harness, &copy::exact_issues(330));
    let before = sent(&fake);

    pick(&harness, Pill::Status, "To Do");
    assert_eq!(
        support::group_names(&harness),
        [group_name(GroupKind::ToDo)]
    );
    assert_eq!(count_now(&harness), Some(copy::exact_issues(260)));
    clear(&harness);

    pick(&harness, Pill::Status, "In Review");
    let todo = group_of(&harness, GroupKind::ToDo);
    assert_eq!(
        todo.foot,
        Some(GroupFoot::NoMatch {
            line: copy::NO_MATCH.to_owned()
        })
    );
    assert_eq!(shown_group(&harness, GroupKind::Done), None);
    assert_quiet(&harness);
    clear(&harness);

    type_text(&harness, "zzzz");
    let IssuesState::NoMatch {
        line, search_whole, ..
    } = issues_view(&harness).state
    else {
        panic!("expected the view's empty state");
    };
    assert_eq!(line, copy::NO_MATCH);
    assert!(!search_whole);
    assert!(toolbar_view(&harness).filters.clear.is_some());
    assert_eq!(count_now(&harness), Some(copy::exact_issues(0)));

    after_pause(&harness);
    assert_eq!(sent(&fake), before);
}

fn offers_the_whole_project(harness: &CoreHarness) -> bool {
    match issues_view(harness).state {
        IssuesState::NoMatch { search_whole, .. } => search_whole,
        other => panic!("expected the view's empty state, got {other:?}"),
    }
}

#[test]
fn search_the_whole_project_keeps_the_text_drops_the_rest_and_sends_nothing() {
    let (fake, harness) = opened();
    harness.send(Intent::ToggleShowDone);
    await_count(&harness, &copy::exact_issues(330));
    let before = sent(&fake);
    type_text(&harness, "claims");
    choose_type(&harness, "Task");
    pick(&harness, Pill::Assignee, "Sam Rivera");
    assert!(offers_the_whole_project(&harness));

    harness.send(Intent::SearchWholeProject);

    let filters = toolbar_view(&harness).filters;
    assert_eq!(filters.text, "claims");
    assert_eq!(
        filters.types.iter().find(|chip| chip.selected).unwrap().id,
        None
    );
    assert!(toolbar_view(&harness).show_done.on);
    assert_shows(&fake, &harness, &KINDS, |issue| text_in(issue, "claims"));
    assert_eq!(count_now(&harness), Some(copy::exact_issues(1)));
    after_pause(&harness);
    assert_eq!(sent(&fake), before);
}

#[test]
fn search_the_whole_project_is_offered_only_with_text_and_another_filter() {
    let (_fake, harness) = opened();

    type_text(&harness, "zzzz");
    assert!(!offers_the_whole_project(&harness));
    type_text(&harness, "   ");
    choose_type(&harness, "Bug");
    pick(&harness, Pill::Assignee, "Sam Rivera");
    assert!(!offers_the_whole_project(&harness));
    type_text(&harness, "zzzz");
    assert!(offers_the_whole_project(&harness));
    all_types(&harness);
    assert!(offers_the_whole_project(&harness));
}

#[test]
fn the_counts_tooltip_keeps_release_ones_echo_while_the_view_is_whole() {
    let (_fake, harness) = opened();

    type_text(&harness, "claims");
    choose_type(&harness, "Bug");

    let filters = toolbar_view(&harness).filters;
    let echo = filters.jql.unwrap();
    assert!(echo.contains("claims") && echo.contains("Bug"), "{echo}");
    assert_eq!(echo.lines().count(), 1, "{echo}");
    assert_eq!(filters.jql_note, None);
}

#[test]
fn show_done_reads_done_unfiltered_and_applies_the_filters_when_it_lands() {
    let (fake, harness) = opened();
    choose_type(&harness, "Task");
    let page = page_of(&fake, GroupKind::Done, WHOLE, 1);
    let before = sent(&fake);

    harness.send(Intent::ToggleShowDone);

    let toolbar = toolbar_view(&harness);
    assert!(toolbar.show_done.pending && toolbar.show_done.enabled);
    assert_eq!(toolbar.count.as_deref(), Some(copy::COUNTING));
    let done = group_of(&harness, GroupKind::Done);
    assert_eq!(done.foot, Some(GroupFoot::Loading));
    assert_eq!(done.head.count_text, copy::COUNTING);
    for kind in OPEN {
        assert!(!group_of(&harness, kind).dimmed);
    }

    type_text(&harness, "issue 3");
    let set = |issue: &IssueRec| issue.issue_type == "Task" && text_in(issue, "issue 3");
    for kind in OPEN {
        assert_eq!(listed(&harness, kind), held(&fake, WHOLE, kind, set));
    }
    after_pause(&harness);
    assert_eq!(sent(&fake), before + 1);
    let jql = unfiltered(&harness, WHOLE, GroupKind::Done);
    assert_eq!(searches(&fake, WHOLE, GroupKind::Done), [jql]);

    page.release();
    harness.settle_until(|_| view_count(&harness).as_deref() != Some(copy::COUNTING));
    harness.settle();

    assert!(!toolbar_view(&harness).show_done.pending);
    assert_shows(&fake, &harness, &KINDS, set);
    clear(&harness);
    assert_shows(&fake, &harness, &KINDS, |_| true);
    after_pause(&harness);
    assert_eq!(sent(&fake), before + 1);
}

#[test]
fn a_done_run_that_ends_with_a_token_counts_and_asks_jira_for_done_alone() {
    let shape = scenario::LargeShape {
        progress: 10,
        recent: 1_001,
        ..scenario::LargeShape::new(30, 1_031)
    };
    let (fake, harness) = shaped(BIG, shape);
    select_project(&harness, BIG);
    await_count(&harness, &copy::exact_issues(30));
    choose_type(&harness, "Task");
    let filtered = type_clause(&harness, GroupKind::Done, "Task");
    let answer = fake.hold_where(Call::Search, &filtered);

    harness.send(Intent::ToggleShowDone);
    harness
        .settle_until(|_| shown_group(&harness, GroupKind::Done).is_some_and(|group| group.dimmed));
    after_pause(&harness);

    assert!(group_of(&harness, GroupKind::Done).dimmed);
    for kind in OPEN {
        assert!(!group_of(&harness, kind).dimmed);
    }
    assert_one_count_of_the_unfiltered(&fake, &harness, GroupKind::Done);
    assert_eq!(
        group_of(&harness, GroupKind::Done).head.count_text,
        copy::about(1_001)
    );
    let asked = searches(&fake, BIG, GroupKind::Done)
        .into_iter()
        .filter(|jql| *jql == filtered)
        .count();
    assert_eq!(asked, 1);
    answer.release();
    harness.settle_until(|_| !group_of(&harness, GroupKind::Done).dimmed);
}

#[test]
fn a_failed_done_read_leaves_the_open_groups_exact_and_try_again_makes_the_view_whole() {
    let (fake, harness) = opened();
    choose_type(&harness, "Task");
    fake.list_fault(ListFault::PageFails {
        group: FakeGroup::Done,
        project: WHOLE.to_owned(),
        page: 1,
    });

    harness.send(Intent::ToggleShowDone);
    harness.settle_until(|_| {
        shown_group(&harness, GroupKind::Done)
            .is_some_and(|group| matches!(group.foot, Some(GroupFoot::Failed { .. })))
    });
    harness.settle();

    let task = |issue: &IssueRec| issue.issue_type == "Task";
    let open: usize = OPEN
        .iter()
        .map(|&kind| held(&fake, WHOLE, kind, task).len())
        .sum();
    assert_eq!(view_count(&harness), Some(copy::exact_issues(open)));
    let before = sent(&fake);
    type_text(&harness, "issue 3");
    for kind in OPEN {
        let set = |issue: &IssueRec| task(issue) && text_in(issue, "issue 3");
        assert_eq!(listed(&harness, kind), held(&fake, WHOLE, kind, set));
        assert!(shown_group(&harness, kind).is_none_or(|group| !group.dimmed));
    }
    after_pause(&harness);
    assert_eq!(sent(&fake), before);

    fake.clear_list_faults();
    harness.send(Intent::RetryList {
        list: ListId::Issues(GroupKind::Done),
    });
    harness.settle_until(|_| view_count(&harness).as_deref() != Some(copy::COUNTING));
    harness.settle();

    let jql = unfiltered(&harness, WHOLE, GroupKind::Done);
    assert_eq!(searches(&fake, WHOLE, GroupKind::Done), [jql.clone(), jql]);
    assert_shows(&fake, &harness, &KINDS, |issue| {
        task(issue) && text_in(issue, "issue 3")
    });
}

#[test]
fn show_done_off_drops_done_and_sends_nothing_also_while_it_reads() {
    let (fake, harness) = opened();
    choose_type(&harness, "Task");
    let task = |issue: &IssueRec| issue.issue_type == "Task";
    harness.send(Intent::ToggleShowDone);
    harness.settle();
    let before = sent(&fake);

    harness.send(Intent::ToggleShowDone);
    after_pause(&harness);

    assert_eq!(shown_group(&harness, GroupKind::Done), None);
    assert_shows(&fake, &harness, &OPEN, task);
    assert_eq!(sent(&fake), before);

    let (fake, harness) = opened();
    choose_type(&harness, "Task");
    let page = page_of(&fake, GroupKind::Done, WHOLE, 1);
    harness.send(Intent::ToggleShowDone);
    let before = sent(&fake);
    harness.send(Intent::ToggleShowDone);
    page.release();
    after_pause(&harness);

    assert_eq!(shown_group(&harness, GroupKind::Done), None);
    assert_shows(&fake, &harness, &OPEN, task);
    assert_eq!(sent(&fake), before);
}

fn create(harness: &CoreHarness, kind: &str, summary: &str) {
    harness.send(Intent::OpenCreate);
    harness.settle_until(|_| support::create::dialog(harness).types.len() > 1);
    choose_create_type(harness, kind);
    type_summary(harness, summary);
    submit(harness);
    harness.settle_until(|_| !support::create::dialog_open(harness));
    harness.settle();
}

#[test]
fn a_create_leaves_the_view_whole_and_a_missed_row_waits_hidden() {
    let (fake, harness) = opened();
    choose_type(&harness, "Task");
    let task = |issue: &IssueRec| issue.issue_type == "Task";

    create(&harness, "Task", "Created task");
    assert_shows(&fake, &harness, &OPEN, task);
    create(&harness, "Story", "Created story");
    assert_shows(&fake, &harness, &OPEN, task);
    let before = sent(&fake);
    all_types(&harness);

    assert_shows(&fake, &harness, &OPEN, |_| true);
    assert_eq!(count_now(&harness), Some(copy::exact_issues(302)));
    after_pause(&harness);
    assert_eq!(sent(&fake), before);
}

#[test]
fn a_create_into_a_whole_group_of_a_thousand_keeps_it_whole() {
    let (fake, harness) = long_run(1_000, 0);
    select_project(&harness, BIG);
    await_count(&harness, &copy::exact_issues(1_000));

    create(&harness, "Task", "One more");
    assert_eq!(group_of(&harness, GroupKind::ToDo).head.count_text, "1,001");
    let before = sent(&fake);
    choose_type(&harness, "Task");
    after_pause(&harness);

    assert_eq!(sent(&fake), before);
    assert!(!group_of(&harness, GroupKind::ToDo).dimmed);
}

#[test]
fn refresh_rereads_a_whole_view_unfiltered_and_keeps_its_exact_counts() {
    let (fake, harness) = opened();
    choose_type(&harness, "Task");
    create(&harness, "Story", "Hidden story");
    fake.with_world(|world| {
        world.add_issue(WHOLE, "Task", "Added meanwhile", "To Do", "High");
    });
    let rows = listed(&harness, GroupKind::ToDo);
    let count = view_count(&harness);
    let held_page = page_of(&fake, GroupKind::ToDo, WHOLE, 1);
    let to_do_before = searches(&fake, WHOLE, GroupKind::ToDo).len();

    harness.send(Intent::Refresh);
    harness.settle_until(|_| searches(&fake, WHOLE, GroupKind::ToDo).len() > to_do_before);
    harness.settle();

    assert_eq!(toolbar_view(&harness).indicator, Indicator::Refreshing);
    assert_eq!(listed(&harness, GroupKind::ToDo), rows);
    assert_eq!(view_count(&harness), count);
    assert_quiet(&harness);
    harness.send(Intent::Refresh);
    type_text(&harness, "meanwhile");
    assert_eq!(listed(&harness, GroupKind::ToDo), Vec::<String>::new());

    held_page.release();
    harness.settle_until(|_| toolbar_view(&harness).indicator == Indicator::Updated);
    harness.settle();

    let set = |issue: &IssueRec| issue.issue_type == "Task" && text_in(issue, "meanwhile");
    assert_shows(&fake, &harness, &OPEN, set);
    clear(&harness);
    assert_shows(&fake, &harness, &OPEN, |_| true);
    let jql = unfiltered(&harness, WHOLE, GroupKind::ToDo);
    let again = &searches(&fake, WHOLE, GroupKind::ToDo)[to_do_before..];
    assert_eq!(again, [jql.clone(), jql.clone(), jql]);
    assert_eq!(counts_of(&fake, WHOLE), vec![]);
}

#[test]
fn a_failed_refresh_shows_the_banner_over_the_narrowed_rows() {
    let (fake, harness) = opened();
    choose_type(&harness, "Task");
    let rows = listed(&harness, GroupKind::ToDo);
    fake.refuse_next_on(Call::Search, WHOLE, 503);

    harness.send(Intent::Refresh);
    harness.settle_until(|_| toolbar_view(&harness).indicator == Indicator::RefreshFailed);
    harness.settle();

    let line = copy::issues_failure_line(&JiraError::status(503, Vec::new()));
    let IssuesState::Groups { banner, .. } = issues_view(&harness).state else {
        panic!("expected the groups");
    };
    assert_eq!(banner, Some(copy::refresh_banner(&line)));
    assert_eq!(listed(&harness, GroupKind::ToDo), rows);
}

#[test]
fn a_whole_view_stays_narrowed_through_a_re_read_for_changed_or_unread_types() {
    let changed: [fn(&FakeJira); 2] = [
        |fake| fake.offer_only(WHOLE, &["Task", "Story"]),
        |fake| fake.refuse_next_on(Call::CreatableTypes, WHOLE, 503),
    ];
    let again: [fn(&CoreHarness); 2] = [
        |harness| harness.send(Intent::Refresh),
        |harness| {
            for view in [ViewKind::Epics, ViewKind::Issues] {
                harness.send(Intent::ShowView { view });
            }
        },
    ];
    for (case, (change, read_again)) in changed
        .into_iter()
        .flat_map(|change| again.map(|read_again| (change, read_again)))
        .enumerate()
    {
        let (fake, harness) = opened();
        type_text(&harness, "issue 1");
        let rows = listed(&harness, GroupKind::ToDo);
        let to_do = |text: &str| held(&fake, WHOLE, GroupKind::ToDo, |issue| text_in(issue, text));
        change(&fake);
        fake.refuse_next_on(Call::SearchToDo, WHOLE, 503);
        let held_page = page_of(&fake, GroupKind::ToDo, WHOLE, 1);
        let before = searches(&fake, WHOLE, GroupKind::ToDo).len();

        read_again(&harness);
        harness.settle_until(|_| searches(&fake, WHOLE, GroupKind::ToDo).len() > before);
        harness.settle();

        assert_eq!(listed(&harness, GroupKind::ToDo), rows, "{case}");
        assert_quiet(&harness);
        type_text(&harness, "issue 2");
        after_pause(&harness);
        assert_eq!(
            listed(&harness, GroupKind::ToDo),
            to_do("issue 2"),
            "{case}"
        );
        assert_eq!(
            group_of(&harness, GroupKind::ToDo).head.count_text,
            copy::grouped(to_do("issue 2").len()),
            "{case}"
        );
        assert_quiet(&harness);

        held_page.release();
        harness.settle_until(|_| toolbar_view(&harness).indicator == Indicator::RefreshFailed);
        harness.settle();

        assert_eq!(toolbar_view(&harness).indicator, Indicator::RefreshFailed);
        assert_eq!(
            listed(&harness, GroupKind::ToDo),
            to_do("issue 2"),
            "{case}"
        );
        clear(&harness);
        assert_eq!(listed(&harness, GroupKind::ToDo).len(), 260, "{case}");
        let sent_since = searches(&fake, WHOLE, GroupKind::ToDo).len() - before;
        assert_eq!(sent_since, 1, "{case}");
    }
}

#[test]
fn a_type_added_since_the_list_was_read_is_asked_of_jira() {
    for failed in [false, true] {
        let fake = world();
        fake.offer_only(WHOLE, &["Task", "Story"]);
        let harness = signed_in_to(&fake);
        select_project(&harness, WHOLE);
        harness
            .settle_until(|_| count_now(&harness).is_some_and(|count| count.ends_with("issues")));
        harness.settle();
        fake.offer_only(WHOLE, &["Task", "Story", "Bug"]);
        if failed {
            fake.refuse_next_on(Call::SearchToDo, WHOLE, 503);
        }
        let held_page = page_of(&fake, GroupKind::ToDo, WHOLE, 1);
        let before = searches(&fake, WHOLE, GroupKind::ToDo).len();
        harness.send(Intent::Refresh);
        harness.settle_until(|_| searches(&fake, WHOLE, GroupKind::ToDo).len() > before);
        harness.settle();
        let mut held_page = Some(held_page);
        if failed {
            if let Some(page) = held_page.take() {
                page.release();
            }
            harness.settle_until(|_| toolbar_view(&harness).indicator == Indicator::RefreshFailed);
            harness.settle();
        }

        choose_type(&harness, "Bug");
        after_pause(&harness);
        harness.settle();

        if let Some(page) = held_page {
            page.release();
        }
        harness.settle();
        let sent = searches(&fake, WHOLE, GroupKind::ToDo);
        let asked = sent.len() - before;
        assert_eq!(asked, 2, "{failed} {sent:?}");
        let bugs = held(&fake, WHOLE, GroupKind::ToDo, |issue| {
            issue.issue_type == "Bug"
        });
        harness.settle_until(|_| listed(&harness, GroupKind::ToDo) == bugs);
        assert_eq!(listed(&harness, GroupKind::ToDo), bugs, "{failed}");
        assert_ne!(bugs, Vec::<String>::new());
    }
}

#[test]
fn every_change_of_every_control_leaves_the_request_log_alone() {
    let (fake, harness) = opened();
    harness.send(Intent::ToggleShowDone);
    await_count(&harness, &copy::exact_issues(330));
    let before = sent(&fake);

    type_text(&harness, "issue");
    for name in ["Bug", "Story", "Task", "All types"] {
        choose_type(&harness, name);
        assert_quiet(&harness);
    }
    for (pill, value) in [
        (Pill::Epic, "Intake form v3"),
        (Pill::Assignee, "Ana Ruiz"),
        (Pill::Label, "ui"),
        (Pill::Priority, "High"),
        (Pill::Status, "To Do"),
    ] {
        pick(&harness, pill, value);
        assert_quiet(&harness);
    }
    harness.send(Intent::SetLabelMode {
        mode: j4m_core::snapshot::LabelMode::All,
    });
    assert_quiet(&harness);
    clear(&harness);
    type_text(&harness, "claims");
    choose_type(&harness, "Task");
    pick(&harness, Pill::Assignee, "Sam Rivera");
    harness.send(Intent::SearchWholeProject);
    harness.send(Intent::ToggleShowDone);
    after_pause(&harness);

    assert_eq!(sent(&fake), before);
}

#[test]
fn a_group_left_during_its_run_is_read_again_unfiltered_on_return() {
    let fake = world();
    let second = page_of(&fake, GroupKind::ToDo, WHOLE, 2);
    let harness = signed_in_to(&fake);
    select_project(&harness, WHOLE);
    harness.settle_until(|_| listed(&harness, GroupKind::ToDo).len() == 100);
    harness.settle();
    choose_type(&harness, "Task");
    let rows = listed(&harness, GroupKind::ToDo);
    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    second.release();
    harness.settle();
    let first = page_of(&fake, GroupKind::ToDo, WHOLE, 1);
    let before = searches(&fake, WHOLE, GroupKind::ToDo).len();

    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle_until(|_| searches(&fake, WHOLE, GroupKind::ToDo).len() > before);
    after_pause(&harness);

    assert_eq!(listed(&harness, GroupKind::ToDo), rows);
    assert!(!group_of(&harness, GroupKind::ToDo).dimmed);
    first.release();
    await_count_of_tasks(&fake, &harness);
    let jql = unfiltered(&harness, WHOLE, GroupKind::ToDo);
    assert!(
        searches(&fake, WHOLE, GroupKind::ToDo)
            .iter()
            .all(|asked| *asked == jql)
    );
    assert_eq!(counts_of(&fake, WHOLE), vec![]);
}

fn await_count_of_tasks(fake: &FakeJira, harness: &CoreHarness) {
    let task = |issue: &IssueRec| issue.issue_type == "Task";
    let total = OPEN
        .iter()
        .map(|&kind| held(fake, WHOLE, kind, task).len())
        .sum();
    await_count(harness, &copy::exact_issues(total));
}

#[test]
fn no_token_or_issue_data_reaches_the_log_through_a_whole_view() {
    let log = captured_log();
    let (fake, harness) = opened();
    type_text(&harness, "claims");
    choose_type(&harness, "Task");
    pick(&harness, Pill::Assignee, "Sam Rivera");
    harness.send(Intent::SearchWholeProject);
    harness.send(Intent::ToggleShowDone);
    harness.settle();
    create(&harness, "Task", "Secret summary");
    harness.send(Intent::Refresh);
    harness.settle();
    fake.refuse_next_on(Call::Search, WHOLE, 503);
    harness.send(Intent::Refresh);
    harness.settle();

    assert_token_stays_out(&harness, log.path());
    let logged = std::fs::read_to_string(log.path()).unwrap();
    for secret in ["claims", "Large issue", "Secret summary", "Sam Rivera"] {
        assert!(!logged.contains(secret), "{secret}");
    }
}
