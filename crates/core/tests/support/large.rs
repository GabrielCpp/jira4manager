use j4m_core::snapshot::{GroupView, IssuesState, ListEnd, ListId, ListKind, RefusedFilterView};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, FakeJira, Recorded};
use jira_api::scenario;

use super::{
    issues_view, list_end, main_view, more_end, requests_to, select_project, signed_in_to,
    toolbar_view,
};

pub const LARGE: &str = "LARGE";

pub fn large(open: usize) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    scenario::large_project(&fake, LARGE, scenario::LargeShape::new(open, open));
    let harness = signed_in_to(&fake);
    (fake, harness)
}

pub fn open_groups(harness: &CoreHarness) -> Vec<GroupView> {
    match main_view(harness).issues.map(|issues| issues.state) {
        Some(IssuesState::Groups { groups, .. }) => groups
            .into_iter()
            .filter(|group| group.list == ListId::Issues(ListKind::Open))
            .collect(),
        _ => Vec::new(),
    }
}

pub fn open_rows(harness: &CoreHarness) -> usize {
    open_groups(harness)
        .iter()
        .map(|group| group.rows.len())
        .sum()
}

pub fn open_end(harness: &CoreHarness) -> Option<ListEnd> {
    list_end(harness, ListKind::Open)
}

pub fn await_end(harness: &CoreHarness, end: &ListEnd) {
    harness.settle_until(|_| open_end(harness).as_ref() == Some(end));
    harness.settle();
}

pub fn cut_off_large() -> (FakeJira, CoreHarness) {
    let (fake, harness) = large(scenario::LARGE_OPEN);
    select_project(&harness, LARGE);
    await_end(&harness, &more_end(ListKind::Open, 1_000));
    (fake, harness)
}

pub fn open_searches(fake: &FakeJira) -> Vec<Recorded> {
    requests_to(fake, Call::SearchOpen)
        .into_iter()
        .filter(|request| request.target == LARGE)
        .collect()
}

pub fn view_count(harness: &CoreHarness) -> Option<String> {
    toolbar_view(harness).count
}

pub fn summaries(group: &GroupView) -> Vec<String> {
    group.rows.iter().map(|row| row.summary.clone()).collect()
}

pub fn refused(harness: &CoreHarness) -> Option<RefusedFilterView> {
    issues_view(harness).refused
}

pub fn line(message: &str, enabled: bool, announcement: u64) -> RefusedFilterView {
    RefusedFilterView {
        source: j4m_core::LineSource::Filters,
        message: message.to_owned(),
        retry_enabled: enabled,
        announcement,
    }
}

pub fn answered(harness: &CoreHarness) {
    harness.settle();
    harness.advance(j4m_core::PAUSE);
    harness.settle_until(|_| {
        !issues_view(harness).dimmed && view_count(harness).as_deref() != Some(copy::FILTERING)
    });
    harness.settle();
}

pub fn try_again(harness: &CoreHarness) {
    harness.send(Intent::TryFilterAgain);
}

pub fn assert_filtering(harness: &CoreHarness) {
    assert_eq!(view_count(harness).as_deref(), Some(copy::FILTERING));
    assert!(issues_view(harness).dimmed);
}
