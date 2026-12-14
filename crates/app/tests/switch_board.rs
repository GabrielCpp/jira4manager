#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_app::a11y::Node;
use j4m_core::copy;
use jira_api::local_jira::{BoardDef, Call, FakeJira};
use jira_api::scenario::{
    add_namesake_flow_board, board_unreadable, listed_boards, multi_no_sprint, set_boards,
    squad_world,
};
use support::board::{
    assert_browser_button_opens, assert_failed, assert_loading, assert_no_pane, await_loaded,
    await_that, board_content, card, card_keys, cards_in, column_headers, drawn_cards,
    frames_after, headers, refresh, signed_in_to_board,
};
use support::epics::{assert_role, focus_is};
use support::{Ui, none, some};

mod support;

const PICKER: &str = "board-picker";
const LIST: &str = "board-picker-list";
const SCRUM: &str = "board-option-4";
const FLOW: &str = "board-option-5";
const LITE: &str = "board-option-6";
const SCRUM_LINE: &str = "Jira board MULTI scrum \u{b7} Scrum \u{b7} MULTI Sprint 1, ends Nov 30";
const PLAIN_SCRUM_LINE: &str = "Jira board MULTI scrum \u{b7} Scrum";
const FLOW_LINE: &str = "Jira board MULTI flow \u{b7} Kanban";
const LITE_LINE: &str = "Jira board MULTI lite \u{b7} Kanban";
const MULTI_URL: &str = "https://acme-labs.atlassian.net/browse/MULTI";
const NOT_FOUND: &str = "Jira answered with 404 Not Found";
const LONG_NAME: &str = "Digital platform engineering and delivery for the whole programme";

fn on_multi<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    signed_in_to_board(cx, fake, "MULTI")
}

fn assert_line(ui: &mut Ui<'_>, line: &str) {
    assert_eq!(ui.label(PICKER), copy::board_picker_label(line));
}

fn open_picker(ui: &mut Ui<'_>) {
    ui.click(PICKER);
    assert!(ui.has(LIST), "the list did not open");
}

fn choose(ui: &mut Ui<'_>, option: &str) {
    open_picker(ui);
    ui.click(option);
    await_loaded(ui);
}

fn choose_held(ui: &mut Ui<'_>, option: &str) {
    open_picker(ui);
    ui.click(option);
}

fn options(ui: &mut Ui<'_>) -> Vec<Node> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::ListBoxOption && node.id.starts_with("board-option-"))
        .collect()
}

fn scrum_columns() -> Vec<(String, String)> {
    headers(&[("To Do", "1"), ("In Progress", "1"), ("Done", "1")])
}

fn flow_columns() -> Vec<(String, String)> {
    headers(&[("Selected", "1"), ("Doing", "2"), ("Shipped", "1")])
}

fn lite_columns() -> Vec<(String, String)> {
    headers(&[("Queue", "2"), ("Closed", "1")])
}

fn assert_closed_on_line(ui: &mut Ui<'_>) {
    none(ui.find(LIST));
    assert_eq!(ui.node(PICKER).expanded, Some(false));
    focus_is(ui, PICKER);
}

#[gpui::test]
fn a_one_board_project_draws_the_plain_line_and_no_picker(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    assert_eq!(
        ui.label("board-line"),
        "Jira board CASE1 board \u{b7} Kanban"
    );
    assert_eq!(ui.node("board-line").role, Role::Label);
    none(ui.find(PICKER));
    none(ui.find(LIST));
    for _ in 0..30 {
        ui.press("tab");
        assert_ne!(ui.focused_id().as_deref(), Some("board-line"));
    }
}

#[gpui::test]
fn the_picker_shows_on_board_alone(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);
    assert_line(&mut ui, SCRUM_LINE);

    for entry in ["project-MULTI-issues", "project-MULTI-epics"] {
        ui.click(entry);
        none(ui.find(PICKER));
        none(ui.find("board-line"));
    }
    ui.show_board("MULTI");
    await_loaded(&mut ui);

    assert_line(&mut ui, SCRUM_LINE);
}

#[gpui::test]
fn the_picker_works_by_keyboard_alone(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);
    ui.tab_to(PICKER);

    ui.activate("enter");

    focus_is(&mut ui, SCRUM);
    for (key, row) in [
        ("up", SCRUM),
        ("down", FLOW),
        ("down", LITE),
        ("down", LITE),
        ("up", FLOW),
        ("down", LITE),
    ] {
        ui.press(key);
        focus_is(&mut ui, row);
    }
    ui.press("escape");
    assert_closed_on_line(&mut ui);
    assert_eq!(column_headers(&mut ui), scrum_columns());
    for leave in ["tab", "shift-tab"] {
        ui.activate("enter");
        focus_is(&mut ui, SCRUM);
        ui.press(leave);
        assert_closed_on_line(&mut ui);
    }
    let held = fake.hold_on(Call::BoardConfiguration, "5");
    ui.activate("space");
    focus_is(&mut ui, SCRUM);
    ui.press("down");
    ui.activate("enter");

    assert_closed_on_line(&mut ui);
    assert_line(&mut ui, FLOW_LINE);
    assert_loading(&mut ui);
    held.release();
    await_loaded(&mut ui);
    assert_eq!(column_headers(&mut ui), flow_columns());
    ui.activate("enter");
    focus_is(&mut ui, FLOW);
}

#[gpui::test]
fn escape_closes_the_list_before_the_open_pane(cx: &mut TestAppContext) {
    let (fake, mix) = squad_world();
    let mut ui = on_multi(cx, &fake);
    ui.click(&card(&mix.ready));
    await_that(&mut ui, "the pane", |ui| ui.pane_key().is_some());
    open_picker(&mut ui);

    ui.press("escape");

    assert_closed_on_line(&mut ui);
    assert_eq!(ui.pane_key(), Some(mix.ready));
}

#[gpui::test]
fn a_pointer_opens_chooses_and_closes_the_list(cx: &mut TestAppContext) {
    let (fake, mix) = squad_world();
    let mut ui = on_multi(cx, &fake);

    ui.pointer_click(PICKER);
    assert_eq!(ui.node(PICKER).expanded, Some(true));
    ui.pointer_click("header-view");
    assert_closed_on_line(&mut ui);
    assert_line(&mut ui, SCRUM_LINE);

    ui.pointer_click(PICKER);
    ui.pointer_click(PICKER);
    assert_closed_on_line(&mut ui);

    ui.pointer_click(PICKER);
    ui.pointer_click("refresh");
    await_loaded(&mut ui);
    assert_closed_on_line(&mut ui);

    ui.pointer_click(PICKER);
    ui.pointer_click_id(&card(&mix.ready));
    await_that(&mut ui, "the pane", |ui| ui.pane_key().is_some());
    none(ui.find(LIST));
    assert_ne!(ui.focused_id().as_deref(), Some(PICKER));

    ui.pointer_click(PICKER);
    ui.pointer_click(LITE);
    await_loaded(&mut ui);
    assert_closed_on_line(&mut ui);
    assert_line(&mut ui, LITE_LINE);
    assert_eq!(column_headers(&mut ui), lite_columns());
}

#[gpui::test]
fn the_list_holds_every_board_in_order_and_marks_the_shown_one(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);
    choose(&mut ui, FLOW);

    open_picker(&mut ui);

    let rows: Vec<(String, String, bool)> = options(&mut ui)
        .into_iter()
        .map(|node| (node.id, node.label, node.selected))
        .collect();
    let row = |id: &str, label: &str, selected| (id.to_owned(), label.to_owned(), selected);
    assert_eq!(
        rows,
        [
            row(SCRUM, "MULTI scrum \u{b7} Scrum", false),
            row(FLOW, "MULTI flow \u{b7} Kanban", true),
            row(LITE, "MULTI lite \u{b7} Kanban", false),
        ]
    );
    assert!(ui.shown("board-option-5-check"));
    assert!(!ui.shown("board-option-4-check"));
    assert!(!ui.shown("board-option-6-check"));
    let inside: Vec<Role> = ui
        .nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("board-picker"))
        .map(|node| node.role)
        .collect();
    assert_eq!(inside, [Role::Button, Role::ListBox]);
}

#[gpui::test]
fn the_picker_and_its_rows_have_roles_labels_and_unique_ids(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    add_namesake_flow_board(&fake);
    let mut ui = on_multi(cx, &fake);

    open_picker(&mut ui);

    assert_role(
        &mut ui,
        PICKER,
        Role::Button,
        &copy::board_picker_label(SCRUM_LINE),
    );
    assert_eq!(ui.node(PICKER).expanded, Some(true));
    assert_role(&mut ui, LIST, Role::ListBox, copy::BOARD_LIST);
    for id in [FLOW, "board-option-7"] {
        assert_role(&mut ui, id, Role::ListBoxOption, "MULTI flow \u{b7} Kanban");
    }
    let selected: Vec<String> = options(&mut ui)
        .into_iter()
        .filter(|node| node.selected)
        .map(|node| node.id)
        .collect();
    assert_eq!(selected, [SCRUM]);
    ui.assert_unique_ids();
}

#[gpui::test]
fn a_switch_replaces_the_columns_cards_and_header(cx: &mut TestAppContext) {
    let (fake, mix) = squad_world();
    let mut ui = on_multi(cx, &fake);
    assert_eq!(column_headers(&mut ui), scrum_columns());

    choose(&mut ui, FLOW);

    assert_eq!(column_headers(&mut ui), flow_columns());
    assert_eq!(card_keys(&mut ui, 1), [mix.doing, mix.loose]);
    assert_line(&mut ui, FLOW_LINE);

    choose(&mut ui, LITE);

    assert_eq!(column_headers(&mut ui), lite_columns());
    assert_eq!(card_keys(&mut ui, 0), [mix.queued, mix.ready]);
    assert_line(&mut ui, LITE_LINE);

    choose(&mut ui, SCRUM);

    assert_eq!(column_headers(&mut ui), scrum_columns());
    assert_line(&mut ui, SCRUM_LINE);
}

#[gpui::test]
fn each_pick_keeps_the_manager_on_board(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);

    for option in [FLOW, LITE, SCRUM] {
        choose(&mut ui, option);

        assert_eq!(ui.label("header-view"), "Board");
        assert!(ui.node("project-MULTI-board").selected, "{option}");
    }
}

#[gpui::test]
fn a_scrum_board_with_no_sprint_says_so_and_names_no_sprint(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);
    choose(&mut ui, FLOW);
    multi_no_sprint(&fake);
    fake.refuse_next(Call::BoardIssues, 500);

    choose(&mut ui, SCRUM);

    refresh(&mut ui);
    assert_eq!(
        ui.label("board-no-sprint"),
        "No sprint is active on this board."
    );
    assert_line(&mut ui, PLAIN_SCRUM_LINE);
    assert_eq!(board_content(&ui.nodes()), Vec::<String>::new());
    assert_browser_button_opens(&mut ui, MULTI_URL);
}

#[gpui::test]
fn the_first_load_of_a_picked_board_shows_the_skeleton_then_the_board(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);
    open_picker(&mut ui);
    let held = fake.hold_on(Call::BoardConfiguration, "5");

    let frames = frames_after(&mut ui, FLOW);

    let first = &frames[0];
    assert_eq!(cards_in(first), Vec::<String>::new());
    assert!(first.iter().any(|node| node.id == "board-skeleton"));
    assert!(
        first
            .iter()
            .any(|node| node.id == PICKER && node.label == copy::board_picker_label(FLOW_LINE))
    );
    held.release();
    await_loaded(&mut ui);
    assert_eq!(column_headers(&mut ui), flow_columns());
    assert_eq!(ui.label("refresh-status"), copy::UPDATED_JUST_NOW);
}

#[gpui::test]
fn a_kept_board_shows_at_once_and_refreshes(cx: &mut TestAppContext) {
    for succeeds in [true, false] {
        let (fake, mix) = squad_world();
        let mut ui = on_multi(cx, &fake);
        choose(&mut ui, FLOW);
        choose(&mut ui, SCRUM);
        if !succeeds {
            fake.refuse_next(Call::BoardIssues, 500);
        }
        let held = fake.hold_on(Call::BoardIssues, "5");
        open_picker(&mut ui);

        let frames = frames_after(&mut ui, FLOW);

        let kept = [
            mix.ready.clone(),
            mix.doing.clone(),
            mix.loose.clone(),
            mix.shipped.clone(),
        ];
        assert_eq!(cards_in(&frames[0]), kept);
        assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
        held.release();
        await_loaded(&mut ui);
        let status = if succeeds {
            copy::UPDATED_JUST_NOW
        } else {
            copy::REFRESH_FAILED
        };
        assert_eq!(ui.label("refresh-status"), status);
        assert_eq!(drawn_cards(&mut ui), kept);
        none(ui.find("board-error"));
        let end = ui.find("board-end");
        assert_eq!(
            end.as_ref().map(|node| node.role),
            (!succeeds).then_some(Role::Alert)
        );
        assert_eq!(
            end.map(|node| node.label),
            (!succeeds).then(|| copy::page_failed_line(4))
        );
        assert_eq!(
            ui.find("board-more").map(|node| node.label),
            (!succeeds).then(|| copy::try_again_in(copy::ListPlace::Board, 4))
        );
    }
}

#[gpui::test]
fn a_third_pick_draws_while_the_second_still_loads(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);
    let held = fake.hold_on(Call::BoardConfiguration, "5");
    choose_held(&mut ui, FLOW);

    choose(&mut ui, LITE);

    assert_eq!(column_headers(&mut ui), lite_columns());
    open_picker(&mut ui);
    ui.press("escape");
    assert_closed_on_line(&mut ui);
    held.release();
    ui.settle();
    assert_eq!(column_headers(&mut ui), lite_columns());
    assert_line(&mut ui, LITE_LINE);
}

#[gpui::test]
fn a_failed_board_keeps_the_picker_and_try_again_reads_it_again(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    board_unreadable(&fake, "MULTI lite", true).unwrap();
    let mut ui = on_multi(cx, &fake);
    choose(&mut ui, LITE);
    assert_failed(&mut ui, NOT_FOUND);
    assert_line(&mut ui, LITE_LINE);
    ui.click("board-retry");
    await_loaded(&mut ui);
    assert_failed(&mut ui, NOT_FOUND);
    open_picker(&mut ui);
    assert_eq!(options(&mut ui).len(), 3);
    ui.press("escape");
    board_unreadable(&fake, "MULTI lite", false).unwrap();

    let frames = frames_after(&mut ui, "board-retry");

    let first = &frames[0];
    assert!(first.iter().any(|node| node.id == "board-skeleton"));
    assert!(!first.iter().any(|node| node.id == "board-error"));
    assert!(first.iter().any(|node| node.id == PICKER));
    await_loaded(&mut ui);
    assert_eq!(column_headers(&mut ui), lite_columns());
}

#[gpui::test]
fn try_again_over_a_kept_board_keeps_it_drawn(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);
    choose(&mut ui, FLOW);
    fake.refuse_next(Call::BoardIssues, 500);
    refresh(&mut ui);
    none(ui.find("board-error"));
    let cards = drawn_cards(&mut ui);
    assert_eq!(ui.label("board-end"), copy::page_failed_line(cards.len()));
    assert_eq!(ui.node("board-end").role, Role::Alert);
    assert_eq!(
        ui.label("board-more"),
        copy::try_again_in(copy::ListPlace::Board, cards.len())
    );
    let held = fake.hold_on(Call::BoardIssues, "5");

    let frames = frames_after(&mut ui, "board-more");

    for frame in &frames {
        assert_eq!(cards_in(frame), cards);
        assert!(!frame.iter().any(|node| node.id == "board-skeleton"));
    }
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    assert_eq!(ui.label("board-more"), copy::LOADING);
    held.release();
    await_loaded(&mut ui);
    none(ui.find("board-end"));
    assert_eq!(drawn_cards(&mut ui), cards);
}

#[gpui::test]
fn a_pick_over_a_failure_removes_it_in_the_next_frame(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    board_unreadable(&fake, "MULTI lite", true).unwrap();
    let mut ui = on_multi(cx, &fake);
    choose(&mut ui, LITE);
    assert_failed(&mut ui, NOT_FOUND);
    open_picker(&mut ui);
    let held = fake.hold_on(Call::BoardConfiguration, "5");

    let frames = frames_after(&mut ui, FLOW);

    let first = &frames[0];
    assert!(first.iter().any(|node| node.id == "board-skeleton"));
    for gone in ["board-error", "board-retry"] {
        assert!(!first.iter().any(|node| node.id == gone), "{gone}");
    }
    held.release();
    await_loaded(&mut ui);
    assert_eq!(column_headers(&mut ui), flow_columns());
}

#[gpui::test]
fn a_switch_closes_the_pane_and_switching_back_opens_none(cx: &mut TestAppContext) {
    let (fake, mix) = squad_world();
    let mut ui = on_multi(cx, &fake);
    ui.click(&card(&mix.ready));
    await_that(&mut ui, "the pane", |ui| ui.pane_key().is_some());

    choose(&mut ui, FLOW);

    assert_no_pane(&mut ui);
    focus_is(&mut ui, PICKER);
    choose(&mut ui, SCRUM);
    assert_no_pane(&mut ui);
    some(ui.find(&card(&mix.ready)));
}

#[gpui::test]
fn a_narrow_row_keeps_the_picker_and_its_sprint_inside_the_column(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);

    ui.resize(640., 720.);

    let name = ui.bounds("board-picker-name");
    let sprint = ui.bounds("board-picker-sprint");
    let header = ui.bounds("header");
    assert!(
        sprint.left() >= name.right() && sprint.right() <= header.right(),
        "{name:?} {sprint:?} {header:?}"
    );
    assert!(sprint.size.width > gpui::px(100.), "{sprint:?}");
    open_picker(&mut ui);
    let list = ui.bounds(LIST);
    assert!(list.right() <= gpui::px(640.), "{list:?}");
}

#[gpui::test]
fn a_narrow_row_cuts_a_long_board_name_before_anything_else(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let columns: &[(&str, &[&str])] = &[("To Do", &["To Do"])];
    set_boards(
        &fake,
        "MULTI",
        vec![
            BoardDef::new(4, LONG_NAME, "scrum", columns),
            BoardDef::new(5, "MULTI flow", "kanban", columns),
        ],
    );
    let mut ui = on_multi(cx, &fake);
    ui.resize(1600., 720.);
    let parts = [
        "board-picker-name",
        "board-picker-kind",
        "board-picker-sprint",
        "header-project",
    ];
    let wide = parts.map(|id| ui.bounds(id).size);

    ui.resize(800., 720.);

    let [name, kind, sprint, project] = parts.map(|id| ui.bounds(id));
    assert!(name.size.width < wide[0].width, "{name:?} {wide:?}");
    assert_eq!([kind.size, sprint.size, project.size], wide[1..]);
    assert!(
        kind.left() >= name.right() && sprint.left() >= kind.right(),
        "{name:?} {kind:?} {sprint:?}"
    );
    assert!(sprint.right() <= ui.bounds("header").right(), "{sprint:?}");

    ui.resize(520., 720.);

    let [kind, sprint] = [parts[1], parts[2]].map(|id| ui.bounds(id));
    assert_eq!([kind.size, sprint.size], wide[1..3]);
    assert!(sprint.right() <= ui.bounds("header").right(), "{sprint:?}");
    ui.resize(800., 720.);
    open_picker(&mut ui);
    ui.click("board-option-5");
    await_loaded(&mut ui);
    let [name, kind] = [parts[0], parts[1]].map(|id| ui.bounds(id));
    assert!(kind.left() >= name.right(), "{name:?} {kind:?}");
    assert!(kind.right() <= ui.bounds("header").right(), "{kind:?}");
}

#[gpui::test]
fn an_open_pane_never_pushes_the_picker_out_of_the_column(cx: &mut TestAppContext) {
    let (fake, mix) = squad_world();
    let mut ui = on_multi(cx, &fake);
    ui.resize(1600., 800.);
    ui.click(&card(&mix.ready));
    await_that(&mut ui, "the pane", |ui| ui.pane_key().is_some());
    let parts = [
        "board-picker-name",
        "board-picker-kind",
        "board-picker-sprint-name",
        "board-picker-ends",
    ];
    let wide = parts.map(|id| ui.bounds(id).size);

    for width in [1280., 1200., 1100., 1000., 861.] {
        ui.resize(width, 800.);

        let header = ui.bounds("header");
        let picker = ui.bounds(PICKER);
        let [name, kind, sprint, ends] = parts.map(|id| ui.bounds(id));
        assert!(picker.right() <= header.right(), "{width} {picker:?}");
        assert!(ends.right() <= header.right(), "{width} {ends:?}");
        assert_eq!(ends.size, wide[3], "{width}");
        assert_sprint_kept(sprint.size.width, wide[2].width, width);
        assert!(kind.left() >= name.right(), "{width} {name:?} {kind:?}");
    }
}

fn assert_sprint_kept(drawn: gpui::Pixels, whole: gpui::Pixels, width: f32) {
    assert!(
        drawn >= whole.min(gpui::px(60.)) - gpui::px(0.5),
        "{width}: the sprint name is {drawn:?} of {whole:?}"
    );
}

#[gpui::test]
fn an_open_pane_cuts_a_long_board_name_before_the_sprint(cx: &mut TestAppContext) {
    let (fake, mix) = squad_world();
    let columns: &[(&str, &[&str])] = &[("To Do", &["To Do"])];
    set_boards(
        &fake,
        "MULTI",
        vec![
            BoardDef::new(4, LONG_NAME, "scrum", columns),
            BoardDef::new(5, "MULTI flow", "kanban", columns),
        ],
    );
    let mut ui = on_multi(cx, &fake);
    ui.resize(1600., 800.);
    let parts = [
        "board-picker-name",
        "board-picker-kind",
        "board-picker-sprint-name",
        "board-picker-ends",
    ];
    let wide = parts.map(|id| ui.bounds(id).size);
    ui.click(&card(&mix.ready));
    await_that(&mut ui, "the pane", |ui| ui.pane_key().is_some());

    ui.resize(1100., 800.);

    let header = ui.bounds("header");
    let [name, kind, sprint, ends] = parts.map(|id| ui.bounds(id));
    assert!(name.size.width < wide[0].width, "{name:?} {wide:?}");
    if sprint.size.width < wide[2].width {
        assert!(name.size.width < gpui::px(1.), "{name:?} {sprint:?}");
    }
    assert_sprint_kept(sprint.size.width, wide[2].width, 1100.);
    assert_eq!(ends.size, wide[3]);
    assert!(kind.left() >= name.right(), "{name:?} {kind:?}");
    assert!(ends.right() <= header.right(), "{ends:?} {header:?}");
}

#[gpui::test]
fn the_open_list_leaves_the_picker_line_in_view(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);

    open_picker(&mut ui);

    let picker = ui.bounds(PICKER);
    let list = ui.bounds(LIST);
    assert!(list.top() >= picker.bottom(), "{picker:?} {list:?}");
}

#[gpui::test]
fn the_open_list_keeps_the_screen_shortcuts_from_the_pane_behind_it(cx: &mut TestAppContext) {
    let (fake, mix) = squad_world();
    let mut ui = on_multi(cx, &fake);
    ui.click(&card(&mix.ready));
    await_that(&mut ui, "the pane", |ui| ui.pane_key().is_some());
    open_picker(&mut ui);

    for key in ["s", "a", "p", "e", "l", "c", "j", "k", "/"] {
        ui.press(key);

        focus_is(&mut ui, SCRUM);
        assert!(ui.has(LIST), "{key} closed the list");
    }
    ui.press("escape");

    assert_closed_on_line(&mut ui);
    assert_eq!(ui.pane_key(), Some(mix.ready));
}

#[gpui::test]
fn a_click_on_empty_board_space_leaves_focus_on_the_picker(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);
    ui.pointer_click(PICKER);

    ui.pointer_click("board");

    assert_closed_on_line(&mut ui);
}

#[gpui::test]
fn a_chosen_board_starts_unscrolled(cx: &mut TestAppContext) {
    let (fake, mix) = squad_world();
    let mut ui = on_multi(cx, &fake);
    ui.resize(640., 720.);
    let left = ui.bounds("board-column-0-header").left();
    ui.tab_to(&card(&mix.shipped));
    assert!(
        ui.bounds("board-column-0-header").left() < left,
        "the board did not scroll"
    );

    choose(&mut ui, FLOW);

    assert_eq!(ui.bounds("board-column-0-header").left(), left);
}

#[gpui::test]
fn an_open_list_keeps_the_keyboard_when_a_refresh_drops_its_focused_board(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    let mut ui = on_multi(cx, &fake);
    let held = fake.hold(Call::Boards);
    ui.click("refresh");
    open_picker(&mut ui);
    ui.press("down");
    ui.press("down");
    focus_is(&mut ui, LITE);
    set_boards(&fake, "MULTI", listed_boards(&fake, &[4, 5]));

    held.release();
    await_loaded(&mut ui);

    focus_is(&mut ui, SCRUM);
    ui.press("escape");
    assert_closed_on_line(&mut ui);
}

#[gpui::test]
fn a_project_with_no_board_shows_no_picker(cx: &mut TestAppContext) {
    let (fake, _) = squad_world();
    set_boards(&fake, "MULTI", Vec::new());

    let mut ui = on_multi(cx, &fake);

    assert_eq!(ui.label("board-none"), copy::NO_BOARD);
    none(ui.find(PICKER));
    none(ui.find("board-line"));
}
