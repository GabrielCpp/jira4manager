#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::snapshot::{BoardContent, Indicator, ListEnd, ViewKind};
use j4m_core::test_support::{
    CoreHarness, NO_ANSWER, TEST_TOKEN, await_sent, board_card, board_content, board_end,
    board_failure, board_line, board_line_of, board_loaded, board_of, board_open, board_ready,
    board_sync, board_view, card_keys, column_counts, column_keys, drawn_card, drawn_columns,
    empty_line, named_columns, open_board_card, retry_board, sent_calls, sent_details, show_board,
    status_clause,
};
use jira_api::JiraError;
use jira_api::local_jira::{BoardDef, Call, FakeJira};
use jira_api::scenario::{
    SprintMix, add_issue, board_rank, close_first_sprint, fake_year, in_sprint, set_boards,
    set_sprint, sprint_cap, sprint_mix, sprint_mix_world as mix_world, sprint_unmapped,
    start_second_sprint, utc_noon,
};
use support::board::{
    board_more, board_page_failed, end_of, first_page_gives_up, load_more, rate_limited_page_fails,
    whole,
};
use support::property::{done, pick};
use support::{
    MILLI, assert_board_read_tried_four_times_at_most, assert_revoked_session_keeps_no_board,
    assert_token_stays_out, assert_waits, captured_log, count, just_under, pane_view, rate_limited,
    requests_to, select_project, token_echoes,
};

const SCRUM_READS: [Call; 4] = [
    Call::Boards,
    Call::BoardConfiguration,
    Call::Sprints,
    Call::SprintIssues,
];
const ACTIVE_FIRST_PAGE: &str = "state=active&startAt=0";
const LINE: &str = "Jira board CASE board \u{b7} Scrum \u{b7} Sprint 14, ends Nov 28";
const PLAIN_LINE: &str = "Jira board CASE board \u{b7} Scrum";

fn sprintless_world() -> (FakeJira, SprintMix) {
    let (fake, mix) = mix_world();
    close_first_sprint(&fake);
    (fake, mix)
}

fn open_case(fake: &FakeJira) -> CoreHarness {
    board_open(fake, "CASE")
}

fn mix_columns(mix: &SprintMix) -> Vec<(String, Vec<String>)> {
    let [first, second, third, fourth, fifth, ..] = mix.keys.as_slice() else {
        panic!("the mix seeds seven issues");
    };
    named_columns(&[
        ("To Do", &[first, second, third]),
        ("In Progress", &[fourth]),
        ("In Review", &[]),
        ("Done", &[fifth]),
    ])
}

fn refresh_done(harness: &CoreHarness) {
    harness.send(Intent::Refresh);
    harness.settle_until(|_| board_sync(harness) == Some(Indicator::Updated));
    harness.settle();
}

fn leave_and_return(harness: &CoreHarness) {
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle();
    show_board(harness);
}

#[test]
fn a_scrum_board_reads_its_configuration_its_active_sprint_and_that_sprints_issues() {
    let (fake, mix) = mix_world();

    let harness = open_case(&fake);

    assert_eq!(drawn_columns(&harness), mix_columns(&mix));
    assert_eq!(column_counts(&harness), ["3", "1", "0", "1"]);
    assert_eq!(empty_line(&harness), None);
    assert_eq!(board_end(&harness), None);
    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
    assert_eq!(sent_calls(&fake), SCRUM_READS);
    assert_eq!(sent_details(&fake, Call::Sprints), [ACTIVE_FIRST_PAGE]);
    assert_eq!(requests_to(&fake, Call::Sprints)[0].target, "1");
    let columns = ["To Do", "In Progress", "In Review", "Done"];
    assert_eq!(
        sent_details(&fake, Call::SprintIssues),
        [format!(
            "project = CASE AND {}",
            status_clause(&fake, "1", &columns)
        )]
    );
    assert_eq!(requests_to(&fake, Call::SprintIssues)[0].target, "14");
    for key in [&mix.keys[5], &mix.keys[6], &mix.epic] {
        assert_eq!(drawn_card(&harness, key), None, "{key}");
    }
    let first = board_card(&harness, &mix.keys[0]);
    assert_eq!(first.epic.map(|chip| chip.key), Some(mix.epic.clone()));
}

#[test]
fn opening_refreshing_and_retrying_a_scrum_board_sends_only_its_reads() {
    let (fake, _) = mix_world();
    let harness = open_case(&fake);
    refresh_done(&harness);
    fake.fail_next(Call::Sprints, JiraError::status(500, Vec::new()));
    harness.send(Intent::Refresh);
    harness.settle_until(|_| board_view(&harness).banner.is_some());
    retry_board(&harness);
    harness.settle_until(|_| board_sync(&harness) == Some(Indicator::Updated));
    harness.advance(Duration::from_secs(60));

    let sent = sent_calls(&fake);
    assert!(
        sent.iter().all(|call| SCRUM_READS.contains(call)),
        "{sent:?}"
    );
    for call in SCRUM_READS {
        assert_eq!(count(&harness, call), 4, "{call:?}");
    }
    assert!(
        sent_details(&fake, Call::Sprints)
            .iter()
            .all(|detail| detail == ACTIVE_FIRST_PAGE)
    );
}

#[test]
fn the_line_names_another_year_and_drops_the_date_a_sprint_does_not_have() {
    let year = fake_year() + 1;
    let next_year = utc_noon(year, 12, 11);
    let dated = format!("{PLAIN_LINE} \u{b7} Sprint 14, ends Dec 11, {year}");
    let cases = [
        (Some(next_year.as_str()), dated.as_str()),
        (None, "Jira board CASE board \u{b7} Scrum \u{b7} Sprint 14"),
    ];
    for (end, expected) in cases {
        let fake = FakeJira::mockup_world();
        sprint_mix(&fake, end);

        let harness = open_case(&fake);

        assert_eq!(board_line(&harness).as_deref(), Some(expected), "{end:?}");
    }
}

#[test]
fn a_column_named_backlog_is_drawn_and_asked_for_on_a_scrum_board() {
    let (fake, mix) = mix_world();
    set_boards(
        &fake,
        "CASE",
        vec![BoardDef::new(
            1,
            "CASE board",
            "scrum",
            &[("Backlog", &["To Do"]), ("Done", &["Done"])],
        )],
    );

    let harness = open_case(&fake);

    assert_eq!(column_keys(&harness, "Backlog"), mix.keys[..3].to_vec());
    assert_eq!(
        sent_details(&fake, Call::SprintIssues),
        [format!(
            "project = CASE AND {}",
            status_clause(&fake, "1", &["Backlog", "Done"])
        )]
    );
}

#[test]
fn another_projects_issue_in_the_sprint_has_no_card() {
    let (fake, mix) = mix_world();
    let other = add_issue(&fake, "OPS", "Task", "Another team", "To Do");
    in_sprint(&fake, &other, 14);

    let harness = open_case(&fake);

    assert_eq!(drawn_columns(&harness), mix_columns(&mix));
}

#[test]
fn an_unmapped_status_makes_no_card_and_no_column() {
    let (fake, mix) = mix_world();
    let blocked = sprint_unmapped(&fake);

    let harness = open_case(&fake);

    assert_eq!(drawn_card(&harness, &blocked), None);
    assert_eq!(drawn_columns(&harness), mix_columns(&mix));
    assert_eq!(column_counts(&harness), ["3", "1", "0", "1"]);
}

#[test]
fn the_first_of_two_active_sprints_is_the_only_one_read() {
    let (fake, mix) = mix_world();
    set_sprint(&fake, 15, "active", Some(&utc_noon(fake_year(), 12, 12)));

    let harness = open_case(&fake);

    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
    assert_eq!(drawn_card(&harness, &mix.keys[5]), None);
    let read = requests_to(&fake, Call::SprintIssues);
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].target, "14");
}

#[test]
fn a_board_with_no_active_sprint_reads_no_issue_and_keeps_its_name_in_the_line() {
    let (fake, _) = sprintless_world();

    let harness = open_case(&fake);

    assert_eq!(board_content(&harness), BoardContent::NoSprint);
    assert_eq!(board_line(&harness).as_deref(), Some(PLAIN_LINE));
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(sent_calls(&fake), SCRUM_READS[..3]);
}

#[test]
fn a_project_with_no_board_sends_no_sprint_read() {
    let (fake, _) = mix_world();
    set_boards(&fake, "CASE", Vec::new());

    let harness = open_case(&fake);

    assert_eq!(board_content(&harness), BoardContent::NoBoard);
    assert_eq!(board_line(&harness), None);
    assert_eq!(sent_calls(&fake), [Call::Boards]);
}

#[test]
fn a_kanban_board_reads_no_sprint() {
    let fake = FakeJira::mockup_world();
    board_rank(&fake);

    let harness = board_open(&fake, "CASE1");

    assert_eq!(
        board_line(&harness).as_deref(),
        Some("Jira board CASE1 board \u{b7} Kanban")
    );
    assert_eq!(count(&harness, Call::Sprints), 0);
    assert_eq!(count(&harness, Call::SprintIssues), 0);
    assert_eq!(count(&harness, Call::BoardIssues), 1);
}

#[test]
fn an_empty_sprint_is_columns_at_zero_with_a_line_naming_it() {
    for blocked_only in [false, true] {
        let fake = FakeJira::mockup_world();
        if blocked_only {
            sprint_unmapped(&fake);
        }

        let harness = open_case(&fake);

        assert_eq!(column_counts(&harness), ["0", "0", "0", "0"]);
        assert_eq!(
            empty_line(&harness).as_deref(),
            Some("No issue in Sprint 14 is in a board column yet"),
            "{blocked_only}"
        );
    }
}

#[test]
fn cards_keep_the_boards_rank_inside_a_column_whatever_their_priority() {
    for moved in [false, true] {
        let (fake, mix) = mix_world();
        let mut expected = mix.keys[..3].to_vec();
        if moved {
            fake.with_world(|world| world.rank_before(&mix.keys[2], &mix.keys[0]));
            expected.rotate_right(1);
        }

        let harness = open_case(&fake);

        assert_eq!(column_keys(&harness, "To Do"), expected, "{moved}");
    }
}

#[test]
fn a_sprint_over_a_thousand_cards_ends_cut_off_and_load_more_reads_on() {
    for (total, shown, end, pages) in [
        (1250, 1000, Some(board_more(1000)), 10),
        (1000, 1000, None, 10),
        (150, 150, None, 2),
    ] {
        let fake = FakeJira::mockup_world();
        let keys = sprint_cap(&fake, total);

        let harness = open_case(&fake);
        harness.advance(Duration::from_secs(60));

        assert_eq!(column_keys(&harness, "To Do"), keys[..shown], "{total}");
        assert_eq!(end_of(&harness), end, "{total}");
        assert_eq!(count(&harness, Call::SprintIssues), pages, "{total}");
        let count = match (shown, &end) {
            (1000, Some(_)) => "1,000+",
            (1000, None) => "1,000",
            _ => "150",
        };
        assert_eq!(column_counts(&harness)[0], count, "{total}");
        if end.is_some() {
            load_more(&harness);
            whole(&harness);
            assert_eq!(column_keys(&harness, "To Do"), keys, "{total}");
            assert_eq!(column_counts(&harness)[0], "1,250", "{total}");
        }
    }
}

#[test]
fn a_key_answered_on_two_sprint_pages_makes_one_card() {
    let fake = FakeJira::mockup_world();
    let keys = sprint_cap(&fake, 150);
    let harness = board_ready(&fake, "CASE");
    let first = fake.hold(Call::SprintIssues);
    show_board(&harness);
    await_sent(&harness, Call::SprintIssues, 1);
    let second = fake.hold(Call::SprintIssues);
    first.release();
    await_sent(&harness, Call::SprintIssues, 2);
    fake.with_world(|world| world.rank_before(&keys[0], &keys[149]));

    second.release();
    board_loaded(&harness);

    let drawn = card_keys(&harness);
    assert_eq!(drawn.iter().filter(|key| **key == keys[0]).count(), 1);
    assert_eq!(drawn[0], keys[0]);
}

#[test]
fn the_columns_and_the_line_draw_before_the_first_sprint_page_and_each_page_adds_its_cards() {
    let fake = FakeJira::mockup_world();
    let keys = sprint_cap(&fake, 101);
    let harness = board_ready(&fake, "CASE");
    let first = fake.hold(Call::SprintIssues);
    show_board(&harness);
    await_sent(&harness, Call::SprintIssues, 1);
    assert_eq!(card_keys(&harness), Vec::<String>::new());
    assert_eq!(end_of(&harness), Some(ListEnd::Loading));
    let line = board_line(&harness).unwrap();
    assert!(
        line.starts_with("Jira board CASE board \u{b7} Scrum \u{b7} Sprint 14"),
        "{line}"
    );
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    let second = fake.hold(Call::SprintIssues);

    first.release();
    await_sent(&harness, Call::SprintIssues, 2);

    assert_eq!(column_keys(&harness, "To Do"), keys[..100]);
    assert_eq!(column_counts(&harness)[0], "100+");
    second.release();
    whole(&harness);
    assert_eq!(card_keys(&harness).len(), 101);
    assert_eq!(column_counts(&harness)[0], "101");
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
}

#[test]
fn any_failed_scrum_read_is_one_failure_message_with_no_line() {
    let status = |code| JiraError::status(code, Vec::new());
    let cases = [
        (
            Call::Boards,
            status(500),
            "Jira answered with 500 Internal Server Error",
        ),
        (
            Call::BoardConfiguration,
            status(404),
            "Jira answered with 404 Not Found",
        ),
        (
            Call::Sprints,
            status(400),
            "Jira answered with 400 Bad Request",
        ),
        (
            Call::Sprints,
            status(404),
            "Jira answered with 404 Not Found",
        ),
        (
            Call::Sprints,
            status(500),
            "Jira answered with 500 Internal Server Error",
        ),
        (
            Call::Sprints,
            JiraError::Unreachable,
            "Jira could not be reached",
        ),
    ];
    for (call, error, text) in cases {
        let (fake, _) = mix_world();
        let harness = board_ready(&fake, "CASE");
        fake.fail_next(call, error.clone());

        show_board(&harness);
        board_loaded(&harness);
        harness.advance(Duration::from_secs(60));

        assert_eq!(board_failure(&harness), text, "{call:?} {error:?}");
        assert_eq!(board_view(&harness).banner, None);
        assert_eq!(board_line(&harness), None, "{call:?} {error:?}");
        assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
        let sent = SCRUM_READS.iter().position(|held| *held == call).unwrap();
        assert_eq!(sent_calls(&fake), SCRUM_READS[..=sent]);
    }
}

#[test]
fn a_failed_first_sprint_page_keeps_the_columns_and_try_again_asks_the_first_page_again() {
    let status = |code| JiraError::status(code, Vec::new());
    for error in [
        status(400),
        status(404),
        status(500),
        JiraError::Unreachable,
        rate_limited(None),
    ] {
        let (fake, mix) = mix_world();
        let harness = board_ready(&fake, "CASE");
        fake.fail_next(Call::SprintIssues, error.clone());

        show_board(&harness);
        board_loaded(&harness);
        harness.advance(Duration::from_secs(60));

        assert_eq!(board_line(&harness).as_deref(), Some(LINE), "{error:?}");
        let names: Vec<String> = drawn_columns(&harness)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            ["To Do", "In Progress", "In Review", "Done"],
            "{error:?}"
        );
        assert_eq!(card_keys(&harness), Vec::<String>::new(), "{error:?}");
        assert_eq!(end_of(&harness), Some(board_page_failed(0)), "{error:?}");
        assert_eq!(board_view(&harness).banner, None, "{error:?}");
        assert_eq!(
            board_sync(&harness),
            Some(Indicator::RefreshFailed),
            "{error:?}"
        );
        assert_eq!(sent_calls(&fake), SCRUM_READS, "{error:?}");

        load_more(&harness);
        whole(&harness);

        assert_eq!(drawn_columns(&harness), mix_columns(&mix), "{error:?}");
        let tokens: Vec<_> = requests_to(&fake, Call::SprintIssues)
            .into_iter()
            .map(|request| request.token)
            .collect();
        assert_eq!(tokens, [None, None], "{error:?}");
    }
}

#[test]
fn a_sprint_page_rate_limited_four_times_fails_that_page_with_no_fifth_attempt() {
    let fake = FakeJira::mockup_world();
    let keys = sprint_cap(&fake, 101);
    let harness = board_ready(&fake, "CASE");
    let first = fake.hold(Call::SprintIssues);
    show_board(&harness);
    await_sent(&harness, Call::SprintIssues, 1);
    for _ in 0..4 {
        fake.fail_next(Call::SprintIssues, rate_limited(Some(1)));
    }
    first.release();
    await_sent(&harness, Call::SprintIssues, 2);

    rate_limited_page_fails(&harness, Call::SprintIssues, |harness| {
        assert_eq!(end_of(harness), Some(ListEnd::Loading));
    });

    assert_eq!(column_keys(&harness, "To Do"), keys[..100]);
    let sent = requests_to(&fake, Call::SprintIssues);
    assert_eq!(sent.len(), 5);
    assert!(sent[1].token.is_some());
    assert!(
        sent[2..]
            .iter()
            .all(|request| request.token == sent[1].token)
    );
    load_more(&harness);
    whole(&harness);
    assert_eq!(column_keys(&harness, "To Do"), keys);
}

#[test]
fn a_sprint_first_page_with_no_answer_for_thirty_seconds_fails_that_page_alone() {
    let (fake, _) = mix_world();
    let harness = board_ready(&fake, "CASE");
    let held = fake.hold(Call::SprintIssues);
    show_board(&harness);
    await_sent(&harness, Call::SprintIssues, 1);

    first_page_gives_up(&harness);

    assert_eq!(card_keys(&harness), Vec::<String>::new());
    held.release();
    harness.settle();
    assert_eq!(end_of(&harness), Some(board_page_failed(0)));
    assert_eq!(card_keys(&harness), Vec::<String>::new());
    assert_eq!(count(&harness, Call::SprintIssues), 1);
}

#[test]
fn a_sprint_read_with_no_answer_for_thirty_seconds_fails_the_load() {
    let call = Call::Sprints;
    {
        let (fake, _) = mix_world();
        let harness = board_ready(&fake, "CASE");
        let held = fake.hold(call);
        show_board(&harness);
        await_sent(&harness, call, 1);

        harness.advance(just_under(NO_ANSWER));
        assert_eq!(board_content(&harness), BoardContent::Loading, "{call:?}");
        harness.advance(MILLI);
        board_loaded(&harness);

        assert_eq!(board_failure(&harness), "Jira could not be reached");
        held.release();
        harness.settle();
        assert_eq!(board_failure(&harness), "Jira could not be reached");
        assert_eq!(count(&harness, call), 1, "{call:?}");
    }
}

#[test]
fn try_again_after_a_failed_sprint_list_starts_at_the_board_list() {
    let (fake, mix) = mix_world();
    let harness = board_ready(&fake, "CASE");
    fake.fail_next(Call::Sprints, JiraError::status(500, Vec::new()));
    show_board(&harness);
    board_loaded(&harness);
    fake.clear_requests();
    let list = fake.hold(Call::Boards);

    retry_board(&harness);

    assert_eq!(board_content(&harness), BoardContent::Loading);
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    list.release();
    board_loaded(&harness);
    assert_eq!(drawn_columns(&harness), mix_columns(&mix));
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(sent_calls(&fake), SCRUM_READS);
}

#[test]
fn a_rate_limited_sprint_page_is_asked_again_on_the_same_token() {
    let fake = FakeJira::mockup_world();
    sprint_cap(&fake, 101);
    let harness = board_ready(&fake, "CASE");
    let first = fake.hold(Call::SprintIssues);
    show_board(&harness);
    await_sent(&harness, Call::SprintIssues, 1);
    fake.fail_next(Call::SprintIssues, rate_limited(Some(1)));
    first.release();
    await_sent(&harness, Call::SprintIssues, 2);

    assert_waits(&harness, Call::SprintIssues, 1, 2, |harness| {
        assert_eq!(end_of(harness), Some(ListEnd::Loading));
        assert_eq!(column_counts(harness)[0], "100+");
    });
    whole(&harness);

    assert_eq!(card_keys(&harness).len(), 101);
    let sent = requests_to(&fake, Call::SprintIssues);
    assert_eq!(sent.len(), 3);
    assert!(sent[1].token.is_some());
    assert_eq!(sent[2].token, sent[1].token);
}

#[test]
fn every_scrum_board_read_is_tried_four_times_at_most() {
    for call in &SCRUM_READS[..3] {
        for refusals in [3, 4] {
            let (fake, mix) = mix_world();
            let cards: Vec<String> = mix_columns(&mix)
                .into_iter()
                .flat_map(|(_, keys)| keys)
                .collect();
            assert_board_read_tried_four_times_at_most(&fake, "CASE", *call, refusals, &cards);
        }
    }
}

#[test]
fn a_401_on_a_sprint_read_returns_to_sign_in_and_keeps_no_board() {
    for call in [Call::Sprints, Call::SprintIssues] {
        for refreshing in [false, true] {
            let (fake, _) = mix_world();
            let harness = if refreshing {
                open_case(&fake)
            } else {
                board_ready(&fake, "CASE")
            };
            fake.fail_next(call, JiraError::status(401, Vec::new()));

            let case = format!("{call:?} {refreshing}");
            assert_revoked_session_keeps_no_board(&harness, &fake, "CASE", refreshing, &case);
        }
    }
}

#[test]
fn a_revisit_shows_the_kept_sprint_then_the_new_one() {
    let (fake, mix) = mix_world();
    let harness = open_case(&fake);
    let kept = (board_content(&harness), board_line(&harness));
    let second = start_second_sprint(&fake);
    let held = fake.hold(Call::Boards);

    leave_and_return(&harness);

    assert_eq!((board_content(&harness), board_line(&harness)), kept);
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    held.release();
    harness.settle_until(|_| board_sync(&harness) == Some(Indicator::Updated));
    assert_eq!(
        board_line(&harness).as_deref(),
        Some("Jira board CASE board \u{b7} Scrum \u{b7} Sprint 15, ends Dec 12")
    );
    assert_eq!(
        drawn_columns(&harness),
        named_columns(&[
            ("To Do", &[&mix.keys[5]]),
            ("In Progress", &[&second]),
            ("In Review", &[]),
            ("Done", &[]),
        ])
    );
}

#[test]
fn a_refresh_crosses_between_an_active_sprint_and_none_in_both_directions() {
    let (fake, mix) = mix_world();
    let harness = open_case(&fake);
    close_first_sprint(&fake);

    refresh_done(&harness);

    assert_eq!(board_content(&harness), BoardContent::NoSprint);
    assert_eq!(board_line(&harness).as_deref(), Some(PLAIN_LINE));

    set_sprint(&fake, 14, "active", Some(&utc_noon(fake_year(), 11, 28)));
    refresh_done(&harness);

    assert_eq!(drawn_columns(&harness), mix_columns(&mix));
    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
}

#[test]
fn a_failed_refresh_keeps_a_board_and_a_no_sprint_view_under_its_message() {
    for (fake, _) in [mix_world(), sprintless_world()] {
        let harness = open_case(&fake);
        let kept = (board_content(&harness), board_line(&harness));
        fake.fail_next(Call::Sprints, JiraError::status(500, Vec::new()));

        harness.send(Intent::Refresh);
        harness.settle_until(|_| board_view(&harness).banner.is_some());

        assert_eq!((board_content(&harness), board_line(&harness)), kept);
        assert_eq!(
            board_view(&harness).banner.as_deref(),
            Some("Jira answered with 500 Internal Server Error")
        );
        assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
        let held = fake.hold(Call::Boards);
        retry_board(&harness);
        assert_eq!((board_content(&harness), board_line(&harness)), kept);
        assert_eq!(board_view(&harness).banner, None);
        assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
        held.release();
        harness.settle_until(|_| board_sync(&harness) == Some(Indicator::Updated));
    }
}

#[test]
fn switching_project_during_a_sprint_read_keeps_and_shows_nothing_of_it() {
    let (fake, _) = mix_world();
    let harness = board_ready(&fake, "CASE");
    let late = fake.hold_on(Call::SprintIssues, "14");
    show_board(&harness);
    await_sent(&harness, Call::SprintIssues, 1);
    let _ = harness.published();

    select_project(&harness, "OPS");
    board_loaded(&harness);
    let switched = harness.snapshot();
    late.release();
    harness.settle();

    assert_eq!(harness.snapshot(), switched);
    for snapshot in harness.published() {
        let board = board_of(&snapshot).unwrap();
        assert_eq!(board.project_key, "OPS");
        let line = board_line_of(&snapshot);
        assert!(
            line.as_deref()
                .is_none_or(|line| !line.contains("Sprint 14")),
            "{line:?}"
        );
    }
    let held = fake.hold_on(Call::Boards, "CASE");
    select_project(&harness, "CASE");
    assert_eq!(board_content(&harness), BoardContent::Loading);
    assert_eq!(board_line(&harness), None);
    held.release();
}

#[test]
fn the_token_is_in_no_sprint_failure_line_snapshot_or_log() {
    let log = captured_log();
    let (fake, _) = mix_world();
    let harness = board_ready(&fake, "CASE");
    let _ = harness.published();
    for error in token_echoes() {
        fake.fail_next(Call::Sprints, error);
        show_board(&harness);
        board_loaded(&harness);

        let line = board_failure(&harness);

        assert!(!line.contains(TEST_TOKEN), "{line}");
        harness.send(Intent::ShowView {
            view: ViewKind::Issues,
        });
    }
    for error in token_echoes() {
        fake.fail_next(Call::SprintIssues, error);
        show_board(&harness);
        board_loaded(&harness);

        harness.settle_until(|_| end_of(&harness) == Some(board_page_failed(0)));

        let board = format!("{:?}", board_view(&harness));
        assert!(!board.contains(TEST_TOKEN), "{board}");
        harness.send(Intent::ShowView {
            view: ViewKind::Issues,
        });
    }

    assert_token_stays_out(&harness, log.path());
}

#[test]
fn a_sprint_moved_from_the_pane_leaves_the_board_and_returns_last_in_its_column() {
    let (fake, mix) = mix_world();
    let harness = open_case(&fake);
    let moved = mix.keys[1].clone();
    open_board_card(&harness, &moved);
    harness.settle();

    pick(&harness, "Sprint", "Sprint 15");
    done(&harness, "Sprint");
    harness.settle();

    assert_eq!(drawn_card(&harness, &moved), None);
    assert_eq!(column_counts(&harness), ["2", "1", "0", "1"]);
    assert_eq!(pane_view(&harness).key, moved);

    pick(&harness, "Sprint", "Sprint 14");
    done(&harness, "Sprint");
    harness.settle();

    let [first, second, third, fourth, fifth, ..] = mix.keys.as_slice() else {
        panic!("the mix seeds seven issues");
    };
    assert_eq!(
        drawn_columns(&harness),
        named_columns(&[
            ("To Do", &[first, third, second]),
            ("In Progress", &[fourth]),
            ("In Review", &[]),
            ("Done", &[fifth]),
        ])
    );

    pick(&harness, "Sprint", "Sprint 15");
    done(&harness, "Sprint");
    harness.settle();
    let held = fake.hold(Call::Boards);
    leave_and_return(&harness);

    assert_eq!(drawn_card(&harness, &moved), None);
    held.release();
    harness.settle_until(|_| board_sync(&harness) == Some(Indicator::Updated));
    assert_eq!(drawn_card(&harness, &moved), None);
}
