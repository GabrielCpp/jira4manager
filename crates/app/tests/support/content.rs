use gpui::TestAppContext;
use jira_api::local_jira::FakeJira;

use super::screen_fields::with_required_paragraph;
use super::{Setup, Ui, seed_field};

pub const STORY: &str = "CASE-2";
pub const OTHER: &str = "CASE-4";
pub const DESCRIPTION: &str = "description";
pub const EDIT: &str = "description-edit";
pub const FIELD: &str = "description-editor-field";
pub const WRITE: &str = "description-editor-write";
pub const PREVIEW: &str = "description-editor-preview";
pub const PREVIEW_TAB: &str = "description-editor-preview-tab";
pub const CANCEL: &str = "description-editor-cancel";
pub const REQUIRED_PREFIX: &str = "paragraph-customfield_99999";

pub fn seeded(name: &str) -> FakeJira {
    let fake = FakeJira::mockup_world();
    seed_field(&fake, STORY, DESCRIPTION, name);
    fake
}

pub fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.open_issue(STORY);
    ui
}

pub fn open_with_a_required_paragraph(cx: &mut TestAppContext) -> Ui<'_> {
    let rig = Setup::new().start();
    let mut ui = with_required_paragraph(rig, "customfield_99999").open(cx);
    ui.sign_in();
    ui.open_issue(STORY);
    ui.click("empty-fields");
    ui
}

pub fn leave_the_story_and_return(ui: &mut Ui<'_>) {
    ui.press("j");
    assert_ne!(ui.pane_key().as_deref(), Some(STORY));
    ui.press("k");
    assert_eq!(ui.pane_key().as_deref(), Some(STORY));
}
