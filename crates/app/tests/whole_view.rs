#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::large::FILTER;
use support::{Ui, open_pill_in, value_id};

mod support;

const SEARCH: &str = "issues-no-match-search";
const CLEAR: &str = "issues-no-match-clear";

fn world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, "whole-project=WHOLE").unwrap();
    fake
}

fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.click("project-WHOLE");
    ui.settle();
    ui
}

fn choose(ui: &mut Ui<'_>, name: &str) {
    let id = ui.chip(name);
    ui.click(&id);
}

fn pick_sam(ui: &mut Ui<'_>) {
    open_pill_in(ui, "issues", "assignee");
    let id = value_id(ui, "assignee", "Sam Rivera");
    ui.click(&id);
    ui.press("escape");
}

#[gpui::test]
fn the_headers_and_the_count_read_exact_numbers_as_the_filters_change(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake);
    assert_eq!(ui.group_labels()[0], "In progress, 40 issues, expanded");
    assert_eq!(ui.label("issues-count"), "300 issues");
    let before = fake.requests().len();

    choose(&mut ui, "Task");
    pick_sam(&mut ui);

    assert_eq!(
        ui.group_labels(),
        [
            "In progress, 3 issues, expanded",
            "To do, 9 issues, expanded"
        ]
    );
    assert_eq!(ui.label("issues-count"), "12 issues");
    assert!(!ui.has("issues-throttle"));
    assert_eq!(fake.requests().len(), before);
}

#[gpui::test]
fn the_issues_header_offers_refresh_which_rereads_the_view(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake);
    let node = ui.node("refresh");
    assert_eq!(node.role, Role::Button);
    assert_eq!(node.label, copy::REFRESH);
    choose(&mut ui, "Task");
    let rows = ui.rows();
    let searches = ui.rig.requests_of(Call::SearchToDo).len();

    ui.click("refresh");
    ui.settle();

    assert_eq!(ui.rig.requests_of(Call::SearchToDo).len(), searches + 3);
    assert_eq!(ui.rig.requests_of(Call::CountIssues).len(), 0);
    assert_eq!(ui.rows(), rows);
}

#[gpui::test]
fn search_the_whole_project_comes_before_clear_filters_and_hands_focus_to_the_text(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = opened(cx, &fake);
    ui.type_into(FILTER, "claims");
    choose(&mut ui, "Task");
    pick_sam(&mut ui);
    let node = ui.node(SEARCH);
    assert_eq!(node.role, Role::Button);
    assert_eq!(node.label, copy::SEARCH_WHOLE_PROJECT);
    assert_eq!(ui.label("issues-count"), "0 issues");
    let before = fake.requests().len();

    ui.tab_to(SEARCH);
    ui.press("tab");
    assert_eq!(ui.focused_id().as_deref(), Some(CLEAR));
    ui.press("shift-tab");
    ui.activate("enter");

    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
    assert_eq!(ui.filter_text_in_snapshot(), "claims");
    assert_eq!(ui.rows().len(), 1);
    assert_eq!(ui.label("issues-count"), "1 issue");
    assert_eq!(fake.requests().len(), before);
}

#[gpui::test]
fn text_alone_with_no_match_offers_clear_filters_only(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake);

    ui.type_into(FILTER, "zzzz");

    assert!(ui.has(CLEAR));
    assert!(!ui.has(SEARCH));
}
