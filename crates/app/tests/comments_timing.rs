#![allow(clippy::unwrap_used)]

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use jira_api::fake::{Call, FakeJira, scenarios};
use support::{Ui, by_build, ids_in, pane_limits, tab_answers_within};

mod support;

const KEY: &str = "CASE-1";

static TURN: Mutex<()> = Mutex::new(());

#[gpui::test]
fn a_five_second_comment_read_leaves_the_fields_drawn_and_a_key_answered(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let (show_limit, key_limit) = pane_limits();
    let fake = FakeJira::mockup_world();
    fake.delay_on(Call::IssueComments, Some(KEY), Duration::from_secs(5));
    let mut ui = Ui::signed_in_with(cx, &fake);
    let opened = Instant::now();
    assert!(ui.click_without_settling(&format!("issue-{KEY}")));
    while !(ui.has("description") && ui.has("comments-skeleton")) {
        ui.cx.run_until_parked();
        ui.redraw();
        assert!(
            opened.elapsed() < show_limit,
            "the fields never drew beside the skeleton"
        );
    }
    let shown = opened.elapsed();
    assert!(shown < show_limit, "drawn after {shown:?}");
    assert!(ui.has("pane-title"));

    tab_answers_within(&mut ui, key_limit);
    assert!(ui.has("comments-skeleton"));
}

#[gpui::test]
fn a_thousand_comments_list_in_order_and_take_a_key_quickly(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let show_limit = by_build(Duration::from_secs(20), Duration::from_secs(4));
    let key_limit = by_build(Duration::from_secs(2), Duration::from_millis(400));
    let fake = FakeJira::mockup_world();
    scenarios::with_comments(&fake, "CASE-2", 1000);
    let mut ui = Ui::signed_in_with(cx, &fake);
    let opened = Instant::now();
    ui.open_issue("CASE-2");
    assert_eq!(ui.label("comments-header"), "Comments \u{b7} 1000");
    assert_eq!(ids_in(&mut ui, "comment-row-").len(), 1000);
    let shown = opened.elapsed();
    assert!(shown < show_limit, "listed after {shown:?}");

    tab_answers_within(&mut ui, key_limit);
}
