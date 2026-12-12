#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::TestAppContext;
use j4m_core::copy;
use j4m_core::test_support::{MachineTime, budget_guard};
use jira_api::local_jira::{Call, FakeJira, descriptions};
use jira_api::scenario;
use support::content::{DESCRIPTION, FIELD, PREVIEW, PREVIEW_TAB, WRITE, opened, seeded};
use support::{Ui, block_placeholders, ids, pane_limits, tab_answers_within};

mod support;

const KEY: &str = "CASE-3";

#[gpui::test]
fn the_large_description_shows_within_a_second_and_answers_a_key(cx: &mut TestAppContext) {
    let _budget = budget_guard();
    let (show_limit, key_limit) = pane_limits();
    let fake = FakeJira::mockup_world();
    scenario::with_rich_description(&fake, KEY, descriptions::document("large").unwrap());
    let held = fake.hold_on(Call::ReadIssue, KEY);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue(KEY);
    assert!(!ui.has("description"));
    let released = MachineTime::now();
    held.release();
    while !ui.has("description-placeholder-99") {
        ui.cx.run_until_parked();
        ui.redraw();
        assert!(
            released.elapsed() < show_limit,
            "the description never showed"
        );
    }
    let shown = released.elapsed();
    assert!(shown < show_limit, "shown after {shown:?}");
    ui.settle();
    assert_eq!(ids(&mut ui, "description-block-").len(), 400);
    assert_eq!(
        block_placeholders(&mut ui),
        vec![copy::not_shown("Panel"); 100]
    );
    tab_answers_within(&mut ui, key_limit);
}

#[gpui::test]
fn twenty_thousand_characters_take_a_key_and_each_tab_quickly(cx: &mut TestAppContext) {
    let _budget = budget_guard();
    let limit = if cfg!(debug_assertions) {
        Duration::from_millis(800)
    } else {
        Duration::from_millis(200)
    };
    let fake = seeded("twenty_thousand_characters");
    let mut ui = opened(cx, &fake);
    ui.open_editor(DESCRIPTION);
    let before = ui.editor_text();
    assert!(before.len() >= 20_000, "{}", before.len());

    let pressed = MachineTime::now();
    ui.cx.simulate_input("z");
    ui.cx.run_until_parked();
    ui.redraw();
    let keyed = pressed.elapsed();
    assert_eq!(ui.editor_text(), format!("{before}z"));
    assert!(keyed < limit, "key shown after {keyed:?}");

    for (tab, shown) in [(PREVIEW_TAB, PREVIEW), (WRITE, FIELD)] {
        let pressed = MachineTime::now();
        assert!(ui.click_without_settling(tab));
        while !ui.has(shown) {
            ui.cx.run_until_parked();
            ui.redraw();
            assert!(pressed.elapsed() < limit * 4, "{shown} never showed");
        }
        let answered = pressed.elapsed();
        assert!(answered < limit, "{shown} after {answered:?}");
    }
}
