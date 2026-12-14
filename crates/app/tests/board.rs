#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Bounds, Pixels, Role, TestAppContext, px};
use j4m_app::strings;
use j4m_core::copy;
use j4m_core::test_support::{MachineTime, budget_guard};
use jira_api::local_jira::{BoardDef, Call, FakeJira};
use jira_api::scenario;
use jira_api::scenario::{add_issue, rich_card, set_boards, set_status};
use jira_api::world::plain_document;
use support::board::{
    SERVER_ERROR, adopt, assert_browser_button_opens, assert_cards_and_chips_are_stops,
    assert_epic_pane, assert_failed, assert_issue_pane, assert_kept_board_in_every_frame,
    assert_loading, assert_no_pane, await_loaded, await_that, board_content, calls_sent, card,
    card_keys, cards_in, chip_of, column_headers, counted, drawn_cards, frames_after, headers,
    pane_reads, parts_of, rank_world, refresh, retry_twice_with_the_board_list_held,
    signed_in_to_board,
};
use support::board_filters::{CASE1_TYPES, bar_stops};
use support::epics::{assert_role, focus_is};
use support::{Ui, assert_named, choose, created_key, none, some};

mod support;

const CASE1_LINE: &str = "Jira board CASE1 board \u{b7} Kanban";
const CASE1_URL: &str = "https://acme-labs.atlassian.net/browse/CASE1";
const NARROW: f32 = 720.;

struct Chips {
    fake: FakeJira,
    epic: String,
    other: String,
    full: String,
    foreign: String,
    sub_task: String,
    loose: String,
}

fn chips_world() -> Chips {
    let fake = FakeJira::mockup_world();
    let epic = add_issue(&fake, "CASE1", "Epic", "Client portal", "Backlog");
    let story = add_issue(&fake, "CASE1", "Story", "Parent story", "Backlog");
    let other = add_issue(&fake, "CASE", "Epic", "Other platform", "To Do");
    let full = add_issue(&fake, "CASE1", "Story", "Show the case timeline", "To Do");
    let foreign = add_issue(&fake, "CASE1", "Task", "Under another project", "To Do");
    let sub_task = add_issue(&fake, "CASE1", "Sub-task", "A step", "To Do");
    let loose = add_issue(&fake, "CASE1", "Task", "In no epic", "To Do");
    adopt(&fake, &full, &epic);
    adopt(&fake, &foreign, &other);
    adopt(&fake, &sub_task, &story);
    rich_card(&fake, &full);
    fake.with_world(|world| {
        world.issue_mut(&epic).unwrap().description = Some(plain_document("Let clients sign in."));
    });
    Chips {
        fake,
        epic,
        other,
        full,
        foreign,
        sub_task,
        loose,
    }
}

fn walk_world() -> (FakeJira, String) {
    let fake = FakeJira::mockup_world();
    set_status(&fake, "CASE1-1", "To Do");
    let second = add_issue(&fake, "CASE1", "Task", "Second", "To Do");
    add_issue(&fake, "CASE1", "Task", "Third", "In Progress");
    let epic = add_issue(&fake, "CASE1", "Epic", "Client portal", "Backlog");
    adopt(&fake, &second, &epic);
    (fake, epic)
}

fn assert_within(inner: Bounds<Pixels>, outer: Bounds<Pixels>, what: &str) {
    assert!(
        inner.left() >= outer.left()
            && inner.right() <= outer.right()
            && inner.top() >= outer.top()
            && inner.bottom() <= outer.bottom(),
        "{what}: {inner:?} is not inside {outer:?}"
    );
}

fn rank_columns(ui: &mut Ui<'_>) -> [Vec<String>; 3] {
    [0, 1, 2].map(|at| card_keys(ui, at))
}

#[gpui::test]
fn the_board_entry_under_the_current_project_shows_that_projects_board(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.click("project-CASE1");

    ui.show_board("CASE1");
    await_loaded(&mut ui);

    assert_eq!(ui.label("header-project"), "Case Portal CASE1");
    assert_eq!(ui.label("header-view"), "Board");
    assert!(ui.node("project-CASE1-board").selected);
    assert!(!ui.node("project-CASE1-issues").selected);
    assert!(!ui.node("project-CASE1-epics").selected);
    assert_eq!(ui.label("board"), "Board");
    none(ui.within("issues"));
    none(ui.within("epics"));
}

#[gpui::test]
fn the_board_line_follows_the_board_tab_and_leaves_with_the_view(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    let header: Vec<String> = ui.header().into_iter().map(|(id, _)| id).collect();
    assert_eq!(
        header,
        ["header-project", "header-view", "refresh-status", "refresh"]
    );
    assert_eq!(ui.label("board-line"), CASE1_LINE);
    assert!(ui.bounds("board-line").top() >= ui.bounds("header").bottom());
    assert!(ui.bounds("board-line").left() >= ui.bounds("board-tab-backlog").right());
    assert_eq!(ui.ids_labelled("Backlog"), ["board-tab-backlog"]);

    for view in ["project-CASE1-issues", "project-CASE1-epics"] {
        ui.show_board("CASE1");
        await_loaded(&mut ui);
        assert!(ui.has("board-line"), "{view}");

        ui.click(view);

        assert!(!ui.has("board-line"), "{view}");
    }
}

#[gpui::test]
fn the_line_shows_beside_the_skeleton_and_above_a_later_failure(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    let held = fake.hold(Call::BoardConfiguration);
    fake.refuse_next(Call::BoardConfiguration, 500);

    ui.show_board("CASE1");
    await_that(&mut ui, "the board list answer", |ui| ui.has("board-line"));

    assert_eq!(ui.label("board-line"), CASE1_LINE);
    assert_loading(&mut ui);

    held.release();
    await_loaded(&mut ui);

    assert_eq!(ui.label("board-line"), CASE1_LINE);
    assert_failed(&mut ui, SERVER_ERROR);
    assert!(ui.bounds("board-line").bottom() <= ui.bounds("board-error").top());
}

#[gpui::test]
fn a_failed_board_list_shows_no_line_and_no_way_to_the_browser(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    fake.refuse_next(Call::Boards, 500);
    ui.show_board("CASE1");
    await_loaded(&mut ui);

    assert_failed(&mut ui, SERVER_ERROR);
    none(ui.find("board-line"));
    none(ui.find("board-none"));
    none(ui.find("board-open-in-browser"));

    ui.click("board-retry");
    await_loaded(&mut ui);

    assert_eq!(ui.label("board-line"), CASE1_LINE);
    none(ui.find("board-error"));
}

#[gpui::test]
fn several_boards_open_the_first_in_a_picker_and_read_only_it(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    set_boards(
        &fake,
        "CASE1",
        vec![
            BoardDef::new(40, "Team A", "kanban", &[("Team A work", &["Backlog"])]),
            BoardDef::new(41, "Team B", "kanban", &[("Team B work", &["Backlog"])]),
        ],
    );

    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    assert_eq!(
        ui.label("board-picker"),
        copy::board_picker_label("Jira board Team A \u{b7} Kanban")
    );
    none(ui.find("board-line"));
    assert_eq!(column_headers(&mut ui), headers(&[("Team A work", "1")]));
    assert_eq!(card_keys(&mut ui, 0), ["CASE1-1"]);
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.label.contains("Team B")),
    );
    for call in [Call::BoardConfiguration, Call::BoardIssues] {
        let targets: Vec<String> = ui
            .rig
            .requests_of(call)
            .into_iter()
            .map(|request| request.target)
            .collect();
        assert_eq!(targets, ["40"], "{call:?}");
    }
}

#[gpui::test]
fn a_board_with_no_backlog_column_draws_every_column(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();

    let mut ui = signed_in_to_board(cx, &fake, "OPS");

    assert_eq!(
        column_headers(&mut ui),
        headers(&[("To Do", "1"), ("In Progress", "0"), ("Done", "0")])
    );
    assert_eq!(card_keys(&mut ui, 0), ["OPS-1"]);
    let lefts: Vec<Pixels> = (0..3)
        .map(|at| ui.bounds(&format!("board-column-{at}")).left())
        .collect();
    assert!(lefts.is_sorted_by(|a, b| a < b), "{lefts:?}");
}

#[gpui::test]
fn a_card_shows_its_fields_and_a_bare_card_the_unassigned_mark_alone(cx: &mut TestAppContext) {
    let world = chips_world();
    let mut ui = signed_in_to_board(cx, &world.fake, "CASE1");
    let (full, loose) = (card(&world.full), card(&world.loose));

    assert_eq!(
        ui.label(&full),
        format!(
            "{}, Story, Show the case timeline, Highest, Ana Ruiz, ux",
            world.full
        )
    );
    assert_eq!(
        parts_of(&mut ui, &world.full),
        [
            "assignee", "epic", "key", "label-0", "priority", "summary", "type"
        ]
    );
    for (part, text) in [
        ("type", "Story"),
        ("key", world.full.as_str()),
        ("summary", "Show the case timeline"),
        ("priority", "Highest"),
        ("label-0", "Filter by label ux"),
        ("assignee", "A"),
    ] {
        assert_eq!(ui.label(&format!("{full}-{part}")), text, "{part}");
    }
    assert_eq!(
        ui.node(&format!("{full}-assignee")).description.as_deref(),
        Some("Ana Ruiz")
    );
    let chip = ui.node(&chip_of(&world.full));
    assert_eq!(chip.label, copy::open_epic_label(&world.epic));
    assert_eq!(
        chip.description,
        Some(format!("{} Client portal", world.epic))
    );
    let around = ui.bounds(&full);
    for part in parts_of(&mut ui, &world.full) {
        let id = format!("{full}-{part}");
        let drawn = ui.bounds(&id);
        assert!(drawn.size.width > px(0.), "{id} has no width");
        assert_within(drawn, around, &id);
    }

    assert_eq!(
        ui.label(&loose),
        format!("{}, Task, In no epic, Unassigned", world.loose)
    );
    assert_eq!(
        parts_of(&mut ui, &world.loose),
        ["assignee", "key", "summary", "type"]
    );
    assert_eq!(ui.label(&format!("{loose}-assignee")), "Unassigned");
    assert_eq!(ui.node(&format!("{loose}-assignee")).description, None);
}

#[gpui::test]
fn a_card_chip_shows_the_key_and_summary_of_its_epic(cx: &mut TestAppContext) {
    let world = chips_world();
    let mut ui = signed_in_to_board(cx, &world.fake, "CASE1");
    let chip = chip_of(&world.full);

    assert!(ui.shown(&format!("{chip}-summary")), "no summary is drawn");
    assert!(ui.shown(&format!("{chip}-key")), "the chip draws no key");
}

#[gpui::test]
fn a_long_summary_is_cut_on_the_card_and_whole_in_its_label(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let long = format!("{:x<255}", "Show the whole summary ");
    let cut = add_issue(&fake, "CASE1", "Task", &long, "To Do");
    let short = add_issue(&fake, "CASE1", "Task", "Short", "To Do");

    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    assert_eq!(long.chars().count(), 255);
    assert_eq!(
        ui.label(&card(&cut)),
        format!("{cut}, Task, {long}, Unassigned")
    );
    let drawn = ui.bounds(&format!("card-{cut}-summary"));
    let one_line = ui.bounds(&format!("card-{short}-summary"));
    assert_eq!(drawn.size.height, one_line.size.height);
    assert_within(drawn, ui.bounds(&card(&cut)), "the long summary");
    assert_within(
        ui.bounds(&card(&cut)),
        ui.bounds("board-column-0"),
        "the card",
    );
    assert_eq!(
        ui.bounds(&card(&cut)).size.width,
        ui.bounds(&card(&short)).size.width
    );
}

#[gpui::test]
fn long_epic_summaries_are_cut_so_the_chip_and_the_label_stay_on_the_card(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let long = "Client portal for the whole support organisation and its partners";
    let own = add_issue(&fake, "CASE1", "Epic", long, "Backlog");
    let foreign = add_issue(&fake, "OPS", "Epic", long, "Backlog");
    let long_label = "waiting-on-the-external-security-review";
    let cards: Vec<(String, &str)> = [(&own, "web"), (&own, long_label), (&foreign, "web")]
        .into_iter()
        .map(|(epic, label)| {
            let key = add_issue(&fake, "CASE1", "Task", "Under a long epic", "To Do");
            adopt(&fake, &key, epic);
            fake.with_world(|world| {
                world.issue_mut(&key).unwrap().labels = vec![label.to_owned()];
            });
            (key, label)
        })
        .collect();
    let alone = add_issue(&fake, "CASE1", "Task", "In no epic", "To Do");
    fake.with_world(|world| {
        world.issue_mut(&alone).unwrap().labels = vec!["web".to_owned()];
    });

    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    let natural = ui.bounds(&format!("card-{alone}-label-0")).size.width;
    for (key, label) in cards {
        let whole = ui.bounds(&card(&key));
        let chip = ui.bounds(&chip_of(&key));
        let tag = ui.bounds(&format!("card-{key}-label-0"));
        assert_within(chip, whole, &format!("the epic chip of {key}"));
        assert_within(tag, whole, &format!("the label of {key}"));
        assert!(chip.right() <= tag.left(), "{key}: {chip:?} covers {tag:?}");
        assert!(chip.size.width >= px(80.), "{key}: {chip:?}");
        if label == "web" {
            assert_eq!(tag.size.width, natural, "{key}");
        }
    }
}

#[gpui::test]
fn only_a_level_one_parent_makes_a_chip_and_only_this_projects_epic_is_a_stop(
    cx: &mut TestAppContext,
) {
    let world = chips_world();
    let mut ui = signed_in_to_board(cx, &world.fake, "CASE1");

    let opening = ui.node(&chip_of(&world.full));
    assert_eq!(opening.role, Role::Button);
    assert!(opening.handler.is_some());
    let plain = ui.node(&chip_of(&world.foreign));
    assert_eq!(plain.role, Role::Label);
    assert_eq!(plain.label, format!("{} Other platform", world.other));
    assert_eq!(
        plain.description.as_deref(),
        Some(world.other.as_str()),
        "the plain chip names no key"
    );
    assert!(plain.handler.is_none(), "the plain chip can be pressed");
    assert!(plain.focus.is_none(), "the plain chip takes focus");
    none(ui.find(&chip_of(&world.sub_task)));
    none(ui.find(&chip_of(&world.loose)));
    assert!(ui.has(&card(&world.sub_task)));

    ui.tab_to(&card(&world.full));
    let stops = ui.tab_stops(5);

    let expected = [
        chip_of(&world.full),
        format!("{}-label-0", card(&world.full)),
        card(&world.foreign),
        card(&world.sub_task),
        card(&world.loose),
    ];
    assert_eq!(stops, expected.map(Some));
    ui.pointer_click_id(&chip_of(&world.foreign));
    none(ui.find("epic-pane"));
}

#[gpui::test]
fn the_rank_fixture_lists_its_column_in_rank_order(cx: &mut TestAppContext) {
    let fake = rank_world();

    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    assert_eq!(card_keys(&mut ui, 0), ["CASE1-1", "CASE1-2", "CASE1-3"]);
    let tops: Vec<Pixels> = ["CASE1-1", "CASE1-2", "CASE1-3"]
        .iter()
        .map(|key| ui.bounds(&card(key)).top())
        .collect();
    assert!(tops.is_sorted_by(|a, b| a < b), "{tops:?}");
}

fn redraw_times(ui: &mut Ui<'_>) -> Vec<Duration> {
    let mut times: Vec<Duration> = (0..9)
        .map(|_| {
            let start = MachineTime::now();
            ui.redraw();
            start.elapsed()
        })
        .collect();
    times.sort();
    times
}

#[gpui::test]
fn the_cap_fixture_draws_the_first_thousand_cards_and_the_cut_off_end(cx: &mut TestAppContext) {
    let _budget = budget_guard();
    let fake = rank_world();
    scenario::board_cap(&fake);
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    assert_eq!(drawn_cards(&mut ui).len(), 3);
    none(ui.find("board-more"));
    let small = redraw_times(&mut ui);

    ui.click("project-OPS");
    await_loaded(&mut ui);

    let expected: Vec<String> = (1..=1000).map(|at| format!("OPS-{at}")).collect();
    assert_eq!(
        column_headers(&mut ui),
        headers(&[("To Do", "1,000+"), ("In Progress", "0+"), ("Done", "0+")])
    );
    assert_eq!(ui.label("board-end"), copy::cut_off_line(1_000));
    assert_eq!(ui.node("board-end").role, Role::Label);
    let more = ui.node("board-more");
    assert_eq!(more.role, Role::Button);
    assert_eq!(
        more.label,
        copy::load_more_in(copy::ListPlace::Board, 1_000)
    );
    assert!(ui.bounds("board-end").top() >= ui.bounds("board-column-0").bottom());
    none(ui.find("board-cap"));
    let through = ui.scrolled_through("board-column-0", |ui| card_keys(ui, 0));
    assert_eq!(through, expected);
    ui.advance(Duration::from_secs(60));
    let ops_reads = ui
        .rig
        .requests_of(Call::BoardIssues)
        .into_iter()
        .filter(|request| request.target == "3")
        .count();
    assert_eq!(ops_reads, 10);
    let large = redraw_times(&mut ui);
    for (cards, times) in [(3, small), (1000, large)] {
        eprintln!(
            "one redraw of a {cards}-card board: min {:?}, median {:?}, max {:?}",
            times[0],
            times[times.len() / 2],
            times[times.len() - 1]
        );
    }
}

#[gpui::test]
fn a_clicked_card_opens_in_the_pane_and_close_returns_focus_to_it(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    ui.pointer_click_id("card-CASE1-2");

    assert_issue_pane(&mut ui, "CASE1-2");
    assert_eq!(pane_reads(&ui), (vec!["CASE1-2".to_owned()], 1));
    assert!(ui.has("card-CASE1-1"), "the board left");
    assert!(ui.bounds("issue-pane").left() >= ui.bounds("board").right());

    ui.tab_to("pane-open-in-browser");
    ui.pointer_click_id("pane-close");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, "card-CASE1-2");
}

#[gpui::test]
fn enter_on_a_focused_card_opens_it_and_escape_returns_focus_to_it(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.tab_to("card-CASE1-2");
    assert_no_pane(&mut ui);

    ui.activate("enter");

    assert_issue_pane(&mut ui, "CASE1-2");
    assert_eq!(pane_reads(&ui), (vec!["CASE1-2".to_owned()], 1));

    ui.press("escape");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, "card-CASE1-2");

    ui.activate("enter");
    ui.tab_to("pane-close");
    ui.activate("enter");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, "card-CASE1-2");
}

#[gpui::test]
fn a_clicked_chip_opens_the_epic_with_its_children_and_not_its_card(cx: &mut TestAppContext) {
    let world = chips_world();
    let mut ui = signed_in_to_board(cx, &world.fake, "CASE1");

    ui.pointer_click_id(&chip_of(&world.full));

    assert_epic_pane(&mut ui, &world.epic);
    assert_eq!(ui.read_keys(), std::slice::from_ref(&world.epic));
    assert_eq!(ui.label("pane-title"), "Client portal");
    assert_eq!(ui.label("description-block-0"), "Let clients sign in.");
    assert!(ui.has(&format!("epic-child-{}", world.full)));
    assert!(ui.has(&card(&world.full)), "the board left at full width");
    some(ui.find("epic-pane-close"));
    none(ui.find("epic-pane-back"));

    ui.pointer_click_id("epic-pane-close");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, &chip_of(&world.full));
}

#[gpui::test]
fn enter_on_a_focused_chip_opens_the_epic_and_escape_returns_focus_to_it(cx: &mut TestAppContext) {
    let (fake, epic) = walk_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.tab_to("card-CASE1-2-epic");
    assert_no_pane(&mut ui);

    ui.activate("enter");

    assert_epic_pane(&mut ui, &epic);
    assert_eq!(ui.read_keys(), [epic]);

    ui.press("escape");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, "card-CASE1-2-epic");
}

#[gpui::test]
fn at_720_px_a_chips_pane_covers_the_window_with_back_to_board(cx: &mut TestAppContext) {
    let world = chips_world();
    let mut ui = signed_in_to_board(cx, &world.fake, "CASE1");
    ui.resize(NARROW, 800.);
    none(ui.within("sidebar"));
    some(ui.find("sidebar-menu"));
    let chip = chip_of(&world.full);

    ui.click(&chip);

    let child = format!("epic-child-{}", world.full);
    for (pane, close, back, next) in [
        (
            "epic-pane",
            "epic-pane-close",
            "epic-pane-back",
            child.as_str(),
        ),
        ("issue-pane", "pane-close", "pane-back", "pane-epic"),
        ("epic-pane", "epic-pane-close", "epic-pane-back", ""),
    ] {
        assert_eq!(ui.bounds(pane).size.width, px(NARROW), "{pane}");
        let node = ui.node(back);
        assert_eq!(
            (node.role, node.label.as_str()),
            (Role::Button, "Back to board")
        );
        none(ui.find(close));
        none(ui.within("sidebar"));
        if !next.is_empty() {
            ui.click(next);
        }
    }
    ui.tab_to("epic-pane-back");
    ui.activate("enter");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, &chip);
}

#[gpui::test]
fn at_720_px_a_cards_pane_covers_the_board_with_back_to_board(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.resize(NARROW, 800.);

    ui.click("card-CASE1-2");

    assert_issue_pane(&mut ui, "CASE1-2");
    assert_eq!(ui.label("pane-back"), "Back to board");
    none(ui.find("pane-close"));
    none(ui.within("sidebar"));
    some(ui.find("sidebar-menu"));
    assert!(!ui.shown("card-CASE1-2"), "the pane covers the board");
    assert_eq!(ui.bounds("issue-pane").size.width, px(NARROW));

    ui.click("pane-back");

    assert_no_pane(&mut ui);
    none(ui.within("sidebar"));
    some(ui.find("sidebar-menu"));
    focus_is(&mut ui, "card-CASE1-2");

    ui.activate("enter");
    ui.press("escape");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, "card-CASE1-2");
}

fn move_in_pane_to_backlog(ui: &mut Ui<'_>) {
    assert!(ui.pick("Backlog"), "the pane offers no move to Backlog");
    await_that(ui, "the card leaving the board", |ui| {
        !ui.has("card-CASE1-2")
    });
}

#[gpui::test]
fn closing_the_pane_of_a_card_that_left_sends_focus_to_the_board(cx: &mut TestAppContext) {
    for close in ["click", "escape"] {
        let fake = rank_world();
        let mut ui = signed_in_to_board(cx, &fake, "CASE1");
        ui.pointer_click_id("card-CASE1-2");
        move_in_pane_to_backlog(&mut ui);
        assert_issue_pane(&mut ui, "CASE1-2");

        if close == "click" {
            ui.click("pane-close");
        } else {
            ui.press("escape");
        }

        assert_no_pane(&mut ui);
        assert_eq!(ui.focused_id().as_deref(), Some("board"), "{close}");
    }
}

#[gpui::test]
fn closing_an_epic_whose_chip_left_sends_focus_to_the_board(cx: &mut TestAppContext) {
    let (fake, epic) = walk_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.pointer_click_id("card-CASE1-2-epic");
    set_status(&fake, "CASE1-2", "Backlog");
    refresh(&mut ui);
    none(ui.find("card-CASE1-2-epic"));
    assert_epic_pane(&mut ui, &epic);

    ui.press("escape");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, "board");
}

#[gpui::test]
fn a_focused_card_a_refresh_removes_sends_focus_to_the_board(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.tab_to("card-CASE1-2");
    set_status(&fake, "CASE1-2", "Backlog");

    refresh(&mut ui);

    none(ui.find("card-CASE1-2"));
    focus_is(&mut ui, "board");
}

#[gpui::test]
fn a_focused_card_a_refresh_keeps_in_its_column_keeps_the_focus(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.tab_to("card-CASE1-2");
    set_status(&fake, "CASE1-1", "Done");

    refresh(&mut ui);

    assert_eq!(card_keys(&mut ui, 0), ["CASE1-2", "CASE1-3"]);
    focus_is(&mut ui, "card-CASE1-2");
}

#[gpui::test]
fn a_focused_card_a_refresh_moves_to_another_column_keeps_the_focus(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.tab_to("card-CASE1-2");
    set_status(&fake, "CASE1-2", "In Progress");

    refresh(&mut ui);

    assert_eq!(card_keys(&mut ui, 1), ["CASE1-2"]);
    focus_is(&mut ui, "card-CASE1-2");
}

#[gpui::test]
fn closing_the_pane_of_a_card_that_moved_column_returns_focus_to_it(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    ui.pointer_click_id("card-CASE1-2");
    assert!(ui.pick("In Progress"));
    await_that(&mut ui, "the card moving", |ui| {
        card_keys(ui, 1) == ["CASE1-2"]
    });

    ui.press("escape");

    assert_no_pane(&mut ui);
    focus_is(&mut ui, "card-CASE1-2");
}

#[gpui::test]
fn tab_walks_cards_in_column_order_with_each_chip_after_its_card(cx: &mut TestAppContext) {
    let (fake, _) = walk_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    let mut walk: Vec<String> = ["refresh", "board-tab-board", "board-tab-backlog"]
        .map(str::to_owned)
        .to_vec();
    walk.extend(bar_stops(&CASE1_TYPES));
    walk.extend(
        [
            "card-CASE1-1",
            "card-CASE1-2",
            "card-CASE1-2-epic",
            "card-CASE1-3",
            "board-count",
            "project-CASE",
        ]
        .map(str::to_owned),
    );
    let walk: Vec<Option<String>> = walk.into_iter().map(Some).collect();
    ui.tab_to("refresh");

    assert_eq!(ui.tab_stops(walk.len() - 1), walk[1..]);

    let back: Vec<Option<String>> = (1..walk.len())
        .map(|_| {
            ui.press("shift-tab");
            ui.focused_id()
        })
        .collect();
    let reversed: Vec<Option<String>> = walk.iter().rev().skip(1).cloned().collect();
    assert_eq!(back, reversed);
}

#[gpui::test]
fn arrows_and_h_j_k_l_open_nothing_and_send_nothing_on_the_board(cx: &mut TestAppContext) {
    let (fake, _) = walk_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    let cards = drawn_cards(&mut ui);
    let sent = ui.rig.jira.requests().len();

    for focused in [None, Some("card-CASE1-2")] {
        if let Some(id) = focused {
            ui.tab_to(id);
        }
        for key in ["up", "down", "left", "right", "h", "j", "k", "l"] {
            ui.press(key);

            assert_no_pane(&mut ui);
            assert_eq!(drawn_cards(&mut ui), cards, "{key}");
            assert_eq!(ui.rig.jira.requests().len(), sent, "{key}");
        }
    }
}

fn tall_world() -> (FakeJira, String) {
    let fake = FakeJira::mockup_world();
    for at in 2..=20 {
        add_issue(&fake, "OPS", "Task", &format!("Task {at}"), "To Do");
    }
    let done = add_issue(&fake, "OPS", "Task", "Finished", "Done");
    (fake, done)
}

fn tabbed_into_sight(ui: &mut Ui<'_>, key: &str, column: usize) {
    ui.tab_to(&card(key));
    ui.redraw();
    let drawn = ui.bounds(&card(key));
    let column = ui.bounds(&format!("board-column-{column}"));
    assert_within(drawn, column, key);
    assert_within(drawn, ui.bounds("board"), key);
}

#[gpui::test]
fn the_wheel_moves_a_column_or_the_board_along_its_own_axis_alone(cx: &mut TestAppContext) {
    let (fake, _) = tall_world();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    ui.resize(900., 500.);
    let place = |ui: &mut Ui<'_>| {
        (
            ui.bounds("board-column-0").left(),
            ui.bounds("card-OPS-3").top(),
        )
    };
    let (left, top) = place(&mut ui);

    ui.wheel("board-column-0", 0., 120.);

    let (after_down, scrolled) = place(&mut ui);
    assert_eq!(after_down, left, "a vertical wheel moved the columns");
    assert!(scrolled < top, "the column did not scroll");

    ui.wheel("board-column-0", 120., 0.);

    let (across, held) = place(&mut ui);
    assert!(across < left, "the board did not scroll across");
    assert_eq!(held, scrolled, "a horizontal wheel moved the cards");
}

#[gpui::test]
fn a_tabbed_card_cut_off_below_or_beside_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (fake, done) = tall_world();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    ui.resize(900., 500.);
    let board = ui.bounds("board");
    assert!(!ui.shown("card-OPS-20"), "the last card already fits");
    assert!(
        ui.bounds(&card(&done)).right() > board.right(),
        "the third column already fits"
    );

    tabbed_into_sight(&mut ui, "OPS-20", 0);
    tabbed_into_sight(&mut ui, &done, 2);
    assert!(ui.bounds("board-column-0").left() < ui.bounds("board").left());

    for _ in 0..20 {
        ui.press("shift-tab");
    }
    ui.redraw();

    focus_is(&mut ui, "card-OPS-1");
    assert_within(ui.bounds("card-OPS-1"), ui.bounds("board"), "OPS-1");
    assert_within(
        ui.bounds("card-OPS-1"),
        ui.bounds("board-column-0"),
        "OPS-1",
    );
}

#[gpui::test]
fn every_tabbed_card_stays_in_sight_in_a_window_too_short_for_three_cards(cx: &mut TestAppContext) {
    let (fake, _) = tall_world();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    ui.resize(900., 360.);

    for at in 1..=20 {
        tabbed_into_sight(&mut ui, &format!("OPS-{at}"), 0);
    }
    for at in (1..20).rev() {
        ui.press("shift-tab");
        ui.redraw();
        let key = format!("card-OPS-{at}");
        focus_is(&mut ui, &key);
        assert_within(ui.bounds(&key), ui.bounds("board-column-0"), &key);
    }
}

#[gpui::test]
fn a_focused_card_a_refresh_moves_out_of_sight_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (fake, _) = tall_world();
    let mut ui = signed_in_to_board(cx, &fake, "OPS");
    ui.resize(900., 500.);
    tabbed_into_sight(&mut ui, "OPS-1", 0);
    set_status(&fake, "OPS-1", "Done");

    refresh(&mut ui);
    ui.redraw();

    focus_is(&mut ui, "card-OPS-1");
    assert_within(ui.bounds("card-OPS-1"), ui.bounds("board"), "OPS-1");
}

#[gpui::test]
fn the_skeleton_shows_until_the_columns_answer_and_the_end_until_every_page_answered(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    scenario::with_open_issues(&fake, "OPS", 101);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-OPS");
    let list = fake.hold(Call::Boards);

    for frame in frames_after(&mut ui, "project-OPS-board") {
        assert_eq!(board_content(&frame), ["board-skeleton"]);
    }
    assert_loading(&mut ui);

    let first = fake.hold(Call::BoardIssues);
    list.release();
    await_that(&mut ui, "the first page request", |ui| {
        ui.rig.requests_of(Call::BoardIssues).len() == 1
    });
    none(ui.find("board-skeleton"));
    assert_eq!(
        column_headers(&mut ui),
        headers(&[
            ("To Do", "\u{2014}"),
            ("In Progress", "\u{2014}"),
            ("Done", "\u{2014}")
        ])
    );
    none(drawn_cards(&mut ui));
    assert_eq!(ui.node("board-column-0-count").role, Role::Label);
    assert_eq!(ui.label("board-more"), copy::LOADING);

    let second = fake.hold(Call::BoardIssues);
    first.release();
    await_that(&mut ui, "the second page request", |ui| {
        ui.rig.requests_of(Call::BoardIssues).len() == 2
    });
    none(ui.find("board-skeleton"));
    assert_eq!(
        column_headers(&mut ui),
        headers(&[("To Do", "100+"), ("In Progress", "0+"), ("Done", "0+")])
    );
    some(drawn_cards(&mut ui));
    assert_eq!(ui.node("board-column-0-count").role, Role::Label);
    assert_eq!(ui.label("board-more"), copy::LOADING);

    second.release();
    await_loaded(&mut ui);

    none(ui.find("board-skeleton"));
    none(ui.find("board-more"));
    none(ui.find("board-end"));
    assert_eq!(column_headers(&mut ui).len(), 3);
    assert_eq!(counted(&mut ui), 101);
    assert_eq!(ui.node("board-column-0-count").role, Role::Status);
}

fn assert_empty_board(ui: &mut Ui<'_>, names: &[&str]) {
    let expected: Vec<(&str, &str)> = names.iter().map(|name| (*name, "0")).collect();
    assert_eq!(column_headers(ui), headers(&expected));
    none(drawn_cards(ui));
    assert_eq!(ui.label("board-empty"), "No issue is in a board column yet");
    let line = ui.bounds("board-empty");
    for at in 0..names.len() {
        let header = ui.bounds(&format!("board-column-{at}-header"));
        assert!(line.top() >= header.bottom(), "{line:?} {header:?}");
    }
}

#[gpui::test]
fn a_board_with_no_card_shows_every_header_at_zero_and_the_empty_line(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    set_boards(
        &fake,
        "CASE",
        vec![BoardDef::new(
            40,
            "Unmapped",
            "kanban",
            &[("Done", &["Done"])],
        )],
    );
    fake.with_world(|world| {
        world.remove_project_issues("CASE");
        world.remove_project_issues("OPS");
    });
    add_issue(&fake, "CASE", "Task", "In no column", "In Review");

    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_empty_board(&mut ui, &["Done"]);
    for (project, names) in [
        ("CASE1", ["To Do", "In Progress", "Done"]),
        ("OPS", ["To Do", "In Progress", "Done"]),
    ] {
        ui.click(&format!("project-{project}"));
        await_loaded(&mut ui);
        assert_empty_board(&mut ui, &names);
    }

    add_issue(&fake, "OPS", "Task", "The first card", "Done");
    refresh(&mut ui);

    assert_eq!(drawn_cards(&mut ui).len(), 1);
    none(ui.find("board-empty"));
}

#[gpui::test]
fn an_empty_column_among_full_ones_has_a_body_with_the_drop_line_alone(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();

    let mut ui = signed_in_to_board(cx, &fake, "OPS");

    assert_eq!(
        column_headers(&mut ui),
        headers(&[("To Do", "1"), ("In Progress", "0"), ("Done", "0")])
    );
    assert_eq!(card_keys(&mut ui, 0), ["OPS-1"]);
    let board: Vec<String> = ui
        .within("board")
        .into_iter()
        .filter(|node| !node.scope.iter().any(|entry| entry == "board-column-0"))
        .map(|node| node.id)
        .collect();
    let from = board.iter().position(|id| id == "board-column-0").unwrap();
    assert_eq!(
        board[from + 1..],
        [
            "board-column-1-header",
            "board-column-1-count",
            "board-column-1-cards",
            "board-column-1-drop",
            "board-column-1",
            "board-column-2-header",
            "board-column-2-count",
            "board-column-2-cards",
            "board-column-2-drop",
            "board-column-2",
        ]
    );
    assert_eq!(ui.drop_lines(), [1, 2]);
    none(ui.find("board-empty"));
}

#[gpui::test]
fn no_board_offers_the_projects_jira_page(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    set_boards(&fake, "CASE1", Vec::new());

    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    assert_eq!(ui.label("board-none"), "This project has no board.");
    none(board_content(&ui.nodes()));
    none(ui.find("board-line"));
    none(ui.find("board-empty"));
    assert_browser_button_opens(&mut ui, CASE1_URL);
}

#[gpui::test]
fn try_again_without_a_kept_board_shows_the_skeleton_and_reads_from_the_list(
    cx: &mut TestAppContext,
) {
    let fake = rank_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    fake.refuse_next(Call::BoardConfiguration, 500);
    ui.show_board("CASE1");
    let list = retry_twice_with_the_board_list_held(&mut ui, &fake, Call::BoardConfiguration);

    list.release();
    await_loaded(&mut ui);

    assert_eq!(
        calls_sent(&ui),
        [Call::Boards, Call::BoardConfiguration, Call::BoardIssues]
    );
    assert_eq!(card_keys(&mut ui, 0), ["CASE1-1", "CASE1-2", "CASE1-3"]);
    none(ui.find("board-error"));
}

#[gpui::test]
fn a_revisit_shows_the_kept_board_at_once_and_refreshes_it(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    let kept = rank_columns(&mut ui);
    ui.click("project-CASE1-issues");
    let first = fake.hold(Call::BoardIssues);
    set_status(&fake, "CASE1-2", "In Progress");

    assert_kept_board_in_every_frame(&mut ui, "project-CASE1-board", &kept[0], CASE1_LINE);
    assert_eq!(rank_columns(&mut ui), kept);
    assert_eq!(ui.label("refresh-status"), "Refreshing\u{2026}");

    first.release();
    await_loaded(&mut ui);

    assert_eq!(card_keys(&mut ui, 0), ["CASE1-1", "CASE1-3"]);
    assert_eq!(card_keys(&mut ui, 1), ["CASE1-2"]);
    assert_eq!(ui.label("refresh-status"), "Updated just now");
}

fn assert_banner_over_the_board(ui: &mut Ui<'_>, shown: &[Vec<String>; 3]) {
    let banner = ui.node("board-error");
    assert_eq!(banner.role, Role::Alert);
    assert_eq!(
        banner.label,
        format!("The board could not be loaded. {SERVER_ERROR}")
    );
    assert_eq!(ui.label("board-retry"), strings::TRY_AGAIN);
    assert_eq!(&rank_columns(ui), shown);
    assert_eq!(ui.label("board-line"), CASE1_LINE);
    assert_eq!(ui.label("refresh-status"), "Refresh failed");
    assert!(ui.bounds("board-error").bottom() <= ui.bounds("board-column-0-header").top());
}

#[gpui::test]
fn a_failed_refresh_keeps_the_board_under_the_message(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    set_status(&fake, "CASE1-2", "In Progress");
    fake.refuse_next(Call::BoardConfiguration, 500);

    refresh(&mut ui);

    let shown = rank_columns(&mut ui);
    assert_eq!(shown[0], ["CASE1-1", "CASE1-3"]);
    assert_eq!(shown[1], ["CASE1-2"]);
    assert_banner_over_the_board(&mut ui, &shown);

    for fails in [true, false] {
        if fails {
            fake.refuse_next(Call::BoardConfiguration, 500);
        }
        let list = fake.hold(Call::Boards);

        ui.click("board-retry");

        none(ui.find("board-error"));
        none(ui.find("board-retry"));
        none(ui.find("board-skeleton"));
        assert_eq!(rank_columns(&mut ui), shown);
        assert_eq!(ui.label("refresh-status"), "Refreshing\u{2026}");
        list.release();
        await_loaded(&mut ui);
        if fails {
            assert_banner_over_the_board(&mut ui, &shown);
        }
    }

    none(ui.find("board-error"));
    assert_eq!(ui.label("refresh-status"), "Updated just now");
    assert_eq!(card_keys(&mut ui, 1), ["CASE1-2"]);
}

fn assert_columns_await_their_cards(ui: &mut Ui<'_>) {
    await_that(ui, "the columns", |ui| ui.has("board-column-0"));
    none(ui.find("board-skeleton"));
    none(drawn_cards(ui));
    assert_eq!(ui.label("board-column-0-count"), copy::NO_COUNT);
    assert_eq!(ui.node("board-column-0-count").role, Role::Label);
    assert_eq!(ui.label("board-more"), copy::LOADING);
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
}

#[gpui::test]
fn the_window_answers_while_the_board_loads(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    let held = fake.hold(Call::BoardIssues);
    ui.show_board("CASE1");
    await_that(&mut ui, "the page request", |ui| {
        !ui.rig.requests_of(Call::BoardIssues).is_empty()
    });
    assert_columns_await_their_cards(&mut ui);

    ui.click("project-CASE1-issues");
    assert_eq!(ui.label("header-view"), strings::ISSUES);
    assert_eq!(ui.rows(), ["CASE1-1"]);

    ui.click("project-CASE1-board");
    assert_columns_await_their_cards(&mut ui);

    ui.click("project-OPS");
    assert_eq!(ui.label("header-project"), "Operations OPS");
    assert_eq!(ui.current_projects(), ["OPS"]);
    assert_columns_await_their_cards(&mut ui);

    held.release();
    await_loaded(&mut ui);
    assert_eq!(drawn_cards(&mut ui), ["OPS-1"]);
}

#[gpui::test]
fn every_board_control_has_a_role_a_label_and_a_unique_id(cx: &mut TestAppContext) {
    let (fake, epic) = walk_world();
    adopt(&fake, "CASE1-1", &epic);
    scenario::board_cap(&fake);
    set_boards(&fake, "CASE", Vec::new());
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    assert_named(&mut ui);
    assert_role(&mut ui, "board-line", Role::Label, CASE1_LINE);
    assert_role(&mut ui, "refresh", Role::Button, "Refresh");
    assert_role(&mut ui, "board-column-0", Role::List, "To Do, 2");
    assert_role(&mut ui, "board-column-0-header", Role::Heading, "To Do");
    assert_role(&mut ui, "board-column-0-count", Role::Status, "2");
    assert_cards_and_chips_are_stops(&mut ui, &["CASE1-1", "CASE1-2"], &epic);
    ui.tab_to("card-CASE1-3");

    fake.refuse_next(Call::Boards, 500);
    refresh(&mut ui);
    assert_named(&mut ui);
    assert_role(&mut ui, "board-retry", Role::Button, strings::TRY_AGAIN);

    fake.refuse_next(Call::Boards, 500);
    ui.click("project-OPS");
    await_loaded(&mut ui);
    assert_named(&mut ui);
    assert_failed(&mut ui, SERVER_ERROR);
    assert_role(&mut ui, "board-retry", Role::Button, strings::TRY_AGAIN);

    ui.click("board-retry");
    await_loaded(&mut ui);
    assert_named(&mut ui);
    assert_role(
        &mut ui,
        "board-end",
        Role::Label,
        &copy::cut_off_line(1_000),
    );
    assert_role(
        &mut ui,
        "board-more",
        Role::Button,
        &copy::load_more_in(copy::ListPlace::Board, 1_000),
    );

    ui.click("project-CASE");
    await_loaded(&mut ui);
    assert_named(&mut ui);
    assert_role(
        &mut ui,
        "board-open-in-browser",
        Role::Button,
        strings::OPEN_IN_BROWSER,
    );
}

#[gpui::test]
fn switching_project_never_shows_the_prior_board(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    let kept = rank_columns(&mut ui);
    let late = fake.hold_on(Call::BoardIssues, "2");
    ui.click("refresh");
    await_that(&mut ui, "the refresh page request", |ui| {
        ui.rig.requests_of(Call::BoardIssues).len() == 2
    });
    let list = fake.hold_on(Call::Boards, "OPS");

    for frame in frames_after(&mut ui, "project-OPS") {
        assert_eq!(board_content(&frame), ["board-skeleton"]);
        none(frame.iter().filter(|node| node.id == "board-line"));
        let project = frame.iter().find(|node| node.id == "header-project");
        assert_eq!(project.unwrap().label, "Operations OPS");
    }

    set_status(&fake, "CASE1-2", "Done");
    late.release();
    ui.settle();

    assert_loading(&mut ui);
    none(ui.find("board-line"));
    assert_eq!(ui.label("header-project"), "Operations OPS");

    list.release();
    await_loaded(&mut ui);
    assert_eq!(drawn_cards(&mut ui), ["OPS-1"]);

    let again = fake.hold_on(Call::BoardIssues, "2");
    for frame in frames_after(&mut ui, "project-CASE1") {
        assert_eq!(cards_in(&frame), kept[0]);
        assert!(!frame.iter().any(|node| node.id == "board-skeleton"));
    }
    assert_eq!(rank_columns(&mut ui), kept);
    assert_eq!(ui.label("board-line"), CASE1_LINE);
    again.release();
    await_loaded(&mut ui);
    assert_eq!(card_keys(&mut ui, 0), ["CASE1-1", "CASE1-3"]);
    assert_eq!(card_keys(&mut ui, 2), ["CASE1-2"]);
}

#[gpui::test]
fn an_issue_created_from_the_board_adds_no_card_and_opens_in_issues(cx: &mut TestAppContext) {
    let fake = rank_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    let before = rank_columns(&mut ui);
    let reads = ui.rig.requests_of(Call::BoardIssues).len();

    ui.press("c");
    ui.await_has("create-submit");
    choose(&mut ui, "Task");
    ui.await_has("create-fields");
    ui.type_summary("Raised from the board");
    ui.click("create-submit");
    ui.await_has("message-open");

    let key = created_key(&mut ui);
    assert_eq!(key, "CASE1-4");
    assert_eq!(ui.label("header-view"), "Board");
    assert_eq!(rank_columns(&mut ui), before);
    assert_eq!(ui.rig.requests_of(Call::BoardIssues).len(), reads);

    ui.click("message-open");

    assert_eq!(ui.label("header-view"), strings::ISSUES);
    none(ui.find("board"));
    assert!(ui.rows().contains(&key), "{:?}", ui.rows());
    assert_issue_pane(&mut ui, &key);
}
