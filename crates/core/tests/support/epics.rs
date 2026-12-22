use j4m_core::Intent;
use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::{
    Added, ChildRowView, ChildrenView, EpicGroupView, EpicParts, EpicRowView, EpicsContent,
    EpicsView, Indicator, ListEnd, ListEndView, ListId, ListKind, MainView, PaneBody, PaneView,
    ProgressView, ViewKind,
};
use j4m_core::test_support::{CoreHarness, epics_listed, epics_open, project_open};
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
    harness.settle_until(|snapshot| epics_listed(snapshot) == count);
    harness.settle();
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
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0 && reached(&progress(harness, key)));
}

pub fn counted(done: usize, in_progress: usize, total: usize) -> ProgressView {
    ProgressView::Counted {
        done,
        in_progress,
        total,
        text: copy::progress_text(done, total, false),
        name: copy::progress_label(done, in_progress, total),
    }
}

pub fn whole_counted(done: usize, in_progress: usize, total: usize) -> ProgressView {
    ProgressView::Counted {
        done,
        in_progress,
        total,
        text: copy::progress_text(done, total, false),
        name: copy::children_done(done, total, false),
    }
}

pub fn cut_counted(done: usize, in_progress: usize, total: usize) -> ProgressView {
    ProgressView::Counted {
        done,
        in_progress,
        total,
        text: copy::progress_text(done, total, true),
        name: copy::children_done(done, total, true),
    }
}

pub const OPEN: ListId = ListId::Epics(ListKind::Open);
pub const DONE: ListId = ListId::Epics(ListKind::Done);

pub fn epics_ends(harness: &CoreHarness) -> Vec<ListEndView> {
    match content(harness) {
        EpicsContent::Groups { ends, .. } | EpicsContent::Empty { ends, .. } => ends,
        _ => Vec::new(),
    }
}

pub fn epics_end(harness: &CoreHarness, list: ListId) -> Option<ListEnd> {
    epics_ends(harness)
        .into_iter()
        .find(|end| end.list == list)
        .map(|end| end.end)
}

pub fn epics_added(harness: &CoreHarness) -> Vec<Added> {
    match content(harness) {
        EpicsContent::Groups { added, .. } => added,
        _ => Vec::new(),
    }
}

pub fn children_end(harness: &CoreHarness) -> Option<ListEnd> {
    match children(harness) {
        ChildrenView::Listed { end, .. } => end.map(|end| end.end),
        _ => None,
    }
}

pub fn children_added(harness: &CoreHarness) -> Option<Added> {
    match children(harness) {
        ChildrenView::Listed { added, .. } => added,
        _ => None,
    }
}

pub fn label(harness: &CoreHarness) -> String {
    match children(harness) {
        ChildrenView::Listed { label, .. } => label,
        ChildrenView::Loading => copy::PROGRESS_LOADING.to_owned(),
        other @ ChildrenView::Empty(_) => panic!("expected a label, got {other:?}"),
    }
}

pub fn press_end(harness: &CoreHarness, list: ListId) {
    harness.send(Intent::LoadMore { list });
}

fn place(list: ListId) -> ListPlace<'static> {
    match list {
        ListId::Epics(kind) => ListPlace::Epics(kind),
        ListId::Children => ListPlace::Children,
        other => panic!("{other:?} is not an epics list"),
    }
}

pub fn more(list: ListId, shown: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(shown),
        name: copy::load_more_in(place(list), shown),
        busy: false,
    }
}

pub fn busy(shown: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(shown),
        name: copy::LOADING.to_owned(),
        busy: true,
    }
}

pub fn page_failed(list: ListId, shown: usize) -> ListEnd {
    ListEnd::PageFailed {
        line: copy::page_failed_line(shown),
        name: copy::try_again_in(place(list), shown),
    }
}

pub fn await_epics_end(harness: &CoreHarness, list: ListId, end: &ListEnd) {
    harness.settle_until(|_| epics_end(harness, list).as_ref() == Some(end));
    harness.settle();
}

pub fn await_children_end(harness: &CoreHarness, end: Option<&ListEnd>) {
    harness.settle_until(|_| {
        matches!(children(harness), ChildrenView::Listed { .. })
            && children_end(harness).as_ref() == end
    });
    harness.settle();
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
