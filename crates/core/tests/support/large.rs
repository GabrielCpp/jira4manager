use std::time::Duration;

use j4m_core::jql::ListQuery;
use j4m_core::snapshot::{
    GroupFoot, GroupKind, GroupView, IssuesState, ListId, Pill, RefusedFilterView, ThrottleView,
};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, FakeGroup, FakeJira, Held, ListFault, Recorded};
use jira_api::scenario;

use super::{
    issues_view, main_view, more_foot, pill_list, requests_to, select_project, signed_in_to,
    todo_group, toolbar_view,
};

pub const LARGE: &str = "LARGE";
pub const WIDE: &str = "WIDE";
pub const WIDE_PROGRESS: usize = 4_500;
const WHOLE_PROGRESS: usize = 20;

pub fn total() -> usize {
    scenario::large_todo(scenario::LARGE_OPEN)
}

fn large_world(open: usize) -> FakeJira {
    let fake = FakeJira::mockup_world();
    let to_do = scenario::large_todo(open);
    let progress = (open - to_do).min(WHOLE_PROGRESS);
    let shape = scenario::LargeShape {
        progress,
        ..scenario::LargeShape::new(to_do + progress, to_do + progress)
    };
    scenario::large_project(&fake, LARGE, shape);
    fake
}

pub fn large(open: usize) -> (FakeJira, CoreHarness) {
    let fake = large_world(open);
    let harness = signed_in_to(&fake);
    (fake, harness)
}

pub fn large_queued(open: usize) -> (FakeJira, CoreHarness) {
    let fake = large_world(open);
    let harness = CoreHarness::builder().jira(fake.clone()).queued().start();
    harness.sign_in();
    (fake, harness)
}

pub fn todo_now(harness: &CoreHarness) -> Option<GroupView> {
    match main_view(harness).issues.map(|issues| issues.state) {
        Some(IssuesState::Groups { groups, .. }) => groups
            .into_iter()
            .find(|group| group.head.name == copy::TODO_GROUP),
        _ => None,
    }
}

pub fn todo_rows(harness: &CoreHarness) -> usize {
    todo_now(harness).map_or(0, |todo| todo.rows.len())
}

pub fn foot_now(harness: &CoreHarness) -> Option<GroupFoot> {
    todo_now(harness).and_then(|todo| todo.foot)
}

pub fn await_foot(harness: &CoreHarness, foot: &GroupFoot) {
    harness.settle_until(|_| foot_now(harness).as_ref() == Some(foot));
    harness.settle();
}

pub fn more(rows: usize, label: &str, enabled: bool) -> GroupFoot {
    more_foot(GroupKind::ToDo, rows, total(), label, enabled)
}

pub fn cut_off_at(rows: usize) -> GroupFoot {
    more(rows, copy::LOAD_MORE, true)
}

pub fn cut_off_large() -> (FakeJira, CoreHarness) {
    let (fake, harness) = large(scenario::LARGE_OPEN);
    select_project(&harness, LARGE);
    await_foot(&harness, &cut_off_at(1_000));
    harness.settle();
    (fake, harness)
}

pub fn to_do_searches(fake: &FakeJira) -> Vec<Recorded> {
    requests_to(fake, Call::SearchToDo)
        .into_iter()
        .filter(|request| request.target == LARGE)
        .collect()
}

pub fn searches_for(fake: &FakeJira, jql: &str) -> usize {
    to_do_searches(fake)
        .into_iter()
        .filter(|request| request.detail == jql)
        .count()
}

pub fn scope(harness: &CoreHarness) -> Vec<String> {
    toolbar_view(harness)
        .filters
        .types
        .into_iter()
        .filter_map(|chip| chip.id)
        .collect()
}

pub fn to_do_jql(harness: &CoreHarness, type_id: Option<&str>, text: &str) -> String {
    ListQuery::of(GroupKind::ToDo, LARGE, &scope(harness), type_id, text).jql()
}

pub fn view_count(harness: &CoreHarness) -> Option<String> {
    toolbar_view(harness).count
}

pub fn summaries(group: GroupView) -> Vec<String> {
    group.rows.into_iter().map(|row| row.summary).collect()
}

pub fn throttle(harness: &CoreHarness) -> Option<ThrottleView> {
    issues_view(harness).throttle
}

pub fn load_more(harness: &CoreHarness) {
    harness.send(Intent::LoadMore {
        list: ListId::Issues(GroupKind::ToDo),
    });
}

pub fn limited(seconds: u64, text_only: bool, times: Option<u32>) -> ListFault {
    ListFault::Limited {
        group: FakeGroup::ToDo,
        project: LARGE.to_owned(),
        seconds,
        text_only,
        times,
    }
}

pub fn advance_seconds(harness: &CoreHarness, seconds: u64) {
    for _ in 0..seconds {
        harness.advance(Duration::from_secs(1));
    }
}

pub fn throttled_as(harness: &CoreHarness, seconds: u64, first: u64) -> Option<ThrottleView> {
    let expected = ThrottleView {
        text: copy::throttle_line(seconds),
        label: copy::throttle_line(first),
    };
    harness.settle_until(|_| throttle(harness).as_ref() == Some(&expected));
    throttle(harness)
}

pub fn first_load_held_at_page_three(fake: &FakeJira, harness: &CoreHarness) -> Held {
    let third = fake.hold_todo_page(LARGE, 3);
    select_project(harness, LARGE);
    harness.settle_until(|_| todo_rows(harness) == 200 && to_do_searches(fake).len() == 3);
    third
}

pub fn shaped(project: &str, shape: scenario::LargeShape) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    scenario::large_project(&fake, project, shape);
    let harness = signed_in_to(&fake);
    (fake, harness)
}

pub fn wide() -> (FakeJira, CoreHarness) {
    shaped(
        WIDE,
        scenario::LargeShape {
            progress: WIDE_PROGRESS,
            ..scenario::LargeShape::new(7_000, 7_000)
        },
    )
}

pub fn refused(harness: &CoreHarness) -> Option<RefusedFilterView> {
    issues_view(harness).refused
}

pub fn line(message: &str, enabled: bool, announcement: u64) -> RefusedFilterView {
    RefusedFilterView {
        message: message.to_owned(),
        retry_enabled: enabled,
        announcement,
    }
}

pub fn undimmed(harness: &CoreHarness) {
    harness.settle_until(|_| !todo_group(harness).dimmed);
    harness.settle();
}

pub fn try_again(harness: &CoreHarness) {
    harness.send(Intent::TryFilterAgain);
}

pub fn picked_large() -> (FakeJira, CoreHarness) {
    let (fake, harness) = large(scenario::LARGE_OPEN);
    scenario::large_picks(&fake, LARGE);
    select_project(&harness, LARGE);
    await_foot(&harness, &cut_off_at(1_000));
    harness.settle();
    (fake, harness)
}

pub fn picked_wide() -> (FakeJira, CoreHarness) {
    let (fake, harness) = wide();
    scenario::large_picks(&fake, WIDE);
    select_project(&harness, WIDE);
    harness.settle_until(|_| {
        super::group_views(&harness)
            .iter()
            .all(|group| matches!(group.foot, Some(GroupFoot::More { .. })))
    });
    harness.settle();
    (fake, harness)
}

pub fn fake_keys(fake: &FakeJira, jql: &str) -> Vec<String> {
    fake.with_world(|world| world.matching_keys(jql).unwrap())
}

pub fn fake_count(fake: &FakeJira, jql: &str) -> u64 {
    fake.with_world(|world| world.count(jql).unwrap().body["count"].as_u64().unwrap())
}

pub fn first_pages_of(fake: &FakeJira, project: &str) -> Vec<Recorded> {
    fake.requests()
        .into_iter()
        .filter(|request| {
            matches!(request.call, Call::SearchToDo | Call::Search)
                && request.target == project
                && request.token.is_none()
        })
        .collect()
}

pub fn counts_of(fake: &FakeJira, project: &str) -> Vec<Recorded> {
    requests_to(fake, Call::CountIssues)
        .into_iter()
        .filter(|request| request.target == project)
        .collect()
}

pub fn tick(harness: &CoreHarness, pill: Pill, text: &str) {
    tick_where(harness, pill, |value| {
        value == text || (pill == Pill::Epic && value.ends_with(&format!(" {text}")))
    });
}

fn tick_where(harness: &CoreHarness, pill: Pill, wanted: impl Fn(&str) -> bool) {
    let open = toolbar_view(harness)
        .filters
        .pills
        .iter()
        .any(|view| view.pill == pill && view.list.is_some());
    if !open {
        harness.send(Intent::TogglePill { pill });
    }
    let list = pill_list(toolbar_view(harness).filters, pill);
    let token = list
        .values
        .into_iter()
        .find(|value| wanted(&value.text))
        .unwrap_or_else(|| panic!("no wanted value in the {pill:?} list"))
        .token;
    harness.send(Intent::ToggleValue { pill, token });
    harness.settle();
}

pub fn listed(harness: &CoreHarness, pill: Pill) -> Vec<String> {
    let open = toolbar_view(harness)
        .filters
        .pills
        .iter()
        .any(|view| view.pill == pill && view.list.is_some());
    if !open {
        harness.send(Intent::TogglePill { pill });
    }
    pill_list(toolbar_view(harness).filters, pill)
        .values
        .into_iter()
        .map(|value| value.text)
        .collect()
}

pub fn close_pills(harness: &CoreHarness) {
    let open: Vec<Pill> = toolbar_view(harness)
        .filters
        .pills
        .iter()
        .filter(|view| view.list.is_some())
        .map(|view| view.pill)
        .collect();
    for pill in open {
        harness.send(Intent::TogglePill { pill });
    }
    harness.settle();
}

pub fn answered(harness: &CoreHarness) {
    harness.settle();
    harness.advance(j4m_core::PAUSE);
    harness.settle_until(|_| {
        super::group_views(harness)
            .iter()
            .all(|group| !group.dimmed)
            && view_count(harness).as_deref() != Some(copy::FILTERING)
    });
    harness.settle();
}
