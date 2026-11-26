use std::time::Duration;

use gpui::TestAppContext;
use jira_api::fake::FakeJira;
use jira_api::fake::scenarios::{self, CaseEpics};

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
