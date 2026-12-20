#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{ClipboardItem, Modifiers, MouseButton, Pixels, Point, Role, TestAppContext, point, px};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira, Held};
use support::{Ui, assert_no_token, assert_toast_clears_at_four_seconds, retype_title, save_title};

mod support;

const KEY: &str = "CASE-3";
const NEW: &str = "Fix login page";
const TOO_LONG: &str = "Summary must be less than 255 characters.";

fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> (Ui<'c>, String) {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.advance(Duration::from_secs(3));
    ui.open_issue(KEY);
    let title = ui.label("pane-title");
    (ui, title)
}

fn held_save(cx: &mut TestAppContext) -> (FakeJira, Ui<'_>, Held) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::EditIssue, KEY);
    let (mut ui, _) = opened(cx, &fake);
    save_title(&mut ui, NEW);
    (fake, ui, held)
}

fn edits(ui: &Ui<'_>) -> usize {
    ui.rig.requests_of(Call::EditIssue).len()
}

fn assert_closed_on(ui: &mut Ui<'_>, title: &str) {
    assert!(!ui.has("pane-title-field"));
    assert_eq!(ui.label("pane-title"), title);
    assert_eq!(edits(ui), 0);
    assert_eq!(ui.message(), None);
}

fn assert_marked(ui: &mut Ui<'_>) {
    for id in ["pane-title-saving", "issue-CASE-3-saving"] {
        let node = ui.node(id);
        assert_eq!(node.role, Role::Status, "{id}");
        assert_eq!(node.label, strings::SAVING, "{id}");
    }
    assert!(ui.node("pane-title").handler.is_none());
}

#[gpui::test]
fn a_click_opens_a_focused_field_on_the_shown_title_and_sends_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);
    let sent = fake.requests().len();
    assert_eq!(ui.node("pane-title").role, Role::Heading);

    ui.pointer_click("pane-title");

    assert!(ui.title_focused());
    assert_eq!(ui.label("pane-title-field"), strings::TITLE_FIELD);
    assert_eq!(ui.node("pane-title-field").role, Role::TextInput);
    assert_eq!(ui.title_value(), title);
    ui.type_text("!");
    assert_eq!(ui.title_value(), format!("{title}!"));
    assert_eq!(fake.requests().len(), sent);
    ui.assert_unique_ids();
}

#[gpui::test]
fn enter_and_space_on_the_focused_title_open_the_field(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);
    for key in ["enter", "space"] {
        ui.tab_to("pane-title");

        ui.activate(key);

        assert!(ui.title_focused(), "{key}");
        assert_eq!(ui.title_value(), title, "{key}");
        assert!(!ui.has("pane-title-required"), "{key}");
        ui.press("escape");
    }
    assert_closed_on(&mut ui, &title);
}

#[gpui::test]
fn shortcut_letters_type_into_the_field(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);
    ui.click("pane-title");
    let sent = fake.requests().len();
    let highlighted = ui.selected_rows();

    ui.type_text("/jkcsapelJKCSAPEL");
    ui.press("down");

    assert_eq!(ui.title_value(), format!("{title}/jkcsapelJKCSAPEL"));
    assert!(ui.title_focused());
    assert_eq!(ui.selected_rows(), highlighted);
    assert_eq!(ui.pane_key().as_deref(), Some(KEY));
    assert!(!ui.has("create-dialog"));
    assert_eq!(fake.requests().len(), sent);
}

#[gpui::test]
fn esc_cancels_the_field_and_a_second_esc_closes_the_pane(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);
    ui.click("pane-title");
    ui.type_text(" and more");

    ui.press("escape");

    assert_closed_on(&mut ui, &title);
    assert_eq!(ui.pane_key().as_deref(), Some(KEY));
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
}

#[gpui::test]
fn the_list_takes_the_keys_again_after_a_cancel(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, _) = opened(cx, &fake);
    ui.click("pane-title");
    ui.press("escape");
    assert_eq!(ui.selected_rows(), vec![KEY.to_owned()]);

    ui.press("k");
    ui.press("enter");

    assert_eq!(ui.pane_key().as_deref(), Some("CASE-7"));
}

fn reopen_and_type(ui: &mut Ui<'_>, title: &str) {
    ui.click("pane-title");
    assert_eq!(ui.title_value(), title);
    ui.type_text(" dropped");
}

#[gpui::test]
fn leaving_the_field_any_way_cancels_it(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);

    reopen_and_type(&mut ui, &title);
    ui.pointer_click_corner("pane-main");
    assert_closed_on(&mut ui, &title);

    reopen_and_type(&mut ui, &title);
    ui.press("tab");
    assert_closed_on(&mut ui, &title);
    assert!(!ui.title_focused());

    reopen_and_type(&mut ui, &title);
    ui.press("shift-tab");
    assert_closed_on(&mut ui, &title);

    reopen_and_type(&mut ui, &title);
    ui.pointer_click("issue-CASE-4");
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-4"));
    assert_ne!(ui.label("pane-title"), title);
    assert!(!ui.has("pane-title-field"));

    ui.open_issue(KEY);
    reopen_and_type(&mut ui, &title);
    ui.pointer_click("pane-close");
    assert!(!ui.has("issue-pane"));
    assert_eq!(edits(&ui), 0);
    assert_eq!(ui.message(), None);
}

fn middle(ui: &mut Ui<'_>, id: &str) -> Point<Pixels> {
    ui.bounds(id).center()
}

fn held_click(ui: &mut Ui<'_>, at: Point<Pixels>) {
    ui.cx
        .simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    ui.settle();
    ui.cx
        .simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    ui.settle();
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn open_field_menu(ui: &mut Ui<'_>) -> Point<Pixels> {
    let at = middle(ui, "pane-title-field");
    ui.cx
        .simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    ui.settle();
    ui.cx
        .simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    ui.settle();
    assert!(!ui.title_focused(), "the menu takes the focus");
    at
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn paste_item(menu: Point<Pixels>) -> Point<Pixels> {
    menu + point(px(30.), px(74.))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[gpui::test]
fn the_fields_own_menu_belongs_to_the_edit(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);
    ui.click("pane-title");
    ui.type_text(" extra");
    ui.cx
        .write_to_clipboard(ClipboardItem::new_string(" pas\nted".to_string()));

    open_field_menu(&mut ui);
    assert!(ui.has("pane-title-field"));
    ui.press("escape");
    assert!(ui.title_focused());
    assert_eq!(ui.pane_key().as_deref(), Some(KEY));

    let menu = open_field_menu(&mut ui);
    held_click(&mut ui, paste_item(menu));

    assert!(ui.title_focused());
    assert!(ui.title_value().contains(" pasted"), "{}", ui.title_value());
    assert!(ui.title_value().starts_with(&title[..3]));
    assert_eq!(edits(&ui), 0);
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[gpui::test]
fn a_press_outside_the_open_menu_leaves_the_field(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);

    reopen_and_type(&mut ui, &title);
    open_field_menu(&mut ui);
    ui.pointer_click_corner("pane-main");
    assert_closed_on(&mut ui, &title);

    reopen_and_type(&mut ui, &title);
    open_field_menu(&mut ui);
    ui.pointer_click("issue-CASE-4");
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-4"));
    assert!(!ui.has("pane-title-field"));
    assert_eq!(edits(&ui), 0);
}

#[gpui::test]
fn the_field_stays_open_until_an_outside_press_is_released(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);
    for target in ["issues-type", "issue-CASE-4"] {
        ui.open_issue(KEY);
        reopen_and_type(&mut ui, &title);
        let at = middle(&mut ui, target);

        ui.cx
            .simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        ui.settle();
        assert!(ui.has("pane-title-field"), "{target}");
        ui.cx
            .simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        ui.settle();

        assert!(!ui.has("pane-title-field"), "{target}");
    }
    assert_eq!(ui.pane_key().as_deref(), Some("CASE-4"));
    assert_eq!(edits(&ui), 0);
}

fn assert_a_low_press_on_a_status_runs_it(cx: &mut TestAppContext, message: bool) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);
    let option = ui
        .options()
        .into_iter()
        .find(|node| !node.selected && !node.disabled)
        .unwrap()
        .id;
    ui.click("pane-title");
    if message {
        retype_title(&mut ui, "");
        ui.press("enter");
        assert!(ui.has("pane-title-required"));
    }
    let shown = ui.bounds(&option);

    held_click(&mut ui, point(shown.center().x, shown.bottom() - px(3.)));

    assert_closed_on(&mut ui, &title);
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 1);
}

#[gpui::test]
fn a_press_on_a_status_below_the_open_field_runs_it(cx: &mut TestAppContext) {
    assert_a_low_press_on_a_status_runs_it(cx, false);
}

#[gpui::test]
fn a_press_on_a_status_below_the_required_message_runs_it(cx: &mut TestAppContext) {
    assert_a_low_press_on_a_status_runs_it(cx, true);
}

#[gpui::test]
fn an_unchanged_enter_closes_the_field_and_sends_nothing(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);
    ui.click("pane-title");
    ui.type_text(" ");

    ui.press("enter");

    assert_closed_on(&mut ui, &title);
    assert_eq!(ui.pane_key().as_deref(), Some(KEY));
}

#[gpui::test]
fn an_empty_enter_asks_for_a_title_until_typing_clears_it(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, _) = opened(cx, &fake);
    ui.click("pane-title");
    for text in ["", "   "] {
        retype_title(&mut ui, text);

        ui.press("enter");

        assert!(ui.title_focused());
        let required = ui.node("pane-title-required");
        assert_eq!(required.role, Role::Alert);
        assert_eq!(required.label, "A title is required.");
        ui.assert_unique_ids();
    }
    ui.press("left");
    assert!(ui.has("pane-title-required"));

    ui.type_text("x");

    assert!(!ui.has("pane-title-required"));
    assert!(ui.has("pane-title-field"));
    assert_eq!(edits(&ui), 0);
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn a_title_off_the_edit_screen_is_plain_text(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.screen_without_summary(KEY));
    let (mut ui, title) = opened(cx, &fake);
    let node = ui.node("pane-title");
    assert_eq!(node.role, Role::Heading);
    assert!(node.handler.is_none());

    ui.pointer_click("pane-title");
    ui.press("tab");
    ui.press("enter");

    assert_closed_on(&mut ui, &title);
}

#[gpui::test]
fn a_changed_title_is_trimmed_sent_and_shown_after_a_relaunch(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, _) = opened(cx, &fake);

    save_title(&mut ui, &format!("  {NEW}  "));

    let sent = ui.rig.requests_of(Call::EditIssue);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].detail,
        format!(r#"{{"fields":{{"summary":"{NEW}"}}}}"#)
    );
    assert_eq!(ui.rig.requests_of(Call::ReadSummary).len(), 1);
    assert_eq!(ui.label("pane-title"), NEW);
    assert!(ui.row_label(KEY).contains(NEW));
    assert!(!ui.has("pane-title-saving"));
    assert!(!ui.has("issue-CASE-3-saving"));
    assert!(!ui.has("pane-title-note"));
    assert_eq!(ui.message(), None);

    let rig = ui.relaunch();
    let mut ui = rig.open(cx);
    ui.open_issue(KEY);
    assert_eq!(ui.label("pane-title"), NEW);
    assert!(ui.row_label(KEY).contains(NEW));
}

#[gpui::test]
fn a_pasted_line_break_is_dropped(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, _) = opened(cx, &fake);
    ui.click("pane-title");
    retype_title(&mut ui, "");
    ui.cx
        .write_to_clipboard(ClipboardItem::new_string("Fix\r\nlogin\n".to_string()));

    ui.press(if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    });

    assert_eq!(ui.title_value(), "Fixlogin");
}

#[gpui::test]
fn the_pending_title_shows_at_once_with_a_mark_and_a_lock(cx: &mut TestAppContext) {
    let (_fake, mut ui, held) = held_save(cx);

    assert_eq!(ui.label("pane-title"), NEW);
    assert!(ui.row_label(KEY).contains(NEW));
    assert_marked(&mut ui);
    assert!(!ui.title_focused());
    ui.pointer_click("pane-title");
    ui.press("enter");
    assert!(!ui.has("pane-title-field"));
    assert!(!ui.has("pane-saving"));
    ui.assert_unique_ids();

    held.release();
    ui.settle();

    assert_eq!(edits(&ui), 1);
    assert!(!ui.has("pane-title-saving"));
    assert!(!ui.has("issue-CASE-3-saving"));
    assert!(ui.node("pane-title").handler.is_some());
}

#[gpui::test]
fn the_mark_and_the_lock_belong_to_the_edited_issue(cx: &mut TestAppContext) {
    let (fake, mut ui, first) = held_save(cx);
    ui.click("pane-close");
    ui.open_issue("CASE-4");
    assert!(!ui.has("pane-title-saving"));
    assert!(!ui.has("issue-CASE-4-saving"));
    let second = fake.hold_on(Call::EditIssue, "CASE-4");
    save_title(&mut ui, "Second title");
    assert!(ui.has("issue-CASE-3-saving"));
    assert!(ui.has("issue-CASE-4-saving"));

    let read = fake.hold_on(Call::ReadIssue, KEY);
    ui.open_issue(KEY);
    assert_eq!(ui.label("pane-title"), NEW);
    assert_marked(&mut ui);
    read.release();
    ui.settle();
    assert_eq!(ui.label("pane-title"), NEW);
    assert_marked(&mut ui);
    support::some(ui.options());
    assert!(ui.options().iter().all(|node| !node.disabled));

    second.release();
    ui.settle();
    assert!(!ui.has("issue-CASE-4-saving"));
    assert_marked(&mut ui);

    ui.open_issue("CASE-4");
    first.release();
    ui.settle();
    assert!(!ui.has("issue-CASE-3-saving"));
    assert_eq!(ui.label("pane-title"), "Second title");
}

#[gpui::test]
fn the_window_keeps_responding_while_a_save_is_held(cx: &mut TestAppContext) {
    let (_fake, mut ui, held) = held_save(cx);
    ui.press("j");
    ui.press("j");
    ui.press("k");

    ui.press("enter");
    let opened = ui.pane_key().unwrap();
    assert_ne!(opened, KEY);
    ui.press("escape");

    assert!(!ui.has("issue-pane"));
    assert!(ui.has("issue-CASE-3-saving"));
    drop(held);
}

#[gpui::test]
fn a_save_that_ends_while_the_pane_loads_holds_the_kept_title(cx: &mut TestAppContext) {
    let (fake, mut ui, held) = held_save(cx);
    ui.click("pane-close");
    let read = fake.hold_on(Call::ReadIssue, KEY);
    ui.open_issue(KEY);

    held.release();
    ui.settle();

    assert_eq!(ui.label("pane-title"), NEW);
    assert!(ui.node("pane-title").handler.is_none());
    assert!(!ui.has("pane-title-saving"));
    read.release();
    ui.settle();
    assert_eq!(ui.label("pane-title"), NEW);
    assert!(ui.node("pane-title").handler.is_some());
}

#[gpui::test]
fn a_refused_title_is_restored_with_jiras_words_in_a_four_second_toast(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let (mut ui, title) = opened(cx, &fake);

    save_title(&mut ui, &"t".repeat(256));

    assert_eq!(
        ui.message().unwrap(),
        format!("{KEY} Summary not saved: {TOO_LONG} (HTTP 400)")
    );
    assert_eq!(ui.node("message").role, Role::Alert);
    assert_eq!(ui.label("pane-title"), title);
    assert!(ui.row_label(KEY).contains(&title));
    assert!(!ui.has("issue-CASE-3-saving"));
    assert_eq!(ui.rig.requests_of(Call::ReadSummary).len(), 0);
    let dismiss = ui.node("message-dismiss");
    assert_eq!(dismiss.role, Role::Button);
    assert_eq!(dismiss.label, strings::DISMISS);
    ui.assert_unique_ids();
    assert_no_token(&mut ui);
    ui.hover("message");
    assert_toast_clears_at_four_seconds(&mut ui, "issue-pane");
    ui.click("pane-title");
    assert_eq!(ui.title_value(), title);
}

#[gpui::test]
fn dismiss_clears_the_failure_toast_at_once(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::EditIssue, JiraError::Unreachable);
    let (mut ui, _) = opened(cx, &fake);
    save_title(&mut ui, NEW);
    assert_eq!(
        ui.message().unwrap(),
        format!("{KEY} Summary not saved: no response from Jira.")
    );
    assert_no_token(&mut ui);

    ui.pointer_click("message-dismiss");

    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn a_failed_read_back_shows_the_note_and_no_toast(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.fail_next(Call::ReadSummary, JiraError::Unreachable);
    let (mut ui, _) = opened(cx, &fake);

    save_title(&mut ui, NEW);

    let note = ui.node("pane-title-note");
    assert_eq!(note.role, Role::Status);
    assert_eq!(note.label, copy::REREAD);
    assert_eq!(ui.label("pane-title"), NEW);
    assert!(ui.row_label(KEY).contains(NEW));
    assert_eq!(ui.message(), None);
    ui.assert_unique_ids();
    ui.click("pane-title");
    assert!(!ui.has("pane-title-note"));
}
