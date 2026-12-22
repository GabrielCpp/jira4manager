#![allow(clippy::unwrap_used)]

use accesskit::Live;
use gpui::{Role, TestAppContext};
use j4m_core::{PAUSE, copy};
use jira_api::local_jira::Call;
use support::people::{BUTTON, TEXT, searches, site};
use support::{Ui, none};

mod support;

#[gpui::test]
fn slash_focuses_the_box_named_search_issues_and_the_text_filters_after_the_pause(
    cx: &mut TestAppContext,
) {
    let fake = site();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.settle();
    let before = searches(&fake).len();

    ui.press("/");
    assert_eq!(ui.focused_id().as_deref(), Some(TEXT));
    let node = ui.node(TEXT);
    assert_eq!(node.role, Role::TextInput);
    assert_eq!(node.label, copy::SEARCH_ISSUES);
    assert_eq!(ui.filter_placeholder(), copy::SEARCH_PLACEHOLDER);
    ui.type_text("export");
    assert_eq!(ui.filter_value(), "export");
    assert_eq!(searches(&fake).len(), before);

    ui.advance(PAUSE);
    ui.settle();

    let sent = searches(&fake);
    assert!(sent.len() > before);
    assert!(
        sent.last().unwrap().contains("text ~ \"export*\""),
        "{sent:?}"
    );
    ui.press("escape");
    assert_ne!(ui.focused_id().as_deref(), Some(TEXT));
}

#[gpui::test]
fn the_bar_holds_four_controls_in_order_and_no_pill(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);

    let left = |ui: &mut Ui<'_>, id: &str| ui.bounds(id).left();
    let order = [TEXT, "issues-type", BUTTON, "issues-show-done"];
    for pair in order.windows(2) {
        let (first, second) = (left(&mut ui, pair[0]), left(&mut ui, pair[1]));
        assert!(first < second, "{} after {}", pair[0], pair[1]);
    }
    assert!(
        ui.nodes()
            .iter()
            .all(|node| !node.id.starts_with("issues-pill-"))
    );
}

#[gpui::test]
fn the_box_and_the_pickers_are_disabled_under_the_skeleton(cx: &mut TestAppContext) {
    let fake = site();
    let held = fake.hold(Call::SearchOpen);
    let mut ui = Ui::signed_in_with(cx, &fake);

    for id in [TEXT, "issues-type", BUTTON] {
        assert!(ui.node(id).disabled, "{id}");
    }
    held.release();
    ui.await_rows(1);
    for id in [TEXT, "issues-type", BUTTON] {
        assert!(!ui.node(id).disabled, "{id}");
    }
}

#[gpui::test]
fn clear_filters_on_the_no_match_line_empties_the_box_and_focuses_it(cx: &mut TestAppContext) {
    let fake = site();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.settle();
    let all = ui.rows();
    ui.press("/");
    ui.type_text("zzzzqqqq");
    ui.advance(PAUSE);
    ui.settle();

    assert_eq!(ui.node("issues-empty").label, copy::NO_MATCH);
    assert_eq!(ui.node("issues-empty").live, Some(Live::Polite));
    none(ui.rows());
    ui.click("issues-clear-filters");
    ui.advance(PAUSE);
    ui.settle();

    assert_eq!(ui.filter_value(), "");
    assert_eq!(ui.focused_id().as_deref(), Some(TEXT));
    assert_eq!(ui.rows(), all);
}
