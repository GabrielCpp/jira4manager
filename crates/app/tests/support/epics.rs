use std::time::{Duration, Instant};

use gpui::{AppContext as _, Role, TestAppContext};
use j4m_app::strings;
use j4m_app::views::list_end;
use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::{ChildrenView, EpicsContent, ListId, ListKind, Screen};
use j4m_core::test_support::epics_listed;
use jira_api::local_jira::FakeJira;
use jira_api::scenario::{self, CaseEpics, EpicEditProject, EpicShape};

use super::Ui;

pub const NEW_EPIC: &str = "epics-new-epic";
pub const EMPTY_NEW_EPIC: &str = "epics-empty-new-epic";
pub const INTAKE: &str = "Intake form v3";
pub const OPEN: ListId = ListId::Epics(ListKind::Open);
pub const DONE: ListId = ListId::Epics(ListKind::Done);
pub const CHILDREN: ListId = ListId::Children;

pub fn case_world() -> (FakeJira, CaseEpics) {
    let fake = FakeJira::mockup_world();
    let epics = scenario::epics_in_case(&fake);
    (fake, epics)
}

pub fn row(key: &str) -> String {
    format!("epic-{key}")
}

pub fn focus_is(ui: &mut Ui<'_>, id: &str) {
    assert_eq!(ui.focused_id().as_deref(), Some(id));
}

pub fn empty_world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    let _ = scenario::open_epics(&fake, "CASE", 0);
    fake
}

pub fn epics_of<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_to_epics(cx, fake);
    ui.advance(Duration::from_secs(5));
    ui
}

pub fn go_epics(ui: &mut Ui<'_>, project: &str) {
    ui.click(&format!("project-{project}"));
    ui.show_epics(project);
}

pub fn open_epic<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, epic: &str) -> Ui<'c> {
    let mut ui = epics_of(cx, fake);
    ui.click(&row(epic));
    ui
}

pub fn open_project_epic<'c>(
    cx: &'c mut TestAppContext,
    fake: &FakeJira,
    project: &str,
    epic: &str,
) -> Ui<'c> {
    let mut ui = epics_of(cx, fake);
    go_epics(&mut ui, project);
    ui.click(&row(epic));
    ui
}

pub fn child_keys(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::Button)
        .filter_map(|node| node.id.strip_prefix("epic-child-").map(str::to_owned))
        .filter(|rest| !rest.ends_with("-remove"))
        .collect()
}

pub fn progress(ui: &mut Ui<'_>, prefix: &str) -> (String, String) {
    (
        ui.label(&format!("{prefix}-progress")),
        ui.label(&format!("{prefix}-progress-text")),
    )
}

pub fn pane_progress(ui: &mut Ui<'_>) -> (String, String) {
    (ui.label("epic-children-progress"), label(ui))
}

pub fn pane_counted(done: usize, in_progress: usize, total: usize) -> (String, String) {
    (
        copy::progress_label(done, in_progress, total),
        copy::children_label(done, total, false),
    )
}

pub fn counted(done: usize, in_progress: usize, total: usize) -> (String, String) {
    (
        copy::progress_label(done, in_progress, total),
        format!("{done} of {total}"),
    )
}

pub fn assert_role(ui: &mut Ui<'_>, id: &str, role: Role, label: &str) {
    ui.assert_unique_ids();
    let node = ui.node(id);
    assert_eq!(node.role, role, "{id}");
    assert_eq!(node.label, label, "{id}");
}

pub fn open_dialog(ui: &mut Ui<'_>, opener: &str) {
    ui.click(opener);
    ui.await_has("create-fields");
    ui.settle();
}

pub fn edit_world() -> (FakeJira, EpicEditProject) {
    let fake = FakeJira::mockup_world();
    let records = scenario::epic_edit_records(&fake);
    (fake, records.case)
}

pub fn editing<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, key: &str) -> Ui<'c> {
    let mut ui = Ui::signed_in_to_epics(cx, fake);
    ui.advance(Duration::from_secs(600));
    ui.click(&row(key));
    ui.await_has("properties");
    ui.settle();
    ui
}

pub fn await_gone(ui: &mut Ui<'_>, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while ui.has(id) && Instant::now() < deadline {
        ui.settle();
    }
    ui.settle();
    assert!(!ui.has(id), "{id} is still shown");
}

pub fn row_mark(key: &str) -> String {
    format!("{}-saving", row(key))
}

pub fn assert_epic_marked(ui: &mut Ui<'_>, key: &str) {
    let marks = [
        (row_mark(key), strings::SAVING),
        ("pane-saving".to_owned(), strings::SAVING_TO_JIRA),
    ];
    for (id, text) in marks {
        let node = ui.node(&id);
        assert_eq!(node.role, Role::Status, "{id}");
        assert_eq!(node.label, text, "{id}");
    }
}

pub fn assert_epic_unmarked(ui: &mut Ui<'_>, key: &str) {
    for id in [
        row_mark(key),
        "pane-saving".to_owned(),
        "pane-title-saving".to_owned(),
        "description-saving".to_owned(),
    ] {
        assert!(!ui.has(&id), "{id} is still shown");
    }
}

pub fn rows_in_group(ui: &mut Ui<'_>, name: &str) -> Vec<String> {
    let head = format!("{name}, ");
    let mut inside = false;
    let mut keys = Vec::new();
    for node in ui.within("epics") {
        if node.role == Role::Button && node.id.starts_with("group-") {
            inside = node.label.starts_with(&head);
        } else if inside && node.role == Role::ListItem && node.id.starts_with("epic-") {
            keys.push(node.id.trim_start_matches("epic-").to_string());
        }
    }
    keys
}

pub fn large_world(open: usize, done: usize) -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::large_epics(&fake, "CASE", open, done);
    fake
}

pub fn intake_world(children: usize, done_first: usize, done_all: usize) -> FakeJira {
    let fake = large_world(3, 2);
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
    fake
}

pub fn intake_key(fake: &FakeJira) -> String {
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.project == "CASE" && issue.summary == INTAKE)
            .map(|issue| issue.key.clone())
            .unwrap()
    })
}

pub fn epics_end(ui: &mut Ui<'_>, list: ListId) -> Option<(String, String)> {
    let line = ui.find(&list_end::end_id(list))?;
    let button = ui.node(&list_end::more_id(list));
    Some((line.label, button.label))
}

pub fn children_end(ui: &mut Ui<'_>) -> Option<(String, String)> {
    epics_end(ui, CHILDREN)
}

pub fn more_button(ui: &mut Ui<'_>, list: ListId) -> j4m_app::a11y::Node {
    ui.node(&list_end::more_id(list))
}

pub fn press_end(ui: &mut Ui<'_>, list: ListId) {
    ui.click(&list_end::more_id(list));
}

pub fn label(ui: &mut Ui<'_>) -> String {
    ui.label("epic-children-label")
}

pub fn end_text(list: ListId, shown: usize, more: bool) -> (String, String) {
    let place = match list {
        ListId::Epics(kind) => ListPlace::Epics(kind),
        ListId::Children => ListPlace::Children,
        other => panic!("{other:?} is not an epics list"),
    };
    if more {
        (copy::cut_off_line(shown), copy::load_more_in(place, shown))
    } else {
        (
            copy::page_failed_line(shown),
            copy::try_again_in(place, shown),
        )
    }
}

pub fn epics_shown(ui: &Ui<'_>) -> usize {
    epics_listed(&ui.rig.handle.latest())
}

pub fn children_held(ui: &Ui<'_>) -> Vec<String> {
    let Screen::Main(main) = ui.rig.handle.latest().screen else {
        return Vec::new();
    };
    let children = main
        .pane
        .and_then(|pane| pane.epic_parts)
        .and_then(|parts| parts.children);
    match children {
        Some(ChildrenView::Listed { rows, .. }) => rows.into_iter().map(|row| row.key).collect(),
        _ => Vec::new(),
    }
}

pub fn children_shown(ui: &Ui<'_>) -> usize {
    children_held(ui).len()
}

pub fn await_epics_shown(ui: &mut Ui<'_>, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while epics_shown(ui) != count && Instant::now() < deadline {
        ui.settle();
    }
    ui.settle();
    assert_eq!(epics_shown(ui), count);
}

pub fn await_children_shown(ui: &mut Ui<'_>, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while children_shown(ui) != count && Instant::now() < deadline {
        ui.settle();
    }
    ui.settle();
    assert_eq!(children_shown(ui), count);
}

pub fn scroll_epics_to_end(ui: &mut Ui<'_>) {
    let last = ui.cx.read_entity(&ui.shell, |shell, _| {
        shell.epic_rows().item_count().saturating_sub(1)
    });
    ui.scroll_epics_to(last);
}

pub fn first_added(ui: &Ui<'_>) -> Option<String> {
    let Screen::Main(main) = ui.rig.handle.latest().screen else {
        return None;
    };
    match main.epics.map(|epics| epics.content) {
        Some(EpicsContent::Groups { added, .. }) => added.first().map(|added| added.key.clone()),
        _ => None,
    }
}

pub fn focus_end(ui: &mut Ui<'_>, list: ListId) {
    if list == CHILDREN {
        ui.focus_node(&list_end::more_id(list));
    } else {
        ui.focus_node("epic-list");
        ui.tab_to(&list_end::more_id(list));
    }
}
