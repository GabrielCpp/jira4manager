#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use gpui::{Role, TestAppContext};
use j4m_core::test_support::{MachineTime, budget_guard};
use j4m_core::{PAUSE, copy};
use jira_api::LOOKUP_FIELDS;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario::{self, add_issue};
use support::board::{rank_world, signed_in_to_board};
use support::{Ui, none};

mod support;

const OPEN: &str = if cfg!(target_os = "macos") {
    "cmd-p"
} else {
    "ctrl-p"
};
const PALETTE: &str = if cfg!(target_os = "macos") {
    "cmd-k"
} else {
    "ctrl-k"
};
const DIALOG: &str = "command-palette";
const SEARCH: &str = "palette-search";
const LOOKUP: &str = "palette-option-lookup";

fn option(key: &str) -> String {
    format!("palette-option-{key}")
}

fn typed(ui: &mut Ui<'_>, text: &str) {
    ui.type_text(text);
    ui.advance(PAUSE);
}

fn results(ui: &mut Ui<'_>) -> Vec<String> {
    ui.ids_of(DIALOG, Role::ListBoxOption)
}

fn read_requests(fake: &FakeJira) -> Vec<jira_api::local_jira::Recorded> {
    fake.requests()
        .into_iter()
        .filter(|request| request.call == Call::ReadRow)
        .collect()
}

fn reads(fake: &FakeJira) -> usize {
    read_requests(fake).len()
}

fn clear_search(ui: &mut Ui<'_>) {
    let length = ui.palette_text().chars().count();
    for _ in 0..length {
        ui.cx.simulate_keystrokes("backspace");
    }
    ui.settle();
}

fn arrived_later(cx: &mut TestAppContext) -> (FakeJira, Ui<'_>, String) {
    let fake = FakeJira::mockup_world();
    let ui = Ui::signed_in_with(cx, &fake);
    let key = add_issue(&fake, "CASE", "Task", "Checkout timeout", "To Do");
    (fake, ui, key)
}

fn unsettled(ui: &mut Ui<'_>) {
    ui.cx.run_until_parked();
    ui.redraw();
}

fn await_unsettled(ui: &mut Ui<'_>, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ui.has(id) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(3));
        unsettled(ui);
    }
    assert!(ui.has(id), "{id} never drew");
}

fn await_gone(ui: &mut Ui<'_>, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while ui.has(id) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(3));
        unsettled(ui);
    }
    assert!(!ui.has(id), "{id} never left");
}

#[gpui::test]
fn ctrl_p_opens_go_to_issue_with_the_search_box_focused_and_sends_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.clear_requests();
    none(ui.find(DIALOG));
    ui.press(OPEN);
    assert!(ui.has(DIALOG));
    assert_eq!(ui.focused_id().as_deref(), Some(SEARCH));
    assert_eq!(ui.label("palette-title"), copy::PALETTE_ISSUES);
    assert_eq!(ui.node(SEARCH).label, copy::PALETTE_ISSUES);
    assert_eq!(
        ui.label("palette-footer"),
        copy::palette_searching("Case Platform")
    );
    assert_eq!(fake.requests().len(), 0);
    ui.assert_unique_ids();
}

#[gpui::test]
fn the_other_platforms_modifier_and_extra_modifiers_do_not_open_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let chords = if cfg!(target_os = "macos") {
        ["ctrl-p", "cmd-shift-p", "cmd-alt-p"]
    } else {
        ["cmd-p", "ctrl-shift-p", "ctrl-alt-p"]
    };
    for chord in chords {
        ui.press(chord);
        none(ui.find(DIALOG));
    }
    ui.press(OPEN);
    assert!(ui.has(DIALOG));
}

#[gpui::test]
fn the_chords_switch_the_mode_and_the_same_chord_closes(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.tab_to("issue-CASE-3");
    ui.press(OPEN);
    ui.type_text("abc");
    ui.press(PALETTE);
    assert_eq!(ui.label("palette-title"), copy::PALETTE_COMMANDS);
    assert_eq!(ui.focused_id().as_deref(), Some(SEARCH));
    ui.press(OPEN);
    assert_eq!(ui.label("palette-title"), copy::PALETTE_ISSUES);
    ui.press(OPEN);
    none(ui.find(DIALOG));
    assert_eq!(ui.focused_id().as_deref(), Some("issue-CASE-3"));
}

#[gpui::test]
fn a_chord_over_the_create_dialog_opens_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("issues-new-issue");
    ui.press(OPEN);
    none(ui.find(DIALOG));
    assert!(ui.has("create-dialog"));
}

#[gpui::test]
fn part_of_a_summary_lists_the_issue_with_its_type_key_status_and_summary_and_enter_opens_it(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let key = "CASE-3".to_owned();
    let summary = "Reconcile ledger exports".to_owned();
    fake.with_world(|world| {
        world.issue_mut(&key).unwrap().summary.clone_from(&summary);
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.clear_requests();
    ui.press(OPEN);
    typed(&mut ui, "ledger");
    let row = ui.node(&option(&key));
    assert_eq!(row.role, Role::ListBoxOption);
    assert!(
        row.label.contains(&key) && row.label.contains(&summary),
        "{}",
        row.label
    );
    for part in ["type", "key", "status", "summary"] {
        assert!(ui.shown(&format!("{}-{part}", option(&key))), "{part}");
    }
    assert_eq!(reads(&fake), 0);
    ui.press("enter");
    none(ui.find(DIALOG));
    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
    ui.assert_unique_ids();
}

#[gpui::test]
fn an_exact_key_lists_first_in_any_case_without_a_request(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press(OPEN);
    typed(&mut ui, "case-3");
    assert_eq!(results(&mut ui)[0], option("CASE-3"));
    none(ui.find(LOOKUP));
    assert_eq!(reads(&fake), 0);
}

#[gpui::test]
fn text_nothing_matches_and_no_complete_key_shows_nothing_matches_and_keeps_the_text(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press(OPEN);
    for text in [
        "zzz",
        "-812",
        "CASE-812a",
        "CASE--8",
        "CASE 812",
        "CASE-8-1",
    ] {
        clear_search(&mut ui);
        typed(&mut ui, text);
        assert_eq!(
            ui.label("palette-nothing"),
            copy::nothing_matches(text),
            "{text}"
        );
        assert_eq!(ui.palette_text(), text);
        none(ui.find(LOOKUP));
    }
    clear_search(&mut ui);
    fake.clear_requests();
    ui.type_text("CASE-");
    none(ui.find(LOOKUP));
    assert_eq!(reads(&fake), 0);
}

#[gpui::test]
fn a_complete_key_shows_looking_up_while_jira_answers_and_the_box_keeps_taking_keys(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui, key) = arrived_later(cx);
    let held = fake.hold_on(Call::ReadRow, &key);
    ui.press(OPEN);
    ui.cx.simulate_input(&key.to_lowercase());
    await_unsettled(&mut ui, LOOKUP);
    let line = ui.node(LOOKUP);
    assert_eq!(line.label, copy::looking_up(&key));
    assert!(line.pending);
    assert_eq!(line.role, Role::ListBoxOption);
    ui.cx.simulate_keystrokes("backspace");
    unsettled(&mut ui);
    assert_eq!(ui.focused_id().as_deref(), Some(SEARCH));
    ui.cx.simulate_input("1");
    unsettled(&mut ui);
    let request = &read_requests(&fake)[0];
    assert_eq!(request.target, key);
    assert_eq!(request.detail, LOOKUP_FIELDS.join(","));
    held.release();
    ui.settle();
    assert_ne!(ui.focused_id(), None);
}

#[gpui::test]
fn the_answer_replaces_the_looking_up_row_with_the_issue_and_enter_opens_it_over_the_list(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui, key) = arrived_later(cx);
    let rows = ui.rows();
    assert!(!rows.contains(&key));
    ui.press(OPEN);
    typed(&mut ui, &key);
    none(ui.find(LOOKUP));
    assert_eq!(results(&mut ui), [option(&key)]);
    ui.press("enter");
    none(ui.find(DIALOG));
    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
    assert_eq!(ui.rows(), rows);
    assert_eq!(reads(&fake), 1);
}

#[gpui::test]
fn the_same_key_typed_again_is_one_read_and_a_new_opening_asks_again(cx: &mut TestAppContext) {
    let (fake, mut ui, key) = arrived_later(cx);
    ui.press(OPEN);
    ui.type_text(&key);
    clear_search(&mut ui);
    ui.type_text("zz");
    clear_search(&mut ui);
    ui.type_text(&key);
    assert_eq!(reads(&fake), 1);
    ui.press("escape");
    ui.press(OPEN);
    ui.type_text(&key);
    assert_eq!(reads(&fake), 2);
}

#[gpui::test]
fn a_five_second_lookup_leaves_the_window_handling_typing_moving_and_escape(
    cx: &mut TestAppContext,
) {
    let _budget = budget_guard();
    let (fake, mut ui, key) = arrived_later(cx);
    fake.delay_on(Call::ReadRow, Some(&key), Duration::from_secs(5));
    let started = MachineTime::now();
    ui.press(OPEN);
    ui.cx.simulate_input(&key);
    await_unsettled(&mut ui, LOOKUP);
    ui.cx.simulate_input("x");
    unsettled(&mut ui);
    assert_eq!(ui.palette_text(), format!("{key}x"));
    ui.cx.simulate_keystrokes("down up");
    unsettled(&mut ui);
    ui.cx.simulate_keystrokes("escape");
    await_gone(&mut ui, DIALOG);
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
}

#[gpui::test]
fn a_key_jira_does_not_know_reads_as_not_found_and_enter_does_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press(OPEN);
    ui.type_text("case-999999");
    let line = ui.node(LOOKUP);
    assert_eq!(line.label, copy::no_issue_under("CASE-999999"));
    assert!(!line.pending);
    ui.press("enter");
    assert!(ui.has(DIALOG));
    none(ui.find("issue-pane"));
}

#[gpui::test]
fn a_failed_lookup_names_the_status_and_try_again_asks_once_more(cx: &mut TestAppContext) {
    let (fake, mut ui, key) = arrived_later(cx);
    fake.refuse_next_on(Call::ReadRow, &key, 503);
    ui.press(OPEN);
    ui.type_text(&key);
    assert_eq!(ui.node(LOOKUP).label, copy::lookup_failed(&key, Some(503)));
    let retry = ui.node("palette-option-lookup-retry");
    assert_eq!(retry.role, Role::ListBoxOption);
    assert_eq!(retry.label, "Try again");
    ui.assert_unique_ids();
    assert!(ui.has("palette-error"));
    ui.click("palette-option-lookup-retry");
    assert_eq!(reads(&fake), 2);
    none(ui.find(LOOKUP));
    assert_eq!(results(&mut ui), [option(&key)]);
    none(ui.find("issue-pane"));
}

#[gpui::test]
fn enter_on_the_failed_row_is_try_again(cx: &mut TestAppContext) {
    let (fake, mut ui, key) = arrived_later(cx);
    fake.refuse_next_on(Call::ReadRow, &key, 500);
    ui.press(OPEN);
    ui.type_text(&key);
    ui.press("enter");
    assert_eq!(reads(&fake), 2);
    assert_eq!(results(&mut ui), [option(&key)]);
}

#[gpui::test]
fn an_answer_for_text_the_box_no_longer_holds_is_discarded(cx: &mut TestAppContext) {
    let (fake, mut ui, key) = arrived_later(cx);
    let held = fake.hold_on(Call::ReadRow, &key);
    ui.press(OPEN);
    ui.cx.simulate_input(&key);
    await_unsettled(&mut ui, LOOKUP);
    ui.cx.simulate_input("-9");
    unsettled(&mut ui);
    held.release();
    ui.settle();
    assert_eq!(ui.palette_text(), format!("{key}-9"));
    assert!(!results(&mut ui).contains(&option(&key)));
}

#[gpui::test]
fn a_looked_up_issue_opens_over_a_board_that_has_no_card_for_it(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    let key = add_issue(&fake, "CASE1", "Task", "Late arrival", "To Do");
    ui.press(OPEN);
    typed(&mut ui, &key);
    ui.press("enter");
    none(ui.find(DIALOG));
    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
    none(ui.find(&format!("card-{key}")));
}

#[gpui::test]
fn a_key_of_another_sidebar_project_switches_to_its_issues_view_and_opens_the_pane(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let key = add_issue(&fake, "CASE1", "Task", "Portal claim page", "To Do");
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_eq!(ui.current_projects(), ["CASE"]);
    ui.press(OPEN);
    typed(&mut ui, &key);
    assert!(ui.node(&option(&key)).label.ends_with(", CASE1"));
    ui.press("enter");
    none(ui.find(DIALOG));
    assert_eq!(ui.current_projects(), ["CASE1"]);
    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
}

#[gpui::test]
fn esc_in_a_pane_opened_from_the_palette_returns_focus_to_the_row_that_held_it(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.tab_to("issue-CASE-3");
    ui.press(OPEN);
    typed(&mut ui, "case-4");
    ui.press("enter");
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-4"));
    ui.press("escape");
    none(ui.find("issue-pane"));
    assert_eq!(ui.focused_id().as_deref(), Some("issue-CASE-3"));
}

#[gpui::test]
fn esc_in_a_pane_opened_from_the_palette_returns_focus_to_the_filter_box(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.focus_filter();
    let origin = ui.focused_id();
    ui.press(OPEN);
    typed(&mut ui, "case-4");
    ui.press("enter");
    ui.press("escape");
    none(ui.find("issue-pane"));
    assert_eq!(ui.focused_id(), origin);
}

#[gpui::test]
fn esc_closes_the_palette_and_returns_focus_while_a_lookup_is_in_flight(cx: &mut TestAppContext) {
    let (fake, mut ui, key) = arrived_later(cx);
    let held = fake.hold_on(Call::ReadRow, &key);
    ui.tab_to("issue-CASE-3");
    ui.press(OPEN);
    ui.cx.simulate_input(&key);
    await_unsettled(&mut ui, LOOKUP);
    ui.cx.simulate_keystrokes("escape");
    await_gone(&mut ui, DIALOG);
    assert_eq!(ui.focused_id().as_deref(), Some("issue-CASE-3"));
    held.release();
    ui.settle();
    none(ui.find("issue-pane"));
}

#[gpui::test]
fn esc_in_a_pane_opened_from_the_palette_returns_focus_to_the_board_card(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.tab_to("card-CASE1-2");
    ui.press(OPEN);
    typed(&mut ui, "case1-3");
    ui.press("enter");
    assert_eq!(ui.pane_key().as_deref(), Some("CASE1-3"));
    ui.press("escape");
    none(ui.find("issue-pane"));
    assert_eq!(ui.focused_id().as_deref(), Some("card-CASE1-2"));
}

#[gpui::test]
fn esc_in_a_pane_opened_from_the_palette_returns_focus_to_the_epics_row(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let _ = scenario::epics_in_case(&fake);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let rows = ui.epic_rows();
    let (origin, other) = (format!("epic-{}", rows[0]), rows[1].clone());
    ui.tab_to(&origin);
    ui.press(OPEN);
    typed(&mut ui, &other);
    ui.press("enter");
    assert!(ui.has("pane-header") || ui.has("epic-pane-header"));
    ui.press("escape");
    none(ui.find("pane-header"));
    assert_eq!(ui.focused_id().as_deref(), Some(origin.as_str()));
}

fn matching_world() -> (FakeJira, String) {
    let fake = FakeJira::mockup_world();
    let key = add_issue(
        &fake,
        "CASE",
        "Bug",
        "Export timeout on the claims report",
        "To Do",
    );
    (fake, key)
}

#[gpui::test]
fn the_box_stays_usable_and_says_it_is_busy_while_the_search_is_out(cx: &mut TestAppContext) {
    let (fake, key) = matching_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let held = fake.hold(Call::SearchPalette);
    ui.press(OPEN);
    let before = ui.bounds(SEARCH);
    ui.cx.simulate_input("export");
    ui.advance(PAUSE);
    unsettled(&mut ui);
    assert_eq!(ui.focused_id().as_deref(), Some(SEARCH));
    assert_eq!(ui.palette_text(), "export");
    assert!(ui.has("palette-loading"));
    let line = ui.node("palette-option-search");
    assert_eq!(line.role, Role::Status);
    assert_eq!(line.label, copy::SEARCHING_JIRA);
    assert!(line.pending);
    none(ui.find(&option(&key)));
    ui.cx.simulate_input("s");
    unsettled(&mut ui);
    assert_eq!(ui.palette_text(), "exports");
    assert_eq!(ui.bounds(SEARCH), before);
    ui.advance(PAUSE);
    held.release();
    ui.settle();
    none(ui.find("palette-loading"));
    none(ui.find("palette-option-search"));
    assert_eq!(ui.bounds(SEARCH), before);
}

#[gpui::test]
fn a_match_the_app_does_not_hold_lists_selected_and_enter_opens_its_pane(cx: &mut TestAppContext) {
    let (fake, key) = matching_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press(OPEN);
    typed(&mut ui, "export tim");
    assert!(results(&mut ui).contains(&option(&key)));
    assert!(ui.node(&option(&key)).selected);
    none(ui.find("palette-loading"));
    ui.press("enter");
    none(ui.find(DIALOG));
    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
}

#[gpui::test]
fn the_keys_row_and_the_matches_draw_together_and_try_again_is_an_option(cx: &mut TestAppContext) {
    let (fake, mut ui, key) = arrived_later(cx);
    let held = fake.hold_on(Call::ReadRow, &key);
    ui.press(OPEN);
    ui.cx.simulate_input(&key);
    ui.advance(PAUSE);
    unsettled(&mut ui);
    assert!(ui.node(LOOKUP).pending);
    none(ui.find("palette-option-search"));
    held.release();
    ui.settle();

    let (fake, mut ui, key) = arrived_later(cx);
    fake.refuse_next_on(Call::ReadRow, &key, 503);
    ui.press(OPEN);
    typed(&mut ui, &key);
    assert_eq!(ui.node("palette-error").role, Role::Alert);
    assert_eq!(
        ui.node("palette-error").label,
        copy::lookup_failed(&key, Some(503))
    );
    assert_eq!(ui.node(LOOKUP).label, copy::lookup_failed(&key, Some(503)));
    assert_eq!(
        ui.node("palette-option-lookup-retry").role,
        Role::ListBoxOption
    );
    ui.cx.simulate_keystrokes("down");
    ui.settle();
    ui.press("enter");
    assert_eq!(reads(&fake), 2);
}

#[gpui::test]
fn nothing_matches_shows_the_text_and_enter_keeps_the_palette_open(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press(OPEN);
    for text in ["zzzqx", "\""] {
        clear_search(&mut ui);
        typed(&mut ui, text);
        assert_eq!(ui.label("palette-nothing"), copy::nothing_matches(text));
        none(ui.find("palette-options"));
        ui.press("enter");
        assert!(ui.has(DIALOG));
    }
}

#[gpui::test]
fn a_failed_search_is_tried_again_from_the_keyboard_and_by_a_click(cx: &mut TestAppContext) {
    for by_click in [false, true] {
        let (fake, key) = matching_world();
        fake.refuse_next(Call::SearchPalette, 500);
        let mut ui = Ui::signed_in_with(cx, &fake);
        ui.press(OPEN);
        typed(&mut ui, "export tim");
        let error = ui.node("palette-search-error");
        assert_eq!(error.role, Role::Alert);
        assert_eq!(error.label, copy::search_failed(Some(500)));
        let retry = ui.node("palette-option-search-retry");
        assert_eq!(retry.label, "Try again");
        assert!(retry.selected);
        assert_eq!(retry.role, Role::ListBoxOption);
        assert_eq!(ui.ids_of("palette-options", Role::Button).len(), 0);
        ui.assert_unique_ids();
        if by_click {
            ui.click("palette-option-search-retry");
        } else {
            ui.press("enter");
        }
        assert_eq!(ui.focused_id().as_deref(), Some(SEARCH));
        ui.settle();
        none(ui.find("palette-search-error"));
        assert!(results(&mut ui).contains(&option(&key)));
    }
}

#[gpui::test]
fn a_held_key_is_still_listed_and_opens_when_the_search_fails(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::SearchPalette, 500);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press(OPEN);
    typed(&mut ui, "case-3");
    assert_eq!(
        ui.label("palette-search-error"),
        copy::search_failed(Some(500))
    );
    assert_eq!(
        results(&mut ui),
        [option("CASE-3"), "palette-option-search-retry".to_owned()]
    );
    assert!(ui.node(&option("CASE-3")).selected);
    ui.press("enter");
    none(ui.find(DIALOG));
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-3"));
}
