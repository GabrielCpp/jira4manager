#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext, px};
use j4m_app::a11y::Node;
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::scenarios::{KanbanRank, add_issue, fault_backlog, kanban_cap, kanban_empty};
use jira_api::fake::{BacklogFault, Call, FakeJira};
use support::board::{
    SERVER_ERROR, adopt, assert_epic_pane, assert_issue_pane, assert_no_pane, await_backlog,
    await_loaded, frames_after, kanban_world, listed_rows, refresh, row_of, rows_and,
    signed_in_to_backlog, signed_in_to_board, tab_label,
};
use support::board_filters::{CASE1_TYPES, bar_stops};
use support::epics::{assert_role, focus_is};
use support::{Ui, assert_named, none, some};

mod support;

const LINE: &str = "Jira board CASE1 board \u{b7} Kanban";
const ROWS_LINE: &str = "3 issues in the Backlog status, in the order Jira ranks them.";
const TABS: [&str; 2] = ["board-tab-board", "board-tab-backlog"];

fn in_rank(rank: &KanbanRank) -> Vec<String> {
    vec![rank.low.clone(), rank.highest.clone(), rank.medium.clone()]
}

fn fault(fake: &FakeJira, held: Option<(u16, usize)>) {
    let held = held.map(|(status, after)| BacklogFault { status, after });
    fault_backlog(fake, "CASE1 board", held).unwrap();
}

fn assert_follows_in_the_row(ui: &mut Ui<'_>, last_tab: &str) {
    let tab = ui.bounds(last_tab);
    let line = ui.bounds("board-line");
    assert!(line.left() >= tab.right(), "{line:?} {tab:?}");
    let off = line.center().y - tab.center().y;
    assert!(off.abs() <= px(1.), "{line:?} {tab:?}");
    assert!(tab.top() >= ui.bounds("header").bottom(), "{tab:?}");
    assert!(ui.header().iter().all(|(id, _)| id != "board-line"));
}

fn drawn_ids(frame: &[Node]) -> Vec<&str> {
    frame
        .iter()
        .map(|node| node.id.as_str())
        .filter(|id| id.starts_with("backlog-"))
        .collect()
}

#[gpui::test]
fn the_board_line_follows_the_last_tab_in_one_row_on_every_board(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    assert_follows_in_the_row(&mut ui, "board-tab-backlog");
    assert_eq!(ui.label("board-line"), LINE);
    for tab in TABS {
        assert_eq!(ui.node(tab).role, Role::Tab);
    }
    assert!(ui.node("board-tab-board").selected);
    assert_eq!(tab_label(&mut ui), "Backlog");
    none(ui.find("board-tab-backlog-count"));

    ui.click("project-OPS");
    ui.show_board("OPS");
    await_loaded(&mut ui);

    assert_follows_in_the_row(&mut ui, "board-tab-board");
    assert!(ui.node("board-tab-board").selected);
    assert_eq!(ui.label("board-tab-board"), copy::BOARD);
    none(ui.find("board-tab-backlog"));
}

#[gpui::test]
fn the_ranked_rows_stand_under_their_line_with_the_count_on_the_tab(cx: &mut TestAppContext) {
    let (fake, rank) = kanban_world();

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    assert_eq!(listed_rows(&ui.nodes()), in_rank(&rank));
    assert_role(&mut ui, "backlog-rows", Role::List, copy::BACKLOG);
    assert_role(&mut ui, "backlog-kanban-line", Role::Status, ROWS_LINE);
    assert_eq!(tab_label(&mut ui), "Backlog, 3");
    assert_eq!(ui.label("board-tab-backlog-count"), "3");
    assert!(ui.node("board-tab-backlog").selected);
    assert_eq!(ui.label("board-line"), LINE);
    assert_eq!(ui.label("header-view"), "Board");
    assert_eq!(ui.label("refresh-status"), copy::UPDATED_JUST_NOW);
    let line = ui.bounds("backlog-kanban-line");
    assert!(line.bottom() <= ui.bounds(&row_of(&rank.low)).top());
    let low = row_of(&rank.low);
    let age = ui.bounds(&format!("{low}-age"));
    assert_eq!(ui.label(&format!("{low}-age")), "just now");
    assert!(
        age.size.height <= ui.bounds(&format!("{low}-priority")).size.height,
        "the age wraps: {age:?}"
    );
    for absent in [
        "backlog-cap",
        "backlog-empty",
        "backlog-note",
        "backlog-open-in-browser",
        "backlog-skeleton",
    ] {
        none(ui.find(absent));
    }
    assert_named(&mut ui);
}

#[gpui::test]
fn the_tabs_are_chosen_by_click_and_by_the_keyboard(cx: &mut TestAppContext) {
    let (fake, rank) = kanban_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    ui.tab_to("board-tab-board");
    ui.activate("enter");
    await_loaded(&mut ui);
    none(ui.find("backlog"));
    some(ui.find("board-column-0"));
    assert_eq!(tab_label(&mut ui), "Backlog, 3");

    ui.tab_to("board-tab-backlog");
    ui.activate("space");
    await_backlog(&mut ui);

    assert_eq!(listed_rows(&ui.nodes()), in_rank(&rank));
    assert_eq!(ui.label("board-line"), LINE);
}

#[gpui::test]
fn rows_and_a_chip_open_in_the_pane_and_tab_walks_them_in_rank_order(cx: &mut TestAppContext) {
    let (fake, rank) = kanban_world();
    let epic = add_issue(&fake, "CASE1", "Epic", "Portal accessibility", "To Do");
    adopt(&fake, &rank.highest, &epic);
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");
    let [first, second, third] = [&rank.low, &rank.highest, &rank.medium].map(|key| row_of(key));
    let chip = format!("{second}-epic");
    assert_role(&mut ui, &chip, Role::Button, &copy::open_epic_label(&epic));

    ui.tab_to("board-tab-backlog");
    let mut walk = bar_stops(&CASE1_TYPES);
    let controls = |row: &String| [format!("{row}-select"), format!("{row}-move")];
    walk.push(first.clone());
    walk.extend(controls(&first));
    walk.push(second.clone());
    let [second_select, second_move] = controls(&second);
    walk.extend([second_select, chip.clone(), second_move, third.clone()]);
    let walk: Vec<Option<String>> = walk.into_iter().map(Some).collect();
    assert_eq!(ui.tab_stops(walk.len()), walk);

    ui.pointer_click_id(&first);
    assert_issue_pane(&mut ui, &rank.low);
    ui.press("escape");
    assert_no_pane(&mut ui);
    focus_is(&mut ui, &first);

    ui.tab_to(&third);
    ui.activate("enter");
    assert_issue_pane(&mut ui, &rank.medium);
    ui.press("escape");
    focus_is(&mut ui, &third);

    ui.pointer_click_id(&chip);
    assert_epic_pane(&mut ui, &epic);
    ui.press("escape");
    focus_is(&mut ui, &chip);
    assert!(ui.node("board-tab-backlog").selected);
}

#[gpui::test]
fn tabbing_to_a_kanban_row_below_the_fold_scrolls_it_into_view(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let keys: Vec<String> = (0..30)
        .map(|at| add_issue(&fake, "CASE1", "Task", &format!("Waiting {at}"), "Backlog"))
        .collect();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");
    ui.resize(1200., 500.);
    let row = row_of(&keys[28]);
    assert!(!ui.shown(&row), "the row is already drawn");

    ui.tab_to(&row);

    let area = ui.bounds("backlog-rows");
    let drawn = ui.bounds(&row);
    assert!(
        drawn.top() >= area.top() && drawn.bottom() <= area.bottom(),
        "{drawn:?} {area:?}"
    );
}

#[gpui::test]
fn the_skeleton_shows_from_the_first_frame_and_the_window_answers(cx: &mut TestAppContext) {
    let (fake, rank) = kanban_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    let held = fake.hold(Call::BoardBacklog);

    for frame in frames_after(&mut ui, "board-tab-backlog") {
        assert_eq!(drawn_ids(&frame), ["backlog-skeleton"]);
    }
    assert_eq!(ui.node("backlog-skeleton").role, Role::Status);
    assert_eq!(ui.label("backlog-skeleton"), copy::BACKLOG_LOADING);
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    none(ui.find("board-tab-backlog-count"));

    ui.click("project-CASE1-issues");
    some(ui.within("issues"));
    ui.show_board("CASE1");
    await_loaded(&mut ui);
    some(ui.find("board-column-0"));
    held.release();
    await_loaded(&mut ui);
    ui.show_backlog();
    await_backlog(&mut ui);

    assert_eq!(listed_rows(&ui.nodes()), in_rank(&rank));
}

#[gpui::test]
fn the_cap_line_stands_under_the_thousandth_row(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    kanban_cap(&fake);

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    assert_eq!(tab_label(&mut ui), "Backlog, 1000");
    let through = ui.scrolled_through("backlog-rows", |ui| rows_and(ui, "backlog-cap"));
    let mut expected: Vec<String> = (101..=1100)
        .map(|at| row_of(&format!("CASE1-{at}")))
        .collect();
    expected.push("backlog-cap".to_owned());
    assert_eq!(through, expected);
    assert_role(
        &mut ui,
        "backlog-cap",
        Role::Status,
        "This backlog shows the first 1,000 issues.",
    );
    assert!(ui.bounds("backlog-cap").top() >= ui.bounds(&row_of("CASE1-1100")).bottom());
}

#[gpui::test]
fn an_empty_backlog_explains_itself(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    kanban_empty(&fake);

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    assert_role(
        &mut ui,
        "backlog-empty",
        Role::Status,
        "The backlog is empty. Every open issue is on the board.",
    );
    for absent in [
        "backlog-rows",
        "backlog-kanban-line",
        "backlog-cap",
        "backlog-skeleton",
    ] {
        none(ui.find(absent));
    }
    assert_eq!(listed_rows(&ui.nodes()), Vec::<String>::new());
    assert_eq!(tab_label(&mut ui), "Backlog, 0");
    assert_eq!(ui.label("board-line"), LINE);
    assert_eq!(ui.label("refresh-status"), copy::UPDATED_JUST_NOW);
}

#[gpui::test]
fn a_failure_with_nothing_kept_offers_try_again_until_it_loads(cx: &mut TestAppContext) {
    let (fake, rank) = kanban_world();
    fault(&fake, Some((500, 0)));
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");
    let failed = |ui: &mut Ui<'_>| {
        assert_eq!(ui.label("backlog-error-heading"), copy::BACKLOG_FAILED);
        assert_eq!(ui.label("backlog-error-line"), SERVER_ERROR);
        assert_role(ui, "backlog-retry", Role::Button, strings::TRY_AGAIN);
        assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
        assert_eq!(listed_rows(&ui.nodes()), Vec::<String>::new());
        none(ui.find("backlog-kanban-line"));
        none(ui.find("board-tab-backlog-count"));
    };
    failed(&mut ui);
    assert_named(&mut ui);
    let held = fake.hold(Call::BoardBacklog);

    ui.tab_to("backlog-retry");
    ui.activate("enter");
    some(ui.find("backlog-skeleton"));
    none(ui.find("backlog-error"));
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    held.release();
    await_backlog(&mut ui);
    failed(&mut ui);

    fault(&fake, None);
    ui.click("backlog-retry");
    await_backlog(&mut ui);

    assert_eq!(listed_rows(&ui.nodes()), in_rank(&rank));
    assert_eq!(ui.label("refresh-status"), copy::UPDATED_JUST_NOW);
}

#[gpui::test]
fn a_revisit_and_a_failed_refresh_keep_the_rows_on_screen(cx: &mut TestAppContext) {
    let (fake, rank) = kanban_world();
    fault(&fake, Some((500, 1)));
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    refresh(&mut ui);

    let kept = |ui: &mut Ui<'_>| {
        assert_eq!(listed_rows(&ui.nodes()), in_rank(&rank));
        assert_eq!(ui.label("backlog-kanban-line"), ROWS_LINE);
        assert_eq!(tab_label(ui), "Backlog, 3");
        none(ui.find("backlog-skeleton"));
    };
    assert_eq!(
        ui.label("backlog-error"),
        format!("{}. {SERVER_ERROR}", copy::BACKLOG_FAILED)
    );
    assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
    assert!(ui.bounds("backlog-error").bottom() <= ui.bounds("backlog-kanban-line").top());
    kept(&mut ui);
    assert_named(&mut ui);

    ui.click("board-tab-board");
    await_loaded(&mut ui);
    fault(&fake, None);
    let held = fake.hold(Call::BoardBacklog);
    for frame in frames_after(&mut ui, "board-tab-backlog") {
        assert_eq!(listed_rows(&frame), in_rank(&rank));
        assert!(frame.iter().all(|node| node.id != "backlog-skeleton"));
    }
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    kept(&mut ui);
    held.release();
    await_backlog(&mut ui);

    none(ui.find("backlog-error"));
    assert_eq!(ui.label("refresh-status"), copy::UPDATED_JUST_NOW);
}

#[gpui::test]
fn the_board_tab_draws_no_waiting_card_and_reads_no_backlog(cx: &mut TestAppContext) {
    let (fake, rank) = kanban_world();

    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    for key in in_rank(&rank) {
        none(ui.find(&format!("card-{key}")));
    }
    some(ui.find(&format!("card-{}", rank.started)));
    for call in [Call::BoardBacklog, Call::Filter] {
        assert_eq!(ui.rig.requests_of(call).len(), 0, "{call:?}");
    }
}
