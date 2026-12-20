#![allow(clippy::unwrap_used)]

mod support;

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::sync::LazyLock;
use std::time::Duration;

use gpui::{
    AppContext as _, AssetSource, Bounds, Context, Entity, HeadlessAppContext, IntoElement, Pixels,
    PlatformTextSystem, Point, Render, ScrollHandle, TestAppContext, TestDispatcher, Window, px,
    size,
};
use gpui_component::Root;
use gpui_component::input::InputState;
use gpui_component::theme::{ActiveTheme as _, Theme, ThemeMode};
use image::{Rgba, RgbaImage};
use j4m_app::app::init;
use j4m_app::assets::AppAssets;
use j4m_app::views::attach_picker::AttachControls;
use j4m_app::views::create_fields::{LIST_ACTIONS as CREATE_ACTIONS, LIST_PREFIX as CREATE_PREFIX};
use j4m_app::views::description::palette;
use j4m_app::views::issue_properties::{LIST_ACTIONS as PROPERTY_ACTIONS, LIST_PREFIX};
use j4m_app::views::option_list::{self, ListActions};
use j4m_app::views::progress_bar::{done_color, in_progress_color, track_color};
use j4m_app::views::shell::Shell;
use j4m_app::widget::{
    accent_color, danger_text, highlight_ring, mark_color, quiet_text, ring_color, selected_tint,
    success_text, switch_colors,
};
use j4m_core::snapshot::{
    BoardContent, BoardIntent, BoardTab, ChildrenView, EpicParts, EpicsContent, FilterBarView,
    IssuesState, Lead, ListView, MainView, PaletteContext, PaletteIntent, PaletteMode, PaneBody,
    PickerView, Pill, Screen, SectionKey, Tab, ViewKind,
};
use j4m_core::test_support::expect_pick_serial;
use j4m_core::{CoreHandle, Intent, Snapshot, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira, Held, descriptions, status_400};
use jira_api::scenario::{self, NavigationKeys};
use jira_api::scenario::{add_issue, set_boards, set_status};
use jira_api::world::{MANAGER_ID, ScreenKind};
use serde_json::json;
use support::board::{adopt, card, column_body, row_of};
use support::{EMAIL, SITE, Setup, TOKEN, created, screen_field};

const STATES: [&str; 253] = [
    "comments-loading",
    "comments-listed",
    "comments-empty",
    "comments-failed",
    "sign-in",
    "issues-with-pane",
    "status-saving",
    "issues-loading",
    "issues-empty",
    "issues-failed",
    "issues-cut-off",
    "issues-load-failed",
    "issues-both-lists",
    "issues-type-picker",
    "issues-filtering",
    "issues-no-match",
    "issues-refused",
    "issues-text-matches",
    "issues-text-no-match",
    "issues-assignee-loading",
    "issues-assignee-picker",
    "issues-assignee-ticked",
    "issues-assignee-no-name",
    "issues-people-refused",
    "issues-epic-loading",
    "issues-epic-picker",
    "issues-epic-narrowed",
    "issues-epic-no-match",
    "issues-epic-failed",
    "issues-label-all",
    "issues-priority-picker",
    "issues-status-picker",
    "issues-no-epics",
    "issues-pills-ticked-720",
    "issues-count-tip",
    "list-focused",
    "create-required",
    "create-browser",
    "properties-revealed",
    "title-open",
    "title-saving",
    "title-toast",
    "locked-description",
    "editor-write",
    "editor-preview",
    "editor-saving",
    "editor-refused",
    "property-list",
    "property-invalid",
    "property-saving",
    "property-reread",
    "sprint-list",
    "sprint-loading",
    "sprint-failed",
    "sprint-no-board",
    "sprint-saving",
    "sprint-reread",
    "sprint-toast",
    "epics-list",
    "epics-loading",
    "epics-empty-open",
    "epics-empty-all",
    "epics-no-type",
    "epics-failed",
    "epics-progress-loading",
    "epics-progress-failed",
    "epics-done-loading",
    "epic-children",
    "epic-children-loading",
    "epic-no-children",
    "epic-children-failed",
    "epic-children-cut-off",
    "epic-children-whole",
    "epic-children-page-failed",
    "epics-cut-off",
    "epics-both-lists",
    "epics-loading-more",
    "epics-page-failed",
    "epics-first-page-failed",
    "issues-epic-chip",
    "issues-epic-chip-focused",
    "nav-child-row-focused",
    "child-pane-header-chip",
    "pane-navigating",
    "pane-navigation-error",
    "pane-narrow-back",
    "nav-close-focused",
    "epic-dialog",
    "epic-dialog-loading",
    "epic-dialog-field-error",
    "epic-dialog-general-error",
    "epic-dialog-unknown",
    "epic-dialog-sending",
    "epic-dialog-required",
    "epic-dialog-browser",
    "epics-empty-new-epic",
    "epics-toolbar-new-epic",
    "epic-created-toast",
    "epic-children-new-child",
    "child-dialog",
    "child-dialog-no-type",
    "child-dialog-browser",
    "epic-pane-edit",
    "epic-description-editor",
    "epic-properties-revealed",
    "epic-row-saving",
    "epic-refusal-toast",
    "epic-screen-stop",
    "epic-locked-field",
    "epic-covering-assignee",
    "epic-add-existing-populated",
    "epic-add-existing-empty",
    "attach-picker-cut-off",
    "attach-picker-loading-more",
    "attach-picker-page-failed",
    "attach-picker-whole",
    "attach-picker-restarting",
    "attach-picker-filtered",
    "attach-picker-filtering",
    "attach-picker-no-match",
    "attach-picker-refused",
    "attach-picker-none-open",
    "attach-picker-loading",
    "attach-picker-failed",
    "epic-child-saving",
    "attach-refused-toast",
    "epic-child-remove-hovered",
    "epic-row-removal-saving",
    "epic-children-emptied",
    "removal-refused-toast",
    "board-cards",
    "board-card-focused",
    "board-capped",
    "board-empty",
    "board-empty-column",
    "board-skeleton",
    "board-no-board",
    "board-sprint",
    "board-sprint-empty",
    "board-no-sprint",
    "board-failed",
    "board-first-page-failed",
    "board-refresh-failed",
    "board-refreshing",
    "board-picker-closed",
    "board-picker-open",
    "board-picker-narrow",
    "backlog-sections",
    "backlog-collapsed",
    "backlog-ends",
    "backlog-skeleton",
    "backlog-failed",
    "backlog-refresh-failed",
    "kanban-backlog-rows",
    "kanban-backlog-empty",
    "kanban-backlog-capped",
    "kanban-backlog-skeleton",
    "kanban-backlog-failed",
    "kanban-backlog-refresh-failed",
    "board-filtered",
    "board-filtering",
    "board-filter-refused",
    "board-no-match",
    "backlog-filtered",
    "backlog-filter-refused",
    "backlog-section-no-match",
    "kanban-backlog-no-match",
    "board-bar-disabled",
    "board-count-tip",
    "board-card-saving",
    "board-drop-line",
    "board-drag-over",
    "board-move-toast",
    "board-move-screen-toast",
    "backlog-move-menu",
    "backlog-row-saving",
    "backlog-drag-over",
    "backlog-moved-toast",
    "backlog-move-failed-toast",
    "backlog-selected",
    "backlog-selection-menu",
    "backlog-selection-drag",
    "backlog-many-moved-toast",
    "backlog-many-failed-toast",
    "kanban-backlog-selected",
    "kanban-backlog-row-saving",
    "kanban-backlog-moved-toast",
    "kanban-backlog-many-moved-toast",
    "kanban-backlog-many-failed-toast",
    "palette-closed",
    "palette-commands",
    "palette-recent",
    "palette-narrowing",
    "palette-no-match",
    "palette-selected",
    "palette-projects",
    "palette-projects-narrowing",
    "palette-projects-no-match",
    "palette-narrow",
    "goto-recent",
    "goto-empty",
    "goto-summary",
    "goto-key",
    "goto-twenty",
    "goto-no-match",
    "goto-looking-up",
    "goto-found-elsewhere",
    "goto-not-found",
    "goto-failed",
    "goto-lookup-beside",
    "goto-searching",
    "goto-search-failed",
    "goto-both-failed",
    "issues-720",
    "issues-1440",
    "issue-pane-720",
    "issue-pane-1440",
    "epics-720",
    "epics-1440",
    "epic-pane-720",
    "epic-pane-1440",
    "sidebar-shown-720",
    "create-dialog-720",
    "issues-640x480",
    "board-720",
    "board-1440",
    "board-scrolled-720",
    "board-long-line-720",
    "board-pane-720",
    "backlog-720",
    "backlog-1440",
    "backlog-selected-720",
    "kanban-backlog-selected-720",
    "backlog-create-720",
    "board-create-720",
    "board-filters-720",
    "board-640x480",
    "backlog-640x480",
    "settings-off",
    "settings-choosing",
    "settings-on",
    "settings-refused",
    "settings-write-failed",
    "settings-closed",
    "settings-on-720",
    "settings-deleting",
    "settings-delete-failed",
    "settings-delete-failed-closed",
    "settings-on-refused",
    "sign-out-prompt",
    "sign-out-prompt-narrow",
    "sign-out-prompt-deleting",
    "sign-in-delete-banner",
];
const LONG_NAME_LENGTH: usize = 255;
const COPY_FOLDER: &str = "/home/ana/notes/jira";
const LONG_COPY_FOLDER: &str =
    "/home/ana/work/artifacts/planning/jira4manager/checkout-and-payments/kept-copy-of-issues";
const GOTO_UNKNOWN_KEY: &str = "CASE-999999";
const GOTO_BESIDE_KEY: &str = "CASE-777777";
const GOTO_ELSEWHERE_KEY: &str = "CASE1-2";
const EDITED_EPICS: [(&str, &str); 8] = [
    ("epic-pane-edit", "Full screen epic"),
    ("epic-description-editor", "Intake form v2"),
    ("epic-properties-revealed", "Full screen epic"),
    ("epic-row-saving", "Full screen epic"),
    ("epic-refusal-toast", "Full screen epic"),
    ("epic-screen-stop", "Chained epic"),
    ("epic-locked-field", "Cascading epic"),
    ("epic-covering-assignee", "Full screen epic"),
];
const NAV_STATES: [&str; 8] = [
    "issues-epic-chip",
    "issues-epic-chip-focused",
    "nav-child-row-focused",
    "child-pane-header-chip",
    "pane-navigating",
    "pane-navigation-error",
    "pane-narrow-back",
    "nav-close-focused",
];
const SIGN_IN_TOAST: Duration = Duration::from_secs(5);
const ISSUE_SUMMARY: &str = "Login fails on Safari";
const EPIC_SUMMARY: &str = "Checkout in one step";
const THEMES: [(&str, ThemeMode); 2] = [("light", ThemeMode::Light), ("dark", ThemeMode::Dark)];

#[cfg(target_os = "linux")]
fn text_system() -> Arc<dyn PlatformTextSystem> {
    static FONTS: LazyLock<Arc<gpui_wgpu::CosmicTextSystem>> =
        LazyLock::new(|| Arc::new(gpui_wgpu::CosmicTextSystem::new("IBM Plex Sans")));
    FONTS.clone()
}

#[cfg(target_os = "macos")]
fn text_system() -> Arc<dyn PlatformTextSystem> {
    static FONTS: LazyLock<Arc<gpui_apple::AppleTextSystem>> =
        LazyLock::new(|| Arc::new(gpui_apple::AppleTextSystem::new()));
    FONTS.clone()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn text_system() -> Arc<dyn PlatformTextSystem> {
    gpui_platform::current_platform(true).text_system()
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/screens/connect_and_change_first_issue");
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn first_row(snapshot: &Snapshot) -> String {
    let Screen::Main(main) = &snapshot.screen else {
        panic!("expected the main screen");
    };
    match &main.issues.as_ref().unwrap().state {
        IssuesState::Groups { groups, .. } => groups[0].rows[0].key.clone(),
        other => panic!("expected groups, got {other:?}"),
    }
}

fn filter_bar(snapshot: &Snapshot) -> FilterBarView {
    let Screen::Main(main) = &snapshot.screen else {
        panic!("expected the main screen");
    };
    let board = main.board.as_ref().and_then(|board| board.bar.as_ref());
    let backlog = main
        .backlog
        .as_ref()
        .and_then(|backlog| backlog.bar.as_ref());
    board.or(backlog).unwrap().filters.clone()
}

fn issues_types(rig: &support::Rig) -> Vec<String> {
    let Screen::Main(main) = rig.handle.latest().screen else {
        panic!("expected the main screen");
    };
    let types = main.issues.unwrap().toolbar.filters.types;
    types.options.into_iter().map(|option| option.id).collect()
}

fn tick_every_type(rig: &support::Rig) {
    rig.handle.send(Intent::ToggleTypeList);
    rig.quiet();
    for id in issues_types(rig) {
        rig.handle.send(Intent::TickType { id });
        rig.quiet();
    }
    rig.handle.send(Intent::CloseTypeList);
    rig.quiet();
}

fn tick_every_pill(rig: &support::Rig) {
    tick_named(rig, "Bug");
    let pills: Vec<Pill> = filter_bar(&rig.handle.latest())
        .pills
        .iter()
        .map(|view| view.pill)
        .collect();
    for pill in pills {
        rig.handle.send(Intent::TogglePill { pill });
        rig.quiet();
        let token = filter_bar(&rig.handle.latest())
            .pills
            .into_iter()
            .find(|view| view.pill == pill)
            .and_then(|view| view.list)
            .and_then(|list| list.values.into_iter().next())
            .map(|value| value.token);
        if let Some(token) = token {
            rig.handle.send(Intent::ToggleValue { pill, token });
            rig.quiet();
        }
        rig.handle.send(Intent::ClosePill);
        rig.quiet();
    }
}

fn first_option(snapshot: &Snapshot) -> String {
    let Screen::Main(main) = &snapshot.screen else {
        panic!("expected the main screen");
    };
    match &main.pane.as_ref().unwrap().body {
        PaneBody::Shown {
            picker: PickerView::Ready { options, .. },
            ..
        } => options[0].status_id.clone(),
        other => panic!("expected a ready picker, got {other:?}"),
    }
}

fn settle_window(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle) {
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        cx.run_until_parked();
    }
    cx.update_window(window, |_, window, app| window.draw(app).clear(app))
        .unwrap();
}

fn draw(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle) -> RgbaImage {
    settle_window(cx, window);
    cx.capture_screenshot(window).unwrap()
}

fn tick_named(rig: &support::Rig, name: &str) {
    let Screen::Main(main) = rig.handle.latest().screen else {
        panic!("expected the main screen");
    };
    let types = main
        .issues
        .as_ref()
        .map_or_else(
            || filter_bar(&rig.handle.latest()),
            |issues| issues.toolbar.filters.clone(),
        )
        .types;
    let id = types
        .options
        .into_iter()
        .find(|option| option.name == name)
        .unwrap_or_else(|| panic!("no type named {name}"))
        .id;
    rig.handle.send(Intent::ToggleTypeList);
    rig.quiet();
    rig.handle.send(Intent::TickType { id });
    rig.quiet();
    rig.handle.send(Intent::CloseTypeList);
    rig.quiet();
}

fn issues_flow(rig: &support::Rig, state: &str) -> Option<Held> {
    match state {
        "issues-both-lists" => {
            rig.handle.send(Intent::ToggleShowDone);
            rig.quiet();
            None
        }
        "issues-type-picker" => {
            rig.handle.send(Intent::ToggleTypeList);
            rig.quiet();
            None
        }
        "issues-filtering" => {
            let held = rig.hold(Call::SearchOpen);
            tick_named(rig, "Bug");
            rig.clock.advance(j4m_core::PAUSE);
            Some(held)
        }
        "issues-no-match" => {
            tick_named(rig, "Story");
            rig.clock.advance(j4m_core::PAUSE);
            rig.quiet();
            None
        }
        "issues-refused" => {
            tick_named(rig, "Spike");
            rig.clock.advance(j4m_core::PAUSE);
            rig.quiet();
            None
        }
        "issues-count-tip" => {
            tick_named(rig, "Bug");
            None
        }
        _ => pill_flow(rig, state),
    }
}

fn issue_pills(rig: &support::Rig) -> Vec<j4m_core::snapshot::PillView> {
    let Screen::Main(main) = rig.handle.latest().screen else {
        panic!("expected the main screen");
    };
    main.issues.unwrap().toolbar.filters.pills
}

fn open_issue_pill(rig: &support::Rig, pill: Pill) {
    rig.handle.send(Intent::TogglePill { pill });
    rig.quiet();
}

fn tick_issue_value(rig: &support::Rig, pill: Pill, text: &str) {
    let token = issue_pills(rig)
        .into_iter()
        .find(|view| view.pill == pill)
        .and_then(|view| view.list)
        .and_then(|list| {
            list.values
                .into_iter()
                .find(|value| value.text.contains(text))
        })
        .unwrap_or_else(|| panic!("no {pill:?} value shows {text}"))
        .token;
    rig.handle.send(Intent::ToggleValue { pill, token });
    rig.quiet();
}

fn pill_flow(rig: &support::Rig, state: &str) -> Option<Held> {
    match state {
        "issues-epic-loading" => {
            let held = rig.hold(Call::SearchDoneEpics);
            open_issue_pill(rig, Pill::Epic);
            return Some(held);
        }
        "issues-epic-picker" | "issues-epic-failed" | "issues-no-epics" => {
            open_issue_pill(rig, Pill::Epic);
            if state == "issues-epic-picker" {
                tick_issue_value(rig, Pill::Epic, "Intake form v3");
                tick_issue_value(rig, Pill::Epic, "Abandoned import");
                rig.clock.advance(j4m_core::PAUSE);
                rig.quiet();
            }
        }
        "issues-epic-narrowed" | "issues-epic-no-match" => {
            open_issue_pill(rig, Pill::Epic);
            let text = if state == "issues-epic-narrowed" {
                "billing"
            } else {
                "zzq"
            };
            rig.handle.send(Intent::SetPillSearch {
                text: text.to_owned(),
            });
            rig.quiet();
        }
        "issues-label-all" => {
            open_issue_pill(rig, Pill::Label);
            tick_issue_value(rig, Pill::Label, "urgent");
            tick_issue_value(rig, Pill::Label, "customer-facing");
            rig.handle.send(Intent::SetLabelMode {
                mode: j4m_core::snapshot::LabelMode::All,
            });
            rig.clock.advance(j4m_core::PAUSE);
            rig.quiet();
        }
        "issues-priority-picker" => open_issue_pill(rig, Pill::Priority),
        "issues-status-picker" => open_issue_pill(rig, Pill::Status),
        "issues-pills-ticked-720" => {
            for (pill, text) in [
                (Pill::Epic, "Intake form v3"),
                (Pill::Label, "urgent"),
                (Pill::Status, "Blocked"),
            ] {
                open_issue_pill(rig, pill);
                tick_issue_value(rig, pill, text);
                rig.handle.send(Intent::ClosePill);
                rig.quiet();
            }
            rig.clock.advance(j4m_core::PAUSE);
            rig.quiet();
        }
        _ => return people_flow(rig, state),
    }
    None
}

fn type_text(rig: &support::Rig, text: &str) {
    rig.handle.send(Intent::SetFilterText {
        text: text.to_owned(),
    });
    rig.clock.advance(j4m_core::PAUSE);
    rig.quiet();
}

fn first_person(rig: &support::Rig) -> String {
    let Screen::Main(main) = rig.handle.latest().screen else {
        panic!("expected the main screen");
    };
    match main.issues.unwrap().toolbar.filters.assignee.list {
        j4m_core::snapshot::PeopleView::Listed { people, .. } => people[1].id.clone(),
        other => panic!("expected a list of people, got {other:?}"),
    }
}

fn people_flow(rig: &support::Rig, state: &str) -> Option<Held> {
    match state {
        "issues-text-matches" => type_text(rig, "export"),
        "issues-text-no-match" => type_text(rig, "zzzzqqqq"),
        "issues-assignee-loading" => {
            let held = rig.hold(Call::AssignablePeople);
            rig.handle.send(Intent::ToggleAssigneeList);
            rig.quiet();
            return Some(held);
        }
        "issues-assignee-picker" | "issues-people-refused" => {
            rig.handle.send(Intent::ToggleAssigneeList);
            rig.quiet();
        }
        "issues-assignee-ticked" => {
            rig.handle.send(Intent::ToggleAssigneeList);
            rig.quiet();
            let id = first_person(rig);
            rig.handle.send(Intent::TickPerson { id });
            rig.clock.advance(j4m_core::PAUSE);
            rig.quiet();
        }
        "issues-assignee-no-name" => {
            rig.handle.send(Intent::ToggleAssigneeList);
            rig.quiet();
            rig.handle.send(Intent::FindPerson {
                text: "zzzzqqqq".to_owned(),
            });
            rig.quiet();
        }
        _ => {}
    }
    None
}

fn is_issues_flow(state: &str) -> bool {
    matches!(
        state,
        "issues-cut-off"
            | "issues-load-failed"
            | "issues-both-lists"
            | "issues-type-picker"
            | "issues-filtering"
            | "issues-no-match"
            | "issues-refused"
            | "issues-text-matches"
            | "issues-text-no-match"
            | "issues-assignee-loading"
            | "issues-assignee-picker"
            | "issues-assignee-ticked"
            | "issues-assignee-no-name"
            | "issues-people-refused"
            | "issues-epic-loading"
            | "issues-epic-picker"
            | "issues-epic-narrowed"
            | "issues-epic-no-match"
            | "issues-epic-failed"
            | "issues-label-all"
            | "issues-priority-picker"
            | "issues-status-picker"
            | "issues-no-epics"
            | "issues-pills-ticked-720"
            | "issues-count-tip"
    )
}

fn scrolls_to_the_end(state: &str) -> bool {
    matches!(
        state,
        "issues-cut-off"
            | "issues-load-failed"
            | "issues-both-lists"
            | "epics-cut-off"
            | "epics-both-lists"
            | "epics-loading-more"
            | "epics-page-failed"
    )
}

fn scroll_to_end(
    cx: &mut HeadlessAppContext,
    window: gpui::AnyWindowHandle,
    shell: &gpui::Entity<Shell>,
    state: &str,
) {
    settle_window(cx, window);
    cx.update(|app| {
        let rows = if state.starts_with("epics-") {
            shell.read(app).epic_rows().clone()
        } else {
            shell.read(app).rows().clone()
        };
        let count = rows.item_count();
        if count > 0 {
            rows.scroll_to(gpui::ListOffset {
                item_ix: count - 1,
                offset_in_item: px(0.),
            });
        }
    });
}

fn focus_count(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle, tooltip: &str) {
    let id = window.window_id();
    for _ in 0..40 {
        cx.update_window(window, |_, window, app| {
            window.dispatch_keystroke(gpui::Keystroke::parse("shift-tab").unwrap(), app);
        })
        .unwrap();
        settle_window(cx, window);
        if j4m_app::a11y::query::find(id, tooltip).is_some() {
            return;
        }
    }
    panic!("shift-tab never opened the count tooltip");
}

fn tab_to(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle, target: &str) {
    let id = window.window_id();
    for _ in 0..40 {
        cx.update_window(window, |_, window, app| {
            window.dispatch_keystroke(gpui::Keystroke::parse("tab").unwrap(), app);
        })
        .unwrap();
        settle_window(cx, window);
        let focused = j4m_app::a11y::query::find(id, target)
            .and_then(|node| node.focus)
            .is_some_and(|handle| {
                cx.update_window(window, |_, window, _| handle.is_focused(window))
                    .unwrap()
            });
        if focused {
            return;
        }
    }
    panic!("tab never reached {target}");
}

fn press_key(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    cx.update_window(window, |_, window, app| {
        let down = gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        };
        window.dispatch_event(gpui::PlatformInput::KeyDown(down), app);
        let up = gpui::KeyUpEvent {
            keystroke: keystroke.clone(),
        };
        window.dispatch_event(gpui::PlatformInput::KeyUp(up), app);
    })
    .unwrap();
    settle_window(cx, window);
}

fn open_picker_on_the_second_row(
    cx: &mut HeadlessAppContext,
    window: gpui::AnyWindowHandle,
    rig: &support::Rig,
) {
    tab_to(cx, window, "board-picker");
    press_key(cx, window, "enter");
    rig.quiet();
    settle_window(cx, window);
    press_key(cx, window, "down");
    rig.quiet();
    settle_window(cx, window);
    let id = window.window_id();
    let row = j4m_app::a11y::query::find(id, "board-option-5").and_then(|node| node.focus);
    let focused = row.is_some_and(|handle| {
        cx.update_window(window, |_, window, _| handle.is_focused(window))
            .unwrap()
    });
    assert!(focused, "the second board row never took the focus");
}

fn wheel_to_the_end(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle, distance: f32) {
    cx.update_window(window, |_, window, app| {
        let centre = window.viewport_size();
        window.dispatch_event(
            gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                position: gpui::point(centre.width / 2., centre.height / 2.),
                delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-distance))),
                ..Default::default()
            }),
            app,
        );
    })
    .unwrap();
}

fn type_named(snapshot: &Snapshot, name: &str) -> String {
    let Screen::Main(main) = &snapshot.screen else {
        panic!("not signed in");
    };
    main.create
        .as_ref()
        .unwrap()
        .types
        .iter()
        .find(|kind| kind.name == name)
        .unwrap()
        .id
        .clone()
}

fn create_dialog(rig: &support::Rig, state: &str) {
    if state == "create-browser" {
        rig.handle.send(Intent::SelectProject {
            key: "OPS".to_owned(),
        });
        rig.quiet();
    }
    rig.handle.send(Intent::OpenCreate);
    rig.quiet();
    let id = type_named(&rig.handle.latest(), "Bug");
    rig.handle.send(Intent::ChooseCreateType { id });
    rig.quiet();
    rig.handle.send(Intent::SetCreateSummary {
        text: ISSUE_SUMMARY.to_owned(),
    });
    if state == "create-required" {
        rig.handle.send(Intent::SubmitCreate);
    }
    rig.quiet();
}

const PROPERTIES_KEY: &str = "CASE-9";

fn bug_with_root_cause(fake: &FakeJira) {
    let cause = screen_field(fake, "CASE-5", "Root cause");
    let severity = screen_field(fake, "CASE-5", "Severity");
    let key = created(
        fake,
        "CASE",
        "Bug",
        "Attachments fail to upload",
        &json!({
            severity: {"value": "S2 Major"},
            cause: {"value": "Backend", "child": {"value": "Database"}},
            "labels": ["j4m-edit-screen"],
        }),
    );
    assert_eq!(key, PROPERTIES_KEY);
}

fn reveal_properties(rig: &support::Rig) {
    rig.handle.send(Intent::SelectIssue {
        key: PROPERTIES_KEY.to_owned(),
    });
    rig.quiet();
    rig.handle.send(Intent::ToggleEmptyFields);
    rig.quiet();
}

fn edit_property(rig: &support::Rig, state: &str) -> Option<Held> {
    let key = "CASE-2".to_owned();
    rig.handle.send(Intent::SelectIssue { key: key.clone() });
    rig.quiet();
    if state == "property-invalid" {
        let field = screen_field(&rig.jira, &key, "Story Points");
        rig.handle.send(Intent::ToggleEmptyFields);
        rig.handle.send(Intent::OpenProperty {
            key: key.clone(),
            field: field.clone(),
        });
        rig.handle.send(Intent::SubmitProperty {
            key,
            field,
            text: "eight".to_owned(),
        });
        rig.quiet();
        return None;
    }
    let lead = if state == "property-list" {
        Lead::Assignee
    } else {
        Lead::Priority
    };
    rig.handle.send(Intent::OpenLead { lead });
    rig.quiet();
    if state == "property-list" {
        return None;
    }
    let held = (state == "property-saving").then(|| rig.hold(Call::EditIssue));
    if state == "property-reread" {
        rig.jira.refuse_next(Call::ReadContent, 503);
    }
    rig.handle.send(Intent::ChoosePropertyRow {
        token: "2".to_owned(),
    });
    rig.quiet();
    held
}

fn move_sprint(rig: &support::Rig, state: &str) -> Option<Held> {
    let key = "CASE-2".to_owned();
    rig.jira.with_world(|world| {
        world
            .move_to_sprint("14", &json!({"issues": [key]}))
            .unwrap();
    });
    rig.handle.send(Intent::SelectIssue { key });
    rig.quiet();
    let held = match state {
        "sprint-loading" => Some(rig.hold(Call::Sprints)),
        "sprint-saving" => Some(rig.hold(Call::MoveToSprint)),
        _ => None,
    };
    match state {
        "sprint-failed" => rig.jira.refuse_next(Call::Sprints, 500),
        "sprint-no-board" => rig
            .jira
            .fail_next(Call::Sprints, status_400(&["No sprints here."], &[])),
        "sprint-reread" => rig.jira.refuse_next(Call::ReadContent, 503),
        _ => {}
    }
    rig.handle.send(Intent::OpenLead { lead: Lead::Sprint });
    rig.quiet();
    if matches!(state, "sprint-saving" | "sprint-reread" | "sprint-toast") {
        rig.handle.send(Intent::ChoosePropertyRow {
            token: "15".to_owned(),
        });
        rig.quiet();
    }
    held
}

fn edited_epic(state: &str) -> Option<&'static str> {
    EDITED_EPICS
        .iter()
        .find(|(name, _)| *name == state)
        .map(|(_, summary)| *summary)
}

fn epic_world(fake: &FakeJira, state: &str) {
    match state {
        "epic-screen-stop" => {
            scenario::epic_edit_records(fake);
            fake.screen("In Progress", ScreenKind::RequiredPair);
        }
        removal if removes(removal) => {
            scenario::removal_records(fake);
        }
        attach if attaches(attach) => {
            let _ = scenario::attach_records(fake);
            if is_paged_candidates(attach) {
                for setting in [
                    "large-candidates=CASE:Claims intake:2812",
                    "section-matches=CASE:Candidates:audit:30",
                    "section-filter-refused=CASE:Candidates:broken:The text is not valid.",
                ] {
                    scenario::apply(fake, setting).unwrap();
                }
            }
            if attach == "attach-picker-page-failed" {
                scenario::apply(fake, "candidates-page-fail=CASE:12").unwrap();
            }
        }
        edit if edited_epic(edit).is_some() => {
            scenario::epic_edit_records(fake);
        }
        "epics-empty-open" | "epics-empty-all" | "epics-empty-new-epic" => {
            fake.with_world(|world| world.remove_project_issues("CASE"));
        }
        "epics-no-type" => scenario::no_epic_type(fake, "CASE"),
        "epic-dialog-browser" => {
            scenario::epic_create_records(fake);
        }
        "child-dialog-no-type" => {
            scenario::child_create_records(fake);
        }
        _ => {
            let _ = scenario::epics_in_case(fake);
        }
    }
    match state {
        "epics-failed" => fake.refuse_next(Call::SearchEpicRows, 503),
        "epics-progress-failed" => fake.refuse_next(Call::SearchProgress, 503),
        "epic-children-failed" => fake.refuse_next(Call::SearchChildren, 503),
        "epics-cut-off" | "epics-both-lists" | "epics-loading-more" | "epics-page-failed" => {
            scenario::apply(fake, "large-epics=CASE:2300:2100").unwrap();
        }
        "epics-first-page-failed" => {
            scenario::apply(fake, "large-epics=CASE:2300:2100").unwrap();
            fake.refuse_next(Call::SearchEpicRows, 503);
        }
        "epic-children-cut-off" | "epic-children-whole" | "epic-children-page-failed" => {
            scenario::large_epics(fake, "CASE", 3, 2);
            scenario::large_epic(
                fake,
                "CASE",
                "Intake form v3",
                scenario::EpicShape {
                    children: 1300,
                    done_first: 412,
                    done_all: 538,
                },
            );
        }
        _ => {}
    }
}

fn epic_key(snapshot: &Snapshot, summary: &str) -> Option<String> {
    let Screen::Main(main) = &snapshot.screen else {
        return None;
    };
    let EpicsContent::Groups { groups, .. } = &main.epics.as_ref()?.content else {
        return None;
    };
    groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.summary == summary)
        .map(|row| row.key.clone())
}

fn epic_named(rig: &support::Rig, summary: &str) -> String {
    rig.quiet_until(|snapshot| epic_key(snapshot, summary).is_some());
    epic_key(&rig.handle.latest(), summary).unwrap()
}

fn epic_parts<'a>(snapshot: &'a Snapshot, key: &str) -> Option<&'a EpicParts> {
    let Screen::Main(main) = &snapshot.screen else {
        return None;
    };
    let pane = main.pane.as_ref().filter(|pane| pane.key == key)?;
    pane.epic_parts.as_ref()
}

fn children_read(snapshot: &Snapshot, key: &str) -> bool {
    epic_parts(snapshot, key)
        .and_then(|parts| parts.children.as_ref())
        .is_some_and(|children| *children != ChildrenView::Loading)
}

fn candidates_read(snapshot: &Snapshot, key: &str) -> bool {
    epic_parts(snapshot, key)
        .and_then(|parts| parts.picker.as_ref())
        .is_some_and(|picker| picker.count != copy::LOADING)
}

fn create_epic(rig: &support::Rig, state: &str) -> Option<Held> {
    if state == "epic-dialog-browser" {
        rig.handle.send(Intent::SelectProject {
            key: "OPS".to_owned(),
        });
        rig.quiet();
    }
    let loading = (state == "epic-dialog-loading").then(|| rig.hold(Call::CreateFields));
    rig.handle.send(Intent::OpenEpicCreate { opener: None });
    rig.quiet();
    if state != "epic-dialog-required" {
        rig.handle.send(Intent::SetCreateSummary {
            text: EPIC_SUMMARY.to_owned(),
        });
    }
    let refusal = match state {
        "epic-dialog-field-error" => Some(status_400(
            &["Check the dates"],
            &[("duedate", "That day has passed")],
        )),
        "epic-dialog-general-error" => Some(JiraError::status(
            500,
            vec!["The index is offline".to_owned()],
        )),
        "epic-dialog-unknown" => Some(JiraError::Unreachable),
        _ => None,
    };
    if let Some(error) = refusal {
        rig.jira.fail_next(Call::CreateIssue, error);
    }
    let sending = (state == "epic-dialog-sending").then(|| rig.hold(Call::CreateIssue));
    if !matches!(
        state,
        "epic-dialog" | "epic-dialog-loading" | "epic-dialog-browser"
    ) {
        rig.handle.send(Intent::SubmitCreate);
    }
    rig.quiet();
    loading.or(sending)
}

fn edit_epic(rig: &support::Rig, state: &str, summary: &str) -> Option<Held> {
    let key = epic_named(rig, summary);
    rig.handle.send(Intent::SelectEpic { key: key.clone() });
    rig.quiet();
    let held = (state == "epic-row-saving").then(|| rig.hold(Call::EditIssue));
    if state == "epic-refusal-toast" {
        rig.jira.refuse_next(Call::EditIssue, 400);
    }
    match state {
        "epic-pane-edit" => rig.handle.send(Intent::StartTitleEdit { key }),
        "epic-description-editor" => rig.handle.send(Intent::StartContentEdit {
            key,
            field: "description".to_owned(),
        }),
        "epic-properties-revealed" => rig.handle.send(Intent::ToggleEmptyFields),
        "epic-row-saving" | "epic-refusal-toast" => {
            rig.handle.send(Intent::StartTitleEdit { key: key.clone() });
            rig.quiet();
            rig.handle.send(Intent::SubmitTitle {
                key,
                text: "Full screen epic after review".to_owned(),
            });
        }
        "epic-screen-stop" => {
            let status_id = first_option(&rig.handle.latest());
            rig.handle.send(Intent::PickStatus { key, status_id });
        }
        "epic-covering-assignee" => rig.handle.send(Intent::OpenLead {
            lead: Lead::Assignee,
        }),
        _ => {}
    }
    rig.quiet();
    held
}

fn create_child(rig: &support::Rig, state: &str) {
    let (project, summary) = match state {
        "child-dialog-browser" => ("OPS", "Database failover"),
        "child-dialog-no-type" => ("CHN", "Bulk migration"),
        _ => ("CASE", "Intake form v3"),
    };
    rig.handle.send(Intent::SelectProject {
        key: project.to_owned(),
    });
    rig.quiet();
    let key = epic_named(rig, summary);
    rig.handle.send(Intent::SelectEpic { key });
    rig.quiet();
    rig.handle.send(Intent::OpenChildCreate { opener: None });
    rig.quiet();
}

fn attaches(state: &str) -> bool {
    state.starts_with("attach-")
        || state.starts_with("epic-add-existing")
        || state == "epic-child-saving"
}

fn removes(state: &str) -> bool {
    matches!(
        state,
        "epic-child-remove-hovered"
            | "epic-row-removal-saving"
            | "epic-children-emptied"
            | "removal-refused-toast"
    )
}

fn first_child(snapshot: &Snapshot, key: &str) -> String {
    let Some(ChildrenView::Listed { rows, .. }) =
        epic_parts(snapshot, key).and_then(|parts| parts.children.as_ref())
    else {
        panic!("{key} lists no child");
    };
    rows[0].key.clone()
}

fn open_listed_epic(rig: &support::Rig, project: &str, summary: &str) -> String {
    rig.handle.send(Intent::SelectProject {
        key: project.to_owned(),
    });
    rig.quiet();
    let key = epic_named(rig, summary);
    rig.handle.send(Intent::SelectEpic { key: key.clone() });
    rig.quiet_until(|snapshot| children_read(snapshot, &key));
    key
}

fn remove_child(rig: &support::Rig, state: &str) -> Option<Held> {
    let summary = if state == "epic-children-emptied" {
        "Audit trail"
    } else {
        "Claims intake"
    };
    let key = open_listed_epic(rig, "CASE", summary);
    if state == "epic-child-remove-hovered" {
        return None;
    }
    let held = (state == "epic-row-removal-saving").then(|| rig.hold(Call::EditIssue));
    if state == "removal-refused-toast" {
        rig.jira.refuse_next(Call::EditIssue, 403);
    }
    rig.handle.send(Intent::RemoveChild {
        key: first_child(&rig.handle.latest(), &key),
        keyboard: false,
    });
    rig.quiet();
    if held.is_none() {
        rig.quiet_until(|snapshot| snapshot.message.is_some());
    }
    held
}

fn hovered_line_centre() -> Point<Pixels> {
    let state = "epic-child-remove-hovered";
    let child = scenario::removal_records(&FakeJira::mockup_world())
        .case
        .full_children[0]
        .clone();
    let line = format!("epic-child-{child}-line");
    centres(state, |fake| epic_world(fake, state), [&line])[0]
}

fn centres<const N: usize>(
    state: &str,
    world: impl FnOnce(&FakeJira),
    ids: [&str; N],
) -> [Point<Pixels>; N] {
    places(state, world, ids).map(|bounds| bounds.center())
}

fn places<const N: usize>(
    state: &str,
    world: impl FnOnce(&FakeJira),
    ids: [&str; N],
) -> [Bounds<Pixels>; N] {
    let dispatcher = TestDispatcher::new(0);
    let mut cx = TestAppContext::build_with_text_system(dispatcher, None, text_system());
    let fake = FakeJira::mockup_world();
    world(&fake);
    let rig = Setup::new().jira(&fake).start();
    let mut ui = rig.open(&mut cx);
    let (width, height) = window_size(state);
    ui.resize(width, height);
    let held = reach(&ui.rig, state);
    ui.settle();
    ui.settle();
    let places = ids.map(|id| ui.bounds(id));
    drop(held);
    cx.quit();
    places
}

fn drag_for(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle, state: &str) {
    match state {
        "board-drag-over" => drag_between(
            cx,
            window,
            state,
            |fake| board_world(fake, state),
            [&card(MOVED_CARD), &column_body(DONE_COLUMN)],
        ),
        "backlog-drag-over" | "backlog-selection-drag" => drag_between(
            cx,
            window,
            state,
            |fake| {
                let _ = scenario::backlog_mix(fake);
            },
            [&row_of(MOVED_ROW), &row_of(SPRINT_ROW)],
        ),
        _ => {}
    }
}

fn drag_between(
    cx: &mut HeadlessAppContext,
    window: gpui::AnyWindowHandle,
    state: &str,
    world: impl FnOnce(&FakeJira),
    ids: [&str; 2],
) {
    let [from, to] = centres(state, world, ids);
    let held = Some(gpui::MouseButton::Left);
    let moved =
        [from + gpui::point(px(12.), px(12.)), to].map(|position| pressed_move(position, held));
    for event in std::iter::once(press(from)).chain(moved) {
        settle_window(cx, window);
        dispatch(cx, window, event);
    }
}

fn press(position: Point<Pixels>) -> gpui::PlatformInput {
    gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left,
        position,
        click_count: 1,
        ..Default::default()
    })
}

fn pressed_move(
    position: Point<Pixels>,
    pressed_button: Option<gpui::MouseButton>,
) -> gpui::PlatformInput {
    gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position,
        pressed_button,
        ..Default::default()
    })
}

fn release(position: Point<Pixels>) -> gpui::PlatformInput {
    gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
        button: gpui::MouseButton::Left,
        position,
        click_count: 1,
        ..Default::default()
    })
}

fn dispatch(
    cx: &mut HeadlessAppContext,
    window: gpui::AnyWindowHandle,
    event: gpui::PlatformInput,
) {
    cx.update_window(window, |_, window, app| {
        window.dispatch_event(event, app);
    })
    .unwrap();
}

fn move_pointer(
    cx: &mut HeadlessAppContext,
    window: gpui::AnyWindowHandle,
    position: Point<Pixels>,
) {
    dispatch(cx, window, pressed_move(position, None));
}

fn is_paged_candidates(state: &str) -> bool {
    matches!(
        state,
        "attach-picker-cut-off"
            | "attach-picker-loading-more"
            | "attach-picker-page-failed"
            | "attach-picker-restarting"
            | "attach-picker-filtered"
            | "attach-picker-filtering"
            | "attach-picker-no-match"
            | "attach-picker-refused"
    )
}

fn add_existing(rig: &support::Rig, state: &str) -> Option<Held> {
    let (project, summary) = match state {
        "attach-picker-none-open" => ("ATN", "Everything is inside"),
        "epic-add-existing-empty" => ("CASE", "Attachments"),
        _ => ("CASE", "Claims intake"),
    };
    let key = open_listed_epic(rig, project, summary);
    if state.starts_with("epic-add-existing") {
        return None;
    }
    if state == "attach-picker-failed" {
        rig.jira.refuse_next(Call::SearchCandidates, 500);
    }
    let loading = (state == "attach-picker-loading").then(|| rig.hold(Call::SearchCandidates));
    rig.handle.send(Intent::OpenAttachPicker);
    rig.quiet();
    if loading.is_none() {
        rig.quiet_until(|snapshot| candidates_read(snapshot, &key));
    }
    if let Some(held) = paged_candidates(rig, state) {
        return Some(held);
    }
    let saving = (state == "epic-child-saving").then(|| rig.hold(Call::EditIssue));
    if state == "attach-refused-toast" {
        rig.jira.refuse_next(Call::EditIssue, 403);
    }
    if matches!(state, "epic-child-saving" | "attach-refused-toast") {
        rig.handle.send(Intent::ChooseAttachHighlight);
        rig.quiet();
    }
    if state == "attach-refused-toast" {
        rig.quiet_until(|snapshot| snapshot.message.is_some());
    }
    loading.or(saving)
}

fn candidate_text(rig: &support::Rig, text: &str) {
    rig.handle.send(Intent::SetCandidateText {
        text: text.to_owned(),
    });
    rig.quiet();
    rig.clock.advance(j4m_core::PAUSE);
    rig.quiet();
}

fn paged_candidates(rig: &support::Rig, state: &str) -> Option<Held> {
    let list = j4m_core::snapshot::ListId::AddExisting;
    match state {
        "attach-picker-loading-more" => {
            let held = rig.hold(Call::SearchCandidates);
            rig.handle.send(Intent::LoadMore { list });
            Some(held)
        }
        "attach-picker-page-failed" => {
            press_end(rig, list);
            None
        }
        "attach-picker-restarting" => {
            let held = rig.hold(Call::SearchCandidates);
            rig.handle.send(Intent::Refresh);
            Some(held)
        }
        "attach-picker-filtered" | "attach-picker-filtering" => {
            let held =
                (state == "attach-picker-filtering").then(|| rig.hold(Call::SearchCandidates));
            candidate_text(rig, "audit");
            held
        }
        "attach-picker-no-match" => {
            candidate_text(rig, "zzz-no-such-issue");
            None
        }
        "attach-picker-refused" => {
            candidate_text(rig, "broken");
            None
        }
        _ => None,
    }
}

fn show_epics(rig: &support::Rig, state: &str) -> Option<Held> {
    let loading = match state {
        "epics-loading" => Some(rig.hold(Call::SearchEpicRows)),
        "epics-progress-loading" => Some(rig.hold(Call::SearchProgress)),
        _ => None,
    };
    rig.handle.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    rig.quiet();
    if state.starts_with("epic-dialog") || state == "epic-created-toast" {
        return create_epic(rig, state);
    }
    if state.starts_with("child-dialog") {
        create_child(rig, state);
        return None;
    }
    if attaches(state) {
        return add_existing(rig, state);
    }
    if removes(state) {
        return remove_child(rig, state);
    }
    if let Some(summary) = edited_epic(state) {
        return edit_epic(rig, state, summary);
    }
    if is_paged_epics(state) {
        return paged_epics(rig, state);
    }
    if matches!(state, "epics-empty-all" | "epics-done-loading") {
        let held = (state == "epics-done-loading").then(|| rig.hold(Call::SearchDoneEpics));
        rig.handle.send(Intent::ToggleShowDone);
        rig.quiet();
        return held;
    }
    let summary = match state {
        "epic-children"
        | "epic-children-loading"
        | "epic-children-failed"
        | "epic-children-cut-off"
        | "epic-children-whole"
        | "epic-children-page-failed"
        | "epic-children-new-child"
        | "epic-pane-720"
        | "epic-pane-1440" => "Intake form v3",
        "epic-no-children" => "Attachments",
        _ => return loading,
    };
    let key = epic_named(rig, summary);
    let held = (state == "epic-children-loading").then(|| rig.hold(Call::SearchChildren));
    rig.handle.send(Intent::SelectEpic { key });
    rig.quiet();
    paged_children(rig, state);
    held
}

fn press_end(rig: &support::Rig, list: j4m_core::snapshot::ListId) {
    rig.handle.send(Intent::LoadMore { list });
    rig.quiet();
}

fn is_paged_epics(state: &str) -> bool {
    matches!(
        state,
        "epics-cut-off"
            | "epics-both-lists"
            | "epics-loading-more"
            | "epics-page-failed"
            | "epics-first-page-failed"
    )
}

fn paged_epics(rig: &support::Rig, state: &str) -> Option<Held> {
    let open = j4m_core::snapshot::ListId::Epics(j4m_core::snapshot::ListKind::Open);
    match state {
        "epics-both-lists" => {
            rig.handle.send(Intent::ToggleShowDone);
            rig.quiet();
            None
        }
        "epics-loading-more" => {
            let held = rig.hold(Call::SearchEpicRows);
            rig.handle.send(Intent::LoadMore { list: open });
            Some(held)
        }
        "epics-page-failed" => {
            rig.jira.refuse_next(Call::SearchEpicRows, 503);
            press_end(rig, open);
            None
        }
        _ => None,
    }
}

fn paged_children(rig: &support::Rig, state: &str) {
    let children = j4m_core::snapshot::ListId::Children;
    match state {
        "epic-children-whole" => press_end(rig, children),
        "epic-children-page-failed" => {
            rig.jira.refuse_next(Call::SearchChildren, 503);
            press_end(rig, children);
        }
        _ => {}
    }
}

fn navigate(rig: &support::Rig, state: &str, keys: &NavigationKeys) -> Option<Held> {
    if state.starts_with("issues-epic-chip") {
        return None;
    }
    let (epic, child) = (&keys.case.with_children, &keys.case.children[0]);
    rig.handle.send(Intent::OpenRowEpic {
        row: child.clone(),
        epic: epic.clone(),
    });
    rig.quiet();
    if state == "nav-child-row-focused" {
        return None;
    }
    let held = (state == "pane-navigating").then(|| rig.hold(Call::ReadIssue));
    if state == "pane-navigation-error" {
        scenario::refuse_child_read(&rig.jira, child, 1);
    }
    rig.handle.send(Intent::OpenChild { key: child.clone() });
    rig.quiet();
    held
}

fn focus_target(state: &str, keys: Option<&NavigationKeys>) -> Option<String> {
    if state == "list-focused" {
        return Some("issue-list".to_owned());
    }
    if state == "board-card-focused" {
        return Some("card-CASE1-2".to_owned());
    }
    if state == "epics-toolbar-new-epic" {
        return Some("epics-new-epic".to_owned());
    }
    if state == "sidebar-shown-720" {
        return Some("sidebar-menu".to_owned());
    }
    if state == "epic-children-new-child" {
        return Some("epic-new-child".to_owned());
    }
    let child = &keys?.case.children[0];
    match state {
        "issues-epic-chip-focused" => Some(format!("issue-{child}-epic")),
        "nav-child-row-focused" => Some(format!("epic-child-{child}")),
        "child-pane-header-chip" => Some("pane-epic".to_owned()),
        "pane-narrow-back" => Some("pane-back".to_owned()),
        "nav-close-focused" => Some("pane-close".to_owned()),
        _ => None,
    }
}

fn board_project(state: &str) -> &'static str {
    match state {
        "board-capped" => "OPS",
        "board-sprint"
        | "board-sprint-empty"
        | "board-no-sprint"
        | "board-filtered"
        | "board-filtering"
        | "board-filter-refused"
        | "board-no-match"
        | "board-bar-disabled"
        | "board-count-tip" => "CASE",
        picker if picker.starts_with("board-picker-") => "MULTI",
        narrow if fits_the_window(narrow) => "CASE",
        _ => "CASE1",
    }
}

const CARD_MOVE_STATES: [&str; 5] = [
    "board-card-saving",
    "board-drop-line",
    "board-drag-over",
    "board-move-toast",
    "board-move-screen-toast",
];
const MOVED_CARD: &str = "CASE1-1";
const DONE_COLUMN: usize = 2;

fn move_a_card(rig: &support::Rig, state: &str) -> Option<Held> {
    let held = (state == "board-card-saving").then(|| rig.hold(Call::Transitions));
    if matches!(
        state,
        "board-card-saving" | "board-move-toast" | "board-move-screen-toast"
    ) {
        rig.handle.send(Intent::Board(BoardIntent::MoveCard {
            key: MOVED_CARD.to_owned(),
            column: DONE_COLUMN,
        }));
        rig.quiet();
    }
    held
}

fn refuse_broken(fake: &FakeJira, state: &str) {
    if state.ends_with("filter-refused") {
        let setting = "section-filter-refused=CASE:Sprint 14:broken:The text is not valid.";
        scenario::apply(fake, setting).unwrap();
    }
}

fn board_world(fake: &FakeJira, state: &str) {
    match state {
        "board-capped" => scenario::board_cap(fake),
        "board-first-page-failed" => fake.refuse_next(Call::BoardIssues, 500),
        "board-filtered"
        | "board-filtering"
        | "board-filter-refused"
        | "board-no-match"
        | "board-bar-disabled"
        | "board-count-tip" => {
            let _ = scenario::filter_mix(fake);
            refuse_broken(fake, state);
        }
        "board-empty" | "board-sprint-empty" => {}
        moved if CARD_MOVE_STATES.contains(&moved) => {
            let [first, ..] = scenario::card_move_rank(fake);
            match moved {
                "board-move-toast" => scenario::closed_route(fake, "CASE1", "To Do", "Done"),
                "board-move-screen-toast" => scenario::required_pair_screen(fake, "CASE1"),
                _ => assert_eq!(first, MOVED_CARD),
            }
        }
        "board-sprint" => {
            scenario::sprint_mix(
                fake,
                Some(&scenario::utc_noon(scenario::fake_year(), 11, 28)),
            );
        }
        "board-no-sprint" => scenario::set_sprint(fake, 14, "closed", None),
        narrow if fits_the_window(narrow) => {
            scenario::sprint_mix(
                fake,
                Some(&scenario::utc_noon(scenario::fake_year(), 11, 28)),
            );
            if narrow == "board-long-line-720" {
                long_board_line(fake);
            }
        }
        "board-no-board" => set_boards(fake, "CASE1", Vec::new()),
        picker if picker.starts_with("board-picker-") => {
            let _ = scenario::multi_mix(fake);
        }
        _ => scenario::board_rank(fake),
    }
    if !matches!(state, "board-cards" | "board-card-focused") {
        return;
    }
    let epic = add_issue(fake, "CASE1", "Epic", "Client portal sign in", "Backlog");
    let other = add_issue(fake, "CASE", "Epic", "Other platform", "To Do");
    adopt(fake, "CASE1-2", &epic);
    adopt(fake, "CASE1-3", &other);
    set_status(fake, "CASE1-3", "In Progress");
    add_issue(
        fake,
        "CASE1",
        "Task",
        "Write down every step a client takes from the first email to the signed case file",
        "To Do",
    );
    fake.with_world(|world| {
        if let Some(issue) = world.issue_mut("CASE1-2") {
            issue.assignee = Some(MANAGER_ID.to_owned());
            issue.labels = vec!["ux".to_owned()];
        }
    });
}

fn fits_the_window(state: &str) -> bool {
    state.ends_with("-720") || state.ends_with("-1440") || state.ends_with("-640x480")
}

fn long_board_line(fake: &FakeJira) {
    let mut boards = scenario::listed_boards(fake, &[1]);
    "N".repeat(LONG_NAME_LENGTH).clone_into(&mut boards[0].name);
    set_boards(fake, "CASE", boards);
    fake.with_world(|world| {
        if let Some(sprint) = world.sprint_mut(14) {
            sprint.name = "S".repeat(LONG_NAME_LENGTH);
        }
    });
}

fn first_card(rig: &support::Rig) -> String {
    let board = shown_main(rig).board.unwrap();
    let BoardContent::Columns { columns, .. } = board.content else {
        panic!("expected the board columns");
    };
    columns[0].cards[0].key.clone()
}

fn last_card(rig: &support::Rig) -> String {
    let board = shown_main(rig).board.unwrap();
    let BoardContent::Columns { columns, .. } = board.content else {
        panic!("expected the board columns");
    };
    let column = columns
        .iter()
        .rev()
        .find(|held| !held.cards.is_empty())
        .unwrap();
    format!("card-{}", column.cards[0].key)
}

fn narrow_board(rig: &support::Rig, state: &str) {
    match state {
        "board-pane-720" => {
            rig.handle.send(Intent::Board(BoardIntent::OpenCard {
                key: first_card(rig),
            }));
            rig.quiet();
        }
        "board-create-720" => create_dialog(rig, state),
        "board-filters-720" => tick_every_pill(rig),
        _ => {}
    }
}

fn select_rows(rig: &support::Rig, first: usize, last: Option<usize>) {
    let backlog = shown_main(rig).backlog.unwrap();
    let keys: Vec<String> = backlog
        .rows()
        .into_iter()
        .map(|row| row.key.clone())
        .collect();
    for key in &keys[..first] {
        rig.handle.send(Intent::Board(BoardIntent::ToggleSelect {
            key: key.clone(),
        }));
        rig.quiet();
    }
    if let Some(last) = last {
        rig.handle.send(Intent::Board(BoardIntent::RangeSelect {
            key: keys[last.min(keys.len() - 1)].clone(),
        }));
        rig.quiet();
    }
}

fn narrow_backlog(rig: &support::Rig, state: &str) {
    match state {
        "backlog-selected-720" => select_rows(rig, 1, Some(999)),
        "kanban-backlog-selected-720" | "backlog-640x480" => select_rows(rig, 3, None),
        "backlog-create-720" => create_dialog(rig, state),
        _ => {}
    }
}

fn show_board(rig: &support::Rig, state: &str) -> Option<Held> {
    rig.handle.send(Intent::SelectProject {
        key: board_project(state).to_owned(),
    });
    rig.quiet();
    if state == "board-failed" {
        rig.jira.refuse_next(Call::BoardConfiguration, 500);
    }
    let loading = match state {
        "board-skeleton" => Some(rig.hold(Call::BoardIssues)),
        "board-bar-disabled" => Some(rig.hold(Call::SprintIssues)),
        _ => None,
    };
    rig.handle.send(Intent::ShowView {
        view: ViewKind::Board,
    });
    rig.quiet();
    if !state.starts_with("board-refresh") {
        return loading;
    }
    let held = (state == "board-refreshing").then(|| rig.hold(Call::BoardConfiguration));
    if state == "board-refresh-failed" {
        rig.jira.refuse_next(Call::BoardConfiguration, 500);
    }
    rig.handle.send(Intent::Refresh);
    rig.quiet();
    held
}

fn kanban_backlog_world(fake: &FakeJira, state: &str) {
    match state {
        "kanban-backlog-empty" => scenario::kanban_empty(fake),
        "kanban-backlog-capped" => scenario::kanban_cap(fake),
        "kanban-backlog-no-match" => {
            let _ = scenario::kanban_filter_mix(fake);
        }
        _ => {
            let rank = scenario::kanban_rank(fake);
            let epic = add_issue(fake, "CASE1", "Epic", "Client portal sign in", "To Do");
            adopt(fake, &rank.highest, &epic);
            fake.with_world(|world| {
                if let Some(issue) = world.issue_mut(&rank.low) {
                    issue.assignee = Some(MANAGER_ID.to_owned());
                    issue.labels = vec!["ux".to_owned(), "portal".to_owned()];
                }
            });
        }
    }
}

fn show_backlog(rig: &support::Rig, state: &str) -> Option<Held> {
    let kanban = state.strip_prefix("kanban-");
    let project = if kanban.is_some() { "CASE1" } else { "CASE" };
    let state = kanban.unwrap_or(state);
    rig.handle.send(Intent::SelectProject {
        key: project.to_owned(),
    });
    rig.quiet();
    rig.handle.send(Intent::ShowView {
        view: ViewKind::Board,
    });
    rig.quiet();
    let heads = if kanban.is_some() {
        Call::BoardBacklog
    } else {
        Call::Sprints
    };
    if state == "backlog-failed" {
        rig.jira.refuse_next(heads, 500);
    }
    let loading = (state == "backlog-skeleton").then(|| rig.hold(heads));
    rig.handle.send(Intent::Board(BoardIntent::ShowTab {
        tab: BoardTab::Backlog,
    }));
    rig.quiet();
    if state == "backlog-collapsed" {
        rig.handle.send(Intent::Board(BoardIntent::ToggleSection {
            section: SectionKey::Sprint(14),
        }));
        rig.quiet();
    }
    if state == "backlog-refresh-failed" {
        rig.jira.refuse_next(Call::BoardBacklog, 500);
        rig.handle.send(Intent::Refresh);
        rig.quiet();
    }
    loading
}

const MOVED_ROW: &str = "CASE-4";
const SPRINT_ROW: &str = "CASE-9";

const PICKED_ROWS: [&str; 3] = ["CASE-2", MOVED_ROW, "CASE-8"];

fn move_a_selection(rig: &support::Rig, state: &str) {
    if !matches!(
        state,
        "backlog-selected"
            | "backlog-selection-menu"
            | "backlog-selection-drag"
            | "backlog-many-moved-toast"
            | "backlog-many-failed-toast"
    ) {
        return;
    }
    let send = |intent: BoardIntent| {
        rig.handle.send(Intent::Board(intent));
        rig.quiet();
    };
    for key in PICKED_ROWS {
        send(BoardIntent::ToggleSelect {
            key: key.to_owned(),
        });
    }
    if state == "backlog-selection-menu" {
        send(BoardIntent::OpenSelectionMenu { by_key: false });
    }
    if state == "backlog-many-failed-toast" {
        rig.jira.refuse_next(Call::MoveToSprint, 404);
    }
    if state.starts_with("backlog-many-") {
        send(BoardIntent::MoveSelection {
            to: SectionKey::Sprint(15),
        });
    }
}

const KANBAN_PICKED: [&str; 2] = ["CASE1-51", "CASE1-52"];

fn move_a_kanban_row(rig: &support::Rig, state: &str) -> Option<Held> {
    let send = |intent: BoardIntent| {
        rig.handle.send(Intent::Board(intent));
        rig.quiet();
    };
    match state {
        "kanban-backlog-selected" => {
            for key in KANBAN_PICKED {
                send(BoardIntent::ToggleSelect {
                    key: key.to_owned(),
                });
            }
            None
        }
        "kanban-backlog-row-saving" => {
            let held = rig.hold(Call::RunTransition);
            send(BoardIntent::MoveToBoard {
                key: KANBAN_PICKED[0].to_owned(),
            });
            Some(held)
        }
        "kanban-backlog-moved-toast" => {
            send(BoardIntent::MoveToBoard {
                key: KANBAN_PICKED[0].to_owned(),
            });
            None
        }
        "kanban-backlog-many-moved-toast" | "kanban-backlog-many-failed-toast" => {
            for key in KANBAN_PICKED {
                send(BoardIntent::ToggleSelect {
                    key: key.to_owned(),
                });
            }
            if state.ends_with("failed-toast") {
                rig.jira.refuse_next(Call::RunTransition, 404);
                rig.jira.refuse_next(Call::RunTransition, 404);
            }
            send(BoardIntent::MoveSelectionToBoard);
            None
        }
        _ => None,
    }
}

fn move_a_row(rig: &support::Rig, state: &str) -> Option<Held> {
    if state.starts_with("kanban-backlog-") {
        return move_a_kanban_row(rig, state);
    }
    move_a_selection(rig, state);
    let held = (state == "backlog-row-saving").then(|| rig.hold(Call::MoveToSprint));
    if state == "backlog-move-menu" {
        rig.handle.send(Intent::Board(BoardIntent::OpenMoveMenu {
            key: MOVED_ROW.to_owned(),
            by_key: false,
        }));
        rig.quiet();
    }
    if state == "backlog-move-failed-toast" {
        rig.jira.refuse_next(Call::MoveToSprint, 404);
    }
    if matches!(
        state,
        "backlog-row-saving" | "backlog-moved-toast" | "backlog-move-failed-toast"
    ) {
        rig.handle.send(Intent::Board(BoardIntent::MoveRow {
            key: MOVED_ROW.to_owned(),
            to: SectionKey::Sprint(15),
        }));
        rig.quiet();
    }
    held
}

fn filter_view(rig: &support::Rig, state: &str) -> Option<Held> {
    let text = |text: &str| Intent::SetFilterText {
        text: text.to_owned(),
    };
    let intent = match state {
        "board-filtered" | "board-filtering" | "board-count-tip" | "backlog-filtered" => {
            text("the")
        }
        "board-no-match" | "kanban-backlog-no-match" => text("zzz-no-such-issue"),
        "board-filter-refused" | "backlog-filter-refused" => text("broken"),
        "backlog-section-no-match" => Intent::TickLabel {
            label: "urgent".to_owned(),
        },
        _ => return None,
    };
    let held = (state == "board-filtering").then(|| rig.hold(Call::SprintIssues));
    rig.handle.send(intent);
    rig.quiet();
    rig.clock.advance(j4m_core::PAUSE);
    rig.quiet();
    held
}

fn palette_intent(rig: &support::Rig, intent: PaletteIntent) {
    rig.handle.send(Intent::Palette(intent));
    rig.quiet();
}

fn palette_search(rig: &support::Rig, text: &str) {
    let revision = shown_main(rig).palette.unwrap().revision;
    palette_intent(
        rig,
        PaletteIntent::Search {
            text: text.to_owned(),
            revision,
        },
    );
}

fn run_palette_command(rig: &support::Rig, token: &str) {
    palette_intent(
        rig,
        PaletteIntent::Open {
            context: PaletteContext::default(),
            mode: PaletteMode::Commands,
        },
    );
    palette_intent(
        rig,
        PaletteIntent::Choose {
            token: token.to_owned(),
        },
    );
}

fn open_palette(rig: &support::Rig, state: &str) {
    if state == "palette-recent" {
        run_palette_command(rig, "show-done");
        run_palette_command(rig, "go-epics");
    }
    if state == "palette-selected" {
        let key = first_row(&rig.handle.latest());
        rig.handle.send(Intent::SelectIssue { key });
        rig.quiet();
    }
    palette_intent(
        rig,
        PaletteIntent::Open {
            context: PaletteContext {
                filter_box: true,
                ..PaletteContext::default()
            },
            mode: PaletteMode::Commands,
        },
    );
    if state.starts_with("palette-projects") {
        palette_intent(
            rig,
            PaletteIntent::Choose {
                token: "go-project".to_owned(),
            },
        );
    }
    match state {
        "palette-narrowing" => palette_search(rig, "go"),
        "palette-projects-narrowing" => palette_search(rig, "ca"),
        "palette-no-match" | "palette-projects-no-match" => palette_search(rig, "zzq"),
        "palette-closed" => palette_intent(rig, PaletteIntent::Close),
        _ => {}
    }
}

fn goto_world(fake: &FakeJira, state: &str) {
    match state {
        "goto-empty" => scenario::with_project_without_open_issues(fake),
        "goto-twenty" => scenario::with_open_issues(fake, "CASE", 60),
        "goto-found-elsewhere" => {
            let key = add_issue(fake, "CASE1", "Task", "Portal claim page", "To Do");
            assert_eq!(key, GOTO_ELSEWHERE_KEY);
        }
        "goto-failed" => fake.refuse_next_on(Call::ReadRow, GOTO_UNKNOWN_KEY, 503),
        "goto-search-failed" => fake.refuse_next(Call::SearchPalette, 500),
        "goto-both-failed" => {
            fake.refuse_next_on(Call::ReadRow, GOTO_UNKNOWN_KEY, 503);
            fake.refuse_next(Call::SearchPalette, 500);
        }
        "goto-lookup-beside" => fake.with_world(|world| {
            world.issue_mut("CASE-3").unwrap().summary =
                format!("Hand {GOTO_BESIDE_KEY} over to support");
        }),
        _ => {}
    }
}

fn goto_text(rig: &support::Rig, state: &str) -> Option<String> {
    match state {
        "goto-summary" => {
            let key = first_row(&rig.handle.latest());
            let Screen::Main(main) = rig.handle.latest().screen else {
                panic!("expected the main screen");
            };
            let IssuesState::Groups { groups, .. } = &main.issues.as_ref().unwrap().state else {
                panic!("expected groups");
            };
            let row = groups
                .iter()
                .flat_map(|group| &group.rows)
                .find(|row| row.key == key)
                .unwrap();
            row.summary
                .split_whitespace()
                .find(|word| word.len() > 3)
                .map(str::to_owned)
        }
        "goto-key" => Some("case-3".to_owned()),
        "goto-twenty" => Some("open issue".to_owned()),
        "goto-searching" | "goto-search-failed" => Some("export".to_owned()),
        "goto-no-match" => Some("zzq".to_owned()),
        "goto-looking-up" | "goto-not-found" | "goto-failed" | "goto-both-failed" => {
            Some(GOTO_UNKNOWN_KEY.to_owned())
        }
        "goto-found-elsewhere" => Some(GOTO_ELSEWHERE_KEY.to_owned()),
        "goto-lookup-beside" => Some(GOTO_BESIDE_KEY.to_owned()),
        _ => None,
    }
}

fn open_go_to_issue(rig: &support::Rig, state: &str) -> Option<Held> {
    let held = match state {
        "goto-looking-up" | "goto-lookup-beside" => Some(rig.hold(Call::ReadRow)),
        "goto-searching" => Some(rig.hold(Call::SearchPalette)),
        _ => None,
    };
    palette_intent(
        rig,
        PaletteIntent::Open {
            context: PaletteContext {
                filter_box: true,
                ..PaletteContext::default()
            },
            mode: PaletteMode::Issues,
        },
    );
    if let Some(text) = goto_text(rig, state) {
        palette_search(rig, &text);
        rig.clock.advance(j4m_core::PAUSE);
        rig.quiet();
    }
    held
}

fn shows_epics(state: &str) -> bool {
    state.starts_with("epic")
        || state.starts_with("child-dialog")
        || attaches(state)
        || removes(state)
}

fn shows_the_list(rig: &support::Rig, state: &str) -> bool {
    if matches!(state, "issues-720" | "issues-640x480") {
        tick_every_type(rig);
        return true;
    }
    NAV_STATES.contains(&state)
        || matches!(
            state,
            "issues-empty" | "issues-failed" | "list-focused" | "issues-1440" | "sidebar-shown-720"
        )
}

fn open_settings(rig: &support::Rig, state: &str) {
    rig.handle.send(Intent::OpenSettings);
    rig.quiet();
    let folder = match state {
        "settings-on"
        | "settings-on-720"
        | "settings-write-failed"
        | "settings-deleting"
        | "settings-delete-failed"
        | "settings-delete-failed-closed"
        | "settings-on-refused" => Some(COPY_FOLDER),
        "settings-refused" => Some(LONG_COPY_FOLDER),
        _ => None,
    };
    if folder.is_none() && state != "settings-choosing" {
        return;
    }
    rig.handle.send(Intent::PressKeepCopy);
    rig.quiet();
    let Some(folder) = folder else { return };
    if state == "settings-refused" {
        rig.folder.refuse(folder);
    }
    if state == "settings-write-failed" {
        rig.folder.refuse_writes("epics/index.md");
    }
    rig.handle.send(Intent::FolderPicked {
        serial: expect_pick_serial(&rig.handle.events()),
        folder: Some(PathBuf::from(folder)),
    });
    rig.quiet();
    if matches!(
        state,
        "settings-delete-failed" | "settings-delete-failed-closed"
    ) {
        rig.folder.fail_delete(COPY_FOLDER, 3);
        rig.handle.send(Intent::PressKeepCopy);
        rig.quiet();
    }
    if state == "settings-on-refused" {
        rig.folder.refuse(LONG_COPY_FOLDER);
        rig.handle.send(Intent::ChooseFolder);
        rig.quiet();
        rig.handle.send(Intent::FolderPicked {
            serial: expect_pick_serial(&rig.handle.events()),
            folder: Some(PathBuf::from(LONG_COPY_FOLDER)),
        });
        rig.quiet();
    }
}

fn open_sign_out_prompt(rig: &support::Rig, state: &str) {
    rig.handle.send(Intent::OpenSettings);
    rig.quiet();
    rig.handle.send(Intent::PressKeepCopy);
    rig.quiet();
    rig.handle.send(Intent::FolderPicked {
        serial: expect_pick_serial(&rig.handle.events()),
        folder: Some(PathBuf::from(COPY_FOLDER)),
    });
    rig.quiet();
    rig.handle.send(Intent::CloseSettings);
    rig.quiet();
    if state == "sign-in-delete-banner" {
        rig.folder.fail_delete(COPY_FOLDER, 3);
        rig.handle.send(Intent::SignOut);
        rig.quiet();
        rig.handle.send(Intent::DeleteCopyAndSignOut);
        rig.quiet_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
        return;
    }
    rig.handle.send(Intent::SignOut);
    rig.quiet();
}

fn opens_a_panel(rig: &support::Rig, state: &str) -> bool {
    if state.starts_with("palette-") {
        open_palette(rig, state);
    } else if state.starts_with("settings-") {
        open_settings(rig, state);
    } else if matches!(
        state,
        "sign-out-prompt"
            | "sign-out-prompt-narrow"
            | "sign-out-prompt-deleting"
            | "sign-in-delete-banner"
    ) {
        open_sign_out_prompt(rig, state);
    } else {
        return false;
    }
    true
}

fn reach(rig: &support::Rig, state: &str) -> Option<Held> {
    if state == "sign-in" {
        return None;
    }
    let loading = (state == "issues-loading").then(|| rig.hold(Call::SearchOpen));
    rig.handle.send(Intent::SignIn {
        site: SITE.to_string(),
        email: EMAIL.to_string(),
        token: TOKEN.to_string(),
    });
    rig.quiet_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    if loading.is_some() {
        return loading;
    }
    rig.clock.advance(SIGN_IN_TOAST);
    rig.quiet();
    if shows_epics(state) {
        return show_epics(rig, state);
    }
    if state.starts_with("board-") {
        let held = show_board(rig, state);
        let filtering = filter_view(rig, state);
        narrow_board(rig, state);
        return held.or(filtering).or_else(|| move_a_card(rig, state));
    }
    if state.starts_with("backlog-") || state.starts_with("kanban-backlog-") {
        let held = show_backlog(rig, state);
        let filtering = filter_view(rig, state);
        narrow_backlog(rig, state);
        return held.or(filtering).or_else(|| move_a_row(rig, state));
    }
    if is_issues_flow(state) {
        return issues_flow(rig, state);
    }
    if shows_the_list(rig, state) {
        return None;
    }
    if opens_a_panel(rig, state) {
        return None;
    }
    if state.starts_with("goto-") {
        return open_go_to_issue(rig, state);
    }
    if state.starts_with("create-") {
        create_dialog(rig, state);
        return None;
    }
    if state == "properties-revealed" {
        reveal_properties(rig);
        return None;
    }
    if state.starts_with("property-") {
        return edit_property(rig, state);
    }
    if state.starts_with("sprint-") {
        return move_sprint(rig, state);
    }
    let mut key = first_row(&rig.handle.latest());
    let comments_held = (state == "comments-loading").then(|| rig.hold(Call::IssueComments));
    if state == "comments-failed" {
        rig.jira.refuse_next(Call::IssueComments, 503);
    }
    if state.starts_with("comments-") {
        let seeded = if state == "comments-empty" {
            "CASE-2"
        } else {
            "CASE-1"
        };
        seeded.clone_into(&mut key);
    }
    if state == "locked-description" {
        let document = descriptions::document("panel_table_image").unwrap();
        scenario::with_rich_description(&rig.jira, &key, document);
    }
    if state.starts_with("editor-") {
        let document = descriptions::document("supported_only").unwrap();
        scenario::with_rich_description(&rig.jira, &key, document);
    }
    rig.handle.send(Intent::SelectIssue { key: key.clone() });
    rig.quiet();
    if state.starts_with("editor-") {
        return edit_content(rig, state, key);
    }
    if state.starts_with("title-") {
        return edit_title(rig, state, key);
    }
    if state.starts_with("comments-") {
        return comments_held;
    }
    if state != "status-saving" {
        return None;
    }
    let status_id = first_option(&rig.handle.latest());
    let held = rig.hold(Call::RunTransition);
    rig.handle.send(Intent::PickStatus { key, status_id });
    rig.quiet();
    Some(held)
}

fn edit_title(rig: &support::Rig, state: &str, key: String) -> Option<Held> {
    rig.handle.send(Intent::StartTitleEdit { key: key.clone() });
    rig.quiet();
    if state == "title-open" {
        return None;
    }
    let held = (state == "title-saving").then(|| rig.hold(Call::EditIssue));
    if state == "title-toast" {
        rig.jira.refuse_next(Call::EditIssue, 400);
    }
    rig.handle.send(Intent::SubmitTitle {
        key,
        text: "Login fails on Safari after the last update".to_owned(),
    });
    rig.quiet();
    held
}

fn edit_content(rig: &support::Rig, state: &str, key: String) -> Option<Held> {
    let field = "description".to_owned();
    let text =
        "## Goal\n\n- Draft the steps\n- Review them\n\n**Ship** with `make check`.".to_owned();
    rig.handle.send(Intent::StartContentEdit {
        key: key.clone(),
        field: field.clone(),
    });
    rig.quiet();
    if state == "editor-write" {
        return None;
    }
    let held = (state == "editor-saving").then(|| rig.hold(Call::EditIssue));
    if state == "editor-refused" {
        rig.jira.refuse_next(Call::EditIssue, 400);
    }
    if state == "editor-preview" {
        rig.handle.send(Intent::ChooseContentTab {
            key,
            field,
            tab: Tab::Preview,
            text,
        });
    } else {
        rig.handle.send(Intent::SubmitContent { key, field, text });
    }
    rig.quiet();
    held
}

fn typed_summary(state: &str) -> Option<&'static str> {
    match state {
        "epic-dialog-required" | "child-dialog-no-type" => None,
        epic if epic.starts_with("epic-dialog") => Some(EPIC_SUMMARY),
        issue if issue.starts_with("create-") || issue.starts_with("child-dialog") => {
            Some(ISSUE_SUMMARY)
        }
        _ => None,
    }
}

fn show_summary(
    cx: &mut HeadlessAppContext,
    window: gpui::AnyWindowHandle,
    shell: &gpui::Entity<Shell>,
    text: &'static str,
) {
    cx.update_window(window, |_, window, app| {
        let input = shell.read(app).create_summary().clone();
        input.update(app, |input, cx| input.set_value(text, window, cx));
    })
    .unwrap();
}

fn window_size(state: &str) -> (f32, f32) {
    if state.ends_with("-640x480") {
        return (640.0, 480.0);
    }
    if state.ends_with("-720") {
        return (720.0, 800.0);
    }
    if state.ends_with("-1440") {
        return (1440.0, 800.0);
    }
    if state.starts_with("epic-children") || state == "epic-no-children" {
        return (1440.0, 720.0);
    }
    let width = match state {
        "pane-narrow-back" => 700.0,
        "epics-toolbar-new-epic" | "epic-covering-assignee" => 860.0,
        "board-picker-narrow" | "palette-narrow" | "sign-out-prompt-narrow" => 640.0,
        _ => 1100.0,
    };
    let height = if state == "epic-properties-revealed" || state.starts_with("comments-") {
        1000.0
    } else {
        720.0
    };
    (width, height)
}

fn capture(state: &str, theme: (&str, ThemeMode)) -> RgbaImage {
    capture_with(Arc::new(AppAssets), state, theme)
}

fn capture_with(assets: Arc<dyn AssetSource>, state: &str, theme: (&str, ThemeMode)) -> RgbaImage {
    capture_then(assets, state, theme, |_, _| ()).0
}

fn people_world(fake: &FakeJira, people: &str) {
    scenario::apply(fake, "large-project=CASE:2300:4400").unwrap();
    scenario::apply(fake, people).unwrap();
}

fn picker_world(fake: &FakeJira) {
    for setting in [
        "large-project=CASE:2300:4400",
        "assignable-people=CASE:120:40",
        "picker-values=CASE",
    ] {
        scenario::apply(fake, setting).unwrap();
    }
}

fn world_for(fake: &FakeJira, state: &str) {
    match state {
        "issues-empty" => scenario::with_project_without_open_issues(fake),
        "issues-failed" => fake.refuse_next(Call::SearchOpen, 503),
        "issues-cut-off" | "issues-both-lists" => scenario::with_open_issues(fake, "CASE", 1_500),
        "issues-load-failed" => {
            scenario::with_open_issues(fake, "CASE", 250);
            scenario::apply(fake, "open-page-fail=CASE:2").unwrap();
        }
        "issues-no-match" => scenario::apply(fake, "empty-type=CASE:Story").unwrap(),
        "issues-refused" => scenario::apply(fake, "phantom-type=CASE:Spike").unwrap(),
        "issues-assignee-picker"
        | "issues-assignee-loading"
        | "issues-assignee-ticked"
        | "issues-assignee-no-name" => people_world(fake, "assignable-people=CASE:30:40"),
        "issues-people-refused" => {
            people_world(fake, "assignable-people=CASE:120:40");
            scenario::apply(fake, "people-page-fail=CASE:2").unwrap();
        }
        "issues-no-epics" => {
            picker_world(fake);
            fake.with_world(|world| {
                let epics: Vec<String> = world
                    .issues
                    .iter()
                    .filter(|issue| issue.issue_type == "Epic")
                    .map(|issue| issue.key.clone())
                    .collect();
                for key in epics {
                    world.forget_issue(&key);
                }
            });
        }
        "issues-epic-failed" => {
            picker_world(fake);
            scenario::apply(fake, "epics-read-fail=CASE:2").unwrap();
        }
        "issues-epic-loading"
        | "issues-epic-picker"
        | "issues-epic-narrowed"
        | "issues-epic-no-match"
        | "issues-label-all"
        | "issues-priority-picker"
        | "issues-status-picker"
        | "issues-pills-ticked-720" => picker_world(fake),
        goto if goto.starts_with("goto-") => goto_world(fake, goto),
        "properties-revealed" => bug_with_root_cause(fake),
        epics if shows_epics(epics) => epic_world(fake, epics),
        board if board.starts_with("board-") => board_world(fake, board),
        "backlog-filtered" | "backlog-filter-refused" | "backlog-section-no-match" => {
            let _ = scenario::filter_mix(fake);
            refuse_broken(fake, state);
        }
        "backlog-selected-720" => {
            let _ = scenario::backlog_cap(fake, 1_000);
        }
        "backlog-ends" => {
            let _ = scenario::backlog_mix(fake);
            scenario::apply(fake, "large-section=CASE:Sprint 14:1100").unwrap();
            scenario::apply(fake, "section-page-fail=CASE:Backlog:1").unwrap();
        }
        backlog if backlog.starts_with("backlog-") => {
            let _ = scenario::backlog_mix(fake);
        }
        kanban if kanban.starts_with("kanban-backlog-") => kanban_backlog_world(fake, kanban),
        _ => {}
    }
}

fn capture_then<T>(
    assets: Arc<dyn AssetSource>,
    state: &str,
    theme: (&str, ThemeMode),
    then: impl FnOnce(&mut HeadlessAppContext, gpui::AnyWindowHandle) -> T,
) -> (RgbaImage, T) {
    let fake = FakeJira::mockup_world();
    let keys = NAV_STATES
        .contains(&state)
        .then(|| scenario::navigation_records(&fake));
    world_for(&fake, state);
    let rig = Setup::new().jira(&fake).start();
    let text_system = text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, assets, || {
        gpui_platform::current_headless_renderer()
    });
    cx.allow_parking();
    cx.update(init);
    cx.update(|app| {
        Theme::change(theme.1, None, app);
    });
    let handle = Rc::clone(&rig.handle);
    let opener = Arc::clone(&rig.opener);
    let picker = Arc::clone(&rig.picker);
    let (width, height) = window_size(state);
    let mut shell = None;
    let window = cx
        .open_window(size(px(width), px(height)), |window, app| {
            let view = app.new(|cx| Shell::new(handle, opener, picker, window, cx));
            shell = Some(view.clone());
            app.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    let mut held = reach(&rig, state);
    let shell = shell.unwrap();
    if let Some(text) = typed_summary(state) {
        settle_window(&mut cx, window.into());
        show_summary(&mut cx, window.into(), &shell, text);
    }
    if scrolls_to_the_end(state) {
        scroll_to_end(&mut cx, window.into(), &shell, state);
    }
    if state == "issues-count-tip" {
        focus_count(&mut cx, window.into(), "issues-count-jql");
    }
    if state == "board-count-tip" {
        settle_window(&mut cx, window.into());
        focus_count(&mut cx, window.into(), "board-count-jql");
    }
    if state == "board-picker-open" {
        settle_window(&mut cx, window.into());
        open_picker_on_the_second_row(&mut cx, window.into(), &rig);
    }
    drag_for(&mut cx, window.into(), state);
    if let Some(keys) = &keys {
        settle_window(&mut cx, window.into());
        held = navigate(&rig, state, keys);
        settle_window(&mut cx, window.into());
    }
    if let Some(target) = focus_target(state, keys.as_ref()) {
        tab_to(&mut cx, window.into(), &target);
    }
    if state == "sidebar-shown-720" {
        show_sidebar(&mut cx, window.into());
    }
    if state == "board-scrolled-720" {
        settle_window(&mut cx, window.into());
        tab_to(&mut cx, window.into(), &last_card(&rig));
    }
    let top = (state == "epic-dialog-browser").then(|| {
        settle_window(&mut cx, window.into());
        let top = draw(&mut cx, window.into());
        wheel_to_the_end(&mut cx, window.into(), 4_000.);
        top
    });
    if state == "kanban-backlog-capped" {
        settle_window(&mut cx, window.into());
        wheel_to_the_end(&mut cx, window.into(), 100_000.);
    }
    if state == "epic-child-remove-hovered" {
        settle_window(&mut cx, window.into());
        move_pointer(&mut cx, window.into(), hovered_line_centre());
    }
    let delete_hold = matches!(state, "settings-deleting" | "sign-out-prompt-deleting").then(|| {
        settle_window(&mut cx, window.into());
        let hold = rig.folder.hold_delete();
        if state == "sign-out-prompt-deleting" {
            rig.handle.send(Intent::DeleteCopyAndSignOut);
            rig.quiet_until(|snapshot| {
                matches!(
                    snapshot.screen,
                    Screen::Main(ref main) if main.sign_out_prompt.as_ref().is_some_and(|prompt| prompt.deleting)
                )
            });
        } else {
            rig.handle.send(Intent::PressKeepCopy);
            rig.quiet_until(|snapshot| {
                matches!(
                    snapshot.screen,
                    Screen::Main(ref main) if main.settings.as_ref().is_some_and(|pane| pane.deleting)
                )
            });
        }
        hold
    });
    if matches!(state, "settings-closed" | "settings-delete-failed-closed") {
        settle_window(&mut cx, window.into());
        rig.handle.send(Intent::CloseSettings);
        rig.quiet();
    }
    let image = draw(&mut cx, window.into());
    if let Some(top) = top {
        assert!(
            image == top,
            "{state} hides part of the dialog below the fold"
        );
    }
    let after = then(&mut cx, window.into());
    drop(delete_hold);
    drop(held);
    (image, after)
}

fn show_sidebar(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle) {
    let toggle = j4m_app::a11y::query::find(window.window_id(), "sidebar-menu")
        .and_then(|node| node.handler)
        .unwrap();
    cx.update_window(window, |_, window, app| toggle(window, app))
        .unwrap();
    settle_window(cx, window);
    settle_window(cx, window);
    assert!(j4m_app::a11y::query::find(window.window_id(), "project-CASE").is_some());
}

fn below_the_toolbar(image: &RgbaImage) -> RgbaImage {
    let (width, height) = image.dimensions();
    let (left, top) = (width * 252 / 1100, height * 134 / 720);
    image::imageops::crop_imm(image, left, top, width - left, height - top).to_image()
}

#[test]
fn each_epic_loading_screen_draws_its_mark() {
    for state in [
        "epics-progress-loading",
        "epics-done-loading",
        "epic-children-loading",
    ] {
        for theme in THEMES {
            let drawn = below_the_toolbar(&capture(state, theme));
            let bare = below_the_toolbar(&capture_with(Arc::new(()), state, theme));
            assert!(
                drawn != bare,
                "{state} draws no loading mark in the {} theme",
                theme.0
            );
        }
    }
}

struct Picker {
    list: ListView,
    prefix: &'static str,
    actions: &'static ListActions,
    search: Entity<InputState>,
    scroll: ScrollHandle,
    handle: Rc<CoreHandle>,
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        option_list::panel(
            &self.list,
            self.prefix,
            self.actions,
            &self.search,
            &self.scroll,
            &self.handle,
            cx,
        )
    }
}

fn capture_picker(
    rig: &support::Rig,
    list: &ListView,
    (prefix, actions): (&'static str, &'static ListActions),
    assets: Arc<dyn AssetSource>,
    theme: ThemeMode,
) -> RgbaImage {
    let text_system = text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, assets, || {
        gpui_platform::current_headless_renderer()
    });
    cx.allow_parking();
    cx.update(init);
    cx.update(|app| {
        Theme::change(theme, None, app);
    });
    let list = list.clone();
    let handle = Rc::clone(&rig.handle);
    let window = cx
        .open_window(size(px(480.), px(200.)), |window, app| {
            let view = app.new(|cx| Picker {
                list,
                prefix,
                actions,
                search: cx.new(|cx| InputState::new(window, cx)),
                scroll: ScrollHandle::new(),
                handle,
            });
            app.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    draw(&mut cx, window.into())
}

fn shown_main(rig: &support::Rig) -> MainView {
    match rig.handle.latest().screen {
        Screen::Main(main) => *main,
        other => panic!("expected the main screen, got {other:?}"),
    }
}

#[test]
fn the_other_pickers_draw_their_loading_row_as_a_plain_status_line() {
    let fake = FakeJira::mockup_world();
    let rig = Setup::new().jira(&fake).start();
    reach(&rig, "list-focused");
    let held = move_sprint(&rig, "sprint-loading");
    let pane = shown_main(&rig).pane.unwrap();
    let PaneBody::Shown { properties, .. } = pane.body else {
        panic!("expected a shown pane");
    };
    let property = *properties.list.unwrap();
    drop(held);
    rig.handle.send(Intent::ClosePane);
    rig.handle.send(Intent::OpenCreate);
    rig.quiet();
    let held = rig.hold(Call::Labels);
    rig.handle.send(Intent::OpenCreateList {
        id: "labels".to_owned(),
    });
    rig.quiet();
    let create = shown_main(&rig).create.unwrap().list.unwrap();
    drop(held);

    for (list, picker) in [
        (property, (LIST_PREFIX, &PROPERTY_ACTIONS)),
        (create, (CREATE_PREFIX, &CREATE_ACTIONS)),
    ] {
        assert!(list.loading, "{}", picker.0);
        let list = ListView {
            rows: Vec::new(),
            ..list
        };
        let plain = ListView {
            loading: false,
            nothing: Some(copy::LOADING.to_owned()),
            ..list.clone()
        };
        for (name, theme) in THEMES {
            let drawn = capture_picker(&rig, &list, picker, Arc::new(AppAssets), theme);
            let line = capture_picker(&rig, &plain, picker, Arc::new(AppAssets), theme);

            assert!(
                drawn == line,
                "{} changed its loading row in the {name} theme",
                picker.0
            );
        }
    }
}

struct Candidates {
    view: j4m_core::snapshot::CandidatesView,
    controls: AttachControls,
    handle: Rc<CoreHandle>,
}

impl Render for Candidates {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        j4m_app::views::attach_picker::render(&self.view, &self.controls, &self.handle, cx)
    }
}

fn capture_candidates(
    rig: &support::Rig,
    view: &j4m_core::snapshot::CandidatesView,
    assets: Arc<dyn AssetSource>,
    theme: ThemeMode,
) -> RgbaImage {
    let mut cx = HeadlessAppContext::with_platform(text_system(), assets, || {
        gpui_platform::current_headless_renderer()
    });
    cx.allow_parking();
    cx.update(init);
    cx.update(|app| {
        Theme::change(theme, None, app);
    });
    let view = view.clone();
    let handle = Rc::clone(&rig.handle);
    let window = cx
        .open_window(size(px(480.), px(200.)), |window, app| {
            let search = app.new(|cx| InputState::new(window, cx));
            let shown = app.new(|cx| Candidates {
                view,
                controls: AttachControls::new(&handle, search, cx),
                handle,
            });
            app.new(|cx| Root::new(shown, window, cx))
        })
        .unwrap();
    draw(&mut cx, window.into())
}

#[test]
fn the_attach_picker_draws_a_spinner_in_its_loading_row() {
    let fake = FakeJira::mockup_world();
    epic_world(&fake, "attach-picker-loading");
    let rig = Setup::new().jira(&fake).start();
    let held = reach(&rig, "attach-picker-loading");
    let parts = shown_main(&rig).pane.unwrap().epic_parts.unwrap();
    let view = *parts.picker.unwrap();
    drop(held);
    assert_eq!(view.count, copy::LOADING);

    for (name, theme) in THEMES {
        let drawn = capture_candidates(&rig, &view, Arc::new(AppAssets), theme);
        let bare = capture_candidates(&rig, &view, Arc::new(()), theme);

        assert!(drawn != bare, "no spinner in the {name} theme");
    }
}

#[test]
fn the_cut_off_picker_keeps_its_count_beside_the_title_and_its_end_under_the_list() {
    let dispatcher = TestDispatcher::new(0);
    let mut cx = TestAppContext::build_with_text_system(dispatcher, None, text_system());
    let state = "attach-picker-cut-off";
    let fake = FakeJira::mockup_world();
    epic_world(&fake, state);
    let rig = Setup::new().jira(&fake).start();
    let mut ui = rig.open(&mut cx);
    let (width, height) = window_size(state);
    ui.resize(width, height);
    let held = reach(&ui.rig, state);
    ui.settle();
    ui.settle();

    let title = ui.bounds("epic-add-existing-title");
    let count = ui.bounds("epic-add-existing-count");
    let list = ui.bounds("epic-add-existing-options");
    let end = ui.bounds("epic-add-existing-end");
    let picker = ui.bounds("epic-add-existing-picker");
    assert!(count.left() >= title.right(), "{count:?} {title:?}");
    assert!(count.top() < title.bottom(), "{count:?} {title:?}");
    assert!(end.top() >= list.bottom(), "{end:?} {list:?}");
    assert!(list.size.height <= px(234.), "{list:?}");
    assert!(picker.bottom() <= px(height), "{picker:?}");
    let from = ui
        .nodes()
        .into_iter()
        .find(|node| node.id.ends_with("-from"))
        .map(|node| ui.bounds(&node.id));
    if let Some(from) = from {
        assert!(from.size.width <= px(129.), "{from:?}");
    }
    drop(held);
    cx.quit();
}

#[test]
fn screens_are_written_in_both_themes() {
    let dir = out_dir();
    let jobs: Vec<(&str, (&str, ThemeMode))> = STATES
        .into_iter()
        .flat_map(|state| THEMES.into_iter().map(move |theme| (state, theme)))
        .collect();
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, 4);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let backgrounds = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let dir = &dir;
                let jobs = &jobs;
                let next = &next;
                scope.spawn(move || {
                    let mut seen = Vec::new();
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&(state, theme)) = jobs.get(index) else {
                            break;
                        };
                        let image = capture(state, theme);
                        assert!(image.width() > 0 && image.height() > 0);
                        image
                            .save(dir.join(format!("{state}-{}.png", theme.0)))
                            .unwrap();
                        if state == "list-focused" {
                            assert_ring_runs_along_the_list_edges(&image, theme.1);
                        }
                        seen.push((
                            theme.0,
                            state,
                            *image.get_pixel(image.width() - 2, image.height() - 2),
                        ));
                    }
                    seen
                })
            })
            .collect();
        let mut all = Vec::with_capacity(jobs.len());
        for handle in handles {
            all.extend(handle.join().unwrap());
        }
        all
    });
    for (theme, state, pixel) in &backgrounds {
        let other = backgrounds
            .iter()
            .find(|(t, s, _)| s == state && t != theme)
            .unwrap();
        assert_ne!(pixel, &other.2, "{state} looks the same in both themes");
    }
}

#[test]
fn the_narrow_renders_keep_every_control_inside_the_window() {
    let narrow = STATES
        .into_iter()
        .filter(|state| state.ends_with("-720") || state.ends_with("-640x480"));
    for state in narrow {
        let dispatcher = TestDispatcher::new(0);
        let mut cx = TestAppContext::build_with_text_system(dispatcher, None, text_system());
        let fake = FakeJira::mockup_world();
        world_for(&fake, state);
        let rig = Setup::new().jira(&fake).start();
        let mut ui = rig.open(&mut cx);
        let (width, height) = window_size(state);
        ui.resize(width, height);
        let held = reach(&ui.rig, state);
        ui.settle();
        ui.settle();
        if state == "sidebar-shown-720" {
            ui.click("sidebar-menu");
        }
        if state == "board-scrolled-720" {
            let card = last_card(&ui.rig);
            ui.tab_to(&card);
        }
        ui.assert_fits(state, width);
        if state.contains("backlog") {
            ui.assert_backlog_lines(state);
        }
        drop(held);
        cx.quit();
    }
}

#[test]
fn each_epic_dialog_state_draws_its_own_screen() {
    for theme in THEMES {
        let drawn: Vec<(&str, RgbaImage)> = STATES
            .into_iter()
            .filter(|state| state.starts_with("epic-dialog"))
            .map(|state| (state, capture(state, theme)))
            .collect();
        for (at, (state, image)) in drawn.iter().enumerate() {
            for (other, earlier) in &drawn[..at] {
                assert!(
                    image != earlier,
                    "{state} and {other} look the same in the {} theme",
                    theme.0
                );
            }
        }
    }
}

fn ring_pixel(mode: ThemeMode) -> [f32; 3] {
    theme_pixel(mode, ring_color)
}

fn theme_pixel(mode: ThemeMode, color: impl FnOnce(&gpui::App) -> gpui::Hsla) -> [f32; 3] {
    let text_system = text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(init);
    let rgb = cx.update(|app| {
        Theme::change(mode, None, app);
        color(app).to_rgb()
    });
    [rgb.r, rgb.g, rgb.b].map(|channel| (channel * 255.0).round())
}

fn pixels_of(image: &RgbaImage, area: Bounds<Pixels>, window: f32, color: [f32; 3]) -> usize {
    let scale = f32::from(u16::try_from(image.width()).unwrap()) / window;
    let logical = |device: u32| px(f32::from(u16::try_from(device).unwrap()) / scale);
    image
        .enumerate_pixels()
        .filter(|(x, y, _)| area.contains(&gpui::point(logical(*x), logical(*y))))
        .filter(|(_, _, pixel)| (0..3).all(|at| (f32::from(pixel[at]) - color[at]).abs() <= 6.0))
        .count()
}

fn pixels_at(image: &RgbaImage, points: [Point<Pixels>; 3], window: (f32, f32)) -> [Rgba<u8>; 3] {
    points.map(|at| {
        let across = f32::from(at.x) / window.0;
        let down = f32::from(at.y) / window.1;
        image::imageops::sample_nearest(image, across, down).unwrap()
    })
}

fn assert_ring_runs_along_the_list_edges(image: &RgbaImage, mode: ThemeMode) {
    let ring = ring_pixel(mode);
    let near = |x: u32, y: u32| {
        let pixel = image.get_pixel(x, y);
        (0..3).all(|at| (f32::from(pixel[at]) - ring[at]).abs() <= 3.0)
    };
    let (width, height) = image.dimensions();
    let bottom = (height - 40..height).any(|y| near(width * 6 / 10, y));
    let right = (width - 40..width).any(|x| near(x, height / 2));
    assert!(bottom, "no ring pixel along the bottom edge of the list");
    assert!(right, "no ring pixel along the right edge of the list");
}

fn luminance(color: gpui::Hsla) -> f32 {
    let rgb = color.to_rgb();
    let linear = |channel: f32| {
        if channel <= 0.03928 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb.r) + 0.7152 * linear(rgb.g) + 0.0722 * linear(rgb.b)
}

fn contrast(a: gpui::Hsla, b: gpui::Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn focus_ring_meets_the_non_text_contrast_floor_in_both_themes() {
    let text_system = text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(init);
    for (name, mode) in THEMES {
        let pairs = cx.update(|app| {
            Theme::change(mode, None, app);
            let theme = app.theme();
            vec![
                ("ring on background", ring_color(app), theme.background),
                (
                    "ring on the selected row",
                    ring_color(app),
                    selected_tint(app),
                ),
            ]
        });
        for (label, color, ground) in pairs {
            let ratio = contrast(color, ground);
            assert!(
                ratio >= 3.0,
                "{label} in the {name} theme has contrast {ratio}"
            );
        }
    }
}

#[test]
fn the_settings_switch_meets_the_non_text_contrast_floor_in_both_themes() {
    let text_system = text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(init);
    for (name, mode) in THEMES {
        for on in [false, true] {
            let (track, thumb, ground) = cx.update(|app| {
                Theme::change(mode, None, app);
                let (track, thumb) = switch_colors(on, app);
                (track, thumb, app.theme().background)
            });
            for (label, color, under) in [("track", track, ground), ("thumb", thumb, track)] {
                let ratio = contrast(color, under);
                assert!(
                    ratio >= 3.0,
                    "the switch {label} with on {on} in the {name} theme has contrast {ratio}"
                );
            }
        }
    }
}

fn list_state_pairs(app: &gpui::App) -> Vec<TextPair> {
    let theme = app.theme();
    vec![
        (
            "foreground on background",
            theme.foreground,
            theme.background,
        ),
        (
            "muted foreground on background",
            theme.muted_foreground,
            theme.background,
        ),
        ("foreground on chip", theme.foreground, theme.muted),
        (
            "count tooltip text on its popover",
            theme.popover_foreground,
            theme.popover,
        ),
        (
            "selected chip text on its fill",
            theme.button_foreground,
            theme.button_active,
        ),
        (
            "filtered-empty heading on the list",
            theme.foreground,
            theme.background,
        ),
        (
            "filtered-empty hint on the list",
            theme.muted_foreground,
            theme.background,
        ),
        (
            "slash hint beside the box",
            quiet_text(false, app),
            theme.background,
        ),
        (
            "quiet text on an unselected row",
            quiet_text(false, app),
            theme.background,
        ),
        (
            "background on the done icon",
            theme.background,
            theme.muted_foreground,
        ),
        (
            "detail line under a highlighted picker row",
            quiet_text(true, app),
            theme.accent,
        ),
        (
            "read error on the open picker",
            danger_text(app),
            theme.popover,
        ),
        (
            "re-read line under a property row",
            theme.muted_foreground,
            theme.background,
        ),
        (
            "confirmation toast on the window",
            success_text(app),
            theme.background,
        ),
        (
            "failure toast on the window",
            danger_text(app),
            theme.background,
        ),
        (
            "foreground on the selected row",
            theme.foreground,
            selected_tint(app),
        ),
        (
            "quiet text on the selected row",
            quiet_text(true, app),
            selected_tint(app),
        ),
    ]
}

#[test]
fn list_state_text_meets_wcag_aa_in_both_themes() {
    assert_contrast_floors(|app| at_least(4.5, list_state_pairs(app)).collect());
}

#[test]
fn the_palette_text_shortcuts_and_highlight_meet_the_contrast_floors_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let text = vec![
            ("command name", theme.popover_foreground, theme.popover),
            (
                "command name on the highlight",
                theme.foreground,
                theme.accent,
            ),
            ("shortcut on a row", quiet_text(false, app), theme.popover),
            (
                "shortcut on the highlight",
                quiet_text(true, app),
                theme.accent,
            ),
            ("group header", theme.muted_foreground, theme.popover),
            ("hint line", theme.muted_foreground, theme.popover),
            ("footer line", theme.popover_foreground, theme.popover),
        ];
        let marks = vec![
            (
                "highlight border on the card",
                highlight_ring(app),
                theme.popover,
            ),
            (
                "highlight border on the highlight",
                highlight_ring(app),
                theme.accent,
            ),
        ];
        at_least(4.5, text).chain(at_least(3.0, marks)).collect()
    });
}

#[test]
fn board_picker_text_marks_and_rings_meet_the_contrast_floors_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let text = vec![
            (
                "closed picker label",
                quiet_text(true, app),
                theme.background,
            ),
            ("hovered picker label", quiet_text(true, app), theme.accent),
            (
                "board row and its current mark",
                theme.popover_foreground,
                theme.popover,
            ),
            (
                "board row and its current mark on the highlight",
                theme.foreground,
                theme.accent,
            ),
        ];
        let marks = vec![
            ("ring on the open list", ring_color(app), theme.popover),
            ("ring on the header", ring_color(app), theme.background),
            (
                "highlight border on the list",
                highlight_ring(app),
                theme.popover,
            ),
            (
                "highlight border on the highlight",
                highlight_ring(app),
                theme.accent,
            ),
        ];
        at_least(4.5, text).chain(at_least(3.0, marks)).collect()
    });
}

#[test]
fn board_text_meets_wcag_aa_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let pairs = vec![
            (
                "board column name and card summary",
                theme.foreground,
                theme.background,
            ),
            (
                "board column count and card type, key and priority",
                theme.muted_foreground,
                theme.background,
            ),
            (
                "board card chip and assignee initial",
                theme.foreground,
                theme.muted,
            ),
            (
                "board line with its sprint, empty and sprint empty lines and cap line",
                theme.muted_foreground,
                theme.background,
            ),
            (
                "board no sprint, no board and failure messages",
                theme.foreground,
                theme.background,
            ),
            (
                "board failure status line",
                theme.muted_foreground,
                theme.background,
            ),
            (
                "board filter bar chips, pills and search text",
                theme.foreground,
                theme.background,
            ),
            (
                "board selected chip and applied pill text",
                theme.button_foreground,
                theme.button_active,
            ),
            (
                "board n of m column counts, issue count and no-match line",
                theme.muted_foreground,
                theme.background,
            ),
            (
                "board count tooltip text on its popover",
                theme.popover_foreground,
                theme.popover,
            ),
        ];
        at_least(4.5, pairs).collect()
    });
}

#[test]
fn backlog_text_meets_the_contrast_floors_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let pairs = vec![
            (
                "backlog sprint name, category counts and marks, and tab labels",
                theme.foreground,
                theme.background,
            ),
            (
                "backlog sprint dates, goal, subtitle and issue count",
                theme.muted_foreground,
                theme.background,
            ),
            (
                "backlog sprint state and row labels",
                theme.foreground,
                theme.muted,
            ),
            (
                "backlog done mark",
                theme.background,
                theme.muted_foreground,
            ),
            (
                "backlog empty lines, cap lines, kanban line and Jira note",
                theme.muted_foreground,
                theme.background,
            ),
            (
                "backlog failure message",
                theme.foreground,
                theme.background,
            ),
            (
                "backlog failure status line",
                theme.muted_foreground,
                theme.background,
            ),
            (
                "backlog filter bar chips, pills and search text",
                theme.foreground,
                theme.background,
            ),
            (
                "backlog selected chip and applied pill text",
                theme.button_foreground,
                theme.button_active,
            ),
            (
                "backlog n of m section counts and section and list no-match lines",
                theme.muted_foreground,
                theme.background,
            ),
            (
                "backlog count tooltip text on its popover",
                theme.popover_foreground,
                theme.popover,
            ),
        ];
        at_least(4.5, pairs).collect()
    });
}

#[test]
fn the_card_move_draws_its_mark_line_and_toasts_in_the_theme_colours() {
    type Colour = fn(&gpui::App) -> gpui::Hsla;
    let muted: Colour = |app| app.theme().muted_foreground;
    let accent: Colour = |_| accent_color();
    let danger: Colour = danger_text;
    for (state, id, color) in [
        ("board-card-saving", "card-CASE1-1-saving", muted),
        ("board-card-saving", "card-CASE1-1", accent),
        ("board-drop-line", "board-column-2-drop", muted),
        ("board-move-toast", "message", danger),
        ("board-move-screen-toast", "message", danger),
    ] {
        let [area] = places(state, |fake| board_world(fake, state), [id]);
        for theme in THEMES {
            let image = capture(state, theme);
            let wanted = theme_pixel(theme.1, color);
            let drawn = pixels_of(&image, area, window_size(state).0, wanted);
            assert!(
                drawn >= 20,
                "{id} of {state} has {drawn} pixels of its colour in the {} theme",
                theme.0
            );
        }
    }
}

#[test]
fn the_drop_target_tint_follows_the_pointer_and_clears_when_the_drag_ends() {
    let state = "board-drag-over";
    let bodies = [0, 1, DONE_COLUMN].map(column_body);
    let ids = [&card(MOVED_CARD), &bodies[0], &bodies[1], &bodies[2]];
    let [lifted, to_do, in_progress, done] = places(
        state,
        |fake| board_world(fake, state),
        ids.map(String::as_str),
    );
    let window_size = window_size(state);
    let foot = [to_do, in_progress, done]
        .map(|body| gpui::point(body.center().x, px(window_size.1 - 30.)));
    for theme in THEMES {
        let (over_done, [over_own, escaped, dropped]) =
            capture_then(Arc::new(AppAssets), state, theme, |cx, window| {
                let held = Some(gpui::MouseButton::Left);
                dispatch(cx, window, pressed_move(to_do.center(), held));
                let over_own = pixels_at(&draw(cx, window), foot, window_size);
                cx.update_window(window, |_, window, app| {
                    window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), app);
                })
                .unwrap();
                let escaped = pixels_at(&draw(cx, window), foot, window_size);
                dispatch(cx, window, release(to_do.center()));
                let past = lifted.center() + gpui::point(px(12.), px(12.));
                for event in [
                    press(lifted.center()),
                    pressed_move(past, held),
                    pressed_move(done.center(), held),
                    release(done.center()),
                ] {
                    settle_window(cx, window);
                    dispatch(cx, window, event);
                }
                let dropped = pixels_at(&draw(cx, window), foot, window_size);
                [over_own, escaped, dropped]
            });
        let over_done = pixels_at(&over_done, foot, window_size);
        let ground = escaped[0];
        let name = theme.0;
        assert_eq!([over_done[0], over_done[1]], [ground; 2], "{name}");
        assert_ne!(over_done[2], ground, "no tint on Done in the {name} theme");
        assert_eq!([over_own[1], over_own[2]], [ground; 2], "{name}");
        assert_ne!(
            over_own[0], ground,
            "no tint on the own column in the {name} theme"
        );
        assert_eq!(escaped, [ground; 3], "{name}");
        assert_eq!(dropped, [ground; 3], "{name}");
    }
}

#[test]
fn the_card_move_marks_lines_and_toasts_meet_the_text_floor_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let text = vec![
            (
                "saving mark on a card",
                theme.muted_foreground,
                theme.background,
            ),
            ("drop line", theme.muted_foreground, theme.background),
            ("move toast", danger_text(app), theme.background),
            ("card on the board", theme.foreground, theme.background),
        ];
        at_least(4.5, text).collect()
    });
}

#[test]
fn the_backlog_move_draws_its_marks_and_toasts_in_the_theme_colours() {
    type Colour = fn(&gpui::App) -> gpui::Hsla;
    let muted: Colour = |app| app.theme().muted_foreground;
    let mark: Colour = mark_color;
    let success: Colour = success_text;
    let danger: Colour = danger_text;
    let plain: Colour = |app| app.theme().foreground;
    let saving = format!("{}-saving", row_of(MOVED_ROW));
    for (state, id, color) in [
        ("backlog-row-saving", saving.as_str(), muted),
        ("backlog-drag-over", "backlog-sprint-15", mark),
        ("backlog-moved-toast", "message", success),
        ("backlog-move-failed-toast", "message", danger),
        ("backlog-many-moved-toast", "message", success),
        ("backlog-many-failed-toast", "message", danger),
        ("backlog-selected", "backlog-selection-count", plain),
        ("backlog-selected", "backlog-row-CASE-4-select", plain),
        ("backlog-selected", "backlog-row-CASE-3-select", plain),
        ("backlog-selected", "backlog-row-CASE-4", mark),
    ] {
        let [area] = places(
            state,
            |fake| {
                let _ = scenario::backlog_mix(fake);
            },
            [id],
        );
        let margin = gpui::point(px(24.), px(0.));
        let area = Bounds::from_corners(area.origin - margin, area.bottom_right());
        for theme in THEMES {
            let image = capture(state, theme);
            let wanted = theme_pixel(theme.1, color);
            let drawn = pixels_of(&image, area, window_size(state).0, wanted);
            assert!(
                drawn >= 20,
                "{id} of {state} has {drawn} pixels of its colour in the {} theme",
                theme.0
            );
        }
    }
}

#[test]
fn the_backlog_selection_meets_the_text_floor_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let text = vec![
            (
                "selection count and checkboxes",
                theme.foreground,
                theme.background,
            ),
            (
                "checkbox and key on a selected row",
                theme.foreground,
                selected_tint(app),
            ),
            (
                "quiet text on a selected row",
                quiet_text(true, app),
                selected_tint(app),
            ),
            (
                "selection bar Move to and Clear",
                theme.button_foreground,
                theme.button,
            ),
            ("drag count", theme.muted_foreground, theme.background),
            ("checkbox under the pointer", theme.foreground, theme.accent),
            (
                "selection bar button under the pointer",
                theme.button_foreground,
                theme.background.blend(theme.button_hover),
            ),
            (
                "selection bar button while pressed",
                theme.button_foreground,
                theme.background.blend(theme.button_active),
            ),
            (
                "selected-row mark on its row",
                mark_color(app),
                selected_tint(app),
            ),
            (
                "selected-row mark beside its row",
                mark_color(app),
                theme.background,
            ),
            (
                "toast of several moved",
                success_text(app),
                theme.background,
            ),
            (
                "toast of several not moved",
                danger_text(app),
                theme.background,
            ),
        ];
        at_least(4.5, text).collect()
    });
}

#[test]
fn the_backlog_move_menu_marks_and_toasts_meet_the_text_floor_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let text = vec![
            ("move menu name", theme.popover_foreground, theme.popover),
            (
                "highlighted move menu name",
                theme.popover_foreground,
                theme.accent,
            ),
            ("move menu title", theme.muted_foreground, theme.popover),
            ("move menu detail", quiet_text(false, app), theme.popover),
            (
                "highlighted move menu detail",
                quiet_text(true, app),
                theme.accent,
            ),
            (
                "saving mark on a row",
                theme.muted_foreground,
                theme.background,
            ),
            ("move toast", success_text(app), theme.background),
            ("move failure toast", danger_text(app), theme.background),
        ];
        let marks = vec![
            ("drop target border", mark_color(app), theme.background),
            (
                "drop target border on a selected row",
                mark_color(app),
                selected_tint(app),
            ),
        ];
        at_least(4.5, text).chain(at_least(4.5, marks)).collect()
    });
}

fn value_pill_text(app: &gpui::App) -> Vec<TextPair> {
    let theme = app.theme();
    vec![
        (
            "applied pill text on its fill",
            theme.button_foreground,
            theme.button_active,
        ),
        (
            "pill text on the filter bar",
            theme.foreground,
            theme.background,
        ),
        (
            "value text on the open list",
            theme.popover_foreground,
            theme.popover,
        ),
        (
            "ticked value text on the selected tint",
            theme.popover_foreground,
            selected_tint(app),
        ),
        (
            "footer text on the open list",
            quiet_text(false, app),
            theme.popover,
        ),
        (
            "search text on the filter bar",
            theme.foreground,
            theme.background,
        ),
        (
            "count text on the open list",
            theme.popover_foreground,
            theme.popover,
        ),
        (
            "zero count text on the open list",
            quiet_text(false, app),
            theme.popover,
        ),
        (
            "zero count text on the highlight",
            quiet_text(true, app),
            theme.accent,
        ),
        (
            "zero value text on the open list",
            quiet_text(true, app),
            theme.popover,
        ),
        (
            "zero value text on the highlight",
            quiet_text(true, app),
            theme.accent,
        ),
        (
            "zero value text on the selected tint",
            quiet_text(true, app),
            selected_tint(app),
        ),
        (
            "highlighted value text on the highlight",
            theme.popover_foreground,
            theme.accent,
        ),
        (
            "group heading text on the open list",
            quiet_text(false, app),
            theme.popover,
        ),
        (
            "key hint text on the open list",
            quiet_text(false, app),
            theme.popover,
        ),
        (
            "row label chip text on the row",
            theme.foreground,
            theme.background,
        ),
        (
            "row label chip text on the selected row",
            theme.foreground,
            selected_tint(app),
        ),
    ]
}

#[test]
fn value_pill_text_and_focus_ring_meet_the_contrast_floors_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let ring = vec![
            ("ring on the open list", ring_color(app), theme.popover),
            ("ring on the filter bar", ring_color(app), theme.background),
            ("ring on the highlight", highlight_ring(app), theme.accent),
            (
                "ring on a ticked value",
                ring_color(app),
                selected_tint(app),
            ),
        ];
        at_least(4.5, value_pill_text(app))
            .chain(at_least(3.0, ring))
            .collect()
    });
}

type TextPair = (&'static str, gpui::Hsla, gpui::Hsla);

fn at_least(
    floor: f32,
    pairs: Vec<TextPair>,
) -> impl Iterator<Item = (&'static str, gpui::Hsla, gpui::Hsla, f32)> {
    pairs
        .into_iter()
        .map(move |(label, color, ground)| (label, color, ground, floor))
}

fn assert_contrast_floors(
    pairs_of: impl Fn(&gpui::App) -> Vec<(&'static str, gpui::Hsla, gpui::Hsla, f32)>,
) {
    let text_system = text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(init);
    for (name, mode) in THEMES {
        let pairs = cx.update(|app| {
            Theme::change(mode, None, app);
            pairs_of(app)
        });
        for (label, color, ground, floor) in pairs {
            let ratio = contrast(color, ground);
            assert!(
                ratio >= floor,
                "{label} in the {name} theme has contrast {ratio}"
            );
        }
    }
}

#[test]
fn epic_progress_and_error_colours_meet_wcag_aa_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let ground = theme.background;
        let track = track_color(false, app);
        let selected_track = track_color(true, app);
        vec![
            ("done segment on the track", done_color(), track, 3.0),
            (
                "in-progress segment on the track",
                in_progress_color(app),
                track,
                3.0,
            ),
            (
                "done segment on the selected row's track",
                done_color(),
                selected_track,
                3.0,
            ),
            (
                "in-progress segment on the selected row's track",
                in_progress_color(app),
                selected_track,
                3.0,
            ),
            (
                "bar track on the selected row",
                selected_track,
                selected_tint(app),
                1.15,
            ),
            (
                "progress text on the list",
                quiet_text(false, app),
                ground,
                4.5,
            ),
            (
                "progress text on the selected row",
                quiet_text(true, app),
                selected_tint(app),
                4.5,
            ),
            (
                "progress text in the pane",
                theme.muted_foreground,
                ground,
                4.5,
            ),
            ("pane and children errors", danger_text(app), ground, 4.5),
        ]
    });
}

#[test]
fn property_edit_colours_meet_wcag_aa_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let ground = theme.background;
        let panel = theme.popover;
        vec![
            ("value text", theme.foreground, ground, 4.5),
            (
                "value text under the pointer",
                theme.foreground,
                theme.accent,
                4.5,
            ),
            (
                "empty value and re-read note",
                theme.muted_foreground,
                ground,
                4.5,
            ),
            (
                "chip text and avatar initial",
                theme.foreground,
                theme.muted,
                4.5,
            ),
            ("invalid message", danger_text(app), ground, 4.5),
            ("input boundary", ring_color(app), ground, 3.0),
            ("status picker focus boundary", ring_color(app), ground, 3.0),
            ("list row text", theme.popover_foreground, panel, 4.5),
            ("list hint", theme.muted_foreground, panel, 4.5),
            ("highlighted row text", theme.foreground, theme.accent, 4.5),
            ("highlighted row boundary", highlight_ring(app), panel, 3.0),
        ]
    });
}

#[test]
fn epic_navigation_text_and_focus_rings_meet_the_contrast_floors_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let ground = theme.background;
        vec![
            ("epic chip text", theme.foreground, theme.muted, 4.5),
            ("ring around a chip in a row", ring_color(app), ground, 3.0),
            (
                "ring around a chip in the selected row",
                ring_color(app),
                selected_tint(app),
                3.0,
            ),
            ("ring around a child row", ring_color(app), ground, 3.0),
            ("ring around the pane header", ring_color(app), ground, 3.0),
            ("ring around the header chip", ring_color(app), ground, 3.0),
            (
                "ring around Try again, Back and Close",
                theme.ring,
                ground,
                3.0,
            ),
            ("navigation error", danger_text(app), ground, 4.5),
        ]
    });
}

#[test]
fn epic_edit_colours_meet_wcag_aa_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let ground = theme.background;
        let panel = theme.popover;
        vec![
            ("saving mark on a row", quiet_text(false, app), ground, 4.5),
            (
                "saving mark on the selected row",
                quiet_text(true, app),
                selected_tint(app),
                4.5,
            ),
            ("saving mark in the pane", theme.foreground, ground, 4.5),
            ("locked value and its lock", theme.foreground, ground, 4.5),
            (
                "key hints, keycaps and the updated line",
                theme.muted_foreground,
                ground,
                4.5,
            ),
            (
                "refusal toast and screen stop",
                danger_text(app),
                ground,
                4.5,
            ),
            ("status option text", theme.foreground, ground, 4.5),
            ("status option boundary", ring_color(app), ground, 3.0),
            ("picker row text", theme.popover_foreground, panel, 4.5),
            ("picker detail text", theme.muted_foreground, panel, 4.5),
            (
                "highlighted picker row",
                theme.foreground,
                theme.accent,
                4.5,
            ),
            ("picker highlight boundary", highlight_ring(app), panel, 3.0),
        ]
    });
}

#[test]
fn title_edit_colours_meet_wcag_aa_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let ground = theme.background;
        vec![
            ("title and field text", theme.foreground, ground, 4.5),
            (
                "title text under the pointer",
                theme.foreground,
                theme.accent,
                4.5,
            ),
            ("saving mark", theme.foreground, ground, 4.5),
            ("re-read note", theme.muted_foreground, ground, 4.5),
            ("required message and toast", danger_text(app), ground, 4.5),
            ("field boundary", ring_color(app), ground, 3.0),
        ]
    });
}

#[test]
fn content_editor_colours_meet_wcag_aa_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        let ground = theme.background;
        let chosen = ground.blend(theme.secondary_active);
        vec![
            ("editor field text", theme.foreground, ground, 4.5),
            ("tab text", theme.secondary_foreground, ground, 4.5),
            ("selected tab text", theme.secondary_foreground, chosen, 4.5),
            (
                "saving mark, hints and re-read line",
                theme.muted_foreground,
                ground,
                4.5,
            ),
            ("editor message and toast", danger_text(app), ground, 4.5),
            ("selected tab underline", ring_color(app), ground, 3.0),
            ("editor box boundary", ring_color(app), ground, 3.0),
        ]
    });
}

#[test]
fn description_colours_meet_wcag_aa_in_both_themes() {
    let text_system = text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(init);
    for (name, mode) in THEMES {
        let pairs = cx.update(|app| {
            Theme::change(mode, None, app);
            let ground = app.theme().background;
            let colours = palette(app);
            vec![
                ("body text", colours.body, ground, 4.5),
                ("link text", colours.link, ground, 4.5),
                ("link text in code", colours.link, colours.code_ground, 4.5),
                (
                    "placeholder, note and language text",
                    colours.muted,
                    ground,
                    4.5,
                ),
                ("code text", colours.code_text, colours.code_ground, 4.5),
                ("chip text", colours.chip_text, colours.chip_ground, 4.5),
                ("dashed border", colours.dashed, ground, 3.0),
                ("chip edge", colours.dashed, colours.chip_ground, 3.0),
            ]
        });
        for (label, color, ground, floor) in pairs {
            let ratio = contrast(color, ground);
            assert!(
                ratio >= floor,
                "{label} in the {name} theme has contrast {ratio}"
            );
        }
    }
}

#[test]
fn settings_deletion_screens_and_banner_contrast_pass_in_both_themes() {
    assert_contrast_floors(|app| {
        let theme = app.theme();
        vec![
            (
                "copy delete banner text",
                theme.foreground,
                theme.secondary,
                4.5,
            ),
            (
                "copy delete banner accent",
                danger_text(app),
                theme.secondary,
                3.0,
            ),
        ]
    });
}

#[test]
fn sign_out_prompt_screens_render_in_both_themes() {
    let dir = out_dir();
    let states = [
        "sign-out-prompt",
        "sign-out-prompt-narrow",
        "sign-out-prompt-deleting",
        "sign-in-delete-banner",
    ];
    for state in states {
        let mut corners = Vec::new();
        for theme in THEMES {
            let image = capture(state, theme);
            assert!(image.width() > 0 && image.height() > 0);
            image
                .save(dir.join(format!("{state}-{}.png", theme.0)))
                .unwrap();
            corners.push(*image.get_pixel(image.width() - 2, image.height() - 2));
        }
        assert_ne!(
            corners[0], corners[1],
            "{state} looks the same in both themes"
        );
    }
}
