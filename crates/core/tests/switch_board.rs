#![allow(clippy::unwrap_used)]

mod session_support;
mod support;

use std::collections::BTreeMap;
use std::time::Duration;

use j4m_core::snapshot::{BoardContent, BoardIntent, Indicator, ListEnd, Screen, ViewKind};
use j4m_core::test_support::{
    CoreHarness, TEST_TOKEN, await_sent, board_content as content, board_end,
    board_failure as failure, board_line as line, board_loaded as loaded, board_named, board_open,
    board_ready, board_sync as sync, board_view as view, card_keys, choice_of,
    choose_board as choose, drawn_columns, named_columns, picker_of, remembered_boards,
    retry_board, sent_calls, sent_details, show_board,
};
use j4m_core::{Config, Intent};
use jira_api::local_jira::{Call, FakeJira, FakeSection, Recorded};
use jira_api::scenario::{
    add_namesake_flow_board, apply, board_list_fails, board_unreadable, listed_boards, set_boards,
    squad_world,
};
use session_support::{config_builder, saved_config};
use support::{captured_log, count, message_text, rate_limited, requests_to, select_project};

const SCRUM: &str = "MULTI scrum";
const FLOW: &str = "MULTI flow";
const LITE: &str = "MULTI lite";
const SCRUM_LINE: &str = "Jira board MULTI scrum \u{b7} Scrum";
const FLOW_LINE: &str = "Jira board MULTI flow \u{b7} Kanban";
const LITE_LINE: &str = "Jira board MULTI lite \u{b7} Kanban";

fn remembering(boards: &[(&str, u64)]) -> Config {
    Config {
        copy_folder: None,
        boards: remembered_boards(boards),
        ..saved_config(None)
    }
}

fn relaunched(fake: &FakeJira, config: Config) -> CoreHarness {
    let harness = config_builder(fake, config).start();
    harness.settle();
    harness
}

fn stored_boards(harness: &CoreHarness) -> BTreeMap<String, u64> {
    harness.config.current().unwrap().boards
}

fn on_multi(entries: &[(&str, u64)]) -> Config {
    Config {
        copy_folder: None,
        boards: remembering(entries).boards,
        ..saved_config(Some("MULTI"))
    }
}

fn board_failing_open(fake: &FakeJira, config: Config) -> CoreHarness {
    let harness = relaunched(fake, config);
    show_board(&harness);
    loaded(&harness);
    harness
}

fn current(harness: &CoreHarness) -> Option<String> {
    board_named(&harness.snapshot())
}

fn pick_and_load(harness: &CoreHarness, name: &str) {
    choose(harness, name);
    loaded(harness);
    harness.settle();
}

fn cards_end(harness: &CoreHarness) -> Option<ListEnd> {
    board_end(harness).map(|view| view.end)
}

fn flow_pages(fake: &FakeJira) -> Vec<Option<String>> {
    requests_to(fake, Call::BoardIssues)
        .into_iter()
        .filter(|request| request.target == "5")
        .map(|request| request.token)
        .collect()
}

fn large_flow() -> FakeJira {
    let (fake, _) = squad_world();
    apply(&fake, "large-section=MULTI:Board:250").unwrap();
    fake
}

fn labels(harness: &CoreHarness) -> Vec<String> {
    picker_of(&harness.snapshot())
        .into_iter()
        .flat_map(|picker| picker.rows)
        .map(|row| row.label)
        .collect()
}

fn sent(fake: &FakeJira) -> Vec<(Call, String)> {
    fake.requests()
        .into_iter()
        .map(|Recorded { call, target, .. }| (call, target))
        .collect()
}

fn failed_banner(harness: &CoreHarness) -> (Option<String>, Option<Indicator>) {
    (view(harness).banner, sync(harness))
}

#[test]
fn a_write_after_a_relaunch_keeps_every_remembered_board() {
    let fake = FakeJira::mockup_world();
    let entries = [("CASE", 1), ("MULTI", 5)];

    let harness = relaunched(&fake, remembering(&entries));

    assert!(!harness.config.saves().is_empty(), "the project was saved");
    assert_eq!(stored_boards(&harness), remembering(&entries).boards);
}

#[test]
fn a_sign_in_writes_no_remembered_board() {
    let fake = FakeJira::mockup_world();
    let harness = CoreHarness::builder()
        .jira(fake)
        .config(remembering(&[("MULTI", 5)]))
        .start();
    harness.settle();

    harness.sign_in();
    harness.settle();

    assert_eq!(stored_boards(&harness), BTreeMap::new());
    assert!(
        harness
            .config
            .saves()
            .iter()
            .all(|saved| saved.boards.is_empty())
    );
}

#[test]
fn a_second_sign_in_starts_with_no_remembered_board() {
    let (fake, _) = squad_world();
    let harness = relaunched(&fake, remembering(&[("MULTI", 5)]));
    harness.send(Intent::SignOut);
    harness.settle();
    let earlier = harness.config.saves().len();

    harness.sign_in();
    harness.settle();
    select_project(&harness, "MULTI");
    show_board(&harness);
    loaded(&harness);

    assert_eq!(
        current(&harness).as_deref(),
        Some("MULTI scrum \u{b7} Scrum")
    );
    let later = harness.config.saves().split_off(earlier);
    assert!(!later.is_empty(), "the new session saved its project");
    assert!(
        later.iter().all(|saved| saved.boards.is_empty()),
        "{later:?}"
    );
}

#[test]
fn the_picker_names_the_scrum_board_before_the_sprint_and_adds_it_before_the_cards() {
    let (fake, _) = squad_world();
    let harness = board_ready(&fake, "MULTI");
    let sprints = fake.hold_on(Call::Sprints, "4");
    let issues = fake.hold(Call::SprintIssues);

    show_board(&harness);
    await_sent(&harness, Call::Sprints, 1);

    assert_eq!(line(&harness).as_deref(), Some(SCRUM_LINE));
    assert_eq!(labels(&harness).len(), 3);
    sprints.release();
    await_sent(&harness, Call::SprintIssues, 1);
    let with_sprint = format!("{SCRUM_LINE} \u{b7} MULTI Sprint 1, ends Nov 30");
    assert_eq!(line(&harness), Some(with_sprint.clone()));
    assert_eq!(cards_end(&harness), Some(ListEnd::Loading));
    assert_eq!(card_keys(&harness), Vec::<String>::new());
    issues.release();
    loaded(&harness);
    assert_eq!(line(&harness), Some(with_sprint));
}

#[test]
fn choosing_the_current_board_sends_no_request_and_stores_nothing() {
    let (fake, _) = squad_world();
    let harness = board_open(&fake, "MULTI");
    fake.clear_requests();
    let saves = harness.config.saves().len();
    let before = view(&harness);

    harness.send(Intent::Board(BoardIntent::OpenPicker));
    harness.send(Intent::Board(BoardIntent::ChooseFocused));

    assert!(picker_of(&harness.snapshot()).is_some_and(|picker| !picker.open));
    assert_eq!(sent(&fake), []);
    assert_eq!(harness.config.saves().len(), saves);
    assert_eq!(view(&harness), before);
}

#[test]
fn a_board_list_over_several_pages_lists_each_board_once_in_order() {
    let (fake, _) = squad_world();
    add_namesake_flow_board(&fake);
    fake.with_world(|world| world.page_boards(1));

    let harness = board_open(&fake, "MULTI");

    assert_eq!(
        sent_details(&fake, Call::Boards),
        ["startAt=0", "startAt=1", "startAt=2", "startAt=3"]
    );
    assert_eq!(
        labels(&harness),
        [
            "MULTI scrum \u{b7} Scrum",
            "MULTI flow \u{b7} Kanban",
            "MULTI lite \u{b7} Kanban",
            "MULTI flow \u{b7} Kanban"
        ]
    );
    harness.send(Intent::Board(BoardIntent::Choose { board: 7 }));
    loaded(&harness);
    let marked: Vec<(u64, bool)> = picker_of(&harness.snapshot())
        .unwrap()
        .rows
        .into_iter()
        .map(|row| (row.id, row.current))
        .collect();
    assert_eq!(marked, [(4, false), (5, false), (6, false), (7, true)]);
}

#[test]
fn a_switch_reads_the_chosen_board_alone_and_writes_nothing_to_jira() {
    let (fake, mix) = squad_world();
    let harness = board_open(&fake, "MULTI");
    fake.clear_requests();

    pick_and_load(&harness, FLOW);

    assert_eq!(
        sent(&fake),
        [
            (Call::BoardConfiguration, "5".to_owned()),
            (Call::BoardIssues, "5".to_owned()),
        ]
    );
    assert_eq!(
        drawn_columns(&harness),
        named_columns(&[
            ("Selected", &[&mix.ready]),
            ("Doing", &[&mix.doing, &mix.loose]),
            ("Shipped", &[&mix.shipped]),
        ])
    );
    fake.clear_requests();

    pick_and_load(&harness, SCRUM);

    let sent_after = sent(&fake);
    assert_eq!(sent_after.len(), 3);
    for read in [
        (Call::BoardConfiguration, "4".to_owned()),
        (Call::Sprints, "4".to_owned()),
        (Call::SprintIssues, "101".to_owned()),
    ] {
        assert!(sent_after.contains(&read), "{sent_after:?}");
    }
    assert_eq!(card_keys(&harness), [mix.ready, mix.doing, mix.shipped]);
}

#[test]
fn a_left_boards_late_heads_change_nothing_and_start_no_card_read() {
    let (fake, _) = squad_world();
    let harness = board_open(&fake, "MULTI");
    let held = fake.hold_on(Call::BoardConfiguration, "5");
    choose(&harness, FLOW);
    pick_and_load(&harness, LITE);
    let shown = harness.snapshot();

    held.release();
    harness.settle();

    assert_eq!(harness.snapshot(), shown);
    assert_eq!(flow_pages(&fake), []);
    let _again = fake.hold_on(Call::BoardConfiguration, "5");
    choose(&harness, FLOW);
    assert_eq!(card_keys(&harness), Vec::<String>::new());
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
}

#[test]
fn a_left_boards_late_page_changes_nothing_and_its_chain_stops_until_the_board_returns() {
    let fake = large_flow();
    let harness = board_open(&fake, "MULTI");
    let second = fake.hold_section_page(FakeSection::Cards(5), 2);
    pick_and_load(&harness, FLOW);
    assert_eq!(card_keys(&harness).len(), 100);
    pick_and_load(&harness, LITE);
    let shown = harness.snapshot();

    second.release();
    harness.settle();

    assert_eq!(harness.snapshot(), shown);
    assert_eq!(flow_pages(&fake).len(), 2);
    let first = fake.hold_section_page(FakeSection::Cards(5), 1);
    choose(&harness, FLOW);
    assert_eq!(card_keys(&harness).len(), 100);
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    first.release();
    harness.settle_until(|_| cards_end(&harness).is_none());
    harness.settle();
    assert_eq!(card_keys(&harness).len(), 250);
    assert_eq!(flow_pages(&fake).len(), 5);
    assert_eq!(flow_pages(&fake)[2], None);
}

#[test]
fn a_left_boards_late_failure_shows_nowhere_and_keeps_nothing() {
    let (fake, _) = squad_world();
    let harness = board_open(&fake, "MULTI");
    fake.refuse_next_on(Call::BoardConfiguration, "5", 500);
    let held = fake.hold_on(Call::BoardConfiguration, "5");
    choose(&harness, FLOW);
    pick_and_load(&harness, LITE);
    let shown = harness.snapshot();

    held.release();
    harness.settle();

    assert_eq!(harness.snapshot(), shown);
    assert_eq!(failed_banner(&harness), (None, Some(Indicator::Updated)));
    let _again = fake.hold_on(Call::BoardConfiguration, "5");
    choose(&harness, FLOW);
    assert_eq!(content(&harness), BoardContent::Loading);
}

#[test]
fn a_failed_board_list_shows_no_picker_until_try_again_reads_it() {
    let (fake, _) = squad_world();
    board_list_fails(&fake, "MULTI", true);
    let harness = board_failing_open(&fake, on_multi(&[("MULTI", 5)]));

    assert!(matches!(content(&harness), BoardContent::Failed(_)));
    assert_eq!(line(&harness), None);
    assert_eq!(picker_of(&harness.snapshot()), None);
    board_list_fails(&fake, "MULTI", false);

    retry_board(&harness);
    loaded(&harness);

    assert_eq!(line(&harness).as_deref(), Some(FLOW_LINE));
    assert_eq!(
        current(&harness).as_deref(),
        Some("MULTI flow \u{b7} Kanban")
    );
    board_list_fails(&fake, "CASE1", true);
    select_project(&harness, "CASE1");
    loaded(&harness);
    assert_eq!(line(&harness), None);
    board_list_fails(&fake, "CASE1", false);
    retry_board(&harness);
    loaded(&harness);
    assert_eq!(
        line(&harness).as_deref(),
        Some("Jira board CASE1 board \u{b7} Kanban")
    );
    assert_eq!(picker_of(&harness.snapshot()), None);
}

#[test]
fn a_relaunch_opens_the_last_chosen_board_even_when_it_failed() {
    let (fake, _) = squad_world();
    let harness = board_open(&fake, "MULTI");
    pick_and_load(&harness, FLOW);
    board_unreadable(&fake, LITE, true).unwrap();
    pick_and_load(&harness, LITE);
    assert_eq!(harness.config.current(), Some(on_multi(&[("MULTI", 6)])));
    fake.clear_requests();

    let harness = harness.relaunch();
    show_board(&harness);
    loaded(&harness);

    assert!(failure(&harness).contains("404"), "{}", failure(&harness));
    assert_eq!(line(&harness).as_deref(), Some(LITE_LINE));
    let configurations: Vec<(Call, String)> = sent(&fake)
        .into_iter()
        .filter(|(call, _)| *call == Call::BoardConfiguration)
        .collect();
    assert_eq!(configurations, [(Call::BoardConfiguration, "6".to_owned())]);
}

#[test]
fn three_quick_picks_leave_the_last_one_in_the_file() {
    let (fake, _) = squad_world();
    let harness = board_open(&fake, "MULTI");
    let snapshot = harness.snapshot();

    for name in [FLOW, LITE, SCRUM] {
        harness.send_without_settling(choice_of(&snapshot, name));
    }
    harness.settle();
    loaded(&harness);

    assert_eq!(
        stored_boards(&harness),
        BTreeMap::from([("MULTI".to_owned(), 4)])
    );
}

#[test]
fn a_project_with_no_choice_opens_the_first_board_and_stores_none() {
    let (fake, _) = squad_world();

    let harness = board_failing_open(&fake, on_multi(&[]));

    assert_eq!(
        current(&harness).as_deref(),
        Some("MULTI scrum \u{b7} Scrum")
    );
    assert_eq!(stored_boards(&harness), BTreeMap::new());
}

#[test]
fn a_stale_remembered_board_opens_the_first_one_quietly_until_a_pick() {
    let (fake, _) = squad_world();

    let harness = board_failing_open(&fake, on_multi(&[("MULTI", 999)]));

    assert_eq!(
        current(&harness).as_deref(),
        Some("MULTI scrum \u{b7} Scrum")
    );
    assert_eq!(failed_banner(&harness), (None, Some(Indicator::Updated)));
    assert_eq!(
        stored_boards(&harness),
        BTreeMap::from([("MULTI".to_owned(), 999)])
    );
    pick_and_load(&harness, FLOW);
    assert_eq!(
        stored_boards(&harness),
        BTreeMap::from([("MULTI".to_owned(), 5)])
    );
}

#[test]
fn each_project_keeps_its_own_choice() {
    let (fake, _) = squad_world();
    let harness = board_open(&fake, "MULTI");
    pick_and_load(&harness, FLOW);
    select_project(&harness, "CASE");
    loaded(&harness);
    assert!(line(&harness).unwrap().starts_with("Jira board CASE board"));

    let harness = harness.relaunch();
    select_project(&harness, "MULTI");
    show_board(&harness);
    loaded(&harness);
    assert_eq!(line(&harness).as_deref(), Some(FLOW_LINE));
    select_project(&harness, "OPS");
    loaded(&harness);

    assert_eq!(
        line(&harness).as_deref(),
        Some("Jira board OPS board \u{b7} Kanban")
    );
    assert_eq!(
        stored_boards(&harness),
        BTreeMap::from([("MULTI".to_owned(), 5)])
    );
}

#[test]
fn a_rate_limited_switch_read_is_tried_four_times_at_most() {
    for refusals in [1, 4] {
        let (fake, mix) = squad_world();
        let harness = board_open(&fake, "MULTI");
        fake.clear_requests();
        for _ in 0..refusals {
            fake.fail_next(Call::BoardConfiguration, rate_limited(Some(1)));
        }
        choose(&harness, FLOW);
        await_sent(&harness, Call::BoardConfiguration, 1);

        for sent in 2..=refusals.min(3) + 1 {
            assert_eq!(content(&harness), BoardContent::Loading);
            assert_eq!(sync(&harness), Some(Indicator::Refreshing));
            harness.advance(Duration::from_secs(10));
            await_sent(&harness, Call::BoardConfiguration, sent);
        }
        loaded(&harness);
        harness.advance(Duration::from_secs(60));

        let tried = count(&harness, Call::BoardConfiguration);
        if refusals < 4 {
            assert_eq!(tried, 2);
            assert!(card_keys(&harness).contains(&mix.shipped));
        } else {
            assert_eq!(tried, 4);
            assert_eq!(
                failure(&harness),
                "Jira answered with 429 Too Many Requests"
            );
        }
    }
}

#[test]
fn a_one_board_project_sends_the_reads_it_sent_before() {
    for (project, reads) in [
        (
            "CASE1",
            &[Call::Boards, Call::BoardConfiguration, Call::BoardIssues][..],
        ),
        (
            "CASE",
            &[
                Call::Boards,
                Call::BoardConfiguration,
                Call::Sprints,
                Call::SprintIssues,
            ],
        ),
    ] {
        let fake = FakeJira::mockup_world();

        let harness = board_open(&fake, project);

        assert_eq!(sent_calls(&fake), reads, "{project}");
        assert_eq!(sent_details(&fake, Call::Boards), ["startAt=0"]);
        assert_eq!(picker_of(&harness.snapshot()), None);
    }
}

#[test]
fn a_refused_config_write_keeps_the_choice_for_the_session_and_logs_it() {
    let log = captured_log();
    let (fake, _) = squad_world();
    let harness = config_builder(&fake, on_multi(&[]))
        .config_unwritable()
        .start();
    harness.settle();
    show_board(&harness);
    loaded(&harness);

    pick_and_load(&harness, FLOW);
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    show_board(&harness);
    loaded(&harness);

    assert_eq!(line(&harness).as_deref(), Some(FLOW_LINE));
    assert_eq!(message_text(&harness), None);
    assert_eq!(view(&harness).banner, None);
    let logged = std::fs::read_to_string(log.path()).unwrap();
    assert!(logged.contains("the settings file was not written"));
    assert!(!logged.contains(TEST_TOKEN));
}

#[test]
fn a_refresh_that_lost_the_shown_board_keeps_it_until_the_first_one_answers() {
    let (fake, _) = squad_world();
    let harness = board_open(&fake, "MULTI");
    pick_and_load(&harness, FLOW);
    set_boards(&fake, "MULTI", listed_boards(&fake, &[4, 6]));
    let held = fake.hold_on(Call::BoardConfiguration, "4");

    harness.send(Intent::Refresh);

    assert_eq!(line(&harness).as_deref(), Some(FLOW_LINE));
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    assert_eq!(labels(&harness).len(), 3);
    held.release();
    harness.settle_until(|_| sync(&harness) == Some(Indicator::Updated));
    assert!(line(&harness).unwrap().starts_with(SCRUM_LINE));
    assert_eq!(labels(&harness).len(), 2);
    assert_eq!(
        stored_boards(&harness),
        BTreeMap::from([("MULTI".to_owned(), 5)])
    );
}

#[test]
fn a_revoked_token_ends_the_session_when_a_left_board_is_read_again_and_not_before() {
    let fake = large_flow();
    let harness = board_open(&fake, "MULTI");
    let second = fake.hold_section_page(FakeSection::Cards(5), 2);
    pick_and_load(&harness, FLOW);
    pick_and_load(&harness, LITE);
    fake.revoke();

    second.release();
    harness.settle();

    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(flow_pages(&fake).len(), 2);
    harness.send_without_settling(choice_of(&harness.snapshot(), FLOW));

    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
}
