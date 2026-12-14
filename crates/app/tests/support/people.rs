use gpui::{Role, TestAppContext};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;

use super::Ui;
use j4m_app::a11y::Node;

pub const BUTTON: &str = "issues-assignee";
pub const OPTIONS: &str = "issues-assignee-options";
pub const FIND: &str = "issues-assignee-find";
pub const TEXT: &str = "issues-filter-text";

pub fn site() -> FakeJira {
    let fake = FakeJira::mockup_world();
    for setting in [
        "large-project=CASE:2300:4400",
        "assignable-people=CASE:120:40",
    ] {
        scenario::apply(&fake, setting).unwrap();
    }
    fake
}

pub fn failing_site() -> FakeJira {
    let fake = site();
    scenario::apply(&fake, "people-page-fail=CASE:2").unwrap();
    fake
}

pub fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.settle();
    ui
}

pub fn options(ui: &mut Ui<'_>) -> Vec<Node> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("issues-assignee-option-"))
        .collect()
}

pub fn names(ui: &mut Ui<'_>) -> Vec<String> {
    options(ui).into_iter().map(|node| node.label).collect()
}

pub fn option(ui: &mut Ui<'_>, name: &str) -> String {
    options(ui)
        .into_iter()
        .find(|node| node.label == name)
        .unwrap_or_else(|| panic!("expected a person named {name}"))
        .id
}

pub fn open(ui: &mut Ui<'_>) {
    ui.click(BUTTON);
}

pub fn tick(ui: &mut Ui<'_>, name: &str) {
    if !ui.has(OPTIONS) {
        open(ui);
    }
    let id = option(ui, name);
    ui.click(&id);
}

pub fn is_option(node: &Node) -> bool {
    node.role == Role::ListBoxOption
}

pub fn searches(fake: &FakeJira) -> Vec<String> {
    fake.requests()
        .into_iter()
        .filter(|request| request.call == Call::SearchOpen)
        .map(|request| request.detail)
        .collect()
}

pub fn people_reads(fake: &FakeJira) -> usize {
    fake.requests()
        .iter()
        .filter(|request| request.call == Call::AssignablePeople)
        .count()
}
