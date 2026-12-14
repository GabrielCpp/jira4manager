#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario::{
    add_issue, close_first_sprint, fake_year, in_sprint, set_sprint, sprint_cap,
    sprint_mix_world as mix_world, start_second_sprint, utc_noon,
};
use support::board::{
    CASE_URL, LINE, PLAIN_LINE, SERVER_ERROR, adopt, assert_browser_button_opens,
    assert_cards_and_chips_are_stops, assert_epic_pane, assert_failed, assert_issue_pane,
    assert_kept_board_in_every_frame, assert_loading, assert_no_pane, await_loaded, await_that,
    board_content, calls_sent, card, card_keys, cards_in, chip_of, column_headers, counted,
    drawn_cards, four_columns, frames_after, headers, pane_reads, parts_of, refresh,
    retry_twice_with_the_board_list_held, signed_in_to_board, sprint_columns,
};
use support::board_filters::{CASE_TYPES, bar_stops};
use support::epics::{assert_role, focus_is};
use support::{Ui, assert_named, none, some};

mod support;

const NO_SPRINT: &str = "No sprint is active on this board.";
const SCRUM_READS: [Call; 4] = [
    Call::Boards,
    Call::BoardConfiguration,
    Call::Sprints,
    Call::SprintIssues,
];

fn assert_columns_wait_for_their_cards(ui: &mut Ui<'_>) {
    assert_eq!(ui.node("board-columns").role, Role::Group);
    let counts: Vec<String> = column_headers(ui)
        .into_iter()
        .map(|(_, count)| count)
        .collect();
    assert_eq!(counts, ["\u{2014}"; 4]);
    none(drawn_cards(ui));
    let busy = ui.node("board-more");
    assert_eq!(
        (busy.role, busy.label.as_str()),
        (Role::Button, copy::LOADING)
    );
    assert!(busy.pending);
    for absent in ["board-skeleton", "board-end", "board-failure", "board-cap"] {
        none(ui.find(absent));
    }
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
}

fn mix_headers() -> Vec<(String, String)> {
    headers(&[
        ("To Do", "3"),
        ("In Progress", "1"),
        ("In Review", "0"),
        ("Done", "1"),
    ])
}

fn assert_both_tabs(ui: &mut Ui<'_>, state: &str) {
    assert_role(ui, "board-tab-board", Role::Tab, "Board");
    assert_role(ui, "board-tab-backlog", Role::Tab, "Backlog");
    assert!(ui.node("board-tab-board").selected, "{state}");
    assert!(!ui.node("board-tab-backlog").selected, "{state}");
    none(ui.find("board-tab-backlog-count"));
    assert_eq!(ui.label("header-view"), "Board", "{state}");
}

fn assert_sprint_ends_in_the_tab_row(ui: &mut Ui<'_>) {
    let sprint = ui.bounds("board-line-sprint");
    let header = ui.bounds("header");
    let refresh = ui.bounds("refresh");
    assert!(sprint.top() >= header.bottom(), "{sprint:?}");
    assert!(
        sprint.left() >= ui.bounds("board-tab-backlog").right(),
        "{sprint:?}"
    );
    assert!(sprint.right() <= header.right(), "{sprint:?} {header:?}");
    assert!(refresh.right() <= header.right(), "{refresh:?} {header:?}");
}

fn assert_no_sprint(ui: &mut Ui<'_>) {
    let message = ui.node("board-no-sprint");
    assert_eq!(
        (message.role, message.label.as_str()),
        (Role::Status, NO_SPRINT)
    );
    assert_role(
        ui,
        "board-open-in-browser",
        Role::Button,
        strings::OPEN_IN_BROWSER,
    );
    assert_eq!(board_content(&ui.nodes()), Vec::<String>::new());
    none(ui.find("board-empty"));
    none(ui.find("board-cap"));
    assert_eq!(ui.label("board-line"), PLAIN_LINE);
}

#[gpui::test]
fn a_scrum_board_draws_the_active_sprints_cards_in_the_boards_columns(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();

    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_eq!(column_headers(&mut ui), mix_headers());
    assert_eq!(four_columns(&mut ui), sprint_columns(&mix.keys));
    assert_eq!(ui.label("board-line"), LINE);
    for absent in ["board-scrum", "board-no-sprint", "board-empty", "board-cap"] {
        none(ui.find(absent));
    }
    for key in [&mix.keys[5], &mix.keys[6], &mix.epic] {
        none(ui.find(&card(key)));
    }
    none(ui.ids_labelled("Scrum boards show their cards in a later release."));
}

#[gpui::test]
fn a_scrum_card_shows_its_fields_chip_and_first_label(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    let (first, second) = (&mix.keys[0], &mix.keys[1]);

    assert_eq!(
        ui.label(&card(first)),
        format!("{first}, Story, Reassign a case from the review queue, Low, Ana Ruiz, intake")
    );
    assert_eq!(
        parts_of(&mut ui, first),
        [
            "assignee", "epic", "key", "label-0", "priority", "summary", "type"
        ]
    );
    assert_eq!(
        ui.label(&format!("card-{first}-label-0")),
        "Filter by label intake"
    );
    assert_eq!(
        ui.node(&chip_of(first)).description,
        Some(format!("{} Intake v2", mix.epic))
    );
    assert_eq!(
        ui.label(&card(second)),
        format!("{second}, Bug, Double-clicking Submit creates two cases, Highest, Unassigned")
    );
    assert_eq!(
        parts_of(&mut ui, second),
        ["assignee", "key", "priority", "summary", "type"]
    );
    assert_eq!(ui.label(&format!("card-{second}-assignee")), "Unassigned");
}

#[gpui::test]
fn the_scrum_line_shows_with_the_columns_before_any_card_and_at_once_on_a_revisit(
    cx: &mut TestAppContext,
) {
    let (fake, _) = mix_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE");
    let held = fake.hold(Call::SprintIssues);
    ui.show_board("CASE");
    await_that(&mut ui, "the sprint page request", |ui| {
        !ui.rig.requests_of(Call::SprintIssues).is_empty()
    });

    assert_columns_wait_for_their_cards(&mut ui);
    assert_eq!(ui.label("board-line"), LINE);

    held.release();
    await_loaded(&mut ui);

    assert_eq!(ui.label("board-line"), LINE);
    assert!(ui.bounds("board-line").left() >= ui.bounds("board-tab-backlog").right());
    for view in ["project-CASE-issues", "project-CASE-epics"] {
        ui.show_board("CASE");
        await_loaded(&mut ui);
        assert_eq!(ui.label("board-line"), LINE, "{view}");

        ui.click(view);

        none(ui.find("board-line"));
    }
    let list = fake.hold(Call::Boards);

    ui.show_board("CASE");

    assert_eq!(ui.label("board-line"), LINE);
    list.release();
    await_loaded(&mut ui);
}

#[gpui::test]
fn a_failed_first_load_shows_no_scrum_line(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE");
    fake.refuse_next(Call::BoardConfiguration, 500);

    ui.show_board("CASE");
    await_loaded(&mut ui);

    assert_failed(&mut ui, SERVER_ERROR);
    none(ui.find("board-line"));
    none(ui.find("board-no-sprint"));
    none(ui.find("board-open-in-browser"));
}

#[gpui::test]
fn both_tabs_stand_in_every_scrum_state_and_board_alone_without_a_backlog_column(
    cx: &mut TestAppContext,
) {
    let (fake, _) = mix_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE");
    let boards = fake.hold(Call::Boards);
    ui.show_board("CASE");
    none(ui.find("board-tabs"));
    let held = fake.hold(Call::SprintIssues);
    boards.release();
    await_that(&mut ui, "the sprint page request", |ui| {
        !ui.rig.requests_of(Call::SprintIssues).is_empty()
    });
    assert_both_tabs(&mut ui, "skeleton");
    held.release();
    await_loaded(&mut ui);
    assert_both_tabs(&mut ui, "cards");

    let list = fake.hold(Call::Boards);
    ui.click("refresh");
    assert_both_tabs(&mut ui, "refreshing");
    list.release();
    await_loaded(&mut ui);

    fake.refuse_next(Call::Sprints, 500);
    refresh(&mut ui);
    some(ui.find("board-error"));
    assert_both_tabs(&mut ui, "failure");

    close_first_sprint(&fake);
    refresh(&mut ui);
    some(ui.find("board-no-sprint"));
    assert_both_tabs(&mut ui, "no sprint");

    set_sprint(&fake, 15, "active", None);
    refresh(&mut ui);
    assert_eq!(
        ui.label("board-line"),
        format!("{PLAIN_LINE} \u{b7} Sprint 15")
    );
    assert_both_tabs(&mut ui, "another sprint");

    set_sprint(&fake, 15, "closed", None);
    set_sprint(&fake, 16, "active", None);
    refresh(&mut ui);
    assert_eq!(
        ui.label("board-empty"),
        "No issue in Sprint 16 is in a board column yet"
    );
    assert_both_tabs(&mut ui, "empty sprint");

    ui.click("project-OPS");
    await_loaded(&mut ui);
    some(ui.find("board-column-0"));
    assert!(ui.node("board-tab-board").selected);
    none(ui.find("board-tab-backlog"));
}

#[gpui::test]
fn the_scrum_skeleton_lasts_until_the_columns_answer_and_the_cards_page_in(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    sprint_cap(&fake, 101);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE");
    let list = fake.hold(Call::Boards);

    for frame in frames_after(&mut ui, "project-CASE-board") {
        assert_eq!(board_content(&frame), ["board-skeleton"]);
    }
    assert_loading(&mut ui);

    let first = fake.hold(Call::SprintIssues);
    list.release();
    await_that(&mut ui, "the first page request", |ui| {
        ui.rig.requests_of(Call::SprintIssues).len() == 1
    });
    assert_columns_wait_for_their_cards(&mut ui);
    let second = fake.hold(Call::SprintIssues);
    first.release();
    await_that(&mut ui, "the second page request", |ui| {
        ui.rig.requests_of(Call::SprintIssues).len() == 2
    });
    assert_eq!(
        column_headers(&mut ui),
        headers(&[
            ("To Do", "100+"),
            ("In Progress", "0+"),
            ("In Review", "0+"),
            ("Done", "0+"),
        ])
    );
    assert_role(&mut ui, "board-count-text", Role::Label, "100+ issues");
    assert_eq!(ui.label("board-count"), "");
    assert!(ui.node("board-more").pending);
    none(ui.find("board-end"));

    second.release();
    await_loaded(&mut ui);

    none(ui.find("board-skeleton"));
    none(ui.find("board-more"));
    assert_eq!(counted(&mut ui), 101);
    assert_role(&mut ui, "board-count", Role::Status, "101 issues");
    assert_eq!(ui.label("refresh-status"), "Updated just now");
}

#[gpui::test]
fn an_empty_sprint_shows_the_line_naming_it_below_the_headers(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();

    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_eq!(
        column_headers(&mut ui),
        headers(&[
            ("To Do", "0"),
            ("In Progress", "0"),
            ("In Review", "0"),
            ("Done", "0"),
        ])
    );
    none(drawn_cards(&mut ui));
    assert_role(
        &mut ui,
        "board-empty",
        Role::Status,
        "No issue in Sprint 14 is in a board column yet",
    );
    let line = ui.bounds("board-empty");
    for at in 0..4 {
        let header = ui.bounds(&format!("board-column-{at}-header"));
        assert!(line.top() >= header.bottom(), "{line:?} {header:?}");
    }

    let key = add_issue(&fake, "CASE", "Task", "The first card", "Done");
    in_sprint(&fake, &key, 14);
    refresh(&mut ui);

    assert_eq!(drawn_cards(&mut ui), [key]);
    none(ui.find("board-empty"));
}

#[gpui::test]
fn an_empty_scrum_column_among_full_ones_has_an_empty_body(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();

    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_eq!(ui.label("board-column-2-count"), "0");
    assert_eq!(card_keys(&mut ui, 2), Vec::<String>::new());
    none(ui.ids_labelled("Drop issues here"));
    none(ui.find("board-empty"));
}

#[gpui::test]
fn no_active_sprint_offers_the_projects_jira_page(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    close_first_sprint(&fake);

    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_no_sprint(&mut ui);
    assert_eq!(ui.rig.requests_of(Call::SprintIssues).len(), 0);
    assert_browser_button_opens(&mut ui, CASE_URL);
}

#[gpui::test]
fn a_clicked_or_entered_scrum_card_and_chip_open_the_pane(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    let (first, second) = (mix.keys[0].clone(), mix.keys[1].clone());

    ui.pointer_click_id(&card(&second));

    assert_issue_pane(&mut ui, &second);
    assert_eq!(pane_reads(&ui), (vec![second.clone()], 1));
    ui.press("escape");
    assert_no_pane(&mut ui);
    focus_is(&mut ui, &card(&second));

    ui.activate("enter");
    assert_issue_pane(&mut ui, &second);
    ui.press("escape");

    ui.pointer_click_id(&chip_of(&first));

    assert_epic_pane(&mut ui, &mix.epic);
    assert!(ui.has(&format!("epic-child-{first}")));
    ui.press("escape");
    assert_no_pane(&mut ui);
    focus_is(&mut ui, &chip_of(&first));

    ui.activate("enter");
    assert_epic_pane(&mut ui, &mix.epic);
}

#[gpui::test]
fn an_open_card_keeps_the_sprint_and_its_date_whole_in_the_tab_row(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    ui.resize(1600., 800.);
    let whole = ui.bounds("board-line-sprint").size.width;
    assert_eq!(
        ui.bounds("board-line").right(),
        ui.bounds("board-line-sprint").left()
    );
    ui.resize(1100., 800.);

    ui.pointer_click_id(&card(&mix.keys[1]));

    assert_issue_pane(&mut ui, &mix.keys[1]);
    let sprint = ui.bounds("board-line-sprint");
    assert_eq!(sprint.size.width, whole);
    assert_sprint_ends_in_the_tab_row(&mut ui);
    assert_eq!(ui.label("board-line"), LINE);
}

#[gpui::test]
fn a_long_sprint_name_is_cut_inside_the_tab_row(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let name = "Intake hardening and rollout, second half";
    fake.with_world(|world| {
        if let Some(sprint) = world.sprint_mut(14) {
            name.clone_into(&mut sprint.name);
        }
    });
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    ui.resize(1100., 800.);

    ui.pointer_click_id(&card(&mix.keys[1]));

    assert_issue_pane(&mut ui, &mix.keys[1]);
    assert_sprint_ends_in_the_tab_row(&mut ui);
    assert_eq!(
        ui.label("board-line"),
        format!("{PLAIN_LINE} \u{b7} {name}, ends Nov 28")
    );
}

#[gpui::test]
fn tab_walks_scrum_cards_in_column_order_with_the_chip_after_its_card(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    let tabs = ["board-tab-board", "board-tab-backlog"];
    let mut walk = vec!["refresh".to_owned()];
    walk.extend(tabs.map(str::to_owned));
    walk.extend(bar_stops(&CASE_TYPES));
    walk.push(card(&mix.keys[0]));
    walk.push(chip_of(&mix.keys[0]));
    walk.push(format!("{}-label-0", card(&mix.keys[0])));
    walk.extend(mix.keys[1..5].iter().map(|key| card(key)));
    ui.tab_to("refresh");

    let forward: Vec<Option<String>> = walk[1..].iter().cloned().map(Some).collect();
    assert_eq!(ui.tab_stops(forward.len()), forward);

    for expected in walk.iter().rev().skip(1) {
        ui.press("shift-tab");
        assert_eq!(ui.focused_id().as_deref(), Some(expected.as_str()));
    }
}

#[gpui::test]
fn try_again_without_a_kept_scrum_board_reads_from_the_board_list(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE");
    fake.refuse_next(Call::Sprints, 500);
    ui.show_board("CASE");
    let list = retry_twice_with_the_board_list_held(&mut ui, &fake, Call::Sprints);

    list.release();
    await_loaded(&mut ui);

    assert_eq!(calls_sent(&ui), SCRUM_READS);
    assert_eq!(four_columns(&mut ui), sprint_columns(&mix.keys));
    assert_eq!(ui.label("refresh-status"), "Updated just now");
}

#[gpui::test]
fn a_revisit_shows_the_kept_sprint_then_the_one_that_replaced_it(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    let kept = four_columns(&mut ui);
    ui.click("project-CASE-issues");
    let second = start_second_sprint(&fake);
    let list = fake.hold(Call::Boards);

    assert_kept_board_in_every_frame(&mut ui, "project-CASE-board", &kept.concat(), LINE);
    assert_eq!(ui.label("refresh-status"), "Refreshing\u{2026}");

    list.release();
    await_loaded(&mut ui);

    assert_eq!(
        ui.label("board-line"),
        "Jira board CASE board \u{b7} Scrum \u{b7} Sprint 15, ends Dec 12"
    );
    assert_eq!(
        four_columns(&mut ui),
        [
            vec![mix.keys[5].clone()],
            vec![second],
            Vec::new(),
            Vec::new()
        ]
    );
    assert_eq!(ui.label("refresh-status"), "Updated just now");
}

#[gpui::test]
fn a_refresh_swaps_the_board_for_the_no_sprint_view_and_back(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    close_first_sprint(&fake);

    refresh(&mut ui);

    assert_no_sprint(&mut ui);

    set_sprint(&fake, 14, "active", Some(&utc_noon(fake_year(), 11, 28)));
    refresh(&mut ui);

    none(ui.find("board-no-sprint"));
    none(ui.find("board-open-in-browser"));
    assert_eq!(ui.label("board-line"), LINE);
    assert_eq!(four_columns(&mut ui), sprint_columns(&mix.keys));
}

#[gpui::test]
fn a_failed_refresh_keeps_the_scrum_board_and_the_no_sprint_view(cx: &mut TestAppContext) {
    for sprintless in [false, true] {
        let (fake, _) = mix_world();
        if sprintless {
            close_first_sprint(&fake);
        }
        let mut ui = signed_in_to_board(cx, &fake, "CASE");
        let before = (board_content(&ui.nodes()), ui.label("board-line"));
        fake.refuse_next(Call::Sprints, 500);

        refresh(&mut ui);

        assert_eq!(ui.node("board-error").role, Role::Alert);
        assert_eq!(
            ui.label("board-error"),
            format!("{}. {SERVER_ERROR}", copy::BOARD_FAILED)
        );
        assert_eq!(ui.label("refresh-status"), "Refresh failed");
        assert_eq!(
            (board_content(&ui.nodes()), ui.label("board-line")),
            before,
            "{sprintless}"
        );
        assert_eq!(ui.has("board-no-sprint"), sprintless);
        assert_eq!(ui.has("board-open-in-browser"), sprintless);

        let list = fake.hold(Call::Boards);
        ui.click("board-retry");

        none(ui.find("board-error"));
        none(ui.find("board-skeleton"));
        assert_eq!(ui.label("refresh-status"), "Refreshing\u{2026}");
        list.release();
        await_loaded(&mut ui);
        none(ui.find("board-error"));
        assert_eq!(ui.label("refresh-status"), "Updated just now");
    }
}

#[gpui::test]
fn the_window_answers_while_the_sprint_issues_load(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE");
    let held = fake.hold(Call::SprintIssues);
    ui.show_board("CASE");
    await_that(&mut ui, "the sprint page request", |ui| {
        !ui.rig.requests_of(Call::SprintIssues).is_empty()
    });

    ui.click("project-CASE-issues");
    assert_eq!(ui.label("header-view"), strings::ISSUES);

    ui.click("project-CASE-board");
    assert_columns_wait_for_their_cards(&mut ui);

    ui.click("project-OPS");
    assert_eq!(ui.current_projects(), ["OPS"]);
    await_loaded(&mut ui);
    assert_eq!(drawn_cards(&mut ui), ["OPS-1"]);

    held.release();
    ui.settle();
    assert_eq!(drawn_cards(&mut ui), ["OPS-1"]);
}

#[gpui::test]
fn every_scrum_control_has_a_role_a_label_and_a_unique_id(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    adopt(&fake, &mix.keys[1], &mix.epic);
    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_named(&mut ui);
    assert_role(&mut ui, "board-line", Role::Label, LINE);
    assert_role(&mut ui, "board-column-0", Role::List, "To Do, 3");
    assert_role(&mut ui, "board-column-0-header", Role::Heading, "To Do");
    let stops = [mix.keys[0].as_str(), mix.keys[1].as_str()];
    assert_cards_and_chips_are_stops(&mut ui, &stops, &mix.epic);

    fake.refuse_next(Call::Sprints, 500);
    refresh(&mut ui);
    assert_named(&mut ui);
    assert_role(&mut ui, "board-retry", Role::Button, strings::TRY_AGAIN);
    ui.tab_to("board-retry");

    close_first_sprint(&fake);
    refresh(&mut ui);
    assert_named(&mut ui);
    assert_no_sprint(&mut ui);
    ui.tab_to("board-open-in-browser");
}

#[gpui::test]
fn switching_project_never_shows_the_scrum_board_under_another(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    let kept = four_columns(&mut ui);
    let late = fake.hold_on(Call::SprintIssues, "14");
    ui.click("refresh");
    await_that(&mut ui, "the refresh page request", |ui| {
        ui.rig.requests_of(Call::SprintIssues).len() == 2
    });
    let list = fake.hold_on(Call::Boards, "CASE1");

    for frame in frames_after(&mut ui, "project-CASE1") {
        assert_eq!(board_content(&frame), ["board-skeleton"]);
        none(frame.iter().filter(|node| node.id == "board-line"));
    }

    set_sprint(&fake, 14, "closed", None);
    late.release();
    ui.settle();

    assert_loading(&mut ui);
    none(ui.find("board-line"));
    list.release();
    await_loaded(&mut ui);
    for key in &mix.keys {
        none(ui.find(&card(key)));
    }

    let again = fake.hold_on(Call::Boards, "CASE");
    for frame in frames_after(&mut ui, "project-CASE") {
        assert_eq!(cards_in(&frame), kept.concat());
        assert!(!frame.iter().any(|node| node.id == "board-skeleton"));
    }
    assert_eq!(ui.label("board-line"), LINE);
    again.release();
}
