use gpui::{Role, TestAppContext, px};
use j4m_app::strings;
use j4m_core::PAUSE;
use jira_api::local_jira::FakeJira;
use jira_api::scenario;

use super::Ui;

pub const LARGE: &str = "LARGE";
pub const OPEN: usize = 1_500;
pub const FILTER: &str = "issues-filter-text";

pub fn large() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::large_project(&fake, LARGE, scenario::LargeShape::new(OPEN, OPEN));
    fake
}

pub fn far() -> FakeJira {
    let fake = FakeJira::mockup_world();
    let to_do = scenario::large_todo(scenario::LARGE_OPEN);
    let progress = 20;
    let shape = scenario::LargeShape {
        progress,
        ..scenario::LargeShape::new(to_do + progress, to_do + progress)
    };
    scenario::large_project(&fake, LARGE, shape);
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

pub fn assert_refused_line_under_the_filter_bar(ui: &mut Ui<'_>, text_id: &str, message: &str) {
    assert_region(ui, "issues-refused", Role::Status, message);
    assert_region(ui, text_id, Role::Label, message);
    assert_region(ui, "issues-refused-retry", Role::Button, strings::TRY_AGAIN);
    assert!(!ui.node("issues-refused-retry").disabled);
    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
    let bar = ui.bounds("issues-filters");
    let line = ui.bounds("issues-refused");
    let list = ui.bounds("issue-list");
    assert!(line.top() >= bar.bottom(), "{line:?} above {bar:?}");
    assert!(
        line.bottom() <= list.top() + px(1.),
        "{line:?} over {list:?}"
    );
}
