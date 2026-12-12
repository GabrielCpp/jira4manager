use j4m_core::snapshot::{
    ChildRowView, ChildrenView, DoneLine, EpicGroupView, EpicParts, EpicRowView, EpicsContent,
    EpicsView, Indicator, MainView, PaneBody, PaneView, ProgressView, Screen, Snapshot, ViewKind,
};
use j4m_core::test_support::{CoreHarness, epics_open, project_open};
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, FakeJira};

use super::{main_view, requests_to, row_view, select_project};

pub fn show(harness: &CoreHarness, view: ViewKind) {
    harness.send(Intent::ShowView { view });
}

pub fn open_epic(fake: &FakeJira, project: &str, epic: &str) -> CoreHarness {
    let harness = epics_open(fake, project);
    harness.settle();
    choose_epic(&harness, epic);
    harness.settle();
    harness
}

pub fn issues_loaded(fake: &FakeJira, project: &str, seen: &str) -> CoreHarness {
    let harness = project_open(fake, project);
    harness.settle_until(|snapshot| format!("{snapshot:?}").contains(seen));
    harness.settle();
    harness
}

pub fn open_from_issues(harness: &CoreHarness, epic: &str) {
    show(harness, ViewKind::Epics);
    harness.settle();
    choose_epic(harness, epic);
    harness.settle();
}

pub fn switch_project(harness: &CoreHarness, project: &str, epic: &str) {
    select_project(harness, project);
    harness.settle();
    choose_epic(harness, epic);
    harness.settle();
}

pub fn saving_children(harness: &CoreHarness) -> Vec<String> {
    child_rows(harness)
        .into_iter()
        .filter(|row| row.saving)
        .map(|row| row.key)
        .collect()
}

pub fn chip_of(harness: &CoreHarness, key: &str) -> Option<String> {
    row_view(harness, key).epic.map(|chip| chip.key)
}

pub fn refresh(harness: &CoreHarness) {
    harness.send(Intent::Refresh);
}

pub fn await_progress_queries(harness: &CoreHarness, count: usize) {
    harness.settle_until(|_| requests_to(&harness.jira, Call::SearchProgress).len() >= count);
    harness.settle();
}

pub fn await_listed(harness: &CoreHarness, count: usize) {
    harness.settle_until(|snapshot| listed(snapshot) == count);
    harness.settle();
}

fn listed(snapshot: &Snapshot) -> usize {
    let Screen::Main(main) = &snapshot.screen else {
        return 0;
    };
    match main.epics.as_ref().map(|epics| &epics.content) {
        Some(EpicsContent::Groups { groups, .. }) => {
            groups.iter().map(|group| group.rows.len()).sum()
        }
        _ => 0,
    }
}

pub fn toggle_done(harness: &CoreHarness) {
    harness.send(Intent::ToggleShowDone);
}

pub fn choose_epic(harness: &CoreHarness, key: &str) {
    harness.send(Intent::SelectEpic {
        key: key.to_string(),
    });
}

pub fn epics_view(harness: &CoreHarness) -> EpicsView {
    main_view(harness)
        .epics
        .unwrap_or_else(|| panic!("expected an epics view"))
}

pub fn content(harness: &CoreHarness) -> EpicsContent {
    epics_view(harness).content
}

pub fn count_text(harness: &CoreHarness) -> Option<String> {
    epics_view(harness).count
}

pub fn sync(harness: &CoreHarness) -> Option<Indicator> {
    main_view(harness).header.and_then(|header| header.sync)
}

pub fn groups(harness: &CoreHarness) -> Vec<EpicGroupView> {
    match content(harness) {
        EpicsContent::Groups { groups, .. } => groups,
        other => panic!("expected epic groups, got {other:?}"),
    }
}

pub fn epic_rows(harness: &CoreHarness) -> Vec<EpicRowView> {
    groups(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .collect()
}

pub fn epic_keys(harness: &CoreHarness) -> Vec<String> {
    epic_rows(harness).into_iter().map(|row| row.key).collect()
}

pub fn sorted_epic_keys(harness: &CoreHarness) -> Vec<String> {
    let mut keys = epic_keys(harness);
    keys.sort();
    keys
}

pub fn epic_row(harness: &CoreHarness, key: &str) -> EpicRowView {
    epic_rows(harness)
        .into_iter()
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("expected a row for {key}"))
}

pub fn progress(harness: &CoreHarness, key: &str) -> ProgressView {
    epic_row(harness, key).progress
}

pub fn await_progress(harness: &CoreHarness, key: &str, reached: impl Fn(&ProgressView) -> bool) {
    harness.settle_until(|snapshot| listed(snapshot) > 0 && reached(&progress(harness, key)));
}

pub fn counted(done: usize, in_progress: usize, total: usize) -> ProgressView {
    ProgressView::Counted {
        done,
        in_progress,
        total,
        text: copy::progress_text(done, total),
    }
}

pub fn done_line(harness: &CoreHarness) -> DoneLine {
    match content(harness) {
        EpicsContent::Groups { done, .. } | EpicsContent::Empty { done, .. } => done,
        other => panic!("expected a list, got {other:?}"),
    }
}

pub fn progress_failure(harness: &CoreHarness) -> Option<String> {
    match content(harness) {
        EpicsContent::Groups {
            progress_failure, ..
        } => progress_failure,
        other => panic!("expected epic groups, got {other:?}"),
    }
}

pub fn opened_epic(main: &MainView) -> Option<&PaneView> {
    main.pane.as_ref().filter(|pane| pane.epic_parts.is_some())
}

pub fn epic_pane(harness: &CoreHarness) -> PaneView {
    opened_epic(&main_view(harness))
        .cloned()
        .unwrap_or_else(|| panic!("expected an open epic pane"))
}

pub fn epic_parts(harness: &CoreHarness) -> EpicParts {
    epic_pane(harness)
        .epic_parts
        .unwrap_or_else(|| panic!("expected the epic parts"))
}

pub fn children(harness: &CoreHarness) -> ChildrenView {
    epic_parts(harness)
        .children
        .unwrap_or_else(|| panic!("expected a child area"))
}

pub fn child_rows(harness: &CoreHarness) -> Vec<ChildRowView> {
    match children(harness) {
        ChildrenView::Listed { rows, .. } => rows,
        other => panic!("expected child rows, got {other:?}"),
    }
}

pub fn child_keys(harness: &CoreHarness) -> Vec<String> {
    child_rows(harness).into_iter().map(|row| row.key).collect()
}

pub fn sorted_child_keys(harness: &CoreHarness) -> Vec<String> {
    let mut keys = child_keys(harness);
    keys.sort();
    keys
}

pub fn number(key: &str) -> u32 {
    key.rsplit_once('-')
        .and_then(|(_, number)| number.parse().ok())
        .unwrap_or_else(|| panic!("{key} has no number"))
}

pub fn description_shown(harness: &CoreHarness) -> bool {
    matches!(epic_pane(harness).body, PaneBody::Shown { .. })
}

pub fn selected_epic(harness: &CoreHarness) -> Option<String> {
    epic_rows(harness)
        .into_iter()
        .find(|row| row.selected)
        .map(|row| row.key)
}
