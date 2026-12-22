#![allow(clippy::unwrap_used)]

use accesskit::Live;
use gpui::{Role, TestAppContext, px};
use j4m_app::a11y::Node;
use j4m_core::copy;
use jira_api::local_jira::{BacklogFault, Call, FakeJira};
use jira_api::scenario::{KanbanRank, add_issue, fault_backlog, kanban_cap, kanban_empty};
use support::board::{
    adopt, assert_epic_pane, assert_issue_pane, assert_no_pane, await_backlog, await_loaded,
    frames_after, kanban_world, listed_rows, refresh, row_of, signed_in_to_backlog,
    signed_in_to_board, tab_label,
};
use support::board_filters::bar_stops;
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
        .filter(|id| id.starts_with("backlog-") && !id.starts_with("backlog-count"))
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
    assert_role(&mut ui, "backlog-sections", Role::List, copy::BACKLOG);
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
        age.size.height <= ui.bounds(&format!("{low}-summary")).size.height,
        "the age wraps: {age:?}"
    );
    for absent in [
        "backlog-list-end",
        "backlog-list-more",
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
    let mut walk = bar_stops();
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

    let area = ui.bounds("backlog-sections");
    let drawn = ui.bounds(&row);
    assert!(
        drawn.top() >= area.top() && drawn.bottom() <= area.bottom(),
        "{drawn:?} {area:?}"
    );
}

#[gpui::test]
fn the_list_shows_from_the_first_frame_under_a_busy_end_and_the_window_answers(
    cx: &mut TestAppContext,
) {
    let (fake, rank) = kanban_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    let held = fake.hold(Call::BoardBacklog);

    let frames = frames_after(&mut ui, "board-tab-backlog");
    let seen: Vec<Vec<&str>> = frames.iter().map(|frame| drawn_ids(frame)).collect();
    assert_eq!(
        seen,
        [
            vec!["backlog-skeleton"],
            vec!["backlog-sections", "backlog-list-more"]
        ]
    );
    let skeleton = frames[0].iter().find(|node| node.id == "backlog-skeleton");
    let skeleton = skeleton.unwrap();
    assert_eq!(skeleton.role, Role::Status);
    assert_eq!(skeleton.label, copy::BACKLOG_LOADING);
    let busy = ui.node("backlog-list-more");
    assert_eq!(
        (busy.role, busy.label.as_str()),
        (Role::Button, copy::LOADING)
    );
    assert!(busy.pending);
    for absent in [
        "backlog-skeleton",
        "backlog-list-end",
        "backlog-kanban-line",
    ] {
        none(ui.find(absent));
    }
    assert_eq!(listed_rows(&ui.nodes()), Vec::<String>::new());
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    assert_eq!(ui.label("board-tab-backlog-count"), "\u{2014}");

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
    none(ui.find("backlog-list-more"));
}

#[gpui::test]
fn the_end_stands_under_the_thousandth_row_and_says_jira_has_more(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    kanban_cap(&fake);

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    assert_eq!(tab_label(&mut ui), "Backlog, 1,000+");
    assert_eq!(ui.label("board-tab-backlog-count"), "1,000+");
    let through = ui.scrolled_through("backlog-sections", |ui| listed_rows(&ui.nodes()));
    let expected: Vec<String> = (101..=1100).map(|at| format!("CASE1-{at}")).collect();
    assert_eq!(through, expected);
    assert_role(
        &mut ui,
        "backlog-list-end",
        Role::Label,
        "1,000 shown. Jira has more.",
    );
    let more = ui.node("backlog-list-more");
    assert_eq!(more.role, Role::Button);
    assert_eq!(
        more.label,
        "Load more in the Backlog: 1,000 shown, Jira has more"
    );
    assert!(!more.pending);
    assert!(ui.bounds("backlog-list-end").top() >= ui.bounds(&row_of("CASE1-1100")).bottom());
    none(ui.find("backlog-cap"));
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
    assert_eq!(ui.node("backlog-empty").live, Some(Live::Polite));
    for absent in [
        "backlog-sections",
        "backlog-kanban-line",
        "backlog-list-end",
        "backlog-list-more",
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
        assert_role(
            ui,
            "backlog-list-end",
            Role::Alert,
            "0 shown. A page did not load.",
        );
        assert_role(
            ui,
            "backlog-list-more",
            Role::Button,
            "Try again in the Backlog: 0 shown, a page did not load",
        );
        assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
        assert_eq!(listed_rows(&ui.nodes()), Vec::<String>::new());
        assert_eq!(ui.label("board-tab-backlog-count"), "\u{2014}");
        for absent in ["backlog-kanban-line", "backlog-failure", "backlog-error"] {
            none(ui.find(absent));
        }
    };
    failed(&mut ui);
    assert_named(&mut ui);
    let held = fake.hold(Call::BoardBacklog);

    ui.tab_to("backlog-list-more");
    ui.activate("enter");
    let busy = ui.node("backlog-list-more");
    assert_eq!(
        (busy.role, busy.label.as_str()),
        (Role::Button, copy::LOADING)
    );
    assert!(busy.pending);
    none(ui.find("backlog-list-end"));
    none(ui.find("backlog-skeleton"));
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    held.release();
    await_backlog(&mut ui);
    failed(&mut ui);

    fault(&fake, None);
    ui.click("backlog-list-more");
    await_backlog(&mut ui);

    assert_eq!(listed_rows(&ui.nodes()), in_rank(&rank));
    assert_eq!(ui.label("refresh-status"), copy::UPDATED_JUST_NOW);
    none(ui.find("backlog-list-more"));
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
        none(ui.find("backlog-error"));
    };
    assert_role(
        &mut ui,
        "backlog-list-end",
        Role::Alert,
        "3 shown. A page did not load.",
    );
    assert_role(
        &mut ui,
        "backlog-list-more",
        Role::Button,
        "Try again in the Backlog: 3 shown, a page did not load",
    );
    assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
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
    assert!(ui.node("backlog-list-more").pending);
    kept(&mut ui);
    held.release();
    await_backlog(&mut ui);

    kept(&mut ui);
    none(ui.find("backlog-list-end"));
    none(ui.find("backlog-list-more"));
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
