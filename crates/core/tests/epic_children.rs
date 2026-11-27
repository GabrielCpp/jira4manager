#![allow(clippy::unwrap_used)]

use j4m_core::snapshot::{Category, ChildrenView, Indicator, PaneBody, ProgressView, ViewKind};
use j4m_core::test_support::{CoreHarness, epics_open};
use j4m_core::{Intent, copy};
use jira_api::fake::{Call, FakeJira, scenarios};
use jira_api::{IssueQuery, JiraError, Scope};
use support::epics::{
    child_rows, children, choose_epic, counted, description_shown, epic_keys, epic_pane,
    opened_epic, progress, refresh, selected_epic, sync, toggle_done,
};
use support::{main_view, requests_to, select_project};

mod support;

fn open_case() -> (FakeJira, scenarios::CaseEpics, CoreHarness) {
    let fake = FakeJira::mockup_world();
    let epics = scenarios::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");
    (fake, epics, harness)
}

fn number(key: &str) -> u32 {
    key.rsplit_once('-').unwrap().1.parse().unwrap()
}

fn add_child(fake: &FakeJira, parent: &str, status: &str) -> String {
    fake.with_world(|world| {
        let key = world.add_issue("CASE", "Task", "A later child", status, "Low");
        world.issue_mut(&key).unwrap().parent = Some(parent.to_string());
        key
    })
}

fn child_keys(harness: &CoreHarness) -> Vec<String> {
    child_rows(harness).into_iter().map(|row| row.key).collect()
}

#[test]
fn choosing_an_epic_opens_it_and_another_replaces_it() {
    let (_fake, epics, harness) = open_case();

    choose_epic(&harness, &epics.with_children);

    let pane = epic_pane(&harness);
    assert_eq!(pane.title.as_deref(), Some("Intake form v3"));
    assert_eq!(pane.crumb.project, "Case Platform");
    assert_eq!(pane.crumb.issue_type.as_deref(), Some("Epic"));
    assert!(description_shown(&harness));
    assert_eq!(selected_epic(&harness), Some(epics.with_children.clone()));
    choose_epic(&harness, &epics.to_do);
    assert_eq!(epic_pane(&harness).title.as_deref(), Some("Review queue"));
    assert_eq!(main_view(&harness).view, ViewKind::Epics);
    assert_eq!(main_view(&harness).pane, Some(epic_pane(&harness)));
}

#[test]
fn closing_the_pane_keeps_the_project_and_the_selection() {
    let (_fake, epics, harness) = open_case();
    choose_epic(&harness, &epics.to_do);

    harness.send(Intent::ClosePane);

    assert!(opened_epic(&main_view(&harness)).is_none());
    assert_eq!(selected_epic(&harness), Some(epics.to_do));
    assert_eq!(main_view(&harness).header.unwrap().key, "CASE");
}

#[test]
fn collapsing_the_selected_epics_group_clears_the_selection() {
    let (_fake, epics, harness) = open_case();
    choose_epic(&harness, &epics.to_do);
    harness.send(Intent::ClosePane);
    let group = support::epics::groups(&harness)
        .into_iter()
        .find(|group| group.head.category == Category::ToDo)
        .unwrap();

    harness.send(Intent::ToggleGroup { id: group.head.id });

    harness.send(Intent::OpenHighlighted);
    assert!(opened_epic(&main_view(&harness)).is_none());
    harness.send(Intent::HighlightNext);
    assert_eq!(
        selected_epic(&harness),
        Some(epic_keys(&harness)[0].clone())
    );
}

fn to_do_group(harness: &CoreHarness) -> String {
    support::epics::groups(harness)
        .into_iter()
        .find(|group| group.head.category == Category::ToDo)
        .unwrap()
        .head
        .id
}

#[test]
fn closing_the_pane_over_a_collapsed_group_keeps_the_selection() {
    let (_fake, epics, harness) = open_case();
    choose_epic(&harness, &epics.to_do);
    let group = to_do_group(&harness);
    harness.send(Intent::ToggleGroup { id: group.clone() });

    harness.send(Intent::ClosePane);
    harness.send(Intent::OpenHighlighted);
    assert!(opened_epic(&main_view(&harness)).is_none());
    refresh(&harness);
    harness.send(Intent::ToggleGroup { id: group });

    assert_eq!(selected_epic(&harness), Some(epics.to_do));
}

#[test]
fn closing_the_pane_of_a_hidden_done_epic_keeps_the_selection() {
    let (_fake, epics, harness) = open_case();
    toggle_done(&harness);
    choose_epic(&harness, &epics.done[0]);
    toggle_done(&harness);

    harness.send(Intent::ClosePane);
    toggle_done(&harness);

    assert_eq!(selected_epic(&harness), Some(epics.done[0].clone()));
}

#[test]
fn hiding_the_selected_done_epic_with_the_pane_closed_clears_the_selection() {
    let (_fake, epics, harness) = open_case();
    toggle_done(&harness);
    choose_epic(&harness, &epics.done[0]);
    harness.send(Intent::ClosePane);

    toggle_done(&harness);
    toggle_done(&harness);

    assert_eq!(selected_epic(&harness), None);
}

#[test]
fn the_highlight_moves_through_the_rows_and_enter_opens_the_selected_one() {
    let (_fake, _, harness) = open_case();
    let keys = epic_keys(&harness);
    for intent in [
        Intent::HighlightNext,
        Intent::HighlightNext,
        Intent::HighlightNext,
        Intent::HighlightPrevious,
    ] {
        harness.send(intent);
    }
    assert_eq!(selected_epic(&harness), Some(keys[1].clone()));
    assert!(opened_epic(&main_view(&harness)).is_none());

    harness.send(Intent::OpenHighlighted);
    assert_eq!(epic_pane(&harness).key, keys[1]);

    harness.send(Intent::HighlightNext);
    assert_eq!(epic_pane(&harness).key, keys[2]);
}

#[test]
fn the_section_loads_with_the_description_shown_and_no_empty_text() {
    let (fake, epics, harness) = open_case();
    let held = fake.hold(Call::SearchChildren);

    choose_epic(&harness, &epics.childless);

    assert_eq!(children(&harness), ChildrenView::Loading);
    assert!(description_shown(&harness));
    held.release();
    harness.settle();
    assert_eq!(
        children(&harness),
        ChildrenView::Empty(copy::NO_CHILDREN.to_string())
    );
}

#[test]
fn children_run_by_category_then_key_number_and_stay_in_the_project() {
    let (fake, epics, harness) = open_case();
    let late_to_do = add_child(&fake, &epics.with_children, "To Do");
    fake.with_world(|world| {
        world.issue_mut(&epics.children[2]).unwrap().status = "Done".to_string();
    });

    choose_epic(&harness, &epics.with_children);

    assert_eq!(
        child_keys(&harness),
        [
            epics.children[1].clone(),
            epics.children[0].clone(),
            late_to_do.clone(),
            epics.children[2].clone(),
        ]
    );
    assert!(number(&epics.children[0]) < number(&late_to_do));
    assert!(!child_keys(&harness).contains(&epics.foreign_child));
    assert!(!child_keys(&harness).contains(&epics.standard[3]));
    let ChildrenView::Listed {
        progress: section,
        rows,
        notice,
    } = children(&harness)
    else {
        panic!("expected rows");
    };
    assert_eq!(section, Some(counted(1, 1, 4)));
    assert_eq!(progress(&harness, &epics.with_children), counted(1, 1, 4));
    assert_eq!(notice, None);
    assert_eq!(rows[0].issue_type.as_deref(), Some("Task"));
    assert_eq!(rows[0].status, "In Progress");
    let sent = &requests_to(&fake, Call::SearchChildren)[0].detail;
    assert_eq!(
        sent,
        &IssueQuery::under(
            "CASE",
            std::slice::from_ref(&epics.with_children),
            Scope::Children
        )
        .jql()
    );
}

#[test]
fn more_than_a_thousand_children_are_capped_with_no_bar() {
    let fake = FakeJira::mockup_world();
    let big = scenarios::epic_with_children(&fake, "CASE", 1200);
    let harness = epics_open(&fake, "CASE");
    harness.settle_until(|_| progress(&harness, &big) != ProgressView::Loading);

    choose_epic(&harness, &big);
    harness.settle_until(|snapshot| {
        matches!(
            &snapshot.screen,
            j4m_core::snapshot::Screen::Main(main)
                if opened_epic(main)
                    .and_then(|pane| pane.epic_parts.as_ref())
                    .is_some_and(|parts| parts.children != Some(ChildrenView::Loading))
        )
    });

    let ChildrenView::Listed {
        progress: section,
        rows,
        notice,
    } = children(&harness)
    else {
        panic!("expected rows");
    };
    assert_eq!(rows.len(), 1000);
    assert_eq!(section, None);
    assert_eq!(notice.as_deref(), Some(copy::CHILDREN_CAP_NOTICE));
    assert_eq!(progress(&harness, &big), ProgressView::CountUnavailable);
}

#[test]
fn a_failed_children_read_keeps_the_description_and_try_again_reads_it_again() {
    let (fake, epics, harness) = open_case();
    fake.refuse_next(Call::SearchChildren, 500);
    choose_epic(&harness, &epics.with_children);
    let failed = ChildrenView::Failed(
        "Jira answered with 500 Internal Server Error: The fake refused this call with 500."
            .to_string(),
    );
    assert_eq!(children(&harness), failed);
    assert!(description_shown(&harness));
    fake.refuse_next(Call::SearchChildren, 500);
    let held = fake.hold(Call::SearchChildren);

    harness.send(Intent::RetryEpicChildren);

    assert_eq!(children(&harness), ChildrenView::Loading);
    held.release();
    harness.settle();
    assert_eq!(children(&harness), failed);
    harness.send(Intent::RetryEpicChildren);
    assert_eq!(child_rows(&harness).len(), 3);
}

#[test]
fn choosing_the_same_epic_reads_only_what_failed() {
    let (fake, epics, harness) = open_case();
    fake.refuse_next(Call::SearchChildren, 500);
    choose_epic(&harness, &epics.with_children);
    let reads = requests_to(&fake, Call::ReadIssue).len();

    choose_epic(&harness, &epics.with_children);

    assert_eq!(child_rows(&harness).len(), 3);
    assert_eq!(requests_to(&fake, Call::ReadIssue).len(), reads);
    let sent = fake.requests().len();
    choose_epic(&harness, &epics.with_children);
    assert_eq!(fake.requests().len(), sent);
}

#[test]
fn a_failed_epic_read_shows_jiras_message_and_try_again_reads_it() {
    let (fake, epics, harness) = open_case();
    fake.fail_next(
        Call::ReadIssue,
        JiraError::status(404, vec!["Issue does not exist.".to_string()]),
    );
    choose_epic(&harness, &epics.with_children);
    assert_eq!(
        epic_pane(&harness).body,
        PaneBody::Failed("HTTP 404: Issue does not exist.".to_string())
    );
    assert_eq!(epic_pane(&harness).title.as_deref(), Some("Intake form v3"));
    assert_eq!(child_rows(&harness).len(), 3);

    harness.send(Intent::RetryIssue);

    assert!(description_shown(&harness));
}

#[test]
fn a_late_pane_answer_does_not_replace_the_next_epic() {
    let (fake, epics, harness) = open_case();
    let read = fake.hold_on(Call::ReadIssue, &epics.with_children);
    let rows = fake.hold(Call::SearchChildren);
    choose_epic(&harness, &epics.with_children);
    choose_epic(&harness, &epics.to_do);

    read.release();
    rows.release();
    harness.settle();

    assert_eq!(epic_pane(&harness).title.as_deref(), Some("Review queue"));
    assert_eq!(
        children(&harness),
        ChildrenView::Empty(copy::NO_CHILDREN.to_string())
    );
}

#[test]
fn a_refresh_reads_the_open_epics_children_behind_the_shown_rows() {
    let (fake, epics, harness) = open_case();
    choose_epic(&harness, &epics.with_children);
    add_child(&fake, &epics.with_children, "Done");
    let reads = requests_to(&fake, Call::ReadIssue).len();
    let held = fake.hold(Call::SearchChildren);

    refresh(&harness);

    assert_eq!(child_rows(&harness).len(), 3);
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    held.release();
    harness.settle();
    assert_eq!(child_rows(&harness).len(), 4);
    assert_eq!(sync(&harness), Some(Indicator::Updated));
    assert_eq!(requests_to(&fake, Call::ReadIssue).len(), reads);
}

#[test]
fn a_refresh_that_fails_on_the_children_keeps_the_rows() {
    let (fake, epics, harness) = open_case();
    choose_epic(&harness, &epics.with_children);
    fake.refuse_next(Call::SearchChildren, 503);

    refresh(&harness);

    assert_eq!(child_rows(&harness).len(), 3);
    assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
}

#[test]
fn a_refresh_sends_again_the_epic_read_that_has_not_answered() {
    let (fake, epics, harness) = open_case();
    let held = fake.hold_on(Call::ReadIssue, &epics.with_children);
    choose_epic(&harness, &epics.with_children);

    refresh(&harness);
    held.release();
    harness.settle();

    assert!(description_shown(&harness));
}

#[test]
fn a_done_epic_hidden_by_the_toggle_keeps_its_pane() {
    let (_fake, epics, harness) = open_case();
    toggle_done(&harness);
    choose_epic(&harness, &epics.done[0]);

    toggle_done(&harness);

    assert_eq!(epic_pane(&harness).key, epics.done[0]);
}

#[test]
fn a_project_switch_closes_the_pane() {
    let (_fake, epics, harness) = open_case();
    choose_epic(&harness, &epics.with_children);

    select_project(&harness, "OPS");

    assert!(opened_epic(&main_view(&harness)).is_none());
    assert_eq!(selected_epic(&harness), None);
}
