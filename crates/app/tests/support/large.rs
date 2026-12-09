use gpui::{Role, TestAppContext};
use j4m_core::PAUSE;
use jira_api::fake::{FakeJira, scenarios};

use super::Ui;

pub const LARGE: &str = "LARGE";
pub const OPEN: usize = 1_500;
pub const FILTER: &str = "issues-filter-text";

pub fn large() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenarios::large_project(&fake, LARGE, scenarios::LargeShape::new(OPEN, OPEN));
    fake
}

pub fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.click(&format!("project-{LARGE}"));
    ui.settle();
    ui
}

pub fn filtered(ui: &mut Ui<'_>, text: &str) {
    ui.type_into(FILTER, text);
    ui.advance(PAUSE);
}

pub fn assert_region(ui: &mut Ui<'_>, id: &str, role: Role, label: &str) {
    let node = ui.node(id);
    assert_eq!(node.role, role, "{id}");
    assert_eq!(node.label, label, "{id}");
}
