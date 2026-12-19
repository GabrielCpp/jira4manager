#![allow(clippy::unwrap_used)]

mod support;

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::channel;

use accesskit::Live;
use gpui::{FocusHandle, Role, TestAppContext};
use j4m_app::compose::folder_picker;
use j4m_app::folder_picker::{FolderPicker, PipePicker, SystemPicker};
use j4m_app::strings;
use j4m_app::views::header::MENU_ID;
use j4m_core::{DebugOverrides, Intent, copy};
use jira_api::local_jira::FakeJira;
use jira_api::scenario::large_epics;

use support::epics::focus_is;
use support::{Ui, some};

const SWITCH: &str = "settings-keep-copy";
const CHOOSE: &str = "settings-choose-folder";
const NOTES: &str = "/home/ana/notes/jira";

fn world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    large_epics(&fake, "CASE", 3, 2);
    fake
}

fn signed_in(cx: &mut TestAppContext) -> Ui<'_> {
    Ui::signed_in_with(cx, &world())
}

fn open(ui: &mut Ui<'_>) {
    ui.click("settings");
}

fn answer(ui: &mut Ui<'_>, folder: Option<&str>) {
    ui.rig.picker.answer(folder);
    ui.cx.run_until_parked();
    ui.settle();
}

fn shown(ui: &mut Ui<'_>) -> Vec<&'static str> {
    [
        "settings-nothing-kept",
        "settings-holds",
        "settings-not-encrypted",
        "settings-refused",
        "settings-write-failed",
    ]
    .into_iter()
    .filter(|id| ui.has(id))
    .collect()
}

fn first_issue(ui: &mut Ui<'_>) -> String {
    let rows = ui.rows();
    some(&rows);
    format!("issue-{}", rows[0])
}

#[gpui::test]
fn settings_opens_beside_the_list_in_place_of_an_issue(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    let row = first_issue(&mut ui);
    ui.click(&row);
    assert!(ui.has("pane-title"));
    assert_eq!(ui.node("settings").expanded, Some(false));

    open(&mut ui);

    assert!(ui.has("settings-pane"));
    assert!(!ui.has("pane-title"));
    assert!(ui.has(&row));
    assert_eq!(ui.node("settings").expanded, Some(true));
    focus_is(&mut ui, SWITCH);
    let switch = ui.node(SWITCH);
    assert_eq!(switch.role, Role::Switch);
    assert_eq!(switch.label, strings::KEEP_COPY);
    assert_eq!(switch.toggled, Some(false));
    assert_eq!(ui.node("settings-close").label, strings::CLOSE);
    assert_eq!(ui.node(CHOOSE).label, strings::CHOOSE_FOLDER);
    assert_eq!(ui.label("settings-nothing-kept"), copy::NOTHING_KEPT);
    assert_eq!(ui.label("settings-folder"), copy::NO_FOLDER);
    assert_eq!(shown(&mut ui), ["settings-nothing-kept"]);
}

#[gpui::test]
fn close_and_escape_return_focus_to_settings_and_leave_the_issue_closed(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    let row = first_issue(&mut ui);
    ui.click(&row);

    for escape in [false, true] {
        open(&mut ui);
        if escape {
            ui.press("escape");
        } else {
            ui.click("settings-close");
        }

        assert!(!ui.has("settings-pane"), "escape {escape}");
        assert!(!ui.has("pane-title"));
        assert_eq!(ui.node("settings").expanded, Some(false));
        focus_is(&mut ui, "settings");
    }
}

#[gpui::test]
fn settings_is_reached_and_used_by_keyboard(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    open(&mut ui);

    ui.activate("space");
    assert_eq!(ui.rig.picker.calls(), 1);
    answer(&mut ui, None);
    ui.press("tab");
    focus_is(&mut ui, CHOOSE);
    ui.activate("enter");
    assert_eq!(ui.rig.picker.calls(), 2);
    answer(&mut ui, None);
    focus_is(&mut ui, SWITCH);
    ui.press("shift-tab");
    focus_is(&mut ui, "settings-close");
    ui.activate("enter");

    assert!(!ui.has("settings-pane"));
    focus_is(&mut ui, "settings");
}

#[gpui::test]
fn opening_an_issue_or_an_epic_closes_the_pane_and_takes_its_focus(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    let row = first_issue(&mut ui);
    open(&mut ui);

    ui.click(&row);

    assert!(!ui.has("settings-pane"));
    assert!(ui.has("pane-title"));
    assert_ne!(ui.focused_id().as_deref(), Some("settings"));

    ui.show_epics("CASE");
    open(&mut ui);
    let epic = format!("epic-{}", ui.epic_rows()[0]);
    ui.click(&epic);

    assert!(!ui.has("settings-pane"));
    assert!(ui.has("epic-pane"));
}

#[gpui::test]
fn escape_goes_to_what_is_on_top_of_the_pane(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    open(&mut ui);

    ui.press("ctrl-k");
    ui.press("escape");

    assert!(ui.has("settings-pane"));
    ui.press("escape");
    assert!(!ui.has("settings-pane"));
}

#[gpui::test]
fn the_picker_is_asked_once_and_the_switch_reads_busy_until_it_answers(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    open(&mut ui);

    ui.click(CHOOSE);
    ui.click(SWITCH);
    ui.click(CHOOSE);

    assert_eq!(ui.rig.picker.calls(), 1);
    let switch = ui.node(SWITCH);
    assert_eq!((switch.toggled, switch.pending), (Some(false), true));
    assert_eq!(shown(&mut ui), ["settings-nothing-kept"]);

    answer(&mut ui, None);

    let switch = ui.node(SWITCH);
    assert_eq!((switch.toggled, switch.pending), (Some(false), false));
    focus_is(&mut ui, SWITCH);
    assert_eq!(ui.rig.folder.judged(), []);
    assert_eq!(ui.rig.folder.written(), []);
}

#[gpui::test]
fn an_accepted_folder_shows_its_path_and_announces_the_two_lines(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    open(&mut ui);
    ui.click(CHOOSE);

    answer(&mut ui, Some(NOTES));

    assert_eq!(ui.node(SWITCH).toggled, Some(true));
    assert_eq!(ui.label("settings-folder"), "~/notes/jira");
    focus_is(&mut ui, SWITCH);
    assert_eq!(shown(&mut ui), ["settings-holds", "settings-not-encrypted"]);
    for (id, text) in [
        ("settings-holds", copy::HOLDS_WHAT_WAS_SHOWN),
        ("settings-not-encrypted", copy::NOT_ENCRYPTED),
    ] {
        assert_eq!(ui.node(id).role, Role::Status);
        assert_eq!(ui.node(id).live, Some(Live::Polite));
        assert_eq!(ui.label(id), text);
    }
}

#[gpui::test]
fn a_refused_folder_is_an_alert_and_focus_returns_to_what_asked(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    ui.rig.folder.refuse("/home/ana/notes");
    open(&mut ui);

    for control in [CHOOSE, SWITCH] {
        ui.click(control);
        assert!(!ui.has("settings-refused"));
        answer(&mut ui, Some("/home/ana/notes"));

        assert_eq!(ui.node("settings-refused").role, Role::Alert);
        assert_eq!(ui.node("settings-refused").live, Some(Live::Assertive));
        assert_eq!(
            ui.label("settings-refused"),
            "Pick an empty folder. ~/notes holds files the app did not write."
        );
        assert_eq!(ui.node(SWITCH).toggled, Some(false));
        focus_is(&mut ui, control);
    }
}

#[gpui::test]
fn no_write_alert_shows_while_writes_succeed(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    open(&mut ui);
    ui.click(SWITCH);
    answer(&mut ui, Some(NOTES));

    assert_eq!(ui.node(SWITCH).toggled, Some(true));
    assert!(!ui.has("settings-write-failed"));
}

#[gpui::test]
fn a_refused_write_is_an_alert_under_the_switch(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    ui.rig.folder.refuse_writes("epics/index.md");
    open(&mut ui);
    ui.click(SWITCH);
    answer(&mut ui, Some(NOTES));

    assert_eq!(ui.node(SWITCH).toggled, Some(true));
    assert_eq!(ui.node("settings-write-failed").role, Role::Alert);
    assert_eq!(ui.node("settings-write-failed").live, Some(Live::Assertive));
    assert_eq!(
        ui.label("settings-write-failed"),
        "The copy can't be written to ~/notes/jira."
    );
    assert!(!ui.has("settings-refused"));
}

#[gpui::test]
fn a_narrow_window_is_covered_by_the_pane_and_tab_stays_inside(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    ui.show_board("CASE");
    open(&mut ui);
    ui.click("settings-close");

    open(&mut ui);
    ui.resize(900., 700.);

    assert!(ui.has("settings-pane"));
    assert!(!ui.has("board"));
    assert_eq!(ui.node("settings-close").label, strings::CLOSE);
    for _ in 0..6 {
        ui.press("tab");
        assert!(
            ui.focused_id().unwrap().starts_with("settings-"),
            "tab left the pane for {:?}",
            ui.focused_id()
        );
    }
    for _ in 0..6 {
        ui.press("shift-tab");
        assert!(
            ui.focused_id().unwrap().starts_with("settings-"),
            "shift-tab left the pane for {:?}",
            ui.focused_id()
        );
    }
    ui.press("j");
    ui.press("escape");
    assert!(!ui.has("settings-pane"));
    focus_is(&mut ui, "settings");
}

#[gpui::test]
fn narrowing_the_window_moves_focus_into_the_pane(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    open(&mut ui);
    let row = first_issue(&mut ui);
    let handle = ui.node(&row).focus.unwrap();
    ui.cx.update(|window, app| window.focus(&handle, app));
    ui.settle();

    ui.resize(900., 700.);

    focus_is(&mut ui, SWITCH);
}

#[gpui::test]
fn under_800_px_settings_hides_the_drawer_and_close_shows_it_again(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    ui.resize(700., 700.);
    ui.click(MENU_ID);
    assert!(ui.has("settings"));

    open(&mut ui);

    assert!(!ui.has("settings"));
    focus_is(&mut ui, SWITCH);
    ui.click("settings-close");
    assert!(!ui.has("settings-pane"));
    assert!(ui.has("settings"));
    focus_is(&mut ui, "settings");
}

#[gpui::test]
fn settings_pressed_in_the_drawer_of_an_open_pane_hides_the_drawer(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    ui.resize(700., 700.);
    ui.click(MENU_ID);
    open(&mut ui);
    ui.click(MENU_ID);
    assert!(ui.has("settings"));

    open(&mut ui);

    assert!(!ui.has("settings"));
    assert!(ui.has("settings-pane"));
    focus_is(&mut ui, SWITCH);
}

fn holder(ui: &mut Ui<'_>) -> Option<FocusHandle> {
    ui.cx.update(|window, app| window.focused(app))
}

fn open_over(ui: &mut Ui<'_>, over: &str) {
    match over {
        "palette" => ui.press("ctrl-k"),
        "create" => ui.press("c"),
        _ => ui.click(MENU_ID),
    }
}

#[gpui::test]
fn an_answer_takes_no_focus_from_what_lies_over_the_pane(cx: &mut TestAppContext) {
    for over in ["palette", "create", "drawer"] {
        for folder in [Some(NOTES), Some("/home/ana/full"), None] {
            let mut ui = signed_in(cx);
            ui.rig.folder.refuse("/home/ana/full");
            if over == "drawer" {
                ui.resize(700., 700.);
                ui.click(MENU_ID);
            }
            open(&mut ui);
            ui.click(CHOOSE);
            open_over(&mut ui, over);
            let held = holder(&mut ui);
            assert!(held.is_some(), "{over}");

            answer(&mut ui, folder);

            assert!(holder(&mut ui) == held, "{over} {folder:?}");
        }
    }
}

#[gpui::test]
fn a_mouse_press_brings_the_focus_back_to_its_control_after_the_answer(cx: &mut TestAppContext) {
    let answers = [
        (SWITCH, Some(NOTES), SWITCH),
        (SWITCH, Some("/home/ana/full"), SWITCH),
        (SWITCH, None, SWITCH),
        (CHOOSE, Some(NOTES), SWITCH),
        (CHOOSE, Some("/home/ana/full"), CHOOSE),
        (CHOOSE, None, SWITCH),
    ];
    for (pressed, folder, lands) in answers {
        let mut ui = signed_in(cx);
        ui.rig.folder.refuse("/home/ana/full");
        open(&mut ui);
        ui.focus_node("issues-filter-text");

        ui.pointer_click(pressed);
        focus_is(&mut ui, pressed);
        answer(&mut ui, folder);

        assert_eq!(
            ui.focused_id().as_deref(),
            Some(lands),
            "{pressed} {folder:?}"
        );
    }
}

#[gpui::test]
fn narrowing_under_an_overlay_keeps_its_focus_and_then_focuses_the_pane(cx: &mut TestAppContext) {
    for over in ["palette", "create"] {
        let mut ui = signed_in(cx);
        open(&mut ui);
        let row = first_issue(&mut ui);
        let handle = ui.node(&row).focus.unwrap();
        ui.cx.update(|window, app| window.focus(&handle, app));
        ui.settle();
        open_over(&mut ui, over);
        let held = holder(&mut ui);

        ui.resize(900., 700.);

        assert!(holder(&mut ui) == held, "{over}");
        ui.press("escape");
        focus_is(&mut ui, SWITCH);
    }
}

#[gpui::test]
fn a_focused_control_that_goes_leaves_the_focus_in_a_covering_pane(cx: &mut TestAppContext) {
    for view in ["issues", "board", "epics"] {
        let mut ui = signed_in(cx);
        match view {
            "board" => ui.show_board("CASE"),
            "epics" => ui.show_epics("CASE"),
            _ => {}
        }
        ui.resize(900., 700.);
        open(&mut ui);
        ui.rig.handle.send(Intent::BrowserFailed {
            url: "https://acme-labs.atlassian.net".to_owned(),
        });
        ui.settle();
        ui.focus_node("message-dismiss");

        ui.advance(copy::BROWSER_FAILURE_TIME);

        assert!(!ui.has("message-dismiss"));
        focus_is(&mut ui, SWITCH);
    }
}

#[gpui::test]
fn the_system_picker_asks_for_one_folder(cx: &mut TestAppContext) {
    let picked = cx.update(|cx| SystemPicker.pick(cx));
    assert!(cx.did_prompt_for_paths());

    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        Some(vec![PathBuf::from(NOTES)])
    });

    assert_eq!(
        cx.foreground_executor().block_test(picked),
        Some(PathBuf::from(NOTES))
    );
}

#[gpui::test]
fn the_system_picker_answers_none_for_a_cancel(cx: &mut TestAppContext) {
    let picked = cx.update(|cx| SystemPicker.pick(cx));

    cx.simulate_path_prompt_response(|_| None);

    assert_eq!(cx.foreground_executor().block_test(picked), None);
}

#[cfg(unix)]
#[gpui::test]
fn the_pipe_picker_reads_the_path_written_to_it_and_none_for_nothing(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("j4m-picker-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pipe = dir.join("pipe");
    let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());

    for (written, expected) in [(NOTES, Some(PathBuf::from(NOTES))), ("", None)] {
        let picked = cx.update(|cx| PipePicker::new(pipe.clone()).pick(cx));
        let (sender, done) = channel();
        let target = pipe.clone();
        std::thread::spawn(move || sender.send(std::fs::write(target, written)));

        assert_eq!(cx.foreground_executor().block_test(picked), expected);
        done.recv().unwrap().unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[gpui::test]
fn the_picker_is_the_system_dialog_unless_a_pipe_is_named(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let named = DebugOverrides {
        folder_picker: Some(PathBuf::from("/nonexistent/j4m-pipe")),
        ..DebugOverrides::default()
    };

    let piped = cx.update(|cx| folder_picker(&named).pick(cx));
    assert!(!cx.did_prompt_for_paths());
    assert_eq!(cx.foreground_executor().block_test(piped), None);

    let system = cx.update(|cx| folder_picker(&DebugOverrides::default()).pick(cx));
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    assert_eq!(cx.foreground_executor().block_test(system), None);
}

const OTHER: &str = "/home/ana/work/copy";
const BANNER: &str = "copy-delete-banner";

fn turn_on_in_ui(ui: &mut Ui<'_>) {
    open(ui);
    ui.click(SWITCH);
    answer(ui, Some(NOTES));
    assert_eq!(ui.node(SWITCH).toggled, Some(true));
}

#[gpui::test]
fn turning_off_disables_controls_while_deleting_and_finishes_cleanly(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    let row = first_issue(&mut ui);
    turn_on_in_ui(&mut ui);
    ui.rig.folder.clear_written();
    let held = ui.rig.folder.hold_delete();

    ui.click(SWITCH);

    let switch = ui.node(SWITCH);
    assert_eq!(
        (switch.toggled, switch.pending, switch.disabled),
        (Some(false), true, true)
    );
    let choose = ui.node(CHOOSE);
    assert_eq!((choose.pending, choose.disabled), (true, true));
    assert_eq!(shown(&mut ui), ["settings-nothing-kept"]);
    assert_eq!(ui.label("settings-folder"), "~/notes/jira");
    assert!(ui.has(&row));

    let calls = ui.rig.picker.calls();
    focus_is(&mut ui, SWITCH);
    ui.activate("space");
    ui.activate("enter");
    ui.pointer_click(SWITCH);
    ui.pointer_click(CHOOSE);
    assert_eq!(ui.rig.picker.calls(), calls);

    held.release();
    ui.settle();

    let switch = ui.node(SWITCH);
    assert_eq!(
        (switch.toggled, switch.pending, switch.disabled),
        (Some(false), false, false)
    );
    let choose = ui.node(CHOOSE);
    assert_eq!((choose.pending, choose.disabled), (false, false));
    assert_eq!(ui.label("settings-folder"), copy::NO_FOLDER);
    focus_is(&mut ui, SWITCH);
    assert!(!ui.has(BANNER));

    ui.click(CHOOSE);
    assert_eq!(ui.rig.picker.calls(), calls + 1);
    answer(&mut ui, None);
    assert_eq!(ui.rig.folder.written(), []);

    ui.click(SWITCH);
    answer(&mut ui, Some(NOTES));
    ui.rig.folder.clear_written();
    let held = ui.rig.folder.hold_delete();
    ui.click(SWITCH);
    ui.click(&row);
    assert!(ui.has("pane-title"));
    assert!(!ui.has("settings-pane"));
    assert_eq!(ui.rig.folder.written(), []);
    held.release();
    ui.settle();
    assert_eq!(ui.rig.folder.written(), []);
}

#[gpui::test]
fn a_failed_deletion_banner_stays_outside_settings_and_clears_on_next_copy_action(
    cx: &mut TestAppContext,
) {
    let mut ui = signed_in(cx);
    turn_on_in_ui(&mut ui);
    ui.rig.folder.fail_delete(NOTES, 1);

    ui.click(SWITCH);

    let switch = ui.node(SWITCH);
    assert_eq!(
        (switch.toggled, switch.pending, switch.disabled),
        (Some(false), false, false)
    );
    let choose = ui.node(CHOOSE);
    assert_eq!((choose.pending, choose.disabled), (false, false));
    assert_eq!(ui.label("settings-folder"), copy::NO_FOLDER);
    assert_eq!(shown(&mut ui), ["settings-nothing-kept"]);

    let banner = ui.node(BANNER);
    assert_eq!(banner.role, Role::Alert);
    assert_eq!(banner.live, Some(Live::Assertive));
    assert!(banner.focus.is_none());
    assert!(banner.handler.is_none());
    let header = ui.bounds("header");
    let banner_bounds = ui.bounds(BANNER);
    let pane_bounds = ui.bounds("settings-pane");
    assert!(
        banner_bounds.top() >= header.bottom() && banner_bounds.right() <= pane_bounds.left(),
        "copy-delete-banner {banner_bounds:?} must sit below header {header:?} and outside settings-pane {pane_bounds:?}"
    );
    assert_eq!(
        ui.label(BANNER),
        "1 file of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder."
    );
    focus_is(&mut ui, SWITCH);

    ui.click("settings-close");
    assert!(!ui.has("settings-pane"));
    assert!(ui.has(BANNER));

    ui.show_epics("CASE");
    assert!(ui.has(BANNER));

    ui.resize(700., 700.);
    assert!(ui.has(BANNER));
    ui.resize(1200., 800.);
    assert!(ui.has(BANNER));

    open(&mut ui);
    ui.click(SWITCH);
    answer(&mut ui, Some(NOTES));
    assert!(!ui.has(BANNER));

    ui.rig.folder.fail_delete(NOTES, 3);
    ui.click(CHOOSE);
    answer(&mut ui, Some(OTHER));
    assert_eq!(
        ui.label(BANNER),
        "3 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder."
    );
    let held = ui.rig.folder.hold_delete();
    ui.click(CHOOSE);
    answer(&mut ui, Some("/home/ana/work/third"));
    assert!(!ui.has(BANNER));
    held.release();
    ui.settle();
}

#[gpui::test]
fn choosing_a_folder_while_on_cancels_refuses_and_moves_cleanly(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    turn_on_in_ui(&mut ui);

    ui.click(CHOOSE);
    let switch = ui.node(SWITCH);
    assert_eq!(
        (switch.toggled, switch.pending, switch.disabled),
        (Some(true), true, false)
    );
    assert_eq!(shown(&mut ui), ["settings-holds", "settings-not-encrypted"]);
    assert_eq!(ui.label("settings-folder"), "~/notes/jira");
    answer(&mut ui, None);
    assert_eq!(
        (ui.node(SWITCH).toggled, ui.node(SWITCH).pending),
        (Some(true), false)
    );
    focus_is(&mut ui, CHOOSE);

    ui.rig.folder.refuse("/home/ana/work/artifacts");
    ui.click(CHOOSE);
    answer(&mut ui, Some("/home/ana/work/artifacts"));
    assert_eq!(ui.node(SWITCH).toggled, Some(true));
    assert_eq!(ui.label("settings-folder"), "~/notes/jira");
    assert_eq!(
        shown(&mut ui),
        [
            "settings-holds",
            "settings-not-encrypted",
            "settings-refused"
        ]
    );
    assert_eq!(ui.node("settings-refused").role, Role::Alert);
    assert_eq!(ui.node("settings-refused").live, Some(Live::Assertive));
    assert_eq!(
        ui.label("settings-refused"),
        "Pick an empty folder. ~/work/artifacts holds files the app did not write."
    );
    assert!(
        ui.bounds("settings-refused").top() >= ui.bounds("settings-not-encrypted").bottom(),
        "settings-refused must sit below settings-not-encrypted"
    );
    focus_is(&mut ui, CHOOSE);

    let judged_before = ui.rig.folder.judged().len();
    ui.click(CHOOSE);
    assert!(!ui.has("settings-refused"));
    answer(&mut ui, Some(NOTES));
    assert_eq!(ui.node(SWITCH).toggled, Some(true));
    assert_eq!(ui.label("settings-folder"), "~/notes/jira");
    assert_eq!(ui.rig.folder.judged().len(), judged_before);
    assert_eq!(ui.rig.folder.deleted(), []);
    focus_is(&mut ui, CHOOSE);

    ui.rig.folder.fail_delete(NOTES, 3);
    let held = ui.rig.folder.hold_delete();
    ui.click(CHOOSE);
    answer(&mut ui, Some(OTHER));

    let switch = ui.node(SWITCH);
    assert_eq!(
        (switch.toggled, switch.pending, switch.disabled),
        (Some(true), false, false)
    );
    let choose = ui.node(CHOOSE);
    assert_eq!((choose.pending, choose.disabled), (false, false));
    assert_eq!(ui.label("settings-folder"), "~/work/copy");
    assert_eq!(shown(&mut ui), ["settings-holds", "settings-not-encrypted"]);
    focus_is(&mut ui, CHOOSE);

    held.release();
    ui.settle();
    assert_eq!(ui.node(SWITCH).toggled, Some(true));
    assert_eq!(ui.label("settings-folder"), "~/work/copy");
    assert_eq!(
        ui.label(BANNER),
        "3 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder."
    );
}

#[gpui::test]
fn closing_settings_mid_deletion_keeps_focus_outside_and_shows_the_banner(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    turn_on_in_ui(&mut ui);
    ui.rig.folder.fail_delete(NOTES, 2);
    let held = ui.rig.folder.hold_delete();

    ui.click(SWITCH);
    ui.click("settings-close");
    assert!(!ui.has("settings-pane"));
    focus_is(&mut ui, "settings");

    held.release();
    ui.settle();
    assert!(!ui.has("settings-pane"));
    focus_is(&mut ui, "settings");
    assert_eq!(
        ui.label(BANNER),
        "2 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder."
    );
}

#[gpui::test]
fn turning_off_and_choosing_a_folder_work_by_keyboard_alone(cx: &mut TestAppContext) {
    let mut ui = signed_in(cx);
    open(&mut ui);
    ui.activate("space");
    answer(&mut ui, Some(NOTES));
    focus_is(&mut ui, SWITCH);

    ui.press("tab");
    focus_is(&mut ui, CHOOSE);
    ui.activate("enter");
    answer(&mut ui, Some(OTHER));
    assert_eq!(ui.label("settings-folder"), "~/work/copy");
    focus_is(&mut ui, CHOOSE);

    ui.press("shift-tab");
    focus_is(&mut ui, SWITCH);
    ui.activate("space");
    assert_eq!(ui.node(SWITCH).toggled, Some(false));
    assert_eq!(ui.label("settings-folder"), copy::NO_FOLDER);
    focus_is(&mut ui, SWITCH);
}
