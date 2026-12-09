#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext, px};
use j4m_app::strings;
use j4m_core::snapshot::ViewKind;
use j4m_core::{Intent, PAUSE, copy};
use jira_api::fake::{Call, FakeJira};
use support::Ui;
use support::large::{FILTER, assert_region, filtered, large, opened};

mod support;

const PARSER: &str = "Error in the JQL Query: The quoted string is not terminated.";
const QUOTED: &str = "export \"timeout";
const LINE: &str = "issues-refused";
const RETRY: &str = "issues-refused-retry";

fn text(announcement: u32) -> String {
    format!("{LINE}-text-{announcement}")
}

fn refused<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = opened(cx, fake);
    filtered(&mut ui, QUOTED);
    ui.await_has(&text(1));
    ui
}

fn searches(fake: &FakeJira) -> usize {
    fake.requests()
        .into_iter()
        .filter(|request| request.call == Call::SearchToDo)
        .filter(|request| request.detail.contains("text ~"))
        .count()
}

#[gpui::test]
fn the_line_reads_jiras_message_under_the_filter_bar_and_takes_no_focus(cx: &mut TestAppContext) {
    let fake = large();
    let mut ui = refused(cx, &fake);

    assert_region(&mut ui, LINE, Role::Status, PARSER);
    assert_region(&mut ui, &text(1), Role::Label, PARSER);
    assert_region(&mut ui, RETRY, Role::Button, strings::TRY_AGAIN);
    assert!(!ui.node(RETRY).disabled);
    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
    let bar = ui.bounds("issues-filters");
    let line = ui.bounds(LINE);
    let list = ui.bounds("issue-list");
    assert!(line.top() >= bar.bottom(), "{line:?} above {bar:?}");
    assert!(
        line.bottom() <= list.top() + px(1.),
        "{line:?} over {list:?}"
    );
}

#[gpui::test]
fn the_line_is_absent_on_the_epics_view_and_returns_with_the_same_region(cx: &mut TestAppContext) {
    let fake = large();
    let mut ui = refused(cx, &fake);

    ui.rig.handle.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    ui.settle();
    assert!(!ui.has(LINE));
    ui.rig.handle.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    ui.settle();

    assert!(ui.has(&text(1)));
    assert!(!ui.has(&text(2)));
}

#[gpui::test]
fn enter_on_try_again_keeps_the_disabled_button_focused_and_a_second_press_sends_nothing(
    cx: &mut TestAppContext,
) {
    let fake = large();
    let mut ui = refused(cx, &fake);
    let before = searches(&fake);
    ui.tab_to(RETRY);
    let held = fake.hold(Call::SearchToDo);

    ui.activate("enter");

    assert_eq!(searches(&fake), before + 1);
    let node = ui.node(RETRY);
    assert!(node.disabled);
    assert_eq!(node.label, strings::TRY_AGAIN);
    assert_eq!(ui.focused_id().as_deref(), Some(RETRY));
    assert_eq!(
        ui.issues_view().toolbar.count.as_deref(),
        Some(copy::FILTERING)
    );
    assert!(ui.has(&text(1)));
    ui.activate("space");
    assert_eq!(searches(&fake), before + 1);

    held.release();
    ui.await_has(&text(2));
    ui.settle();

    assert!(!ui.has(&text(1)));
    assert_region(&mut ui, LINE, Role::Status, PARSER);
    assert_region(&mut ui, &text(2), Role::Label, PARSER);
    assert!(!ui.node(RETRY).disabled);
    assert_eq!(ui.focused_id().as_deref(), Some(RETRY));
}

#[gpui::test]
fn the_dimming_and_its_end_leave_the_live_region_as_it_was(cx: &mut TestAppContext) {
    let fake = large();
    let mut ui = refused(cx, &fake);
    let held = fake.hold(Call::SearchToDo);

    ui.rig.handle.send(Intent::SetFilterText {
        text: "export \"other".to_owned(),
    });
    ui.advance(PAUSE);

    assert!(ui.has(&text(1)));
    assert!(!ui.has(&text(2)));
    held.release();
    ui.await_has(&text(2));
}

#[gpui::test]
fn focus_returns_to_the_filter_box_when_the_line_clears_under_the_button(cx: &mut TestAppContext) {
    let fake = large();
    let mut ui = refused(cx, &fake);
    ui.tab_to(RETRY);

    ui.rig.handle.send(Intent::SetFilterText {
        text: "export timeout".to_owned(),
    });
    ui.advance(PAUSE);
    for _ in 0..200 {
        if !ui.has(LINE) {
            break;
        }
        ui.advance(Duration::from_millis(50));
    }

    assert!(!ui.has(LINE));
    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
}

#[gpui::test]
fn a_long_message_wraps_inside_a_narrow_window(cx: &mut TestAppContext) {
    let fake = large();
    let mut ui = refused(cx, &fake);
    let wide = ui.bounds(LINE).size.height;

    ui.resize(520., 700.);

    let narrow = ui.bounds(LINE);
    assert!(narrow.right() <= px(520.), "{narrow:?}");
    assert!(narrow.size.height > wide, "{narrow:?} against {wide:?}");
    ui.assert_inside(RETRY, LINE);
}
