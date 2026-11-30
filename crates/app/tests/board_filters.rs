#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::scenarios::{
    BacklogShape, FilterMix, add_issue, backlog_shape, close_first_sprint, filter_cap,
    filter_world, kanban_empty, kanban_filter_mix, kanban_filter_world, set_boards,
};
use jira_api::fake::{Call, FakeJira};
use support::board::{
    assert_issue_pane, assert_no_pane, await_backlog, await_loaded, await_that, card, chip_of,
    column_headers, drawn_cards, four_columns, frames_after, headers, listed_rows, refresh, row_of,
    section_counts, section_rows, signed_in_to_backlog, signed_in_to_board, sprint_columns,
};
use support::board_filters::{
    CASE_TYPES, CASE1_TYPES, assert_no_bar, bar_controls, bar_text_in_snapshot, choose, count_text,
    jql_text, open_pill, pill_id, pill_label, pill_labels, tick, value_id,
};
use support::epics::{assert_role, focus_is};
use support::{REDRAW_BUDGET, Ui, assert_named, none, retype_line, some};

mod support;

const SPRINT_14: &str = "backlog-sprint-14";
const SPRINT_15: &str = "backlog-sprint-15";
const SPRINT_16: &str = "backlog-sprint-16";
const UNPLANNED: &str = "backlog-section";
const BOARD_NO_MATCH: &str = "No card on this board matches the filters.";
const SECTION_NO_MATCH: &str = "No issue here matches the filters.";
const KANBAN_NO_MATCH: &str = "No backlog issue matches the filters.";
const SPRINT_EMPTY: &str = "No issue in Sprint 14 is in a board column yet";
const KANBAN_EMPTY: &str = "The backlog is empty. Every open issue is on the board.";
const THREE_ROWS: &str = "3 issues in the Backlog status, in the order Jira ranks them.";
const ONE_ROW: &str = "1 issue in the Backlog status, in the order Jira ranks them.";
const IDLE_PILLS: [&str; 5] = ["Epic", "Label", "Assignee", "Priority", "Status"];
const BOARD_STORY_JQL: &str =
    "project = CASE AND sprint = 14 AND issuetype = Story ORDER BY Rank ASC";
const BACKLOG_STORY_JQL: &str = "project = CASE AND (sprint in openSprints() OR (sprint is \
     EMPTY AND statusCategory != Done)) AND issuetype = Story ORDER BY Rank ASC";
const NAVIGATION_KEYS: [&str; 14] = [
    "up",
    "down",
    "left",
    "right",
    "shift-up",
    "shift-down",
    "shift-left",
    "shift-right",
    "h",
    "j",
    "k",
    "l",
    "x",
    "m",
];

fn show_board_tab(ui: &mut Ui<'_>) {
    ui.click("board-tab-board");
    await_loaded(ui);
}

fn show_backlog_tab(ui: &mut Ui<'_>) {
    ui.click("board-tab-backlog");
    await_backlog(ui);
}

fn owned(keys: &[&String]) -> Vec<String> {
    keys.iter().map(|key| (*key).clone()).collect()
}

fn case_headers(counts: [&str; 4]) -> Vec<(String, String)> {
    let names = ["To Do", "In Progress", "In Review", "Done"];
    headers(&[0, 1, 2, 3].map(|at| (names[at], counts[at])))
}

fn sections(entries: [&[&String]; 4]) -> Vec<(String, Vec<String>)> {
    [SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED]
        .into_iter()
        .zip(entries)
        .map(|(head, keys)| (head.to_owned(), owned(keys)))
        .collect()
}

fn all_sections(mix: &FilterMix) -> Vec<(String, Vec<String>)> {
    let keys = &mix.backlog.keys;
    let first: Vec<&String> = keys[..5].iter().collect();
    sections([&first, &[&keys[5], &mix.backlog.working], &[], &[&keys[6]]])
}

fn section_texts(ui: &mut Ui<'_>) -> [String; 4] {
    [SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED].map(|head| ui.label(&format!("{head}-count")))
}

fn assert_no_match(ui: &mut Ui<'_>, id: &str, line: &str) {
    assert_role(ui, id, Role::Status, line);
    assert_role(
        ui,
        &format!("{id}-clear"),
        Role::Button,
        copy::CLEAR_FILTERS,
    );
}

fn assert_no_line(ui: &mut Ui<'_>, id: &str) {
    none(ui.find(id));
    none(ui.find(&format!("{id}-clear")));
}

fn type_in_the_box(ui: &mut Ui<'_>, text: &str) {
    ui.focus_filter();
    retype_line(ui, text);
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn board_and_backlog_of_a_scrum_and_a_kanban_board_draw_the_same_bar(cx: &mut TestAppContext) {
    let (fake, _) = filter_world();
    let _ = kanban_filter_mix(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    assert_eq!(ui.label("issues-show-done"), copy::SHOW_DONE);

    for (project, types, board_count, backlog_count, body) in [
        ("CASE", CASE_TYPES, "5 issues", "8 issues", SPRINT_14),
        ("CASE1", CASE1_TYPES, "4 issues", "3 issues", "backlog-rows"),
    ] {
        ui.click(&format!("project-{project}"));
        ui.show_board(project);
        await_loaded(&mut ui);
        for (tab, count, below) in [
            ("board", board_count, "board-column-0-header"),
            ("backlog", backlog_count, body),
        ] {
            ui.click(&format!("board-tab-{tab}"));
            if tab == "backlog" {
                await_backlog(&mut ui);
            } else {
                await_loaded(&mut ui);
            }
            let chips = ["All types", "Bug", "Story", "Task"];
            let mut expected = vec![("board-type-all".to_owned(), chips[0].to_owned())];
            expected.extend(
                types
                    .iter()
                    .zip(&chips[1..])
                    .map(|(id, name)| (format!("board-type-{id}"), (*name).to_owned())),
            );
            expected.extend(
                ["epic", "label", "assignee", "priority", "status"]
                    .into_iter()
                    .zip(IDLE_PILLS)
                    .map(|(slug, name)| (pill_id(slug), name.to_owned())),
            );
            expected.push(("board-filter-text".to_owned(), "Key or text".to_owned()));
            expected.push(("board-filter-hint".to_owned(), "/".to_owned()));

            assert_eq!(bar_controls(&mut ui), expected, "{project} {tab}");
            assert_role(&mut ui, "board-filters", Role::Group, strings::FILTERS);
            assert_eq!(count_text(&mut ui), count, "{project} {tab}");
            assert!(ui.node("board-type-all").selected, "{project} {tab}");
            none(ui.ids_labelled(copy::SHOW_DONE));
            assert!(
                ui.bounds("board-filters").bottom() <= ui.bounds(below).top(),
                "{project} {tab}: the bar is not above {below}"
            );
            assert_named(&mut ui);

            choose(&mut ui, "Bug");

            expected.push((
                "board-clear-filters".to_owned(),
                copy::CLEAR_FILTERS.to_owned(),
            ));
            assert_eq!(bar_controls(&mut ui), expected, "{project} {tab}");
            ui.click("board-clear-filters");
            none(ui.find("board-clear-filters"));
        }
    }
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_label_chip_on_a_row_and_on_a_card_ticks_it_once_and_opens_nothing(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let first = &mix.backlog.keys[0];
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    let chip = format!("{}-label-0", row_of(first));
    assert_role(&mut ui, &chip, Role::Button, "Filter by label intake");
    let sent = ui.rig.jira.requests().len();

    for press in ["first", "second"] {
        ui.pointer_click_id(&chip);

        assert_eq!(pill_label(&mut ui, "label"), "Label: intake", "{press}");
        assert_eq!(
            section_rows(&mut ui),
            sections([&[first], &[], &[], &[]]),
            "{press}"
        );
        assert_eq!(count_text(&mut ui), "1 of 8 issues", "{press}");
        some(ui.find("board-clear-filters"));
        none(ui.find("board-pill-label-list"));
        assert_no_pane(&mut ui);
    }
    assert_eq!(ui.rig.jira.requests().len(), sent);

    ui.click("board-clear-filters");
    show_board_tab(&mut ui);
    let chip = format!("{}-label-0", card(first));
    assert_role(&mut ui, &chip, Role::Button, "Filter by label intake");
    let sent = ui.rig.jira.requests().len();

    for press in ["first", "second"] {
        ui.pointer_click_id(&chip);

        assert_eq!(pill_label(&mut ui, "label"), "Label: intake", "{press}");
        assert_eq!(
            four_columns(&mut ui),
            [vec![first.clone()], vec![], vec![], vec![]],
            "{press}"
        );
        assert_eq!(count_text(&mut ui), "1 of 5 issues", "{press}");
        some(ui.find("board-clear-filters"));
        none(ui.find("board-pill-label-list"));
        assert_no_pane(&mut ui);
    }
    assert_eq!(ui.rig.jira.requests().len(), sent);
}

#[gpui::test]
fn enter_and_space_on_a_label_chip_tick_it_keep_its_focus_and_open_nothing(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = filter_world();
    let first = &mix.backlog.keys[0];
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    for key in ["enter", "space"] {
        let chip = format!("{}-label-0", card(first));
        ui.tab_to(&chip);

        ui.activate(key);

        assert_eq!(pill_label(&mut ui, "label"), "Label: intake", "{key}");
        assert_eq!(count_text(&mut ui), "1 of 5 issues", "{key}");
        assert_no_pane(&mut ui);
        focus_is(&mut ui, &chip);
        ui.click("board-clear-filters");
    }

    show_backlog_tab(&mut ui);
    for key in ["enter", "space"] {
        let chip = format!("{}-label-1", row_of(first));
        ui.tab_to(&chip);

        ui.activate(key);

        assert_eq!(pill_label(&mut ui, "label"), "Label: audit", "{key}");
        assert_eq!(count_text(&mut ui), "1 of 8 issues", "{key}");
        assert_no_pane(&mut ui);
        focus_is(&mut ui, &chip);
        ui.click("board-clear-filters");
    }
}

#[gpui::test]
fn a_cards_label_chip_is_the_tab_stop_right_after_its_epic_chip(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let [first, second] = [&mix.backlog.keys[0], &mix.backlog.keys[1]];
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    ui.tab_to(&card(first));

    let expected = [
        chip_of(first),
        format!("{}-label-0", card(first)),
        card(second),
    ];
    assert_eq!(ui.tab_stops(3), expected.map(Some));
}

#[gpui::test]
fn a_rows_label_chips_are_the_tab_stops_right_after_its_epic_chip(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let [first, second] = [&mix.backlog.keys[0], &mix.backlog.keys[1]];
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    let row = row_of(first);
    ui.tab_to(&row);

    let expected = [
        format!("{row}-epic"),
        format!("{row}-label-0"),
        format!("{row}-label-1"),
        row_of(second),
    ];
    assert_eq!(ui.tab_stops(4), expected.map(Some));
}

fn assert_slash_types_and_escape_leaves(ui: &mut Ui<'_>, body: &str, next: &str) {
    ui.press("/");

    focus_is(ui, "board-filter-text");
    assert_eq!(ui.filter_value(), "");

    ui.type_text("case");
    ui.press("escape");

    focus_is(ui, body);
    assert_eq!(ui.filter_value(), "case");
    assert_no_pane(ui);

    ui.press("tab");

    focus_is(ui, next);
}

#[gpui::test]
fn slash_focuses_the_box_and_escape_leaves_it_for_the_body_on_all_three_views(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = filter_world();
    let kanban = kanban_filter_mix(&fake);
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_slash_types_and_escape_leaves(&mut ui, "board", &card(&mix.backlog.keys[0]));

    ui.click("board-clear-filters");
    show_backlog_tab(&mut ui);
    assert_slash_types_and_escape_leaves(&mut ui, "backlog", SPRINT_14);

    ui.click("project-CASE1");
    ui.show_board("CASE1");
    await_loaded(&mut ui);
    show_backlog_tab(&mut ui);
    assert_slash_types_and_escape_leaves(&mut ui, "backlog", &row_of(&kanban.backlog[0]));
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn tab_after_escape_reaches_the_first_card_and_row_of_a_wheel_scrolled_view(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let cards = ops_tasks_in(&fake, "OPS", "To Do");
    let rows = ops_tasks_in(&fake, "CASE1", "Backlog");
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    ui.resize(1200., 500.);

    ui.wheel("board-column-0", 0., 2_000.);
    assert!(!ui.shown(&card(&cards[0])), "the column did not scroll");
    ui.press("/");
    ui.press("escape");
    ui.press("tab");
    focus_is(&mut ui, &card(&cards[0]));

    ui.click("project-CASE1");
    ui.show_board("CASE1");
    await_loaded(&mut ui);
    ui.show_backlog();
    await_backlog(&mut ui);
    ui.wheel("backlog-rows", 0., 2_000.);
    assert!(!ui.shown(&row_of(&rows[0])), "the rows did not scroll");
    ui.press("/");
    ui.press("escape");
    ui.press("tab");
    focus_is(&mut ui, &row_of(&rows[0]));
}

fn ops_tasks_in(fake: &FakeJira, project: &str, status: &str) -> Vec<String> {
    fake.with_world(|world| world.remove_project_issues(project));
    (1..=30)
        .map(|at| add_issue(fake, project, "Task", &format!("Long list {at}"), status))
        .collect()
}

fn assert_the_box_keeps_the_keys(ui: &mut Ui<'_>, key: &str, body: &str) {
    let sent = ui.rig.jira.requests().len();
    ui.press("/");
    focus_is(ui, "board-filter-text");

    for pressed in NAVIGATION_KEYS {
        ui.press(pressed);

        assert_eq!(
            ui.focused_id().as_deref(),
            Some("board-filter-text"),
            "{pressed}"
        );
        assert_eq!(ui.pane_key().as_deref(), Some(key), "{pressed}");
        none(ui.find("prop-list-search"));
    }
    assert_eq!(ui.filter_value(), "hjklxm");

    ui.press("escape");

    focus_is(ui, body);
    assert_eq!(ui.filter_value(), "hjklxm");
    assert_issue_pane(ui, key);
    assert_eq!(ui.rig.jira.requests().len(), sent);
}

fn assert_the_search_box_keeps_the_keys(ui: &mut Ui<'_>, key: &str) {
    let sent = ui.rig.jira.requests().len();
    open_pill(ui, "label");
    focus_is(ui, "board-pill-label-search");

    for pressed in NAVIGATION_KEYS {
        ui.press(pressed);

        assert_eq!(
            ui.focused_id().as_deref(),
            Some("board-pill-label-search"),
            "{pressed}"
        );
        assert_eq!(ui.pane_key().as_deref(), Some(key), "{pressed}");
        none(ui.find("prop-list-search"));
    }
    assert_eq!(ui.pill_search_value(), "hjklxm");

    ui.press("escape");

    none(ui.find("board-pill-label-search"));
    focus_is(ui, "board-pill-label");
    assert_issue_pane(ui, key);
    assert_eq!(ui.rig.jira.requests().len(), sent);
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn the_box_and_a_pickers_search_keep_the_navigation_keys_and_escape_keeps_the_pane(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = filter_world();
    let bare = &mix.backlog.keys[1];
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    ui.pointer_click_id(&card(bare));
    assert_issue_pane(&mut ui, bare);

    assert_the_box_keeps_the_keys(&mut ui, bare, "board");
    type_in_the_box(&mut ui, "");
    ui.press("escape");
    assert_the_search_box_keeps_the_keys(&mut ui, bare);

    ui.press("escape");
    assert_no_pane(&mut ui);
    show_backlog_tab(&mut ui);
    ui.pointer_click_id(&row_of(bare));
    assert_issue_pane(&mut ui, bare);

    assert_the_box_keeps_the_keys(&mut ui, bare, "backlog");
    type_in_the_box(&mut ui, "");
    ui.press("escape");
    assert_the_search_box_keeps_the_keys(&mut ui, bare);
}

#[gpui::test]
fn the_keyboard_alone_moves_and_ticks_the_values_of_a_pill_on_board_and_backlog(
    cx: &mut TestAppContext,
) {
    let (fake, _) = filter_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    for (tab, full) in [("board", "5 issues"), ("backlog", "8 issues")] {
        ui.click(&format!("board-tab-{tab}"));
        if tab == "backlog" {
            await_backlog(&mut ui);
        }
        ui.tab_to("board-pill-priority");
        ui.activate("enter");
        focus_is(&mut ui, "board-pill-priority-search");
        assert_named(&mut ui);
        let values: Vec<String> = ui
            .by_role("board-filters", Role::CheckBox)
            .into_iter()
            .map(|node| node.id)
            .collect();
        let marked = |ui: &mut Ui<'_>| ui.node("board-pill-priority-list").active_descendant;
        assert_eq!(marked(&mut ui).as_ref(), Some(&values[0]), "{tab}");

        ui.press("down");
        assert_eq!(marked(&mut ui).as_ref(), Some(&values[1]), "{tab}");
        ui.press("up");
        assert_eq!(marked(&mut ui).as_ref(), Some(&values[0]), "{tab}");
        ui.press("enter");
        assert!(ui.node(&values[0]).selected, "{tab}");
        assert_ne!(count_text(&mut ui), full, "{tab}");

        ui.tab_to(&values[1]);
        assert_eq!(marked(&mut ui).as_ref(), Some(&values[1]), "{tab}");
        ui.activate("space");
        assert!(ui.node(&values[1]).selected, "{tab}");
        ui.press("up");
        focus_is(&mut ui, &values[0]);
        ui.activate("space");
        assert!(!ui.node(&values[0]).selected, "{tab}");

        ui.press("escape");
        focus_is(&mut ui, "board-pill-priority");
        ui.click("board-clear-filters");
        assert_eq!(count_text(&mut ui), full, "{tab}");
    }
}

fn highlight(ui: &mut Ui<'_>) -> Option<String> {
    ui.node("board-pill-label-list").active_descendant
}

fn ticked_labels(ui: &mut Ui<'_>) -> Vec<String> {
    ui.by_role("board-filters", Role::CheckBox)
        .into_iter()
        .filter(|node| node.selected)
        .map(|node| node.id)
        .collect()
}

fn assert_an_open_list_swallows_the_move_keys(ui: &mut Ui<'_>, key: &str) {
    open_pill(ui, "label");
    let value = value_id(ui, "label", "audit");
    for stop in [
        value.as_str(),
        "board-pill-label",
        "board-pill-label-mode-any",
    ] {
        ui.focus_node(stop);
        let marked = highlight(ui);
        let drawn = (drawn_cards(ui), listed_rows(&ui.nodes()));
        let sent = ui.rig.jira.requests().len();
        for pressed in [
            "h",
            "l",
            "x",
            "m",
            "shift-up",
            "shift-down",
            "shift-left",
            "shift-right",
        ] {
            ui.press(pressed);

            let at = format!("{pressed} on {stop}");
            assert_eq!(ui.focused_id().as_deref(), Some(stop), "{at}");
            assert_eq!(highlight(ui), marked, "{at}");
            assert_eq!((drawn_cards(ui), listed_rows(&ui.nodes())), drawn, "{at}");
            assert_eq!(ticked_labels(ui), Vec::<String>::new(), "{at}");
            assert_eq!(ui.pane_key().as_deref(), Some(key), "{at}");
            none(ui.find("prop-list-search"));
            none(ui.find("create-submit"));
            assert_eq!(ui.rig.jira.requests().len(), sent, "{at}");
        }
    }

    ui.press("escape");

    none(ui.find("board-pill-label-list"));
    focus_is(ui, "board-pill-label");
    assert_issue_pane(ui, key);

    ui.press("l");
    ui.await_has("prop-list-search");
    some(ui.find("prop-list-search"));
    ui.press("escape");
    assert_issue_pane(ui, key);
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn an_open_pill_list_moves_and_opens_nothing_on_h_l_x_m_and_shift_arrows(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let bare = &mix.backlog.keys[1];
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    ui.pointer_click_id(&card(bare));
    assert_issue_pane(&mut ui, bare);

    assert_an_open_list_swallows_the_move_keys(&mut ui, bare);

    ui.press("escape");
    assert_no_pane(&mut ui);
    show_backlog_tab(&mut ui);
    ui.pointer_click_id(&row_of(bare));
    assert_issue_pane(&mut ui, bare);

    assert_an_open_list_swallows_the_move_keys(&mut ui, bare);
}

fn assert_operable_and_narrowing_nothing(ui: &mut Ui<'_>, empty: &[(&str, &str)]) {
    assert_eq!(count_text(ui), "0 issues");
    none(ui.find("board-clear-filters"));
    ui.press("/");
    ui.type_text("login");
    ui.press("escape");
    tick(ui, "label", "No label");

    assert_eq!(ui.filter_value(), "login");
    assert_eq!(pill_label(ui, "label"), "Label: No label");
    assert_eq!(count_text(ui), "0 issues");
    none(
        ui.within("board-filters")
            .into_iter()
            .filter(|node| node.disabled),
    );
    for (id, line) in empty {
        assert_eq!(ui.label(id), *line);
    }
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.contains("-no-match")),
    );

    ui.click("board-clear-filters");

    assert_eq!(ui.filter_value(), "");
    assert_eq!(pill_labels(ui), IDLE_PILLS);
    none(ui.find("board-clear-filters"));
}

#[gpui::test]
fn an_empty_board_keeps_its_message_under_an_operable_bar(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_operable_and_narrowing_nothing(&mut ui, &[("board-empty", SPRINT_EMPTY)]);
}

#[gpui::test]
fn an_empty_kanban_backlog_keeps_its_message_under_an_operable_bar(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    kanban_empty(&fake);
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    assert_operable_and_narrowing_nothing(&mut ui, &[("backlog-empty", KANBAN_EMPTY)]);
}

#[gpui::test]
fn empty_scrum_sections_keep_their_own_lines_under_an_operable_bar(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.remove_project_issues("CASE"));
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    assert_operable_and_narrowing_nothing(
        &mut ui,
        &[
            ("backlog-sprint-14-empty", "No issues in Sprint 14 yet"),
            ("backlog-sprint-15-empty", "No issues in Sprint 15 yet"),
            ("backlog-sprint-16-empty", "No issues in Sprint 16 yet"),
            ("backlog-section-empty", "Every open issue is in a sprint"),
        ],
    );
}

#[gpui::test]
fn the_cached_board_narrows_during_a_refresh_and_under_its_failure(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    let held = fake.hold(Call::Boards);
    ui.click("refresh");
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);

    choose(&mut ui, "Story");

    assert_eq!(
        four_columns(&mut ui),
        [vec![keys[0].clone()], vec![keys[3].clone()], vec![], vec![]]
    );
    assert_eq!(count_text(&mut ui), "2 of 5 issues");
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);

    held.release();
    await_loaded(&mut ui);
    fake.refuse_next(Call::Sprints, 500);
    refresh(&mut ui);
    some(ui.find("board-error"));

    ui.press("/");
    ui.type_text("queue");
    ui.press("escape");
    tick(&mut ui, "label", "intake");

    assert_eq!(
        four_columns(&mut ui),
        [vec![keys[0].clone()], vec![], vec![], vec![]]
    );
    assert_eq!(count_text(&mut ui), "1 of 5 issues");
    some(ui.find("board-error"));
}

#[gpui::test]
fn a_project_with_no_board_draws_no_bar_and_no_count(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    set_boards(&fake, "CASE1", Vec::new());
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    some(ui.find("board-none"));

    assert_no_bar(&mut ui);
    let before = ui.focused_id();
    ui.press("/");
    assert_eq!(ui.focused_id(), before);
    assert_no_bar(&mut ui);
}

#[gpui::test]
fn a_board_with_no_active_sprint_draws_no_bar_and_backlog_keeps_the_filters(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = filter_world();
    backlog_shape(&fake, &mix.backlog, BacklogShape::NoActive);
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    choose(&mut ui, "Story");
    assert_eq!(count_text(&mut ui), "3 of 7 issues");

    show_board_tab(&mut ui);

    some(ui.find("board-no-sprint"));
    assert_no_bar(&mut ui);

    show_backlog_tab(&mut ui);

    assert!(ui.node(&format!("board-type-{}", CASE_TYPES[1])).selected);
    assert_eq!(count_text(&mut ui), "3 of 7 issues");
    ui.tab_to("board-count");
    assert_eq!(jql_text(&mut ui), BACKLOG_STORY_JQL);
}

#[gpui::test]
fn a_bar_that_leaves_with_the_sprint_hands_its_focus_to_the_body(cx: &mut TestAppContext) {
    let (fake, _) = filter_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    ui.press("/");
    focus_is(&mut ui, "board-filter-text");
    close_first_sprint(&fake);

    refresh(&mut ui);

    some(ui.find("board-no-sprint"));
    assert_no_bar(&mut ui);
    focus_is(&mut ui, "board");
}

fn assert_disabled_with_the_set(ui: &mut Ui<'_>) {
    assert_role(
        ui,
        "board-filters",
        Role::Group,
        "Filters, unavailable while the board loads",
    );
    let controls: Vec<(String, bool)> = ui
        .within("board-filters")
        .into_iter()
        .filter(|node| matches!(node.role, Role::Button | Role::TextInput))
        .map(|node| (node.id, node.disabled))
        .collect();
    let expected: Vec<(String, bool)> = [
        "board-type-all",
        "board-type-10100",
        "board-type-10101",
        "board-type-10102",
        "board-pill-epic",
        "board-pill-label",
        "board-pill-label-remove",
        "board-pill-assignee",
        "board-pill-priority",
        "board-pill-status",
        "board-filter-text",
        "board-clear-filters",
    ]
    .map(|id| (id.to_owned(), true))
    .to_vec();
    assert_eq!(controls, expected);
    assert_eq!(selected_types(ui), ["Bug"]);
    assert_eq!(ui.filter_value(), "login");
    assert_eq!(
        pill_labels(ui),
        ["Epic", "Label: intake", "Assignee", "Priority", "Status"]
    );
    none(ui.find("board-count"));
    none(ui.find("board-count-jql"));

    focus_is(ui, "backlog");
    ui.press("/");
    focus_is(ui, "backlog");
    assert_eq!(ui.filter_value(), "login");
}

fn selected_types(ui: &mut Ui<'_>) -> Vec<String> {
    ui.within("board-filters")
        .into_iter()
        .filter(|node| node.id.starts_with("board-type-") && node.selected)
        .map(|node| node.label)
        .collect()
}

#[gpui::test]
fn a_loading_and_a_failed_backlog_draw_the_set_disabled_then_apply_it(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let login = mix.backlog.keys[1].clone();
    fake.with_world(|world| {
        let issue = world.issue_mut(&login).unwrap();
        "Fix the login button".clone_into(&mut issue.summary);
        issue.labels = vec!["intake".to_owned()];
    });
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    choose(&mut ui, "Bug");
    tick(&mut ui, "label", "intake");
    ui.press("/");
    ui.type_text("login");
    assert_eq!(count_text(&mut ui), "1 of 5 issues");
    fake.refuse_next(Call::BoardBacklog, 500);
    let held = fake.hold(Call::BoardBacklog);

    ui.click("board-tab-backlog");

    some(ui.find("backlog-skeleton"));
    assert_disabled_with_the_set(&mut ui);
    for id in ["board-type-all", "board-pill-label", "board-clear-filters"] {
        assert!(!ui.click_without_settling(id), "{id} can be pressed");
    }

    held.release();
    await_backlog(&mut ui);

    some(ui.find("backlog-error"));
    assert_disabled_with_the_set(&mut ui);

    ui.click("backlog-retry");
    await_backlog(&mut ui);

    none(
        ui.within("board-filters")
            .into_iter()
            .filter(|node| node.disabled),
    );
    assert_role(&mut ui, "board-filters", Role::Group, strings::FILTERS);
    assert_eq!(count_text(&mut ui), "1 of 8 issues");
    assert_eq!(section_rows(&mut ui), sections([&[&login], &[], &[], &[]]));
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_board_with_no_matching_card_shows_the_line_under_its_headers_and_clears(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = filter_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    for by in ["pointer", "keyboard"] {
        type_in_the_box(&mut ui, "no card holds this");

        assert_no_match(&mut ui, "board-no-match", BOARD_NO_MATCH);
        assert_eq!(
            column_headers(&mut ui),
            case_headers(["0 of 3", "0 of 1", "0", "0 of 1"])
        );
        assert_eq!(drawn_cards(&mut ui), Vec::<String>::new());
        assert_eq!(count_text(&mut ui), "0 of 5 issues");
        none(ui.find("board-empty"));
        assert!(
            ui.bounds("board-no-match").top() >= ui.bounds("board-column-0-count").bottom(),
            "{by}"
        );

        if by == "pointer" {
            ui.pointer_click_id("board-no-match-clear");
        } else {
            ui.tab_to("board-no-match-clear");
            ui.activate("enter");
        }

        assert_no_line(&mut ui, "board-no-match");
        assert_eq!(
            four_columns(&mut ui),
            sprint_columns(&mix.backlog.keys),
            "{by}"
        );
        assert_eq!(column_headers(&mut ui), case_headers(["3", "1", "0", "1"]));
        assert_eq!(ui.filter_value(), "");
        none(ui.find("board-clear-filters"));
        focus_is(&mut ui, "board-pill-epic");
    }
}

#[gpui::test]
fn a_board_with_no_loaded_card_shows_no_filtered_line(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    type_in_the_box(&mut ui, "no card holds this");

    assert_no_line(&mut ui, "board-no-match");
    assert_eq!(ui.label("board-empty"), SPRINT_EMPTY);
    assert_eq!(column_headers(&mut ui), case_headers(["0", "0", "0", "0"]));
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn scrum_sections_narrow_and_show_the_filtered_line_with_its_clear_button(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.click(SPRINT_15);

    choose(&mut ui, "Story");

    for (head, counts) in [
        (SPRINT_14, ["1", "1", "0", "2 of 5 issues"]),
        (SPRINT_15, ["1", "0", "0", "1 of 2 issues"]),
        (SPRINT_16, ["0", "0", "0", "0 issues"]),
        (UNPLANNED, ["0", "0", "0", "0 of 1 issue"]),
    ] {
        assert_eq!(section_counts(&mut ui, head), counts, "{head}");
    }
    assert_eq!(
        section_rows(&mut ui),
        sections([&[&keys[0], &keys[3]], &[], &[], &[]])
    );
    assert_eq!(ui.node(SPRINT_15).expanded, Some(false));
    assert_eq!(
        ui.label("backlog-sprint-16-empty"),
        "No issues in Sprint 16 yet"
    );
    assert_no_match(&mut ui, "backlog-section-no-match", SECTION_NO_MATCH);
    for head in [SPRINT_14, SPRINT_15, SPRINT_16] {
        assert_no_line(&mut ui, &format!("{head}-no-match"));
    }
    assert_named(&mut ui);

    ui.pointer_click_id("backlog-section-no-match-clear");

    assert_no_line(&mut ui, "backlog-section-no-match");
    assert_eq!(
        section_texts(&mut ui),
        ["5 issues", "2 issues", "0 issues", "1 issue"]
    );
    assert_eq!(ui.node(SPRINT_15).expanded, Some(false));
    none(ui.find("board-clear-filters"));
    focus_is(&mut ui, "board-pill-epic");

    type_in_the_box(&mut ui, "no row holds this");

    assert_no_match(&mut ui, "backlog-sprint-14-no-match", SECTION_NO_MATCH);
    assert_no_match(&mut ui, "backlog-section-no-match", SECTION_NO_MATCH);
    assert_no_line(&mut ui, "backlog-sprint-15-no-match");
    assert_no_line(&mut ui, "backlog-sprint-16-no-match");
    assert_named(&mut ui);

    ui.tab_to("backlog-sprint-14-no-match-clear");
    ui.activate("enter");

    assert_no_line(&mut ui, "backlog-sprint-14-no-match");
    assert_eq!(
        section_rows(&mut ui)[0],
        (SPRINT_14.to_owned(), keys[..5].to_vec())
    );
    assert_eq!(ui.filter_value(), "");
    focus_is(&mut ui, "board-pill-epic");
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_kanban_backlog_narrows_its_rows_and_shows_the_filtered_line_with_its_clear_button(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = kanban_filter_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");
    assert_eq!(ui.label("backlog-kanban-line"), THREE_ROWS);

    choose(&mut ui, "Bug");

    assert_eq!(listed_rows(&ui.nodes()), [mix.backlog[1].clone()]);
    assert_eq!(ui.label("backlog-kanban-line"), ONE_ROW);
    assert_eq!(count_text(&mut ui), "1 of 3 issues");
    assert_no_line(&mut ui, "backlog-no-match");

    tick(&mut ui, "label", "intake");

    assert_eq!(listed_rows(&ui.nodes()), Vec::<String>::new());
    none(ui.find("backlog-kanban-line"));
    assert_no_match(&mut ui, "backlog-no-match", KANBAN_NO_MATCH);
    assert_eq!(count_text(&mut ui), "0 of 3 issues");
    assert_named(&mut ui);

    show_board_tab(&mut ui);

    assert_no_match(&mut ui, "board-no-match", BOARD_NO_MATCH);
    assert_eq!(drawn_cards(&mut ui), Vec::<String>::new());
    assert_eq!(
        column_headers(&mut ui),
        headers(&[("To Do", "0 of 4"), ("In Progress", "0"), ("Done", "0")])
    );
    assert_eq!(count_text(&mut ui), "0 of 4 issues");

    show_backlog_tab(&mut ui);
    ui.pointer_click_id("backlog-no-match-clear");

    assert_no_line(&mut ui, "backlog-no-match");
    assert_eq!(listed_rows(&ui.nodes()), mix.backlog);
    assert_eq!(ui.label("backlog-kanban-line"), THREE_ROWS);
    assert_eq!(count_text(&mut ui), "3 issues");
    assert_eq!(pill_labels(&mut ui), IDLE_PILLS);
    focus_is(&mut ui, "board-pill-epic");
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn the_count_tooltip_opens_by_focus_and_hover_and_escape_closes_it_in_place(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = filter_world();
    let story = &mix.backlog.keys[3];
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    choose(&mut ui, "Story");
    none(ui.find("board-count-jql"));
    assert_role(&mut ui, "board-count", Role::Status, "2 of 5 issues");

    ui.tab_to("board-count");

    assert_role(&mut ui, "board-count-jql", Role::Tooltip, BOARD_STORY_JQL);

    ui.press("escape");

    none(ui.find("board-count-jql"));
    focus_is(&mut ui, "board-count");

    ui.press("tab");
    ui.press("shift-tab");
    focus_is(&mut ui, "board-count");
    assert_eq!(jql_text(&mut ui), BOARD_STORY_JQL);
    ui.press("tab");
    none(ui.find("board-count-jql"));

    ui.hover("board-count");
    assert_eq!(jql_text(&mut ui), BOARD_STORY_JQL);
    ui.leave();
    none(ui.find("board-count-jql"));

    ui.pointer_click_id(&card(story));
    assert_issue_pane(&mut ui, story);
    ui.tab_to("board-count");
    some(ui.find("board-count-jql"));
    ui.press("escape");
    none(ui.find("board-count-jql"));
    focus_is(&mut ui, "board-count");
    assert_issue_pane(&mut ui, story);

    ui.press("escape");
    assert_no_pane(&mut ui);
    show_backlog_tab(&mut ui);
    none(ui.find("board-count-jql"));
    ui.tab_to("board-count");
    assert_role(&mut ui, "board-count-jql", Role::Tooltip, BACKLOG_STORY_JQL);
    ui.press("escape");
    none(ui.find("board-count-jql"));
    focus_is(&mut ui, "board-count");
}

#[gpui::test]
fn a_pill_remove_and_clear_filters_restore_the_board_and_the_backlog_in_every_frame(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    choose(&mut ui, "Story");
    tick(&mut ui, "label", "audit");
    assert_eq!(drawn_cards(&mut ui), [keys[0].clone()]);

    for frame in frames_after(&mut ui, "board-pill-label-remove") {
        assert_eq!(
            support::board::cards_in(&frame),
            [keys[0].clone(), keys[3].clone()]
        );
    }
    assert_eq!(
        column_headers(&mut ui),
        case_headers(["1 of 3", "1 of 1", "0", "0 of 1"])
    );
    assert_eq!(pill_labels(&mut ui), IDLE_PILLS);
    focus_is(&mut ui, "board-pill-label");

    for frame in frames_after(&mut ui, "board-clear-filters") {
        assert_eq!(
            support::board::cards_in(&frame),
            sprint_columns(&mix.backlog.keys).concat()
        );
        assert!(!frame.iter().any(|node| node.id == "board-clear-filters"));
    }
    assert_eq!(column_headers(&mut ui), case_headers(["3", "1", "0", "1"]));
    assert_eq!(count_text(&mut ui), "5 issues");
    focus_is(&mut ui, "board-pill-epic");

    show_backlog_tab(&mut ui);
    choose(&mut ui, "Story");
    tick(&mut ui, "label", "audit");
    assert_eq!(count_text(&mut ui), "1 of 8 issues");

    let story = sections([&[&keys[0], &keys[3]], &[&keys[5]], &[], &[]]);
    for frame in frames_after(&mut ui, "board-pill-label-remove") {
        assert_eq!(support::board::backlog_rows_in(&frame), story);
    }
    assert_eq!(count_text(&mut ui), "3 of 8 issues");
    focus_is(&mut ui, "board-pill-label");

    for frame in frames_after(&mut ui, "board-clear-filters") {
        assert_eq!(support::board::backlog_rows_in(&frame), all_sections(&mix));
        assert!(!frame.iter().any(|node| node.id == "board-clear-filters"));
    }
    assert_eq!(
        section_texts(&mut ui),
        ["5 issues", "2 issues", "0 issues", "1 issue"]
    );
    assert_eq!(count_text(&mut ui), "8 issues");
    focus_is(&mut ui, "board-pill-epic");
}

#[gpui::test]
fn the_manager_narrows_case_by_story_and_epic_on_both_tabs_and_clears(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let first = &mix.backlog.keys[0];
    let epic = &mix.backlog.epic;
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    let shown = [
        "Epic: Intake v2".to_owned(),
        "Label".to_owned(),
        "Assignee".to_owned(),
        "Priority".to_owned(),
        "Status".to_owned(),
    ];

    choose(&mut ui, "Story");
    tick(&mut ui, "epic", &format!("{epic} Intake v2"));

    assert_eq!(
        section_texts(&mut ui),
        ["1 of 5 issues", "0 of 2 issues", "0 issues", "0 of 1 issue"]
    );
    assert_eq!(section_rows(&mut ui), sections([&[first], &[], &[], &[]]));
    assert_eq!(selected_types(&mut ui), ["Story"]);
    assert_eq!(pill_labels(&mut ui), shown);
    assert_eq!(count_text(&mut ui), "1 of 8 issues");

    show_board_tab(&mut ui);

    assert_eq!(
        column_headers(&mut ui),
        case_headers(["1 of 3", "0 of 1", "0", "0 of 1"])
    );
    assert_eq!(
        four_columns(&mut ui),
        [vec![first.clone()], vec![], vec![], vec![]]
    );
    assert_eq!(count_text(&mut ui), "1 of 5 issues");
    assert_eq!(selected_types(&mut ui), ["Story"]);
    assert_eq!(pill_labels(&mut ui), shown);

    ui.click("board-clear-filters");

    assert_eq!(four_columns(&mut ui), sprint_columns(&mix.backlog.keys));
    assert_eq!(column_headers(&mut ui), case_headers(["3", "1", "0", "1"]));
    assert_eq!(count_text(&mut ui), "5 issues");

    show_backlog_tab(&mut ui);

    assert_eq!(section_rows(&mut ui), all_sections(&mix));
    assert_eq!(count_text(&mut ui), "8 issues");
    assert_eq!(selected_types(&mut ui), ["All types"]);
    assert_eq!(pill_labels(&mut ui), IDLE_PILLS);
}

#[gpui::test]
fn the_box_shows_the_set_of_the_view_in_sight_across_views_and_projects(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let mut ui = Ui::signed_in_with(cx, &fake);
    type_in_the_box(&mut ui, "reassign");
    assert_eq!(ui.rows(), [keys[0].clone()]);

    ui.show_board("CASE");
    await_loaded(&mut ui);

    assert_eq!(ui.filter_value(), "", "board");
    assert_eq!(four_columns(&mut ui), sprint_columns(&mix.backlog.keys));
    type_in_the_box(&mut ui, "queue");

    ui.click("project-CASE-issues");
    assert_eq!(ui.filter_value(), "reassign", "issues");
    assert_eq!(ui.rows(), [keys[0].clone()]);

    ui.show_board("CASE");
    await_loaded(&mut ui);
    assert_eq!(ui.filter_value(), "queue", "board");
    assert_eq!(
        four_columns(&mut ui),
        [vec![keys[0].clone()], vec![], vec![], vec![]]
    );

    show_backlog_tab(&mut ui);
    assert_eq!(ui.filter_value(), "queue", "backlog");
    assert_eq!(count_text(&mut ui), "2 of 8 issues");

    ui.click("project-CASE-issues");
    assert_eq!(ui.filter_value(), "reassign", "issues");

    ui.click("project-CASE1");
    assert_eq!(ui.filter_value(), "", "CASE1 issues");
    ui.show_board("CASE1");
    await_loaded(&mut ui);
    assert_eq!(ui.filter_value(), "", "CASE1 board");
    type_in_the_box(&mut ui, "upload");

    ui.click("project-CASE");
    assert_eq!(ui.filter_value(), "", "CASE issues again");
    ui.show_board("CASE");
    await_loaded(&mut ui);
    assert_eq!(ui.filter_value(), "", "CASE board again");
    assert_eq!(four_columns(&mut ui), sprint_columns(&mix.backlog.keys));
}

fn search_for(ui: &mut Ui<'_>, bar: &str, text: &str) {
    ui.click(&format!("{bar}-pill-label"));
    focus_is(ui, &format!("{bar}-pill-label-search"));
    assert_eq!(ui.pill_search_value(), "", "{bar} opens with old text");
    ui.type_text(text);
    assert_eq!(ui.pill_search_value(), text, "{bar}");
}

#[gpui::test]
fn an_open_pickers_search_shows_the_set_of_the_view_in_sight_across_views_and_projects(
    cx: &mut TestAppContext,
) {
    let (fake, _) = filter_world();
    let _ = kanban_filter_mix(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    search_for(&mut ui, "issues", "int");

    ui.show_board("CASE");
    await_loaded(&mut ui);
    none(ui.find("board-pill-label-list"));
    search_for(&mut ui, "board", "au");
    assert_eq!(
        ui.labels_of("board-filters", Role::CheckBox),
        ["audit, 1 issue"]
    );

    show_backlog_tab(&mut ui);
    none(ui.find("board-pill-label-list"));
    search_for(&mut ui, "board", "urg");
    assert_eq!(
        ui.labels_of("board-filters", Role::CheckBox),
        ["urgent, 1 issue"]
    );

    ui.click("project-CASE-issues");
    none(ui.find("issues-pill-label-list"));
    search_for(&mut ui, "issues", "aud");

    ui.click("project-CASE1");
    ui.show_board("CASE1");
    await_loaded(&mut ui);
    none(ui.find("board-pill-label-list"));
    search_for(&mut ui, "board", "inta");
    assert_eq!(
        ui.labels_of("board-filters", Role::CheckBox),
        ["intake, 1 issue"]
    );
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_card_a_pane_write_unmatches_is_hidden_and_focus_lands_on_the_board(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let moved = &keys[1];
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    tick(&mut ui, "status", "To Do");
    assert_eq!(count_text(&mut ui), "3 of 5 issues");
    ui.pointer_click_id(&card(moved));
    assert_issue_pane(&mut ui, moved);

    ui.focus_node("pane-close");

    assert!(ui.pick("In Progress"));
    await_that(&mut ui, "the card leaving", |ui| !ui.has(&card(moved)));

    assert_eq!(
        four_columns(&mut ui),
        [
            vec![keys[0].clone(), keys[2].clone()],
            vec![],
            vec![],
            vec![]
        ]
    );
    assert_eq!(
        column_headers(&mut ui),
        case_headers(["2 of 2", "0 of 2", "0", "0 of 1"])
    );
    assert_eq!(count_text(&mut ui), "2 of 5 issues");
    assert_issue_pane(&mut ui, moved);
    focus_is(&mut ui, "pane-close");

    ui.press("escape");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, "board");
    ui.press("tab");
    focus_is(&mut ui, &card(&keys[0]));
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_row_a_pane_write_unmatches_is_hidden_and_focus_lands_on_the_backlog(cx: &mut TestAppContext) {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let moved = &keys[1];
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    tick(&mut ui, "status", "To Do");
    assert_eq!(count_text(&mut ui), "5 of 8 issues");
    ui.pointer_click_id(&row_of(moved));
    assert_issue_pane(&mut ui, moved);

    ui.focus_node("pane-close");

    assert!(ui.pick("In Progress"));
    await_that(&mut ui, "the row leaving", |ui| !ui.has(&row_of(moved)));

    assert_eq!(
        section_rows(&mut ui),
        sections([&[&keys[0], &keys[2]], &[&keys[5]], &[], &[&keys[6]]])
    );
    assert_eq!(ui.label("backlog-sprint-14-count"), "2 of 5 issues");
    assert_eq!(count_text(&mut ui), "4 of 8 issues");
    assert_issue_pane(&mut ui, moved);
    focus_is(&mut ui, "pane-close");

    ui.press("escape");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, "backlog");
    ui.press("tab");
    focus_is(&mut ui, SPRINT_14);
}

fn keys_ending_99(fake: &FakeJira, stem: &str) -> Vec<String> {
    let wanted: Vec<String> = std::iter::once(99)
        .chain(990..=999)
        .map(|n| format!("{stem} {n}"))
        .collect();
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| wanted.contains(&issue.summary))
            .map(|issue| issue.key.clone())
            .collect()
    })
}

fn type_and_time(ui: &mut Ui<'_>, text: &str) -> Vec<Duration> {
    ui.focus_filter();
    let mut typed = String::new();
    let redraws = text
        .chars()
        .map(|character| {
            typed.push(character);
            ui.timed_keystroke(character, &typed, bar_text_in_snapshot)
        })
        .collect();
    assert_eq!(ui.filter_value(), text);
    ui.settle();
    redraws
}

fn tick_and_time(ui: &mut Ui<'_>, slug: &str, text: &str, counts: [&str; 2]) -> Vec<Duration> {
    open_pill(ui, slug);
    let value = value_id(ui, slug, text);
    let redraws = [true, false]
        .into_iter()
        .zip(counts)
        .map(|(ticked, count)| {
            let taken = ui.timed_click(&value);
            assert_eq!(ui.node(&value).selected, ticked);
            assert_eq!(count_text(ui), count);
            taken
        })
        .collect();
    ui.press("escape");
    redraws
}

fn assert_within_budget(view: &str, typing: &[Duration], ticking: &[Duration]) {
    let slowest = typing.iter().chain(ticking).max().unwrap();
    assert!(
        *slowest < REDRAW_BUDGET,
        "{view}: typing {typing:?}, ticking {ticking:?}"
    );
}

fn assert_a_thousand_redraw_within_the_budget(
    ui: &mut Ui<'_>,
    view: &str,
    text: &str,
    matched: &[String],
    drawn: fn(&mut Ui<'_>) -> Vec<String>,
    [typed_count, ticked_count, full_count]: [&str; 3],
) {
    assert_eq!(count_text(ui), full_count);

    let typing = type_and_time(ui, text);

    assert_eq!(drawn(ui), matched);
    assert_eq!(count_text(ui), typed_count);
    ui.click("board-clear-filters");

    let ticking = tick_and_time(ui, "priority", "Medium", [ticked_count, full_count]);

    assert_within_budget(view, &typing, &ticking);
}

fn drawn_rows(ui: &mut Ui<'_>) -> Vec<String> {
    listed_rows(&ui.nodes())
}

#[gpui::test]
fn typing_and_ticking_on_a_thousand_cards_redraw_within_the_budget(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let matched = keys_ending_99(&fake, "Sprint task");
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_a_thousand_redraw_within_the_budget(
        &mut ui,
        "board",
        "task 99",
        &matched,
        drawn_cards,
        [
            "11 of 1,000+ issues",
            "1,000 of 1,000+ issues",
            "1,000+ issues",
        ],
    );
}

#[gpui::test]
fn typing_and_ticking_on_a_thousand_scrum_rows_redraw_within_the_budget(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let matched = keys_ending_99(&fake, "Sprint task");
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    assert_eq!(ui.label("backlog-sprint-14-count"), "1,000+ issues");

    assert_a_thousand_redraw_within_the_budget(
        &mut ui,
        "scrum backlog",
        "task 99",
        &matched,
        drawn_rows,
        [
            "11 of 1,007+ issues",
            "1,002 of 1,007+ issues",
            "1,007+ issues",
        ],
    );
}

#[gpui::test]
fn typing_and_ticking_on_a_thousand_kanban_rows_redraw_within_the_budget(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let matched = keys_ending_99(&fake, "Waiting issue");
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");

    assert_a_thousand_redraw_within_the_budget(
        &mut ui,
        "kanban backlog",
        "issue 99",
        &matched,
        drawn_rows,
        [
            "11 of 1,000+ issues",
            "1,000 of 1,000+ issues",
            "1,000+ issues",
        ],
    );
}
