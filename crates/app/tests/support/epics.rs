use std::time::{Duration, Instant};

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use jira_api::fake::FakeJira;
use jira_api::fake::scenarios::{self, CaseEpics, EpicEditProject};

use super::Ui;

pub const NEW_EPIC: &str = "epics-new-epic";
pub const EMPTY_NEW_EPIC: &str = "epics-empty-new-epic";

pub fn case_world() -> (FakeJira, CaseEpics) {
    let fake = FakeJira::mockup_world();
    let epics = scenarios::epics_in_case(&fake);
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
    let _ = scenarios::open_epics(&fake, "CASE", 0);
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

pub fn open_dialog(ui: &mut Ui<'_>, opener: &str) {
    ui.click(opener);
    ui.await_has("create-fields");
    ui.settle();
}

pub fn edit_world() -> (FakeJira, EpicEditProject) {
    let fake = FakeJira::mockup_world();
    let records = scenarios::epic_edit_records(&fake);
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

pub fn epic_toast_clears_at_four_seconds(ui: &mut Ui<'_>) {
    assert!(ui.has("message-dismiss"));
    ui.advance(Duration::from_millis(3900));
    assert!(ui.has("message-dismiss"));
    ui.advance(Duration::from_millis(100));
    assert!(!ui.has("message-dismiss"));
    assert_eq!(ui.message(), None);
    assert!(ui.has("epic-pane"));
}
