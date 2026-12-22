use gpui::{Role, TestAppContext, px};
use j4m_app::strings;
use jira_api::local_jira::{FakeJira, FilterFault};
use jira_api::scenario;

use super::Ui;

pub const LARGE: &str = "LARGE";
pub const OPEN: usize = 1_500;
pub const TYPE: &str = "issues-type";

pub fn large() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::large_project(&fake, LARGE, scenario::LargeShape::new(OPEN, OPEN));
    fake
}

pub fn fault(fake: &FakeJira, kind: &str, make: impl Fn(String, String) -> FilterFault) {
    fake.with_world(|world| {
        let id = world.type_id_of(LARGE, kind).unwrap();
        world.add_filter_fault(make(LARGE.to_owned(), id));
    });
}

pub fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.click(&format!("project-{LARGE}"));
    ui.settle();
    ui
}

pub fn assert_region(ui: &mut Ui<'_>, id: &str, role: Role, label: &str) {
    let node = ui.node(id);
    assert_eq!(node.role, role, "{id}");
    assert_eq!(node.label, label, "{id}");
}

pub fn assert_refused_line_under_the_filter_bar(ui: &mut Ui<'_>, text_id: &str, message: &str) {
    assert_region(ui, "issues-refused", Role::Status, message);
    assert_region(ui, text_id, Role::Status, message);
    assert_region(ui, "issues-refused-retry", Role::Button, strings::TRY_AGAIN);
    assert!(!ui.node("issues-refused-retry").disabled);
    assert_eq!(ui.focused_id().as_deref(), Some(TYPE));
    let bar = ui.bounds("issues-filters");
    let line = ui.bounds("issues-refused");
    let list = ui.bounds("issue-list");
    assert!(line.top() >= bar.bottom(), "{line:?} above {bar:?}");
    assert!(
        line.bottom() <= list.top() + px(1.),
        "{line:?} over {list:?}"
    );
}
