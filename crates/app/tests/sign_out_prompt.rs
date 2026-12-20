#![allow(clippy::unwrap_used)]

mod support;

use accesskit::Live;
use gpui::{Role, TestAppContext};
use j4m_app::a11y;
use j4m_app::strings;
use j4m_app::views::attach_picker::ADD_ID;
use j4m_app::views::child_row::remove_id as child_remove_id;
use j4m_app::views::header::MENU_ID;
use j4m_app::views::issue_properties;
use j4m_app::views::list_end;
use j4m_app::views::refused_filter;
use j4m_app::views::settings::{
    CHOOSE_ID, CLOSE_ID, FOLDER_ID, PANE_ID as SETTINGS_PANE_ID, SWITCH_ID,
};
use j4m_app::views::sidebar::{SETTINGS_ID, SIGN_OUT_ID};
use j4m_app::views::sign_out_prompt::{
    CANCEL_ID, DELETE_ID, DESCRIPTION_ID, DIALOG_ID, KEEP_ID, SCRIM_ID, TITLE_ID,
};
use j4m_app::views::type_picker;
use j4m_core::snapshot::{PaletteContext, PaletteIntent, PaletteMode};
use j4m_core::test_support::KeychainMode;
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, FakeJira, FilterFault};
use jira_api::scenario::{self, large_epics};

use support::board::{mix_world, opened_backlog, row_of};
use support::epics::focus_is;
use support::kept_copy::{BANNER, NOTES, OTHER, answer, assert_delete_banner, signed_in, turn_on};
use support::large;
use support::{Setup, Ui, open_property};

const TWO_FILES_BANNER: &str =
    "2 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder.";

fn open_prompt_from_sidebar(ui: &mut Ui<'_>) {
    ui.click(SIGN_OUT_ID);
    assert!(ui.has(DIALOG_ID));
}

fn open_palette(ui: &mut Ui<'_>) {
    let chord = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    ui.press(chord);
}

fn close_settings(ui: &mut Ui<'_>) {
    ui.click(CLOSE_ID);
}

fn assert_copy_off_in_settings(ui: &mut Ui<'_>) {
    ui.click(SETTINGS_ID);
    assert_eq!(ui.node(SWITCH_ID).toggled, Some(false));
    assert_eq!(ui.label(FOLDER_ID), copy::NO_FOLDER);
}

fn run_palette_command(ui: &mut Ui<'_>, query: &str) {
    open_palette(ui);
    assert!(ui.has("command-palette"));
    ui.type_text(query);
    ui.press("enter");
}

fn open_prompt_from_palette(ui: &mut Ui<'_>) {
    run_palette_command(ui, "sign out");
    assert!(ui.has(DIALOG_ID));
}

#[gpui::test]
fn sign_out_prompt_renders_modal_dialog_with_exact_copy_row_order_and_centering(
    cx: &mut TestAppContext,
) {
    let mut ui = signed_in(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);
    ui.resize(640., 800.);
    open_prompt_from_palette(&mut ui);

    let dialog = ui.node(DIALOG_ID);
    assert_eq!(dialog.role, Role::AlertDialog);
    assert_eq!(dialog.label, "Delete the copy in ~/notes/jira too?");
    assert_eq!(
        dialog.description.as_deref(),
        Some(strings::SIGN_OUT_PROMPT_DESCRIPTION)
    );
    assert_eq!(ui.label(TITLE_ID), "Delete the copy in ~/notes/jira too?");
    assert_eq!(
        ui.label(DESCRIPTION_ID),
        strings::SIGN_OUT_PROMPT_DESCRIPTION
    );
    assert_eq!(ui.label(CANCEL_ID), strings::CANCEL);
    assert_eq!(ui.label(KEEP_ID), strings::SIGN_OUT_KEEP_COPY);
    assert_eq!(ui.label(DELETE_ID), strings::SIGN_OUT_DELETE_COPY);

    let dialog_bounds = ui.bounds(DIALOG_ID);
    let cancel_bounds = ui.bounds(CANCEL_ID);
    let keep_bounds = ui.bounds(KEEP_ID);
    let delete_bounds = ui.bounds(DELETE_ID);
    let header_bounds = ui.bounds("header");

    assert!(cancel_bounds.right() <= keep_bounds.left());
    assert!(keep_bounds.right() <= delete_bounds.left());
    assert!((cancel_bounds.center().y - keep_bounds.center().y).abs() <= gpui::px(4.));
    assert!((keep_bounds.center().y - delete_bounds.center().y).abs() <= gpui::px(4.));
    assert!(dialog_bounds.left() >= header_bounds.left());
    assert!(dialog_bounds.right() <= header_bounds.right());
    let left_gap = dialog_bounds.left() - header_bounds.left();
    let right_gap = header_bounds.right() - dialog_bounds.right();
    assert!((left_gap - right_gap).abs() <= gpui::px(24.));
    let scrim_bounds = ui.bounds(SCRIM_ID);
    let top_gap = dialog_bounds.top() - scrim_bounds.top();
    let bottom_gap = scrim_bounds.bottom() - dialog_bounds.bottom();
    assert!((top_gap - bottom_gap).abs() <= gpui::px(24.));
    assert_eq!(
        ui.ids_of(DIALOG_ID, Role::Button),
        vec![CANCEL_ID, KEEP_ID, DELETE_ID]
    );
    assert!(ui.shown(SCRIM_ID));
    focus_is(&mut ui, CANCEL_ID);
    ui.pointer_click_corner(SCRIM_ID);
    assert!(ui.has(DIALOG_ID));
    focus_is(&mut ui, CANCEL_ID);
}

#[gpui::test]
fn tab_cycles_escape_cancels_and_shortcuts_do_not_leak_behind_prompt(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);
    open_prompt_from_sidebar(&mut ui);

    focus_is(&mut ui, CANCEL_ID);
    ui.press("tab");
    focus_is(&mut ui, KEEP_ID);
    ui.press("tab");
    focus_is(&mut ui, DELETE_ID);
    ui.press("tab");
    focus_is(&mut ui, CANCEL_ID);
    ui.press("shift-tab");
    focus_is(&mut ui, DELETE_ID);

    open_palette(&mut ui);
    assert!(!ui.has("command-palette"));
    ui.press("c");
    assert!(!ui.has("create-dialog"));
    ui.press("/");
    assert!(ui.has(DIALOG_ID));
    focus_is(&mut ui, DELETE_ID);

    ui.pointer_click(SETTINGS_ID);
    assert!(!ui.has(SETTINGS_PANE_ID));
    assert!(ui.has(DIALOG_ID));
    focus_is(&mut ui, DELETE_ID);

    ui.press("escape");
    assert!(!ui.has(DIALOG_ID));
    focus_is(&mut ui, SIGN_OUT_ID);

    ui.click(SETTINGS_ID);
    assert_eq!(ui.node(SWITCH_ID).toggled, Some(true));
    close_settings(&mut ui);

    let target = SETTINGS_ID;
    ui.focus_node(target);
    open_prompt_from_palette(&mut ui);
    ui.activate("enter");
    assert!(!ui.has(DIALOG_ID));
    focus_is(&mut ui, target);

    ui.resize(640., 800.);
    ui.focus_node(MENU_ID);
    open_prompt_from_palette(&mut ui);
    ui.activate("space");
    assert!(!ui.has(DIALOG_ID));
    focus_is(&mut ui, MENU_ID);

    ui.click(MENU_ID);
    ui.click(SIGN_OUT_ID);
    assert!(ui.has(DIALOG_ID));
    ui.press("escape");
    assert!(!ui.has(DIALOG_ID));
    focus_is(&mut ui, MENU_ID);

    ui.resize(1280., 800.);
    ui.focus_node(SETTINGS_ID);
    open_prompt_from_palette(&mut ui);
    ui.resize(640., 800.);
    ui.press("escape");
    assert!(!ui.has(DIALOG_ID));
    focus_is(&mut ui, "issue-list");
}

#[gpui::test]
fn deleting_disables_all_buttons_holds_focus_marks_sidebar_busy_and_blocks_escape(
    cx: &mut TestAppContext,
) {
    let mut ui = signed_in(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);
    let held = ui.rig.folder.hold_delete();

    open_prompt_from_sidebar(&mut ui);
    ui.pointer_click(DELETE_ID);

    let cancel = ui.node(CANCEL_ID);
    let keep = ui.node(KEEP_ID);
    let delete = ui.node(DELETE_ID);
    assert!(cancel.disabled && cancel.handler.is_none());
    assert!(keep.disabled && keep.handler.is_none());
    assert!(delete.disabled && delete.pending && delete.handler.is_none());
    assert_eq!(delete.label, strings::DELETING);

    let sign_out = ui.node(SIGN_OUT_ID);
    assert!(sign_out.disabled && sign_out.pending);
    assert_eq!(sign_out.label, strings::SIGN_OUT);
    focus_is(&mut ui, DELETE_ID);

    ui.pointer_click(CANCEL_ID);
    ui.pointer_click(KEEP_ID);
    ui.pointer_click(DELETE_ID);
    ui.press("escape");
    ui.press("tab");
    ui.press("shift-tab");
    ui.activate("enter");
    ui.activate("space");
    assert!(ui.has(DIALOG_ID));
    focus_is(&mut ui, DELETE_ID);

    held.release();
    ui.settle();
    assert!(!ui.has(DIALOG_ID));
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has(BANNER));

    ui.sign_in();
    assert!(!ui.has(BANNER));
    assert_copy_off_in_settings(&mut ui);
}

#[gpui::test]
fn failed_delete_banner_announces_once_and_silences_across_sign_in_and_main(
    cx: &mut TestAppContext,
) {
    let mut ui = signed_in(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);
    ui.rig.folder.fail_delete(NOTES, 2);

    open_prompt_from_sidebar(&mut ui);
    ui.click(DELETE_ID);

    assert!(ui.has("sign-in-form"));
    assert_delete_banner(&mut ui, Some(Live::Assertive), TWO_FILES_BANNER);
    let banner_bounds = ui.bounds(BANNER);
    let form_bounds = ui.bounds("sign-in-form");
    assert!(banner_bounds.bottom() <= form_bounds.top());

    ui.resize(700., 700.);
    assert_eq!(ui.node(BANNER).live, Some(Live::Assertive));
    ui.resize(1200., 800.);
    assert_eq!(ui.node(BANNER).live, Some(Live::Assertive));

    ui.sign_in();
    assert_delete_banner(&mut ui, None, TWO_FILES_BANNER);
    assert!(ui.bounds(BANNER).top() >= ui.bounds("header").bottom());

    assert_copy_off_in_settings(&mut ui);

    ui.rig.handle.send(Intent::SignOut);
    ui.settle();
    assert!(ui.has("sign-in-form"));
    assert_eq!(ui.node(BANNER).live, None);

    ui.sign_in();
    turn_on(&mut ui, NOTES);
    assert!(!ui.has(BANNER));
    close_settings(&mut ui);

    ui.rig.folder.fail_delete(NOTES, 1);
    open_prompt_from_sidebar(&mut ui);
    ui.click(DELETE_ID);
    assert!(ui.has("sign-in-form"));
    assert_delete_banner(
        &mut ui,
        Some(Live::Assertive),
        "1 file of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder.",
    );

    let mut ui = ui.relaunch().open(cx);
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has(BANNER));
}

#[gpui::test]
fn main_delete_banner_silences_when_surviving_onto_sign_in_via_copy_off_or_keep_copy(
    cx: &mut TestAppContext,
) {
    let mut ui = signed_in(cx);
    turn_on(&mut ui, NOTES);
    ui.rig.folder.fail_delete(NOTES, 2);
    ui.click(SWITCH_ID);
    assert_delete_banner(&mut ui, Some(Live::Assertive), TWO_FILES_BANNER);
    close_settings(&mut ui);
    ui.click(SIGN_OUT_ID);
    assert!(ui.has("sign-in-form"));
    assert_delete_banner(&mut ui, None, TWO_FILES_BANNER);

    ui.sign_in();
    turn_on(&mut ui, NOTES);
    ui.rig.folder.fail_delete(NOTES, 2);
    ui.click(CHOOSE_ID);
    answer(&mut ui, Some(OTHER));
    assert_delete_banner(&mut ui, Some(Live::Assertive), TWO_FILES_BANNER);
    close_settings(&mut ui);
    open_prompt_from_sidebar(&mut ui);
    ui.pointer_click(KEEP_ID);
    assert!(ui.has("sign-in-form"));
    assert_delete_banner(&mut ui, None, TWO_FILES_BANNER);
}

#[gpui::test]
fn keep_copy_button_ends_session_without_deleting_files_and_turns_copy_off(
    cx: &mut TestAppContext,
) {
    let mut ui = signed_in(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);

    open_prompt_from_sidebar(&mut ui);
    ui.pointer_click(CANCEL_ID);
    assert!(!ui.has(DIALOG_ID));
    focus_is(&mut ui, SIGN_OUT_ID);

    open_prompt_from_sidebar(&mut ui);
    ui.pointer_click(KEEP_ID);

    assert!(!ui.has(DIALOG_ID));
    assert!(ui.has("sign-in-form"));
    assert!(!ui.has(BANNER));
    assert_eq!(ui.rig.folder.deleted(), Vec::new());

    ui.sign_in();
    assert_copy_off_in_settings(&mut ui);
}

#[gpui::test]
fn sign_out_with_copy_off_from_palette_and_sidebar_skips_prompt(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    open_palette(&mut ui);
    assert!(ui.has("command-palette"));
    ui.type_text("sign out");
    ui.press("enter");
    assert!(!ui.has(DIALOG_ID));
    assert!(ui.has("sign-in-form"));

    ui.sign_in();
    ui.click(SIGN_OUT_ID);
    assert!(!ui.has(DIALOG_ID));
    assert!(ui.has("sign-in-form"));
}

#[gpui::test]
fn sign_out_prompt_keeps_focus_across_resize_settings_and_inline_edits(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    turn_on(&mut ui, NOTES);
    ui.resize(1280., 800.);
    open_prompt_from_sidebar(&mut ui);
    focus_is(&mut ui, CANCEL_ID);

    ui.resize(640., 800.);
    focus_is(&mut ui, CANCEL_ID);
    ui.resize(1280., 800.);
    focus_is(&mut ui, CANCEL_ID);

    let held = ui.rig.folder.hold_delete();
    ui.click(DELETE_ID);
    focus_is(&mut ui, DELETE_ID);
    ui.resize(640., 800.);
    focus_is(&mut ui, DELETE_ID);
    ui.resize(1280., 800.);
    focus_is(&mut ui, DELETE_ID);
    held.release();
    ui.settle();
    assert!(ui.has("sign-in-form"));

    ui.sign_in();
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);
    let first_issue = ui.rows()[0].clone();
    ui.click(&format!("issue-{first_issue}"));
    ui.click("pane-title");
    support::retype_title(&mut ui, "Unsaved draft");
    open_prompt_from_sidebar(&mut ui);
    focus_is(&mut ui, CANCEL_ID);
    assert!(ui.has("pane-title-field"));
    ui.press("escape");
    assert!(!ui.has(DIALOG_ID));
    focus_is(&mut ui, SIGN_OUT_ID);
}

fn assert_refused_without_stale_return(ui: &mut Ui<'_>) {
    assert!(!ui.has("sign-in-form"));
    assert!(!ui.has(DIALOG_ID));
    assert_eq!(ui.message().as_deref(), Some(copy::SIGN_OUT_REFUSED));
    focus_is(ui, "issue-list");
    open_palette(ui);
    assert!(ui.has("command-palette"));
    ui.press("escape");
}

#[gpui::test]
fn cancel_then_second_sign_out_refused_does_not_apply_stale_return_target(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    large_epics(&fake, "CASE", 3, 2);
    let mut ui = Setup::new()
        .jira(&fake)
        .keychain(KeychainMode::RefusesDelete)
        .saved_session(Some("CASE"))
        .open(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);

    ui.focus_node(SETTINGS_ID);
    open_prompt_from_palette(&mut ui);
    ui.apply_before_a_draw([
        Intent::CancelSignOut,
        Intent::SignOut,
        Intent::KeepCopyAndSignOut,
    ]);
    assert_refused_without_stale_return(&mut ui);

    ui.focus_node(SETTINGS_ID);
    open_prompt_from_palette(&mut ui);
    let applied = ui.before_a_draw(|rig| {
        rig.handle.send(Intent::CancelSignOut);
        rig.quiet();
        rig.handle.send(Intent::OpenSettings);
        rig.quiet();
        rig.handle.send(Intent::PressKeepCopy);
        rig.quiet();
        rig.handle.send(Intent::SignOut);
    });
    assert!(
        applied >= 2,
        "expected coalesced cancel and copy-off sign-out snapshots"
    );
    assert_refused_without_stale_return(&mut ui);
}

fn apply_queued_snapshots(
    ui: &mut Ui<'_>,
    snapshots: &async_channel::Receiver<j4m_core::snapshot::Snapshot>,
) {
    ui.rig.quiet();
    ui.drain_snapshots(snapshots);
}

fn cancel_and_assert_focus(ui: &mut Ui<'_>, target: &str) {
    ui.press("escape");
    ui.redraw();
    ui.settle();
    focus_is(ui, target);
}

#[gpui::test]
fn cancelled_prompt_keeps_return_focus_when_background_focus_arrived_while_open(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let records = scenario::removal_records(&fake).case;
    let mut ui = Ui::signed_in_with(cx, &fake);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);

    let held_people = fake.hold(Call::AssignablePeople);
    fake.fail_next(Call::AssignablePeople, support::http_error(503));
    ui.focus_node("issues-assignee");
    ui.activate("enter");
    assert!(ui.has("issues-assignee-loading"));
    ui.before_a_draw(|rig| {
        held_people.release();
        rig.quiet();
        rig.handle.send(Intent::SignOut);
    });
    assert!(ui.has(DIALOG_ID));
    cancel_and_assert_focus(&mut ui, SIGN_OUT_ID);

    let first_issue = ui.rows()[0].clone();
    let held_issue = fake.hold(Call::ReadIssue);
    fake.fail_next(Call::ReadIssue, support::http_error(503));
    ui.rig.handle.send(Intent::Palette(PaletteIntent::Open {
        context: PaletteContext::default(),
        mode: PaletteMode::Issues,
    }));
    ui.settle();
    ui.press("enter");
    open_prompt_from_sidebar(&mut ui);
    held_issue.release();
    ui.settle();
    assert!(ui.has("pane-retry"));
    cancel_and_assert_focus(&mut ui, SIGN_OUT_ID);

    let held_pick = fake.hold(Call::ReadIssue);
    ui.click(&format!("issue-{first_issue}"));
    run_palette_command(&mut ui, "change status");
    open_prompt_from_sidebar(&mut ui);
    held_pick.release();
    ui.settle();
    focus_is(&mut ui, CANCEL_ID);
    cancel_and_assert_focus(&mut ui, SIGN_OUT_ID);

    ui.show_epics("CASE");
    ui.click(&support::epics::row(&records.pair));
    let removed = records.pair_children[0].clone();
    let next_remove = child_remove_id(&records.pair_children[1]);
    ui.apply_before_a_draw([
        Intent::RemoveChild {
            key: removed,
            keyboard: true,
        },
        Intent::SignOut,
    ]);
    assert!(ui.has(DIALOG_ID));
    cancel_and_assert_focus(&mut ui, SIGN_OUT_ID);
    assert_ne!(ui.focused_id().as_deref(), Some(next_remove.as_str()));

    ui.apply_before_a_draw([Intent::ClosePane, Intent::SignOut]);
    assert!(ui.has(DIALOG_ID));
    cancel_and_assert_focus(&mut ui, SIGN_OUT_ID);

    ui.resize(640., 800.);
    ui.click(MENU_ID);
    assert!(ui.shown("sidebar-overlay"));
    ui.rig.handle.send(Intent::SignOut);
    ui.settle();
    assert!(!ui.shown("sidebar-overlay"));
    cancel_and_assert_focus(&mut ui, MENU_ID);

    ui.click(MENU_ID);
    ui.click(SETTINGS_ID);
    assert!(ui.has(SETTINGS_PANE_ID));
    ui.apply_before_a_draw([Intent::CloseSettings, Intent::SignOut]);
    assert!(!ui.shown("sidebar-overlay"));
    cancel_and_assert_focus(&mut ui, MENU_ID);

    ui.resize(1280., 800.);
    ui.click(SETTINGS_ID);
    open_prompt_from_sidebar(&mut ui);
    let snapshots = ui.rig.handle.snapshots();
    ui.rig.handle.send(Intent::CancelSignOut);
    ui.rig.quiet();
    let applied = ui.drain_snapshots_then(&snapshots, |window, app| {
        window.resize(gpui::size(gpui::px(640.), gpui::px(800.)));
        window.bounds_changed(app);
    });
    assert!(applied >= 1, "expected cancel snapshot before resize");
    ui.redraw();
    ui.settle();
    focus_is(&mut ui, MENU_ID);
}

#[gpui::test]
fn cancelled_prompt_on_backlog_does_not_run_stale_body_walk(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = opened_backlog(cx, &fake);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);
    ui.resize(1200., 260.);

    let key = &mix.keys[0];
    let moved_row = row_of(key);
    ui.focus_node(&moved_row);
    ui.press("m");
    let target_item = format!("move-menu-{key}-sprint-16");
    assert!(ui.has(&target_item));
    let held_move = fake.hold_on(Call::MoveToSprint, key);
    let snapshots = ui.rig.handle.snapshots();
    ui.click_without_a_draw(&target_item);
    apply_queued_snapshots(&mut ui, &snapshots);
    ui.redraw();
    ui.rig.handle.send(Intent::SignOut);
    apply_queued_snapshots(&mut ui, &snapshots);
    ui.settle();
    assert!(ui.has(DIALOG_ID));
    held_move.release();
    ui.settle();
    cancel_and_assert_focus(&mut ui, SIGN_OUT_ID);
    assert_ne!(ui.focused_id().as_deref(), Some(moved_row.as_str()));
}

#[gpui::test]
fn cancelled_palette_prompt_falls_back_to_mounted_focus_under_covering_pane_and_unloaded_projects(
    cx: &mut TestAppContext,
) {
    let mut ui = signed_in(cx);
    turn_on(&mut ui, NOTES);
    ui.resize(1280., 800.);
    ui.focus_node(SETTINGS_ID);
    open_prompt_from_palette(&mut ui);
    ui.resize(640., 800.);
    cancel_and_assert_focus(&mut ui, SWITCH_ID);
    open_palette(&mut ui);
    assert!(ui.has("command-palette"));
    ui.press("escape");

    ui.resize(1280., 800.);
    close_settings(&mut ui);
    let first_issue = ui.rows()[0].clone();
    ui.click(&format!("issue-{first_issue}"));
    ui.focus_node(SETTINGS_ID);
    open_prompt_from_palette(&mut ui);
    ui.resize(640., 800.);
    cancel_and_assert_focus(&mut ui, "pane-header");
    open_palette(&mut ui);
    assert!(ui.has("command-palette"));
    ui.press("escape");

    let empty = FakeJira::mockup_world();
    scenario::browses_nothing(&empty);
    let mut ui = Setup::new().jira(&empty).open(cx);
    ui.sign_in();
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);
    assert_eq!(ui.label("no-project"), copy::NO_PROJECT);
    open_prompt_from_palette(&mut ui);
    ui.resize(640., 800.);
    ui.press("escape");
    ui.redraw();
    ui.settle();
    open_palette(&mut ui);
    assert!(ui.has("command-palette"));
}

#[gpui::test]
fn sync_status_does_not_move_focus_while_sign_out_prompt_blocks_focus(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);

    let first_issue = ui.rows()[0].clone();
    ui.click(&format!("issue-{first_issue}"));
    ui.await_has(&issue_properties::value_id("priority"));
    ui.focus_node(SIGN_OUT_ID);

    ui.rig.handle.send(Intent::Palette(PaletteIntent::Open {
        context: PaletteContext::default(),
        mode: PaletteMode::Commands,
    }));
    ui.rig.quiet();
    ui.rig.handle.send(Intent::Palette(PaletteIntent::Choose {
        token: "change-status".to_owned(),
    }));
    ui.rig.quiet();
    ui.rig.handle.send(Intent::SignOut);
    ui.rig.quiet();
    let latest = ui.rig.handle.latest();
    let shell = ui.shell.clone();
    ui.cx.update(|window, app| {
        shell.update(app, |shell, cx| {
            shell.apply(latest, window, cx);
        });
        assert_eq!(a11y::focused_id(window).as_deref(), Some(SIGN_OUT_ID));
    });
    ui.redraw();
    ui.settle();
    focus_is(&mut ui, CANCEL_ID);
    cancel_and_assert_focus(&mut ui, SIGN_OUT_ID);

    run_palette_command(&mut ui, "change status");
    let before_close = ui.focused_id();
    assert!(
        before_close
            .as_deref()
            .is_some_and(|id| id.starts_with("status-")),
        "expected focus in status picker, got {before_close:?}"
    );
    ui.rig.handle.send(Intent::ClosePane);
    ui.rig.quiet();
    ui.rig.handle.send(Intent::SignOut);
    ui.rig.quiet();
    let latest = ui.rig.handle.latest();
    let shell = ui.shell.clone();
    ui.cx.update(|window, app| {
        shell.update(app, |shell, cx| {
            shell.apply(latest, window, cx);
        });
        assert_ne!(a11y::focused_id(window).as_deref(), Some("issue-list"));
    });
    ui.redraw();
    ui.settle();
    focus_is(&mut ui, CANCEL_ID);
}

#[gpui::test]
fn clear_background_focus_clears_create_pending_and_due_focus_returns(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let records = scenario::removal_records(&fake).case;
    let mut ui = Setup::new()
        .jira(&fake)
        .keychain(KeychainMode::RefusesDelete)
        .saved_session(Some("CASE"))
        .open(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);

    ui.rig.handle.send(Intent::OpenCreate);
    ui.settle();
    ui.apply_before_a_draw([Intent::SubmitCreate, Intent::SignOut]);
    assert!(ui.has(DIALOG_ID));
    cancel_and_assert_focus(&mut ui, SIGN_OUT_ID);

    let first_issue = ui.rows()[0].clone();
    ui.click(&format!("issue-{first_issue}"));
    ui.await_has(&issue_properties::value_id("priority"));
    open_property(&mut ui, "priority");
    ui.apply_before_a_draw([Intent::ClosePropertyControl, Intent::SignOut]);
    assert!(ui.has(DIALOG_ID));
    ui.rig.handle.send(Intent::KeepCopyAndSignOut);
    ui.settle();
    assert!(!ui.has(DIALOG_ID));
    assert_ne!(
        ui.focused_id().as_deref(),
        Some(issue_properties::value_id("priority").as_str())
    );

    ui.rig.handle.send(Intent::ClosePane);
    ui.rig.handle.send(Intent::CloseCreate);
    ui.settle();
    let held_issue = fake.hold(Call::ReadIssue);
    fake.fail_next(Call::ReadIssue, support::http_error(503));
    ui.rig.handle.send(Intent::Palette(PaletteIntent::Open {
        context: PaletteContext::default(),
        mode: PaletteMode::Issues,
    }));
    ui.settle();
    ui.press("enter");
    open_prompt_from_sidebar(&mut ui);
    ui.before_a_draw(|rig| {
        held_issue.release();
        rig.quiet();
        rig.handle.send(Intent::KeepCopyAndSignOut);
    });
    assert!(!ui.has(DIALOG_ID));
    assert!(ui.has("pane-retry"));
    assert_ne!(ui.focused_id().as_deref(), Some("pane-retry"));

    ui.show_epics("CASE");
    ui.click(&support::epics::row(&records.pair));
    ui.click(ADD_ID);
    ui.apply_before_a_draw([Intent::CloseAttachPicker, Intent::SignOut]);
    assert!(ui.has(DIALOG_ID));
    ui.rig.handle.send(Intent::KeepCopyAndSignOut);
    ui.settle();
    assert!(!ui.has(DIALOG_ID));
    assert_ne!(ui.focused_id().as_deref(), Some(ADD_ID));

    assert_children_group_focus_cleared(cx);

    let fake_refused = large::large();
    large::fault(&fake_refused, "Bug", |project, type_id| {
        FilterFault::Refused { project, type_id }
    });
    let mut ui = Setup::new()
        .jira(&fake_refused)
        .keychain(KeychainMode::RefusesDelete)
        .saved_session(Some(large::LARGE))
        .open(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);
    ui.tick_type("Bug");
    ui.await_has(refused_filter::RETRY_ID);
    ui.tab_to(refused_filter::RETRY_ID);
    assert_eq!(ui.focused_id().as_deref(), Some(refused_filter::RETRY_ID));
    ui.before_a_draw(|rig| {
        rig.handle.send(Intent::ClearTypes);
        rig.quiet();
        rig.handle.send(Intent::SignOut);
    });
    assert!(ui.has(DIALOG_ID));
    ui.rig.handle.send(Intent::KeepCopyAndSignOut);
    ui.settle();
    assert!(!ui.has(DIALOG_ID));
    assert_ne!(ui.focused_id().as_deref(), Some(type_picker::BUTTON_ID));
}

fn assert_children_group_focus_cleared(cx: &mut TestAppContext) {
    let fake_children = support::epics::intake_world(1100, 400, 450);
    let intake = support::epics::intake_key(&fake_children);
    let mut ui = Setup::new()
        .jira(&fake_children)
        .keychain(KeychainMode::RefusesDelete)
        .saved_session(Some("CASE"))
        .open(cx);
    turn_on(&mut ui, NOTES);
    close_settings(&mut ui);
    ui.show_epics("CASE");
    ui.click(&support::epics::row(&intake));
    ui.await_has("epic-children-end");
    let more = list_end::more_id(support::epics::CHILDREN);
    support::epics::focus_end(&mut ui, support::epics::CHILDREN);
    assert_eq!(ui.focused_id().as_deref(), Some(more.as_str()));
    ui.before_a_draw(|rig| {
        rig.handle.send(Intent::LoadMore {
            list: support::epics::CHILDREN,
        });
        rig.quiet();
        rig.handle.send(Intent::SignOut);
    });
    assert!(ui.has(DIALOG_ID));
    ui.rig.handle.send(Intent::KeepCopyAndSignOut);
    ui.settle();
    assert!(!ui.has(DIALOG_ID));
    assert!(
        !ui.focused_id()
            .as_deref()
            .is_some_and(|id| id.starts_with("epic-child-")),
        "expected stale group_focus not to focus loaded child row, got {:?}",
        ui.focused_id()
    );
}
