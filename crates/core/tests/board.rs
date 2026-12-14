#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::config_store::View;
use j4m_core::copy;
use j4m_core::snapshot::{
    BoardContent, BoardIntent, CardView, ChildrenView, EpicChip, Indicator, ListEnd, Opens,
    PaneBody, TitleControl, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, NO_ANSWER, TEST_TOKEN, await_sent, board_card as card, board_content as content,
    board_failure as failure, board_line as line, board_line_of, board_loaded as loaded, board_of,
    board_open as open_board, board_ready as ready, board_sync as sync, board_view as view,
    card_keys as all_keys, column_counts as counts, column_keys, column_status_id as status_id,
    drawn_card, drawn_columns as columns, edit_issue_record as edit, empty_line, named_columns,
    open_board_card as open_card, retry_board as retry, sent_calls as calls, sent_details,
    status_clause,
};
use jira_api::JiraError;
use jira_api::local_jira::{BoardDef, Call, FakeJira};
use jira_api::scenario;
use jira_api::scenario::{add_issue, rich_card, set_boards};
use support::board::{
    board_more, board_page_failed, end_of, first_page_gives_up, load_more, rate_limited_page_fails,
    whole,
};
use support::create::{choose_create_type, dialog, submit, type_summary};
use support::epics::{child_rows, children, show};
use support::property::{choose, done, list_labels, open_field, search};
use support::{
    MILLI, assert_board_read_tried_four_times_at_most, assert_revoked_session_keeps_no_board,
    assert_token_stays_out, assert_waits, captured_log, count, just_under, main_view, message_text,
    pane_view, rate_limited, requests_to, row_keys, select_project, token_echoes,
};

const BOARD_READS: [Call; 3] = [Call::Boards, Call::BoardConfiguration, Call::BoardIssues];

fn empty_and_end(harness: &CoreHarness) -> (bool, Option<ListEnd>) {
    (empty_line(harness).is_some(), end_of(harness))
}

fn large_board(count: usize) -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, &format!("large-section=OPS:Board:{count}")).unwrap();
    fake
}

fn cut_off_at(harness: &CoreHarness, rows: usize) {
    harness.settle_until(|_| end_of(harness) == Some(board_more(rows)));
    harness.settle();
}

fn chip_key(harness: &CoreHarness, key: &str) -> Option<String> {
    card(harness, key).epic.map(|chip| chip.key)
}

fn open_chip(harness: &CoreHarness, card: &str, epic: &str) {
    harness.send(Intent::Board(BoardIntent::OpenEpic {
        card: card.to_owned(),
        epic: epic.to_owned(),
    }));
}

fn jqls(fake: &FakeJira) -> Vec<String> {
    sent_details(fake, Call::BoardIssues)
}

fn rank_before(fake: &FakeJira, key: &str, other: &str) {
    fake.with_world(|world| world.rank_before(key, other));
}

fn ops_world(total: usize) -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::ops_tasks(&fake, total);
    fake
}

fn ops_keys(range: std::ops::RangeInclusive<usize>) -> Vec<String> {
    range.map(|at| format!("OPS-{at}")).collect()
}

#[test]
fn a_kanban_board_draws_its_columns_without_backlog_and_asks_their_statuses_in_order() {
    let fake = FakeJira::mockup_world();
    for status in ["To Do", "To Do", "In Progress", "Done"] {
        add_issue(&fake, "CASE1", "Task", status, status);
    }

    let harness = open_board(&fake, "CASE1");

    assert_eq!(
        columns(&harness),
        named_columns(&[
            ("To Do", &["CASE1-2", "CASE1-3"]),
            ("In Progress", &["CASE1-4"]),
            ("Done", &["CASE1-5"]),
        ])
    );
    assert_eq!(counts(&harness), ["2", "1", "1"]);
    assert_eq!(empty_and_end(&harness), (false, None));
    assert_eq!(
        line(&harness).as_deref(),
        Some("Jira board CASE1 board \u{b7} Kanban")
    );
    assert_eq!(
        jqls(&fake),
        [status_clause(&fake, "2", &["To Do", "In Progress", "Done"])]
    );
    assert_eq!(calls(&fake), BOARD_READS);
    let requests = fake.requests();
    assert_eq!(requests[0].target, "CASE1");
    assert_eq!(requests[1].target, "2");
    assert_eq!(requests[2].target, "2");
}

#[test]
fn an_issue_in_a_backlog_status_is_not_asked_for_and_has_no_card() {
    let fake = FakeJira::mockup_world();
    add_issue(&fake, "CASE1", "Task", "Shown", "To Do");
    let backlog = status_id(&fake, "2", "Backlog");

    let harness = open_board(&fake, "CASE1");

    assert_eq!(all_keys(&harness), ["CASE1-2"]);
    assert_eq!(drawn_card(&harness, "CASE1-1"), None);
    let sent = jqls(&fake);
    assert!(!sent[0].contains(&backlog), "{sent:?}");
}

#[test]
fn a_board_with_no_status_in_a_visible_column_reads_no_issue_and_says_it_is_empty() {
    type Columns = &'static [(&'static str, &'static [&'static str])];
    let cases: [(Columns, &[&str]); 2] = [
        (
            &[
                ("Backlog", &["Backlog", "To Do"]),
                ("In Progress", &[]),
                ("Done", &[]),
            ],
            &["In Progress", "Done"],
        ),
        (&[], &[]),
    ];
    for (configured, visible) in cases {
        let fake = FakeJira::mockup_world();
        add_issue(&fake, "CASE1", "Task", "Waiting", "To Do");
        set_boards(
            &fake,
            "CASE1",
            vec![BoardDef::new(2, "Portal", "kanban", configured)],
        );

        let harness = open_board(&fake, "CASE1");
        harness.advance(Duration::from_secs(60));

        let names: Vec<String> = columns(&harness)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, visible);
        assert_eq!(counts(&harness), vec!["0"; visible.len()]);
        assert_eq!(empty_and_end(&harness), (true, None));
        assert_eq!(sync(&harness), Some(Indicator::Updated));
        assert_eq!(calls(&fake), [Call::Boards, Call::BoardConfiguration]);
    }
}

#[test]
fn the_board_sub_filter_hides_its_issues_on_every_page() {
    let fake = ops_world(102);
    edit(&fake, "OPS-2", |issue| {
        issue.labels = vec!["hidden".to_owned()];
    });
    let clause = status_clause(&fake, "3", &["To Do", "In Progress", "Done"]);
    let mut board = BoardDef::new(
        3,
        "Filtered",
        "kanban",
        &[
            ("To Do", &["To Do"]),
            ("In Progress", &["In Progress"]),
            ("Done", &["Done"]),
        ],
    );
    board.sub_query = Some("labels != hidden".to_owned());
    set_boards(&fake, "OPS", vec![board]);

    let harness = open_board(&fake, "OPS");

    let mut shown = vec!["OPS-1".to_owned()];
    shown.extend(ops_keys(3..=102));
    assert_eq!(column_keys(&harness, "To Do"), shown);
    assert_eq!(
        jqls(&fake),
        vec![format!("{clause} AND (labels != hidden)"); 2]
    );
}

#[test]
fn an_empty_sub_query_adds_nothing_to_the_board_request() {
    for sub_query in [None, Some(""), Some("   ")] {
        let fake = FakeJira::mockup_world();
        let clause = status_clause(&fake, "3", &["To Do"]);
        let mut board = BoardDef::new(3, "Plain", "kanban", &[("To Do", &["To Do"])]);
        board.sub_query = sub_query.map(str::to_owned);
        set_boards(&fake, "OPS", vec![board]);

        let harness = open_board(&fake, "OPS");

        assert_eq!(all_keys(&harness), ["OPS-1"]);
        assert_eq!(jqls(&fake), [clause], "{sub_query:?}");
    }
}

#[test]
fn each_column_lists_its_cards_in_rank_order_against_key_and_priority() {
    let fake = FakeJira::mockup_world();
    scenario::board_rank(&fake);
    add_issue(&fake, "CASE1", "Task", "Earlier", "In Progress");
    add_issue(&fake, "CASE1", "Task", "Later", "In Progress");
    rank_before(&fake, "CASE1-5", "CASE1-1");
    rank_before(&fake, "CASE1-3", "CASE1-1");

    let harness = open_board(&fake, "CASE1");

    assert_eq!(
        columns(&harness),
        named_columns(&[
            ("To Do", &["CASE1-3", "CASE1-1", "CASE1-2"]),
            ("In Progress", &["CASE1-5", "CASE1-4"]),
            ("Done", &[]),
        ])
    );
}

#[test]
fn an_issue_in_a_status_no_column_holds_makes_no_card_and_no_column() {
    let fake = FakeJira::mockup_world();
    add_issue(&fake, "OPS", "Task", "Unmapped", "In Progress");
    add_issue(&fake, "OPS", "Task", "Closed", "Done");
    set_boards(
        &fake,
        "OPS",
        vec![BoardDef::new(
            3,
            "Narrow",
            "kanban",
            &[("To Do", &["To Do"]), ("Done", &["Done"])],
        )],
    );

    let harness = open_board(&fake, "OPS");

    assert_eq!(
        columns(&harness),
        named_columns(&[("To Do", &["OPS-1"]), ("Done", &["OPS-3"])])
    );
}

#[test]
fn a_hundred_cards_take_one_page_and_larger_boards_take_one_per_hundred() {
    for (total, pages, count) in [
        (100, 1, "100"),
        (101, 2, "101"),
        (999, 10, "999"),
        (1000, 10, "1,000"),
    ] {
        let fake = ops_world(total);

        let harness = open_board(&fake, "OPS");

        assert_eq!(column_keys(&harness, "To Do"), ops_keys(1..=total));
        assert_eq!(counts(&harness), [count, "0", "0"]);
        assert_eq!(empty_and_end(&harness), (false, None), "{total}");
        let sent = requests_to(&fake, Call::BoardIssues);
        assert_eq!(sent.len(), pages, "{total}");
        assert_eq!(sent[0].token, None);
        assert!(sent.iter().skip(1).all(|request| request.token.is_some()));
    }
}

#[test]
fn the_columns_draw_empty_until_the_first_page_answers_and_each_page_adds_its_cards() {
    let fake = ops_world(101);
    let harness = ready(&fake, "OPS");
    let first = fake.hold(Call::BoardIssues);
    show(&harness, ViewKind::Board);
    await_sent(&harness, Call::BoardIssues, 1);
    assert_eq!(all_keys(&harness), Vec::<String>::new());
    assert_eq!(counts(&harness), ["\u{2014}"; 3]);
    assert_eq!(end_of(&harness), Some(ListEnd::Loading));
    assert_eq!(
        line(&harness).as_deref(),
        Some("Jira board OPS board \u{b7} Kanban")
    );
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    let second = fake.hold(Call::BoardIssues);

    first.release();
    await_sent(&harness, Call::BoardIssues, 2);

    assert_eq!(column_keys(&harness, "To Do"), ops_keys(1..=100));
    assert_eq!(counts(&harness), ["100+", "0+", "0+"]);
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    second.release();
    whole(&harness);
    assert_eq!(all_keys(&harness), ops_keys(1..=101));
    assert_eq!(counts(&harness), ["101", "0", "0"]);
    assert_eq!(empty_and_end(&harness), (false, None));
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

fn open_with_a_rank_change_between_pages(fake: &FakeJira, key: &str, before: &str) -> CoreHarness {
    let harness = ready(fake, "OPS");
    let first = fake.hold(Call::BoardIssues);
    show(&harness, ViewKind::Board);
    await_sent(&harness, Call::BoardIssues, 1);
    let second = fake.hold(Call::BoardIssues);
    first.release();
    await_sent(&harness, Call::BoardIssues, 2);
    rank_before(fake, key, before);
    second.release();
    loaded(&harness);
    harness
}

#[test]
fn a_key_answered_on_two_pages_makes_one_card_at_its_first_place() {
    let fake = ops_world(150);

    let harness = open_with_a_rank_change_between_pages(&fake, "OPS-1", "OPS-999");

    let mut shown = ops_keys(1..=100);
    shown.extend(ops_keys(102..=150));
    assert_eq!(column_keys(&harness, "To Do"), shown);
    assert_eq!(counts(&harness)[0], "149");
}

#[test]
fn a_repeated_key_counts_once_toward_the_thousand_kept_cards() {
    for total in [1001, 1005] {
        let fake = ops_world(total);

        let harness = open_with_a_rank_change_between_pages(&fake, "OPS-1", "OPS-150");

        let mut shown = ops_keys(1..=100);
        shown.extend(ops_keys(102..=total));
        assert_eq!(column_keys(&harness, "To Do"), shown, "{total}");
        assert_eq!(counts(&harness)[0], copy::grouped(total - 1), "{total}");
        assert_eq!(empty_and_end(&harness), (false, None), "{total}");
        assert_eq!(count(&harness, Call::BoardIssues), 11, "{total}");
    }
}

#[test]
fn a_board_of_thousands_reads_a_thousand_cards_in_ten_pages_and_ends_cut_off() {
    let fake = large_board(2_300);

    let harness = open_board(&fake, "OPS");
    harness.advance(Duration::from_secs(60));

    assert_eq!(all_keys(&harness).len(), 1_000);
    assert_eq!(counts(&harness), ["334+", "333+", "333+"]);
    assert_eq!(empty_and_end(&harness), (false, Some(board_more(1_000))));
    let mut sent = vec![Call::Boards, Call::BoardConfiguration];
    sent.extend([Call::BoardIssues; 10]);
    assert_eq!(calls(&fake), sent);
}

#[test]
fn load_more_reads_the_next_thousand_cards_and_the_last_press_ends_the_list() {
    let fake = large_board(2_300);
    let harness = open_board(&fake, "OPS");
    let first = all_keys(&harness);
    fake.clear_requests();

    load_more(&harness);
    cut_off_at(&harness, 2_000);

    assert_eq!(count(&harness, Call::BoardIssues), 10);
    assert_eq!(counts(&harness), ["667+", "667+", "666+"]);
    let kept = all_keys(&harness);
    assert!(first.iter().all(|key| kept.contains(key)));
    fake.clear_requests();
    load_more(&harness);
    whole(&harness);

    assert_eq!(count(&harness, Call::BoardIssues), 3);
    assert_eq!(all_keys(&harness).len(), 2_300);
    assert_eq!(counts(&harness), ["767", "767", "766"]);
    assert_eq!(empty_and_end(&harness), (false, None));
}

#[test]
fn the_thousand_counts_the_rows_a_simple_board_draws_and_not_the_ones_it_leaves_out() {
    let fake = ops_world(1001);
    fake.with_world(|world| {
        for key in ops_keys(2..=11) {
            "Epic".clone_into(&mut world.issue_mut(&key).unwrap().issue_type);
        }
    });
    set_boards(
        &fake,
        "OPS",
        vec![BoardDef::new(3, "Team", "simple", &[("To Do", &["To Do"])])],
    );

    let harness = open_board(&fake, "OPS");

    let mut shown = vec!["OPS-1".to_owned()];
    shown.extend(ops_keys(12..=1001));
    assert_eq!(column_keys(&harness, "To Do"), shown);
    assert_eq!(counts(&harness), ["991"]);
    assert_eq!(empty_and_end(&harness), (false, None));
    assert_eq!(count(&harness, Call::BoardIssues), 11);
    assert_eq!(
        line(&harness).as_deref(),
        Some("Jira board Team \u{b7} Kanban")
    );
}

#[test]
fn any_failed_board_read_is_one_failure_message_with_no_column() {
    let status = |code| JiraError::status(code, Vec::new());
    let unreadable = || JiraError::Decode("not json".to_owned());
    let cases = [
        (
            Call::Boards,
            status(403),
            "Jira answered with 403 Forbidden",
        ),
        (
            Call::Boards,
            status(404),
            "Jira answered with 404 Not Found",
        ),
        (
            Call::Boards,
            status(500),
            "Jira answered with 500 Internal Server Error",
        ),
        (
            Call::Boards,
            JiraError::Unreachable,
            "Jira could not be reached",
        ),
        (Call::Boards, unreadable(), "Jira could not be reached"),
        (
            Call::BoardConfiguration,
            status(403),
            "Jira answered with 403 Forbidden",
        ),
        (
            Call::BoardConfiguration,
            status(404),
            "Jira answered with 404 Not Found",
        ),
        (
            Call::BoardConfiguration,
            status(500),
            "Jira answered with 500 Internal Server Error",
        ),
        (
            Call::BoardConfiguration,
            JiraError::Unreachable,
            "Jira could not be reached",
        ),
        (
            Call::BoardConfiguration,
            unreadable(),
            "Jira could not be reached",
        ),
    ];
    for (call, error, text) in cases {
        let fake = FakeJira::mockup_world();
        let harness = ready(&fake, "OPS");
        fake.fail_next(call, error.clone());

        show(&harness, ViewKind::Board);
        loaded(&harness);
        harness.advance(Duration::from_secs(60));

        assert_eq!(failure(&harness), text, "{call:?} {error:?}");
        assert_eq!(view(&harness).banner, None);
        assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
        assert_eq!(count(&harness, call), 1, "{call:?} {error:?}");
        let listed =
            (call != Call::Boards).then(|| "Jira board OPS board \u{b7} Kanban".to_owned());
        assert_eq!(line(&harness), listed, "{call:?} {error:?}");
        let sent = BOARD_READS.iter().position(|held| *held == call).unwrap();
        assert_eq!(calls(&fake), BOARD_READS[..=sent]);
    }
}

#[test]
fn a_board_read_with_no_answer_for_thirty_seconds_fails_the_load() {
    for call in [Call::Boards, Call::BoardConfiguration] {
        let fake = FakeJira::mockup_world();
        let harness = ready(&fake, "OPS");
        let held = fake.hold(call);
        show(&harness, ViewKind::Board);
        await_sent(&harness, call, 1);

        harness.advance(just_under(NO_ANSWER));
        assert_eq!(content(&harness), BoardContent::Loading, "{call:?}");
        harness.advance(MILLI);
        loaded(&harness);

        assert_eq!(failure(&harness), "Jira could not be reached", "{call:?}");
        held.release();
        harness.settle();
        assert_eq!(failure(&harness), "Jira could not be reached", "{call:?}");
        assert_eq!(count(&harness, call), 1, "{call:?}");
    }
}

#[test]
fn a_first_card_page_with_no_answer_for_thirty_seconds_fails_that_page_alone() {
    let fake = ops_world(101);
    let harness = ready(&fake, "OPS");
    let held = fake.hold(Call::BoardIssues);
    show(&harness, ViewKind::Board);
    await_sent(&harness, Call::BoardIssues, 1);

    first_page_gives_up(&harness);

    assert_eq!(all_keys(&harness), Vec::<String>::new());
    assert_eq!(counts(&harness), ["\u{2014}"; 3]);
    assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
    held.release();
    harness.settle();
    assert_eq!(end_of(&harness), Some(board_page_failed(0)));
    assert_eq!(all_keys(&harness), Vec::<String>::new());
    assert_eq!(count(&harness, Call::BoardIssues), 1);
}

#[test]
fn a_failed_first_card_page_keeps_the_columns_and_try_again_asks_the_first_page_again() {
    let status = |code| JiraError::status(code, Vec::new());
    for error in [
        status(400),
        status(403),
        status(404),
        status(500),
        JiraError::Unreachable,
        JiraError::Decode("not json".to_owned()),
        rate_limited(None),
    ] {
        let fake = ops_world(101);
        let harness = ready(&fake, "OPS");
        fake.fail_next(Call::BoardIssues, error.clone());

        show(&harness, ViewKind::Board);
        loaded(&harness);
        harness.advance(Duration::from_secs(60));

        let names: Vec<String> = columns(&harness)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["To Do", "In Progress", "Done"], "{error:?}");
        assert_eq!(all_keys(&harness), Vec::<String>::new(), "{error:?}");
        assert_eq!(counts(&harness), ["\u{2014}"; 3], "{error:?}");
        assert_eq!(end_of(&harness), Some(board_page_failed(0)), "{error:?}");
        assert_eq!(view(&harness).banner, None, "{error:?}");
        assert_eq!(sync(&harness), Some(Indicator::RefreshFailed), "{error:?}");
        assert_eq!(
            line(&harness).as_deref(),
            Some("Jira board OPS board \u{b7} Kanban")
        );
        assert_eq!(calls(&fake), BOARD_READS, "{error:?}");

        load_more(&harness);
        whole(&harness);

        assert_eq!(all_keys(&harness), ops_keys(1..=101), "{error:?}");
        assert_eq!(counts(&harness), ["101", "0", "0"], "{error:?}");
        let tokens: Vec<_> = requests_to(&fake, Call::BoardIssues)
            .into_iter()
            .map(|request| request.token)
            .collect();
        assert_eq!(tokens.len(), 3, "{error:?}");
        assert_eq!(tokens[..2], [None, None], "{error:?}");
        assert_eq!(count(&harness, Call::Boards), 1, "{error:?}");
        assert_eq!(count(&harness, Call::BoardConfiguration), 1, "{error:?}");
    }
}

#[test]
fn a_failed_second_page_keeps_the_first_and_try_again_asks_the_failed_page_again() {
    let fake = ops_world(101);
    let harness = ready(&fake, "OPS");
    let first = fake.hold(Call::BoardIssues);
    show(&harness, ViewKind::Board);
    await_sent(&harness, Call::BoardIssues, 1);
    fake.fail_next(Call::BoardIssues, JiraError::status(400, Vec::new()));

    first.release();
    harness.settle_until(|_| end_of(&harness) == Some(board_page_failed(100)));

    assert_eq!(column_keys(&harness, "To Do"), ops_keys(1..=100));
    assert_eq!(counts(&harness), ["100+", "0+", "0+"]);
    assert_eq!(count(&harness, Call::BoardIssues), 2);
    fake.clear_requests();
    load_more(&harness);
    whole(&harness);

    assert_eq!(all_keys(&harness), ops_keys(1..=101));
    assert_eq!(calls(&fake), [Call::BoardIssues]);
    assert_eq!(
        requests_to(&fake, Call::BoardIssues)[0].token.as_deref(),
        Some("fake-page-2")
    );
}

fn rate_limit_the_second_page(times: usize) -> (FakeJira, CoreHarness) {
    let fake = ops_world(101);
    let harness = ready(&fake, "OPS");
    let first = fake.hold(Call::BoardIssues);
    show(&harness, ViewKind::Board);
    await_sent(&harness, Call::BoardIssues, 1);
    for _ in 0..times {
        fake.fail_next(Call::BoardIssues, rate_limited(Some(1)));
    }
    first.release();
    await_sent(&harness, Call::BoardIssues, 2);
    (fake, harness)
}

fn still_reading(harness: &CoreHarness) {
    assert_eq!(column_keys(harness, "To Do"), ops_keys(1..=100));
    assert_eq!(end_of(harness), Some(ListEnd::Loading));
    assert_eq!(sync(harness), Some(Indicator::Refreshing));
}

fn asked_on_one_token(fake: &FakeJira, attempts: usize) {
    let sent = requests_to(fake, Call::BoardIssues);
    assert_eq!(sent.len(), attempts + 1);
    assert!(sent[1].token.is_some());
    assert!(
        sent[2..]
            .iter()
            .all(|request| request.token == sent[1].token)
    );
}

#[test]
fn a_rate_limited_page_is_asked_again_on_the_same_token_until_it_answers() {
    let (fake, harness) = rate_limit_the_second_page(3);

    for sent in 2..5 {
        assert_waits(&harness, Call::BoardIssues, 1, sent, still_reading);
    }
    whole(&harness);

    assert_eq!(all_keys(&harness), ops_keys(1..=101));
    asked_on_one_token(&fake, 4);
    assert_eq!(count(&harness, Call::Boards), 1);
    assert_eq!(count(&harness, Call::BoardConfiguration), 1);
}

#[test]
fn a_page_rate_limited_four_times_fails_that_page_with_no_fifth_attempt() {
    let (fake, harness) = rate_limit_the_second_page(4);

    rate_limited_page_fails(&harness, Call::BoardIssues, still_reading);

    assert_eq!(column_keys(&harness, "To Do"), ops_keys(1..=100));
    assert_eq!(end_of(&harness), Some(board_page_failed(100)));
    asked_on_one_token(&fake, 4);
    load_more(&harness);
    whole(&harness);
    assert_eq!(all_keys(&harness), ops_keys(1..=101));
}

#[test]
fn a_rate_limited_list_or_configuration_read_is_tried_four_times_at_most() {
    for call in [Call::Boards, Call::BoardConfiguration] {
        for refusals in [3, 4] {
            let fake = FakeJira::mockup_world();
            let cards = ["OPS-1".to_owned()];
            assert_board_read_tried_four_times_at_most(&fake, "OPS", call, refusals, &cards);
        }
    }
}

#[test]
fn a_401_on_any_board_read_returns_to_sign_in_and_keeps_no_board() {
    for call in BOARD_READS {
        for refreshing in [false, true] {
            let fake = FakeJira::mockup_world();
            let harness = if refreshing {
                open_board(&fake, "OPS")
            } else {
                ready(&fake, "OPS")
            };
            fake.fail_next(call, JiraError::status(401, Vec::new()));

            let case = format!("{call:?} {refreshing}");
            assert_revoked_session_keeps_no_board(&harness, &fake, "OPS", refreshing, &case);
        }
    }
}

#[test]
fn opening_refreshing_and_retrying_the_board_sends_only_board_reads() {
    let fake = FakeJira::mockup_world();
    scenario::board_rank(&fake);
    let harness = open_board(&fake, "CASE1");
    harness.send(Intent::Refresh);
    loaded(&harness);
    fake.fail_next(Call::BoardConfiguration, JiraError::status(500, Vec::new()));
    harness.send(Intent::Refresh);
    harness.settle_until(|_| view(&harness).banner.is_some());
    retry(&harness);
    harness.settle_until(|_| sync(&harness) == Some(Indicator::Updated));
    harness.advance(Duration::from_secs(60));

    assert_eq!(view(&harness).banner, None);
    let sent = calls(&fake);
    assert!(
        sent.iter().all(|call| BOARD_READS.contains(call)),
        "{sent:?}"
    );
    for call in BOARD_READS {
        assert_eq!(count(&harness, call), 4, "{call:?}");
    }
}

#[test]
fn a_failed_refresh_keeps_the_board_under_its_message() {
    let fake = FakeJira::mockup_world();
    let harness = open_board(&fake, "OPS");
    let kept = (columns(&harness), line(&harness));
    add_issue(&fake, "OPS", "Task", "New", "To Do");
    let page = fake.hold(Call::BoardIssues);
    fake.fail_next(Call::BoardConfiguration, JiraError::status(500, Vec::new()));

    harness.send(Intent::Refresh);
    harness.settle_until(|_| view(&harness).banner.is_some());

    assert_eq!((columns(&harness), line(&harness)), kept);
    assert_eq!(
        view(&harness).banner.as_deref(),
        Some("Jira answered with 500 Internal Server Error")
    );
    assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
    let held = fake.hold(Call::Boards);
    retry(&harness);
    assert_eq!((columns(&harness), line(&harness)), kept);
    assert_eq!(view(&harness).banner, None);
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    held.release();
    page.release();
    harness.settle_until(|_| sync(&harness) == Some(Indicator::Updated));
    assert_eq!(column_keys(&harness, "To Do"), ["OPS-1", "OPS-2"]);
}

#[test]
fn switching_project_never_publishes_the_prior_board_and_its_late_answer_changes_nothing() {
    let fake = FakeJira::mockup_world();
    scenario::board_rank(&fake);
    let harness = open_board(&fake, "CASE1");
    let kept = columns(&harness);
    edit(&fake, "CASE1-2", |issue| {
        "Done".clone_into(&mut issue.status);
    });
    let late = fake.hold_on(Call::BoardIssues, "2");
    harness.send(Intent::Refresh);
    await_sent(&harness, Call::BoardIssues, 2);
    let ops = fake.hold_on(Call::Boards, "OPS");
    let _ = harness.published();

    select_project(&harness, "OPS");

    assert_eq!(view(&harness).project_key, "OPS");
    assert_eq!(content(&harness), BoardContent::Loading);
    assert_eq!(line(&harness), None);
    let switched = harness.snapshot();
    late.release();
    harness.settle();
    assert_eq!(harness.snapshot(), switched);
    ops.release();
    loaded(&harness);
    assert_eq!(all_keys(&harness), ["OPS-1"]);
    let published = harness.published();
    assert_ne!(published.len(), 0);
    for snapshot in published {
        let board = board_of(&snapshot).unwrap();
        assert_eq!(board.project_key, "OPS");
        assert!(!format!("{board:?}").contains("CASE1"), "{board:?}");
        let line = board_line_of(&snapshot);
        assert!(
            line.as_deref().is_none_or(|line| line.contains("OPS")),
            "{line:?}"
        );
    }
    let held = fake.hold_on(Call::Boards, "CASE1");
    let page = fake.hold_on(Call::BoardIssues, "2");
    select_project(&harness, "CASE1");
    assert_eq!(columns(&harness), kept);
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    held.release();
    page.release();
    harness.settle_until(|_| sync(&harness) == Some(Indicator::Updated));
    assert_eq!(column_keys(&harness, "Done"), ["CASE1-2"]);
}

#[test]
fn a_switch_during_a_first_load_keeps_nothing_of_it() {
    let fake = FakeJira::mockup_world();
    let harness = ready(&fake, "CASE1");
    let late = fake.hold_on(Call::BoardIssues, "2");
    show(&harness, ViewKind::Board);
    await_sent(&harness, Call::BoardIssues, 1);
    select_project(&harness, "OPS");
    late.release();
    harness.settle();
    assert_eq!(all_keys(&harness), ["OPS-1"]);
    let held = fake.hold_on(Call::Boards, "CASE1");

    select_project(&harness, "CASE1");

    assert_eq!(content(&harness), BoardContent::Loading);
    assert_eq!(
        line(&harness).as_deref(),
        Some("Jira board CASE1 board \u{b7} Kanban")
    );
    held.release();
}

#[test]
fn the_token_is_in_no_board_failure_line_snapshot_or_log() {
    let log = captured_log();
    let fake = FakeJira::mockup_world();
    let harness = ready(&fake, "OPS");
    let _ = harness.published();
    for call in [Call::Boards, Call::BoardConfiguration] {
        for error in token_echoes() {
            fake.fail_next(call, error);
            show(&harness, ViewKind::Board);
            loaded(&harness);

            let line = failure(&harness);

            assert!(!line.contains(TEST_TOKEN), "{call:?} {line}");
            show(&harness, ViewKind::Issues);
        }
    }
    for error in token_echoes() {
        fake.fail_next(Call::BoardIssues, error);
        show(&harness, ViewKind::Board);
        loaded(&harness);

        harness.settle_until(|_| end_of(&harness) == Some(board_page_failed(0)));

        let board = format!("{:?}", view(&harness));
        assert!(!board.contains(TEST_TOKEN), "{board}");
        show(&harness, ViewKind::Issues);
    }
    show(&harness, ViewKind::Board);
    loaded(&harness);
    for error in token_echoes() {
        fake.fail_next(Call::BoardConfiguration, error);
        harness.send(Intent::Refresh);
        harness.settle_until(|_| view(&harness).banner.is_some());
        let banner = view(&harness).banner.unwrap();
        assert!(!banner.contains(TEST_TOKEN), "{banner}");
    }

    assert_token_stays_out(&harness, log.path());
}

struct Cards {
    fake: FakeJira,
    epic: String,
    done_epic: String,
    foreign_epic: String,
    full: String,
    bare: String,
    under_done: String,
    under_foreign: String,
    sub_task: String,
}

fn cards_world() -> Cards {
    let fake = FakeJira::mockup_world();
    let epic = add_issue(&fake, "CASE1", "Epic", "Client portal", "Backlog");
    let done_epic = add_issue(&fake, "CASE1", "Epic", "Old portal", "Done");
    let foreign_epic = add_issue(&fake, "OPS", "Epic", "Backups", "To Do");
    let story = add_issue(&fake, "CASE1", "Story", "Parent story", "Backlog");
    let long = format!("{:.<255}", "Show the whole summary ");
    let full = add_issue(&fake, "CASE1", "Story", &long, "To Do");
    let bare = add_issue(&fake, "CASE1", "Task", "Bare", "To Do");
    let under_done = add_issue(&fake, "CASE1", "Task", "Under a done epic", "To Do");
    let under_foreign = add_issue(&fake, "CASE1", "Task", "Under a foreign epic", "To Do");
    let sub_task = add_issue(&fake, "CASE1", "Sub-task", "A step", "To Do");
    edit(&fake, &full, |issue| issue.parent = Some(epic.clone()));
    edit(&fake, &under_done, |issue| {
        issue.parent = Some(done_epic.clone());
    });
    edit(&fake, &under_foreign, |issue| {
        issue.parent = Some(foreign_epic.clone());
    });
    edit(&fake, &sub_task, |issue| issue.parent = Some(story.clone()));
    rich_card(&fake, &full);
    fake.with_world(|world| world.issue_mut(&bare).unwrap().priority = None);
    Cards {
        fake,
        epic,
        done_epic,
        foreign_epic,
        full,
        bare,
        under_done,
        under_foreign,
        sub_task,
    }
}

fn chip(key: &str, summary: &str, opens: bool) -> EpicChip {
    EpicChip {
        key: key.to_owned(),
        summary: summary.to_owned(),
        opens,
    }
}

#[test]
fn a_card_carries_its_fields_and_its_label_names_them_all() {
    let world = cards_world();
    let summary = format!("{:.<255}", "Show the whole summary ");

    let harness = open_board(&world.fake, "CASE1");

    assert_eq!(
        card(&harness, &world.full),
        CardView {
            key: world.full.clone(),
            summary: summary.clone(),
            issue_type: Some("Story".to_owned()),
            priority: Some("Highest".to_owned()),
            assignee: Some("Ana Ruiz".to_owned()),
            label: Some("ux".to_owned()),
            epic: Some(chip(&world.epic, "Client portal", true)),
            label_text: format!("{}, Story, {summary}, Highest, Ana Ruiz, ux", world.full),
            saving: false,
        }
    );
    assert_eq!(
        card(&harness, &world.bare),
        CardView {
            key: world.bare.clone(),
            summary: "Bare".to_owned(),
            issue_type: Some("Task".to_owned()),
            priority: None,
            assignee: None,
            label: None,
            epic: None,
            label_text: format!("{}, Task, Bare, Unassigned", world.bare),
            saving: false,
        }
    );
}

#[test]
fn only_a_level_one_parent_makes_a_chip_and_only_this_projects_epic_opens() {
    let world = cards_world();

    let harness = open_board(&world.fake, "CASE1");

    let epic_of = |key: &str| card(&harness, key).epic;
    assert_eq!(
        epic_of(&world.under_done),
        Some(chip(&world.done_epic, "Old portal", true))
    );
    assert_eq!(
        epic_of(&world.under_foreign),
        Some(chip(&world.foreign_epic, "Backups", false))
    );
    assert_eq!(epic_of(&world.sub_task), None);
    assert_eq!(epic_of(&world.bare), None);
}

#[test]
fn a_chip_that_does_not_open_and_a_card_that_is_not_drawn_send_nothing() {
    let world = cards_world();
    let harness = open_board(&world.fake, "CASE1");
    world.fake.clear_requests();
    let before = harness.snapshot();

    open_chip(&harness, &world.under_foreign, &world.foreign_epic);
    open_chip(&harness, &world.full, &world.done_epic);
    open_chip(&harness, &world.bare, &world.epic);
    open_chip(&harness, "CASE1-1", &world.epic);
    open_card(&harness, "CASE1-1");
    open_card(&harness, "OPS-1");

    assert_eq!(harness.snapshot(), before);
    assert_eq!(calls(&world.fake), []);
}

#[test]
fn a_card_opens_in_the_pane_with_one_issue_read_and_one_transitions_read() {
    let world = cards_world();
    let harness = open_board(&world.fake, "CASE1");
    world.fake.clear_requests();

    open_card(&harness, &world.full);

    let pane = pane_view(&harness);
    assert_eq!(pane.key, world.full);
    assert!(pane.epic_parts.is_none());
    assert!(matches!(pane.body, PaneBody::Shown { .. }));
    let mut sent = calls(&world.fake);
    sent.sort_by_key(|call| format!("{call:?}"));
    assert_eq!(
        sent,
        [Call::IssueComments, Call::ReadIssue, Call::Transitions]
    );
    assert!(
        world
            .fake
            .requests()
            .iter()
            .all(|request| request.target == world.full)
    );
    let nav = main_view(&harness).nav.unwrap();
    assert_eq!(nav.origin_id, format!("card-{}", world.full));
    assert_eq!(nav.back, "Back to board");
    assert!(!nav.navigated);
    harness.send(Intent::ClosePane);
    assert_eq!(main_view(&harness).pane, None);
    assert_eq!(main_view(&harness).view, ViewKind::Board);
}

#[test]
fn opening_the_open_card_again_sends_nothing_unless_its_read_failed() {
    let world = cards_world();
    let harness = open_board(&world.fake, "CASE1");
    world.fake.refuse_next_on(Call::ReadIssue, &world.full, 500);
    open_card(&harness, &world.full);
    assert!(matches!(pane_view(&harness).body, PaneBody::Failed(_)));
    world.fake.clear_requests();

    open_card(&harness, &world.full);

    let mut sent = calls(&world.fake);
    sent.sort_by_key(|call| format!("{call:?}"));
    assert_eq!(sent, [Call::IssueComments, Call::ReadIssue]);
    assert!(matches!(pane_view(&harness).body, PaneBody::Shown { .. }));
    world.fake.clear_requests();
    open_card(&harness, &world.full);
    assert_eq!(calls(&world.fake), []);
    open_card(&harness, &world.bare);
    assert_eq!(pane_view(&harness).key, world.bare);
    assert_eq!(count(&harness, Call::ReadIssue), 1);
    assert_eq!(count(&harness, Call::Transitions), 1);
}

#[test]
fn a_chip_opens_the_epic_with_its_children_and_not_the_card() {
    let world = cards_world();
    let harness = open_board(&world.fake, "CASE1");
    world.fake.clear_requests();

    open_chip(&harness, &world.full, &world.epic);
    harness.settle();

    let pane = pane_view(&harness);
    assert_eq!(pane.key, world.epic);
    assert_eq!(pane.title.as_deref(), Some("Client portal"));
    assert!(matches!(pane.body, PaneBody::Shown { .. }));
    assert!(matches!(children(&harness), ChildrenView::Listed { .. }));
    let listed: Vec<String> = child_rows(&harness)
        .into_iter()
        .map(|row| row.key)
        .collect();
    assert_eq!(listed, std::slice::from_ref(&world.full));
    let nav = main_view(&harness).nav.unwrap();
    assert_eq!(nav.origin_id, format!("card-{}-epic", world.full));
    assert_eq!(nav.back, "Back to board");
    assert!(nav.navigated);
    let mut sent = calls(&world.fake);
    sent.sort_by_key(|call| format!("{call:?}"));
    assert_eq!(
        sent,
        [
            Call::IssueComments,
            Call::ReadIssue,
            Call::SearchChildren,
            Call::Transitions
        ]
    );
    assert_eq!(count(&harness, Call::ReadIssue), 1);

    world.fake.clear_requests();
    open_chip(&harness, &world.full, &world.epic);
    assert_eq!(calls(&world.fake), []);
}

const CARD: &str = "CASE1-1";

fn write_world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenario::board_rank(&fake);
    scenario::with_create_people(&fake);
    let before = add_issue(&fake, "CASE1", "Task", "Ranked before", "In Progress");
    add_issue(&fake, "CASE1", "Task", "Ranked after", "In Progress");
    rank_before(&fake, &before, CARD);
    edit(&fake, "CASE1-2", |issue| {
        issue.labels = vec!["triaged".to_owned()];
    });
    fake
}

fn card_open(fake: &FakeJira) -> CoreHarness {
    let harness = open_board(fake, "CASE1");
    harness.advance(Duration::from_secs(3));
    open_card(&harness, CARD);
    harness.settle();
    harness
}

fn as_loaded() -> Vec<(String, Vec<String>)> {
    named_columns(&[
        ("To Do", &["CASE1-1", "CASE1-2", "CASE1-3"]),
        ("In Progress", &["CASE1-4", "CASE1-5"]),
        ("Done", &[]),
    ])
}

fn moved_to_in_progress() -> Vec<(String, Vec<String>)> {
    named_columns(&[
        ("To Do", &["CASE1-2", "CASE1-3"]),
        ("In Progress", &["CASE1-4", "CASE1-1", "CASE1-5"]),
        ("Done", &[]),
    ])
}

fn move_card(harness: &CoreHarness, fake: &FakeJira, status: &str) {
    harness.send(Intent::PickStatus {
        key: CARD.to_owned(),
        status_id: status_id(fake, "2", status),
    });
}

#[test]
fn a_status_change_moves_the_card_to_its_rank_place_once_read_back() {
    let fake = write_world();
    let harness = card_open(&fake);
    assert_eq!(columns(&harness), as_loaded());
    let held = fake.hold(Call::ReadStatus);

    move_card(&harness, &fake, "In Progress");

    assert_eq!(columns(&harness), as_loaded());
    held.release();
    harness.settle_until(|_| !pane_view(&harness).saving);
    harness.settle();
    assert_eq!(columns(&harness), moved_to_in_progress());
    assert_eq!(counts(&harness), ["2", "3", "0"]);
    assert_eq!(pane_view(&harness).key, CARD);
}

#[test]
fn a_status_change_to_a_backlog_status_removes_the_card_and_empties_the_board() {
    let fake = FakeJira::mockup_world();
    edit(&fake, CARD, |issue| "To Do".clone_into(&mut issue.status));
    let harness = card_open(&fake);
    assert_eq!(empty_and_end(&harness), (false, None));
    fake.clear_requests();

    move_card(&harness, &fake, "Backlog");
    harness.settle_until(|_| all_keys(&harness).is_empty());

    assert_eq!(counts(&harness), ["0", "0", "0"]);
    assert_eq!(empty_and_end(&harness), (true, None));
    assert_eq!(pane_view(&harness).key, CARD);
    assert_eq!(count(&harness, Call::BoardIssues), 0);
}

#[test]
fn a_refused_status_change_leaves_the_card_where_it_was() {
    let fake = write_world();
    let harness = card_open(&fake);
    fake.refuse_next(Call::RunTransition, 400);

    move_card(&harness, &fake, "In Progress");
    harness.settle_until(|_| !pane_view(&harness).saving);
    harness.settle();

    assert_eq!(count(&harness, Call::RunTransition), 1);
    assert_eq!(columns(&harness), as_loaded());
    assert_eq!(counts(&harness), ["3", "2", "0"]);
}

#[derive(Debug, Clone, Copy)]
enum Write {
    Assignee,
    Label,
    Title,
}

const WRITES: [Write; 3] = [Write::Assignee, Write::Label, Write::Title];

fn send_write(harness: &CoreHarness, write: Write) {
    match write {
        Write::Assignee => {
            open_field(harness, "Assignee");
            search(harness, "omar");
            choose(harness, "Omar Haddad");
        }
        Write::Label => {
            open_field(harness, "Labels");
            choose(harness, "triaged");
        }
        Write::Title => support::retitle(harness, CARD, "Renamed on the pane"),
    }
}

fn written(before: &CardView, write: Write) -> CardView {
    let mut card = before.clone();
    match write {
        Write::Assignee => card.assignee = Some("Omar Haddad".to_owned()),
        Write::Label => card.label = Some("triaged".to_owned()),
        Write::Title => "Renamed on the pane".clone_into(&mut card.summary),
    }
    let parts = [
        Some(card.key.as_str()),
        card.issue_type.as_deref(),
        Some(card.summary.as_str()),
        card.priority.as_deref(),
        Some(card.assignee.as_deref().unwrap_or("Unassigned")),
        card.label.as_deref(),
    ];
    card.label_text = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
    card
}

fn writing(harness: &CoreHarness) -> bool {
    let pane = pane_view(harness);
    pane.saving || pane.title_control == TitleControl::Saving
}

fn write_ended(harness: &CoreHarness) {
    harness.settle_until(|_| !writing(harness));
    harness.settle();
    assert!(!writing(harness));
}

#[test]
fn a_property_or_title_write_shows_on_the_card_while_pending_and_once_confirmed() {
    for write in WRITES {
        let fake = write_world();
        let harness = card_open(&fake);
        let before = card(&harness, CARD);
        let held = fake.hold(Call::EditIssue);

        send_write(&harness, write);

        assert!(writing(&harness), "{write:?}");
        assert_eq!(card(&harness, CARD), written(&before, write), "{write:?}");
        assert_eq!(columns(&harness), as_loaded(), "{write:?}");
        held.release();
        write_ended(&harness);
        assert_eq!(card(&harness, CARD), written(&before, write), "{write:?}");
        assert_eq!(columns(&harness), as_loaded(), "{write:?}");
    }
}

#[test]
fn a_refused_property_or_title_write_leaves_the_card_as_it_was() {
    for write in WRITES {
        let fake = write_world();
        let harness = card_open(&fake);
        let before = card(&harness, CARD);
        fake.refuse_next(Call::EditIssue, 400);

        send_write(&harness, write);
        write_ended(&harness);

        assert_eq!(count(&harness, Call::EditIssue), 1, "{write:?}");
        assert_eq!(card(&harness, CARD), before, "{write:?}");
        assert_eq!(columns(&harness), as_loaded(), "{write:?}");
    }
}

#[test]
fn an_unanswered_write_leaves_the_card_with_what_jira_last_confirmed() {
    for applied in [true, false] {
        let fake = write_world();
        let harness = card_open(&fake);
        let before = card(&harness, CARD);
        let held = (!applied).then(|| fake.hold(Call::EditIssue));
        if applied {
            fake.lose_next(Call::EditIssue);
        }

        send_write(&harness, Write::Assignee);
        assert_eq!(count(&harness, Call::EditIssue), 1, "{applied}");
        if !applied {
            harness.advance(NO_ANSWER + MILLI);
        }
        write_ended(&harness);

        assert_eq!(card(&harness, CARD), before, "{applied}");
        assert_eq!(columns(&harness), as_loaded(), "{applied}");
        drop(held);
    }
}

#[test]
fn a_refresh_started_before_a_write_does_not_undo_it_and_a_later_one_reads_jira() {
    let fake = write_world();
    let harness = card_open(&fake);
    let before = card(&harness, CARD);
    let held = fake.hold(Call::BoardIssues);
    harness.send(Intent::Refresh);
    await_sent(&harness, Call::BoardIssues, 2);
    move_card(&harness, &fake, "In Progress");
    harness.settle_until(|_| column_keys(&harness, "To Do").len() == 2);
    send_write(&harness, Write::Assignee);
    write_ended(&harness);
    edit(&fake, CARD, |issue| "To Do".clone_into(&mut issue.status));
    edit(&fake, CARD, |issue| issue.assignee = None);
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));

    held.release();
    harness.settle_until(|_| sync(&harness) == Some(Indicator::Updated));

    assert_eq!(columns(&harness), moved_to_in_progress());
    assert_eq!(card(&harness, CARD), written(&before, Write::Assignee));

    harness.send(Intent::Refresh);
    harness.settle_until(|_| sync(&harness) == Some(Indicator::Updated));
    assert_eq!(columns(&harness), as_loaded());
    assert_eq!(card(&harness, CARD), before);
}

#[test]
fn a_revisit_shows_the_written_values_before_its_refresh_answers() {
    let fake = write_world();
    let harness = card_open(&fake);
    let before = card(&harness, CARD);
    move_card(&harness, &fake, "In Progress");
    harness.settle_until(|_| column_keys(&harness, "To Do").len() == 2);
    send_write(&harness, Write::Assignee);
    write_ended(&harness);
    show(&harness, ViewKind::Issues);
    let held = fake.hold(Call::Boards);

    show(&harness, ViewKind::Board);

    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    assert_eq!(columns(&harness), moved_to_in_progress());
    assert_eq!(card(&harness, CARD), written(&before, Write::Assignee));
    held.release();
}

#[test]
fn a_write_made_in_issues_shows_on_the_kept_board_at_the_next_visit() {
    let fake = write_world();
    let harness = open_board(&fake, "CASE1");
    show(&harness, ViewKind::Issues);
    harness.settle();
    harness.send(Intent::SelectIssue {
        key: CARD.to_owned(),
    });
    move_card(&harness, &fake, "In Progress");
    harness.settle_until(|_| !pane_view(&harness).saving);
    harness.settle();
    let held = fake.hold(Call::Boards);

    show(&harness, ViewKind::Board);

    assert_eq!(columns(&harness), moved_to_in_progress());
    held.release();
}

fn two_epics() -> (FakeJira, String, String) {
    let fake = FakeJira::mockup_world();
    edit(&fake, CARD, |issue| "To Do".clone_into(&mut issue.status));
    let first = add_issue(&fake, "CASE1", "Epic", "Alpha epic", "Backlog");
    let second = add_issue(&fake, "CASE1", "Epic", "Beta epic", "Backlog");
    (fake, first, second)
}

#[test]
fn the_card_chip_follows_a_parent_pick_while_it_is_pending_and_once_confirmed() {
    let (fake, first, second) = two_epics();
    let harness = card_open(&fake);
    assert_eq!(chip_key(&harness, CARD), None);
    for (label, wanted) in [
        (
            format!("{first} Alpha epic"),
            Some(chip(&first, "Alpha epic", true)),
        ),
        (
            format!("{second} Beta epic"),
            Some(chip(&second, "Beta epic", true)),
        ),
        ("No epic".to_owned(), None),
    ] {
        let held = fake.hold(Call::EditIssue);
        open_field(&harness, "Epic");
        assert!(list_labels(&harness).contains(&label), "{label}");

        choose(&harness, &label);

        assert!(pane_view(&harness).saving, "{label}");
        assert_eq!(card(&harness, CARD).epic, wanted, "{label}");
        held.release();
        done(&harness, "Epic");
        harness.settle();
        assert_eq!(card(&harness, CARD).epic, wanted, "{label}");
    }
    assert_eq!(count(&harness, Call::EditIssue), 3);
}

#[test]
fn the_card_keeps_a_picked_epic_when_the_read_back_fails() {
    let (fake, first, _) = two_epics();
    let harness = card_open(&fake);
    fake.clear_requests();
    fake.refuse_next(Call::ReadContent, 500);

    open_field(&harness, "Epic");
    choose(&harness, &format!("{first} Alpha epic"));
    done(&harness, "Epic");
    harness.settle();

    assert_eq!(count(&harness, Call::ReadContent), 1);
    assert!(!pane_view(&harness).saving);
    assert_eq!(
        card(&harness, CARD).epic,
        Some(chip(&first, "Alpha epic", true))
    );
}

fn saved_view(harness: &CoreHarness) -> (Option<String>, Option<View>) {
    let saved = harness.config.current().unwrap();
    (saved.last_project, saved.last_view)
}

fn saved(project: &str) -> (Option<String>, Option<View>) {
    (Some(project.to_owned()), Some(View::Issues))
}

#[test]
fn a_project_chosen_in_board_is_saved_once_its_board_answers() {
    for (project, boards) in [("OPS", None), ("CASE", None), ("CASE", Some(Vec::new()))] {
        let fake = FakeJira::mockup_world();
        if let Some(boards) = boards {
            set_boards(&fake, project, boards);
        }
        let harness = open_board(&fake, "CASE1");
        let held = fake.hold(Call::Boards);

        select_project(&harness, project);

        assert_eq!(saved_view(&harness), saved("CASE1"), "{project}");
        held.release();
        loaded(&harness);
        assert_eq!(
            saved_view(&harness),
            saved(project),
            "{:?}",
            content(&harness)
        );
    }
}

#[test]
fn a_board_that_fails_or_is_left_before_it_answers_saves_no_project() {
    let fake = FakeJira::mockup_world();
    let harness = open_board(&fake, "CASE1");
    fake.refuse_next(Call::Boards, 500);

    select_project(&harness, "OPS");
    loaded(&harness);

    assert_eq!(
        failure(&harness),
        "Jira answered with 500 Internal Server Error"
    );
    assert_eq!(saved_view(&harness), saved("CASE1"));

    let held = fake.hold(Call::BoardConfiguration);
    select_project(&harness, "OPS");
    harness.settle_until(|snapshot| board_line_of(snapshot).is_some());
    fake.refuse_next(Call::Boards, 500);
    select_project(&harness, "CASE");
    loaded(&harness);
    held.release();
    harness.settle();

    assert_eq!(line(&harness), None);
    assert_eq!(saved_view(&harness), saved("CASE1"));
}

#[test]
fn a_child_removal_takes_the_card_chip_away_and_a_refused_one_brings_it_back() {
    for refused in [true, false] {
        let (fake, first, _) = two_epics();
        edit(&fake, CARD, |issue| issue.parent = Some(first.clone()));
        let harness = open_board(&fake, "CASE1");
        open_chip(&harness, CARD, &first);
        harness.settle();
        if refused {
            fake.refuse_next_on(Call::EditIssue, CARD, 400);
        }
        let held = fake.hold(Call::EditIssue);

        harness.send(Intent::RemoveChild {
            key: CARD.to_owned(),
            keyboard: false,
        });

        assert_eq!(count(&harness, Call::EditIssue), 1);
        assert_eq!(chip_key(&harness, CARD), None);
        held.release();
        harness.settle_until(|_| message_text(&harness).is_some());
        harness.settle();
        let wanted = refused.then(|| chip(&first, "Alpha epic", true));
        assert_eq!(card(&harness, CARD).epic, wanted, "{refused}");
    }
}

#[test]
fn an_issue_created_from_board_adds_no_card_and_its_toast_opens_it_in_issues() {
    let fake = FakeJira::mockup_world();
    let harness = open_board(&fake, "OPS");
    harness.advance(Duration::from_secs(3));
    let before = content(&harness);

    harness.send(Intent::OpenCreate);
    harness.settle_until(|_| dialog(&harness).can_create());
    assert_eq!(dialog(&harness).project_key, "OPS");
    choose_create_type(&harness, "Task");
    harness.settle_until(|_| dialog(&harness).can_create());
    type_summary(&harness, "Made from the board");
    fake.clear_requests();
    submit(&harness);
    harness.settle_until(|_| main_view(&harness).create.is_none());
    harness.settle();

    let toast = harness.snapshot().message.unwrap();
    let Some(Opens::Issue(key)) = toast.open else {
        panic!("the toast opens no issue: {toast:?}");
    };
    assert_eq!(key, "OPS-2");
    assert_eq!(main_view(&harness).view, ViewKind::Board);
    assert_eq!(content(&harness), before);
    assert_eq!(count(&harness, Call::BoardIssues), 0);
    harness.send(Intent::Refresh);
    harness.settle_until(|_| sync(&harness) == Some(Indicator::Updated));
    assert_eq!(column_keys(&harness, "To Do"), ["OPS-1", "OPS-2"]);

    harness.send(Intent::OpenCreated { key: key.clone() });
    harness.settle_until(|_| row_keys(&harness).contains(&key));

    assert_eq!(main_view(&harness).view, ViewKind::Issues);
    assert_eq!(main_view(&harness).board, None);
    assert_eq!(pane_view(&harness).key, key);
    assert!(row_keys(&harness).contains(&key));
}
