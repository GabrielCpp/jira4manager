#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::{
    BacklogContent, BoardIntent, BoardTab, Indicator, KanbanBacklogView, ListEnd, ListId,
};
use j4m_core::test_support::{
    CoreHarness, Extent, TEST_TOKEN, await_sent, backlog_failure, backlog_loaded, backlog_of,
    backlog_open, backlog_view, board_end, board_line, board_loaded, board_of, board_open,
    board_ready, board_sync, choice_of, choose_board, drawn_columns, edit_issue_record,
    kanban_backlog, kanban_keys, kanban_keys_of, retry_board, sent_calls, sent_details,
    show_backlog, show_board, show_tab, tab_label, tab_strip,
};
use jira_api::JiraError;
use jira_api::local_jira::{BacklogFault, BoardDef, Call, FakeJira, FakeSection};
use jira_api::scenario::{
    KANBAN_CAP_ISSUES, KanbanRank, add_issue, board_unreadable, fault_backlog, kanban_cap,
    kanban_empty, kanban_rank, kanban_shapes, set_boards,
};
use serde_json::json;
use support::{
    assert_backlog_failure_hides_the_token, assert_token_stays_out, captured_log, count, open_row,
    pane_view, pick_status, rate_limited, refresh_done, requests_to, select_project,
    settle_refresh, token_echoes,
};

const LINE: &str = "Jira board CASE1 board \u{b7} Kanban";
const BOARD: &str = "CASE1 board";
const THREE: &str = "3 issues in the Backlog status, in the order Jira ranks them.";
const WAITING_ID: &str = "20010";
const TO_DO_ID: &str = "20011";
const FALLBACK: &str = "(project = CASE1) AND status in (20010) ORDER BY Rank ASC";
const ROW_CAP: usize = 1_000;

fn ranked() -> (FakeJira, KanbanRank) {
    let fake = FakeJira::mockup_world();
    let rank = kanban_rank(&fake);
    (fake, rank)
}

fn three(rank: &KanbanRank) -> [String; 3] {
    [rank.low.clone(), rank.highest.clone(), rank.medium.clone()]
}

fn fault(fake: &FakeJira, status: u16, after: usize) {
    fault_backlog(fake, BOARD, Some(BacklogFault { status, after })).unwrap();
}

fn clear_fault(fake: &FakeJira) {
    fault_backlog(fake, BOARD, None).unwrap();
}

fn capped_keys() -> Vec<String> {
    (101..101 + ROW_CAP).map(|n| format!("CASE1-{n}")).collect()
}

fn retry(harness: &CoreHarness) {
    harness.send(Intent::Board(BoardIntent::Retry));
    settle_refresh(harness);
}

fn shown_count(harness: &CoreHarness) -> Option<String> {
    tab_strip(harness).and_then(|(_, backlog)| backlog.flatten())
}

fn end_of(held: &KanbanBacklogView) -> Option<ListEnd> {
    held.end.as_ref().map(|view| view.end.clone())
}

fn backlog_more(rows: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(rows),
        name: copy::load_more_in(ListPlace::Backlog, rows),
        busy: false,
    }
}

fn backlog_page_failed(rows: usize) -> ListEnd {
    ListEnd::PageFailed {
        line: copy::page_failed_line(rows),
        name: copy::try_again_in(ListPlace::Backlog, rows),
    }
}

fn load_more(harness: &CoreHarness) {
    harness.send(Intent::LoadMore {
        list: ListId::KanbanBacklog,
    });
}

fn awaiting_the_first_page(harness: &CoreHarness) {
    let held = kanban_backlog(harness);
    assert_eq!(end_of(&held), Some(ListEnd::Loading));
    assert_eq!((held.line, held.rows, held.empty), (None, Vec::new(), None));
    assert_eq!(shown_count(harness).as_deref(), Some("\u{2014}"));
}

fn whole(harness: &CoreHarness) {
    harness.settle_until(|_| end_of(&kanban_backlog(harness)).is_none());
    harness.settle();
}

fn failed_with_nothing(harness: &CoreHarness) -> String {
    assert_eq!(board_sync(harness), Some(Indicator::RefreshFailed));
    assert_eq!(shown_count(harness), None);
    assert_eq!(backlog_view(harness).banner, None);
    backlog_failure(harness)
}

#[test]
fn a_kanban_board_offers_backlog_once_its_configuration_answers_before_its_cards() {
    let fake = FakeJira::mockup_world();
    let harness = board_ready(&fake, "CASE1");
    let configuration = fake.hold(Call::BoardConfiguration);
    let cards = fake.hold(Call::BoardIssues);

    show_board(&harness);
    harness.settle();
    assert_eq!(tab_strip(&harness), Some((BoardTab::Board, None)));

    configuration.release();
    harness.settle_until(|_| tab_strip(&harness).is_some_and(|(_, backlog)| backlog.is_some()));

    assert_eq!(tab_strip(&harness), Some((BoardTab::Board, Some(None))));
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog"));
    assert_eq!(
        board_end(&harness).map(|view| view.end),
        Some(ListEnd::Loading)
    );
    cards.release();
    board_loaded(&harness);
}

#[test]
fn a_board_without_a_backlog_column_offers_the_board_tab_alone() {
    let fake = FakeJira::mockup_world();
    let harness = board_open(&fake, "OPS");
    assert_eq!(tab_strip(&harness), Some((BoardTab::Board, None)));

    let harness = board_open(&fake, "MULTI");
    choose_board(&harness, "MULTI lite");
    board_loaded(&harness);

    assert_eq!(tab_strip(&harness), Some((BoardTab::Board, None)));
}

#[test]
fn a_failed_first_configuration_draws_no_tab_and_a_later_failure_keeps_it() {
    let (fake, rank) = ranked();
    board_unreadable(&fake, BOARD, true).unwrap();
    let harness = board_open(&fake, "CASE1");
    assert!(tab_strip(&harness).is_none_or(|(_, backlog)| backlog.is_none()));

    board_unreadable(&fake, BOARD, false).unwrap();
    retry_board(&harness);
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);

    board_unreadable(&fake, BOARD, true).unwrap();
    refresh_done(&harness);

    assert_eq!(
        tab_strip(&harness),
        Some((BoardTab::Backlog, Some(Some("3".to_owned()))))
    );
    assert!(backlog_view(&harness).banner.is_some());
    assert_eq!(kanban_keys(&harness), three(&rank));
}

#[test]
fn a_backlog_draws_the_columns_rows_in_rank_order_under_its_line_and_count() {
    let (fake, rank) = ranked();

    let harness = backlog_open(&fake, "CASE1");

    let held = kanban_backlog(&harness);
    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(held.line.as_deref(), Some(THREE));
    assert_eq!((held.empty, held.end), (None, None));
    assert_eq!(shown_count(&harness).as_deref(), Some("3"));
    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(
        sent_calls(&fake),
        [Call::Boards, Call::BoardConfiguration, Call::BoardBacklog]
    );
}

#[test]
fn a_new_waiting_issue_and_a_new_rank_show_after_a_refresh() {
    let (fake, rank) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    let fresh = add_issue(&fake, "CASE1", "Task", "Label every field", "Backlog");

    refresh_done(&harness);
    assert_eq!(
        kanban_keys(&harness),
        [&three(&rank)[..], std::slice::from_ref(&fresh)].concat()
    );

    fake.with_world(|world| world.rank_before(&rank.medium, &rank.low));
    refresh_done(&harness);

    assert_eq!(kanban_keys(&harness)[0], rank.medium);
}

#[test]
fn the_tab_counts_the_drawn_rows_once_a_backlog_is_drawn_and_keeps_it_on_board() {
    let (fake, _) = ranked();
    let harness = board_open(&fake, "CASE1");
    assert_eq!(shown_count(&harness), None);
    let held = fake.hold(Call::BoardBacklog);

    show_backlog(&harness);
    harness.settle();
    awaiting_the_first_page(&harness);
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));

    held.release();
    backlog_loaded(&harness);
    assert_eq!(shown_count(&harness).as_deref(), Some("3"));
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);

    assert_eq!(shown_count(&harness).as_deref(), Some("3"));
}

#[test]
fn an_empty_backlog_and_a_column_with_no_status_explain_themselves() {
    let fake = FakeJira::mockup_world();
    kanban_empty(&fake);
    let harness = backlog_open(&fake, "CASE1");
    let held = kanban_backlog(&harness);
    assert_eq!(held.empty.as_deref(), Some(copy::KANBAN_BACKLOG_EMPTY));
    assert_eq!((held.line, held.rows, held.end), (None, Vec::new(), None));
    assert_eq!(shown_count(&harness).as_deref(), Some("0"));
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));

    let fake = FakeJira::mockup_world();
    let _ = kanban_shapes(&fake);
    let harness = board_open(&fake, "CASE1");
    choose_board(&harness, "CASE1 bare");
    board_loaded(&harness);
    fake.clear_requests();
    show_backlog(&harness);
    backlog_loaded(&harness);

    assert_eq!(
        kanban_backlog(&harness).empty.as_deref(),
        Some(copy::KANBAN_BACKLOG_EMPTY)
    );
    assert_eq!(sent_calls(&fake), [Call::Boards, Call::BoardConfiguration]);
}

#[test]
fn a_simple_board_drops_epics_and_sub_tasks_and_names_every_column_status() {
    let fake = FakeJira::mockup_world();
    let shapes = kanban_shapes(&fake);
    let harness = board_open(&fake, "CASE1");
    choose_board(&harness, "CASE1 simple");
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    let keys = kanban_keys(&harness);
    assert!(
        !keys.contains(&shapes.epic) && !keys.contains(&shapes.subtask),
        "{keys:?}"
    );

    choose_board(&harness, "CASE1 icebox");
    backlog_loaded(&harness);

    let keys = kanban_keys(&harness);
    assert!(
        keys.contains(&shapes.epic) && keys.contains(&shapes.frozen),
        "{keys:?}"
    );
    assert_eq!(
        kanban_backlog(&harness).line,
        Some(copy::kanban_backlog_line(
            keys.len(),
            &["Backlog", "Icebox"],
            Extent::Whole
        ))
    );
}

#[test]
fn a_status_the_project_does_not_list_is_named_from_a_row_and_one_with_neither_is_left_out() {
    let fake = FakeJira::mockup_world();
    let shapes = kanban_shapes(&fake);
    fake.with_world(|world| world.hide_status("CASE1", "Icebox"));
    let harness = board_open(&fake, "CASE1");
    choose_board(&harness, "CASE1 icebox");
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    let line = kanban_backlog(&harness).line.unwrap();
    assert!(line.contains("Backlog and Icebox statuses"), "{line}");

    fake.with_world(|world| world.forget_issue(&shapes.frozen));
    refresh_done(&harness);

    let line = kanban_backlog(&harness).line.unwrap();
    assert!(line.contains("in the Backlog status,"), "{line}");
}

fn emptied_icebox() -> FakeJira {
    let fake = FakeJira::mockup_world();
    let shapes = kanban_shapes(&fake);
    fake.with_world(|world| world.forget_issue(&shapes.frozen));
    fake
}

fn icebox_backlog(harness: &CoreHarness) {
    choose_board(harness, "CASE1 icebox");
    board_loaded(harness);
    show_backlog(harness);
    backlog_loaded(harness);
}

fn reached_from_board(fake: &FakeJira) -> CoreHarness {
    let harness = board_open(fake, "CASE");
    fake.clear_requests();
    select_project(&harness, "CASE1");
    board_loaded(&harness);
    harness
}

fn line_names(harness: &CoreHarness, names: &[&str]) {
    let held = kanban_backlog(harness);
    assert_eq!(
        held.line,
        Some(copy::kanban_backlog_line(
            held.rows.len(),
            names,
            Extent::Whole
        ))
    );
}

#[test]
fn a_project_reached_from_board_names_every_column_status_and_keeps_the_names() {
    let fake = emptied_icebox();
    let harness = reached_from_board(&fake);

    icebox_backlog(&harness);

    line_names(&harness, &["Backlog", "Icebox"]);
    refresh_done(&harness);
    assert_eq!(backlog_view(&harness).banner, None);
    line_names(&harness, &["Backlog", "Icebox"]);
    assert_eq!(count(&harness, Call::ProjectStatuses), 1);
}

#[test]
fn a_failed_statuses_read_draws_the_backlog_with_the_names_its_rows_hold() {
    let fake = emptied_icebox();
    let harness = board_open(&fake, "CASE");
    fake.clear_requests();
    for _ in 0..3 {
        fake.fail_next(Call::ProjectStatuses, JiraError::status(500, Vec::new()));
    }
    select_project(&harness, "CASE1");
    board_loaded(&harness);

    icebox_backlog(&harness);

    assert_eq!(backlog_view(&harness).banner, None);
    line_names(&harness, &["Backlog"]);
    assert_eq!(count(&harness, Call::ProjectStatuses), 3);
    refresh_done(&harness);
    line_names(&harness, &["Backlog", "Icebox"]);
}

#[test]
fn a_backlog_reads_the_statuses_only_when_the_session_holds_none() {
    let fake = emptied_icebox();
    let harness = board_open(&fake, "CASE1");
    fake.clear_requests();

    icebox_backlog(&harness);

    line_names(&harness, &["Backlog", "Icebox"]);
    assert_eq!(count(&harness, Call::ProjectStatuses), 0);
    let single = emptied_icebox();
    let harness = reached_from_board(&single);
    show_backlog(&harness);
    backlog_loaded(&harness);
    line_names(&harness, &["Backlog"]);
    assert_eq!(count(&harness, Call::ProjectStatuses), 1);
}

#[test]
fn a_kanban_row_shows_its_first_label_alone_its_age_and_an_absent_part_as_nothing() {
    let (fake, rank) = ranked();
    let epic = add_issue(&fake, "CASE1", "Epic", "Portal accessibility", "To Do");
    edit_issue_record(&fake, &rank.low, |issue| {
        issue.parent = Some(epic.clone());
        issue.labels = vec!["a11y".to_owned(), "audit".to_owned(), "ui".to_owned()];
        issue.assignee = Some(jira_api::world::MANAGER_ID.to_owned());
        issue.updated = -3 * 86_400;
    });

    let harness = backlog_open(&fake, "CASE1");

    let rows = kanban_backlog(&harness).rows;
    let first = &rows[0];
    assert_eq!(first.labels, ["a11y"]);
    assert_eq!(first.more_labels, None);
    assert_eq!(first.priority, None);
    assert_eq!(first.issue_type.as_deref(), Some("Task"));
    assert!(first.assignee.is_some());
    assert!(first.age.ends_with('d'), "{}", first.age);
    let chip = first.epic.clone().unwrap();
    assert_eq!((chip.key, chip.opens), (epic, true));
    let bare = &rows[1];
    assert_eq!(
        (
            bare.labels.clone(),
            bare.epic.clone(),
            bare.assignee.clone(),
            bare.age.as_str()
        ),
        (Vec::new(), None, None, "just now")
    );
}

#[test]
fn a_row_and_its_chip_open_in_the_pane_and_return_to_the_backlog() {
    let (fake, rank) = ranked();
    let epic = add_issue(&fake, "CASE1", "Epic", "Portal accessibility", "To Do");
    edit_issue_record(&fake, &rank.highest, |issue| {
        issue.parent = Some(epic.clone());
    });
    let harness = backlog_open(&fake, "CASE1");

    open_row(&harness, &rank.low);
    assert_eq!(pane_view(&harness).key, rank.low);
    let nav = support::main_view(&harness).nav.unwrap();
    assert_eq!(nav.origin_id, format!("backlog-row-{}", rank.low));
    assert_eq!(nav.back, copy::BACK_TO_BACKLOG);
    harness.send(Intent::ClosePane);

    harness.send(Intent::Board(BoardIntent::OpenRowEpic {
        row: rank.highest.clone(),
        epic: epic.clone(),
    }));
    harness.settle();

    assert_eq!(pane_view(&harness).key, epic);
    let nav = support::main_view(&harness).nav.unwrap();
    assert_eq!(nav.origin_id, format!("backlog-row-{}-epic", rank.highest));
}

#[test]
fn a_pane_move_out_of_the_column_takes_the_row_and_the_count_and_a_move_back_restores_them() {
    let (fake, rank) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    open_row(&harness, &rank.highest);

    pick_status(&harness, &rank.highest, TO_DO_ID);
    harness.settle();

    assert_eq!(
        kanban_keys(&harness),
        [rank.low.clone(), rank.medium.clone()]
    );
    assert_eq!(shown_count(&harness).as_deref(), Some("2"));
    assert!(
        kanban_backlog(&harness)
            .line
            .unwrap()
            .starts_with("2 issues")
    );

    pick_status(&harness, &rank.highest, WAITING_ID);
    harness.settle();

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(shown_count(&harness).as_deref(), Some("3"));
}

#[test]
fn a_first_page_400_reads_the_filter_once_and_searches_with_no_message() {
    let (fake, rank) = ranked();
    fault(&fake, 400, 0);

    let harness = backlog_open(&fake, "CASE1");

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(backlog_view(&harness).banner, None);
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(
        sent_calls(&fake),
        [
            Call::Boards,
            Call::BoardConfiguration,
            Call::BoardBacklog,
            Call::Filter,
            Call::Search,
        ]
    );
    assert_eq!(sent_details(&fake, Call::Search), [FALLBACK]);
    assert_eq!(sent_details(&fake, Call::Filter), ["10001"]);

    fake.clear_requests();
    clear_fault(&fake);
    refresh_done(&harness);

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(count(&harness, Call::Search), 1);
    assert_eq!(count(&harness, Call::BoardBacklog), 0);
    assert_eq!(count(&harness, Call::Filter), 0);
}

#[test]
fn a_backlog_of_thousands_draws_the_first_thousand_ends_cut_off_and_counts_them_by_either_path() {
    for refused in [false, true] {
        let fake = FakeJira::mockup_world();
        kanban_cap(&fake);
        if refused {
            fault(&fake, 400, 0);
        }

        let harness = backlog_open(&fake, "CASE1");

        let held = kanban_backlog(&harness);
        assert_eq!(kanban_keys(&harness), capped_keys(), "{refused}");
        assert_eq!(end_of(&held), Some(backlog_more(ROW_CAP)), "{refused}");
        assert_eq!(shown_count(&harness).as_deref(), Some("1,000+"));
        assert!(held.line.unwrap().starts_with("1,000+ issues"));
        let read = if refused {
            Call::Search
        } else {
            Call::BoardBacklog
        };
        assert_eq!(count(&harness, read), ROW_CAP / 100, "{refused}");
        if refused {
            assert!(
                sent_details(&fake, Call::Search)
                    .iter()
                    .all(|jql| jql == FALLBACK)
            );
        }

        load_more(&harness);
        whole(&harness);

        assert_eq!(kanban_keys(&harness).len(), KANBAN_CAP_ISSUES, "{refused}");
        assert_eq!(shown_count(&harness).as_deref(), Some("1,250"));
        assert!(
            kanban_backlog(&harness)
                .line
                .unwrap()
                .starts_with("1,250 issues")
        );
    }
}

#[test]
fn the_first_page_draws_while_a_later_page_waits_out_a_429() {
    let fake = FakeJira::mockup_world();
    kanban_cap(&fake);
    let harness = board_open(&fake, "CASE1");
    fake.clear_requests();
    let held = fake.hold(Call::BoardBacklog);
    show_backlog(&harness);
    harness.settle();
    awaiting_the_first_page(&harness);
    fake.fail_next(Call::BoardBacklog, rate_limited(Some(30)));

    held.release();
    harness.settle_until(|_| count(&harness, Call::BoardBacklog) >= 2);
    harness.settle();

    assert_eq!(kanban_keys(&harness), capped_keys()[..100]);
    assert_eq!(shown_count(&harness).as_deref(), Some("100+"));
    assert_eq!(end_of(&kanban_backlog(&harness)), Some(ListEnd::Loading));
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    harness.advance(Duration::from_secs(60));
    harness.settle_until(|_| end_of(&kanban_backlog(&harness)) == Some(backlog_more(ROW_CAP)));
    assert_eq!(kanban_keys(&harness).len(), ROW_CAP);
}

#[test]
fn a_failed_configuration_or_filter_read_is_one_message_with_no_list() {
    type Arrange = fn(&FakeJira);
    let cases: [(&str, Arrange, bool); 2] = [
        (
            "configuration",
            |fake| fake.refuse_next(Call::BoardConfiguration, 500),
            false,
        ),
        (
            "filter",
            |fake| {
                fault(fake, 400, 0);
                fake.refuse_next(Call::Filter, 500);
            },
            true,
        ),
    ];
    for (case, arrange, filtered) in cases {
        let fake = FakeJira::mockup_world();
        kanban_cap(&fake);
        let harness = board_open(&fake, "CASE1");
        fake.clear_requests();
        arrange(&fake);

        show_backlog(&harness);
        backlog_loaded(&harness);

        let _ = failed_with_nothing(&harness);
        assert_eq!(
            count(&harness, Call::Filter),
            usize::from(filtered),
            "{case}"
        );
        assert_eq!(count(&harness, Call::Search), 0, "{case}");
    }
}

#[test]
fn a_failed_first_backlog_page_keeps_the_tab_and_try_again_asks_the_first_page_again() {
    let (fake, rank) = ranked();
    fault(&fake, 500, 0);
    let harness = backlog_open(&fake, "CASE1");

    let held = kanban_backlog(&harness);
    assert_eq!(end_of(&held), Some(backlog_page_failed(0)));
    assert_eq!((held.line, held.rows, held.empty), (None, Vec::new(), None));
    assert_eq!(shown_count(&harness).as_deref(), Some("\u{2014}"));
    assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
    assert_eq!(backlog_view(&harness).banner, None);
    assert_eq!(count(&harness, Call::BoardBacklog), 1);
    clear_fault(&fake);
    fake.clear_requests();

    load_more(&harness);
    whole(&harness);

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(shown_count(&harness).as_deref(), Some("3"));
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(sent_calls(&fake), [Call::BoardBacklog]);
    assert_eq!(requests_to(&fake, Call::BoardBacklog)[0].token, None);
}

#[test]
fn a_failed_later_backlog_page_keeps_the_rows_and_try_again_asks_the_failed_page() {
    let fake = FakeJira::mockup_world();
    kanban_cap(&fake);
    fault(&fake, 400, 1);
    let harness = backlog_open(&fake, "CASE1");

    let held = kanban_backlog(&harness);
    assert_eq!(end_of(&held), Some(backlog_page_failed(100)));
    assert_eq!(kanban_keys(&harness), capped_keys()[..100]);
    assert_eq!(shown_count(&harness).as_deref(), Some("100+"));
    assert_eq!(count(&harness, Call::BoardBacklog), 2);
    assert_eq!(count(&harness, Call::Filter), 0);
    clear_fault(&fake);
    fake.clear_requests();

    load_more(&harness);
    harness.settle_until(|_| end_of(&kanban_backlog(&harness)) == Some(backlog_more(ROW_CAP)));

    assert_eq!(kanban_keys(&harness), capped_keys());
    let tokens: Vec<_> = requests_to(&fake, Call::BoardBacklog)
        .into_iter()
        .map(|request| request.token)
        .collect();
    assert_eq!(tokens.len(), 9);
    assert!(tokens.iter().all(Option::is_some));
}

#[test]
fn a_failed_second_search_page_keeps_the_first_and_try_again_asks_the_failed_page() {
    let fake = FakeJira::mockup_world();
    kanban_cap(&fake);
    fault(&fake, 400, 0);
    let harness = board_open(&fake, "CASE1");
    let held = fake.hold(Call::Search);
    show_backlog(&harness);
    harness.settle_until(|_| count(&harness, Call::Search) >= 1);
    harness.settle();
    fake.fail_next(Call::Search, JiraError::status(500, Vec::new()));

    held.release();
    harness.settle_until(|_| end_of(&kanban_backlog(&harness)) == Some(backlog_page_failed(100)));

    assert_eq!(kanban_keys(&harness), capped_keys()[..100]);
    assert_eq!(count(&harness, Call::Search), 2);
    load_more(&harness);
    harness.settle_until(|_| end_of(&kanban_backlog(&harness)) == Some(backlog_more(ROW_CAP)));
    assert_eq!(kanban_keys(&harness), capped_keys());
    let tokens: Vec<_> = requests_to(&fake, Call::Search)
        .into_iter()
        .map(|request| request.token)
        .collect();
    assert_eq!(tokens[1], tokens[2]);
    assert!(tokens[1].is_some());
}

#[test]
fn try_again_with_nothing_kept_reads_the_list_anew_until_it_answers() {
    let (fake, rank) = ranked();
    fault(&fake, 500, 0);
    let harness = backlog_open(&fake, "CASE1");
    for _ in 0..2 {
        assert_eq!(
            end_of(&kanban_backlog(&harness)),
            Some(backlog_page_failed(0))
        );
        let held = fake.hold(Call::BoardBacklog);
        load_more(&harness);
        awaiting_the_first_page(&harness);
        assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
        held.release();
        harness.settle_until(|_| board_sync(&harness) == Some(Indicator::RefreshFailed));
    }

    clear_fault(&fake);
    load_more(&harness);
    whole(&harness);

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_revisit_shows_the_kept_backlog_at_once_and_replaces_it() {
    let (fake, rank) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);
    let fresh = add_issue(&fake, "CASE1", "Task", "Label every field", "Backlog");
    let held = fake.hold(Call::BoardBacklog);

    show_backlog(&harness);
    harness.settle();

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    held.release();
    backlog_loaded(&harness);
    assert_eq!(kanban_keys(&harness).last(), Some(&fresh));
}

#[test]
fn a_failed_refresh_keeps_the_rows_under_a_try_again_until_one_succeeds() {
    let (fake, rank) = ranked();
    fault(&fake, 500, 1);
    let harness = backlog_open(&fake, "CASE1");

    refresh_done(&harness);

    for round in 0..2 {
        assert_eq!(
            end_of(&kanban_backlog(&harness)),
            Some(backlog_page_failed(3)),
            "{round}"
        );
        assert_eq!(kanban_keys(&harness), three(&rank));
        assert_eq!(kanban_backlog(&harness).line.as_deref(), Some(THREE));
        assert_eq!(shown_count(&harness).as_deref(), Some("3"));
        assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
        let held = fake.hold(Call::BoardBacklog);
        load_more(&harness);
        assert_eq!(kanban_keys(&harness), three(&rank));
        assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
        held.release();
        harness.settle_until(|_| board_sync(&harness) == Some(Indicator::RefreshFailed));
    }
    clear_fault(&fake);
    add_issue(&fake, "CASE1", "Task", "Label every field", "Backlog");
    load_more(&harness);
    whole(&harness);

    assert_eq!(kanban_keys(&harness).len(), 4);
    assert_eq!(backlog_view(&harness).banner, None);
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
}

fn two_kanban_boards() -> (FakeJira, String, String) {
    let fake = FakeJira::mockup_world();
    let column = |name, id, waiting: &[&str]| {
        let columns: [(&str, &[&str]); 3] = [
            ("Backlog", waiting),
            ("Doing", &["In Progress"]),
            ("Shipped", &["Done"]),
        ];
        BoardDef::new(id, name, "kanban", &columns)
    };
    set_boards(
        &fake,
        "MULTI",
        vec![
            BoardDef::new(4, "MULTI scrum", "scrum", &[("To Do", &["To Do"])]),
            column("MULTI flow", 5, &["Backlog"]),
            column("MULTI bravo", 7, &["To Do"]),
            BoardDef::new(
                6,
                "MULTI lite",
                "kanban",
                &[("Queue", &["Backlog", "To Do"])],
            ),
        ],
    );
    let flow = add_issue(&fake, "MULTI", "Task", "Waiting in flow", "Backlog");
    let bravo = add_issue(&fake, "MULTI", "Task", "Waiting in bravo", "To Do");
    (fake, flow, bravo)
}

fn flow_backlog(fake: &FakeJira) -> CoreHarness {
    let harness = board_open(fake, "MULTI");
    choose_board(&harness, "MULTI flow");
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    harness
}

#[test]
fn a_pick_on_backlog_of_a_board_never_answered_stays_and_never_shows_the_prior_rows() {
    let (fake, flow, bravo) = two_kanban_boards();
    let harness = flow_backlog(&fake);
    assert!(kanban_keys(&harness).contains(&flow));
    let held = fake.hold(Call::BoardConfiguration);
    let _ = harness.published();

    harness.send_without_settling(choice_of(&harness.snapshot(), "MULTI bravo"));
    harness.settle();

    assert_eq!(backlog_view(&harness).content, BacklogContent::Loading);
    assert_eq!(tab_strip(&harness), Some((BoardTab::Backlog, Some(None))));
    assert_eq!(
        board_line(&harness).as_deref(),
        Some("Jira board MULTI bravo \u{b7} Kanban")
    );
    held.release();
    backlog_loaded(&harness);
    assert!(kanban_keys(&harness).contains(&bravo));
    for snapshot in harness.published() {
        let view = backlog_of(&snapshot);
        if let Some(view) = view.filter(|view| view.board == Some(7)) {
            assert!(!kanban_keys_of(&view.content).contains(&flow));
        }
    }

    let held = fake.hold(Call::BoardBacklog);
    harness.send_without_settling(choice_of(&harness.snapshot(), "MULTI flow"));
    harness.settle();

    assert!(kanban_keys(&harness).contains(&flow));
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    held.release();
    backlog_loaded(&harness);
}

#[test]
fn a_pick_on_backlog_of_a_board_with_no_column_lands_on_board_once_it_answers() {
    let (fake, _, _) = two_kanban_boards();
    let harness = flow_backlog(&fake);
    let held = fake.hold(Call::BoardConfiguration);
    fake.clear_requests();

    harness.send_without_settling(choice_of(&harness.snapshot(), "MULTI lite"));
    harness.settle();
    assert_eq!(backlog_view(&harness).content, BacklogContent::Loading);
    assert_eq!(tab_strip(&harness), Some((BoardTab::Backlog, Some(None))));

    held.release();
    harness.settle_until(|snapshot| backlog_of(snapshot).is_none());
    board_loaded(&harness);

    assert_eq!(tab_strip(&harness), Some((BoardTab::Board, None)));
    assert_eq!(board_of(&harness.snapshot()).unwrap().board, Some(6));
    assert_eq!(drawn_columns(&harness)[0].0, "Queue");
    assert_eq!(count(&harness, Call::BoardBacklog), 0);

    fake.clear_requests();
    choose_board(&harness, "MULTI flow");
    board_loaded(&harness);
    assert_eq!(
        tab_strip(&harness).map(|(tab, _)| tab),
        Some(BoardTab::Board)
    );
}

#[test]
fn a_pick_on_backlog_of_a_board_known_to_lack_the_column_or_a_scrum_board_lands_on_board() {
    let (fake, _, _) = two_kanban_boards();
    let harness = board_open(&fake, "MULTI");
    choose_board(&harness, "MULTI lite");
    board_loaded(&harness);
    choose_board(&harness, "MULTI flow");
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);

    for (name, board) in [("MULTI lite", 6), ("MULTI scrum", 4)] {
        fake.clear_requests();
        let held = fake.hold(Call::BoardConfiguration);
        harness.send_without_settling(choice_of(&harness.snapshot(), name));
        harness.settle();

        assert!(backlog_of(&harness.snapshot()).is_none(), "{name}");
        assert_eq!(board_of(&harness.snapshot()).unwrap().board, Some(board));
        held.release();
        board_loaded(&harness);
        assert_eq!(count(&harness, Call::BoardBacklog), 0);
        assert_eq!(count(&harness, Call::Boards), 0);
        assert!(
            sent_details(&fake, Call::Sprints)
                .iter()
                .all(|detail| detail.starts_with("state=active&")),
            "{name}"
        );

        choose_board(&harness, "MULTI flow");
        board_loaded(&harness);
        show_backlog(&harness);
        backlog_loaded(&harness);
    }
}

#[test]
fn a_configuration_that_loses_its_column_returns_the_manager_to_board() {
    let (fake, _) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    set_boards(
        &fake,
        "CASE1",
        vec![BoardDef::new(2, BOARD, "kanban", &[("To Do", &["To Do"])])],
    );

    harness.send(Intent::Refresh);
    harness.settle_until(|snapshot| backlog_of(snapshot).is_none());
    board_loaded(&harness);

    assert_eq!(tab_strip(&harness), Some((BoardTab::Board, None)));
    assert_eq!(drawn_columns(&harness)[0].0, "To Do");
}

#[test]
fn a_refresh_that_resolves_to_another_kanban_board_keeps_the_rows_until_its_heads_answer() {
    let (fake, rank) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    set_boards(
        &fake,
        "CASE1",
        vec![BoardDef::new(
            31,
            "CASE1 next",
            "kanban",
            &[("Backlog", &["To Do"])],
        )],
    );
    let heads = fake.hold(Call::Boards);
    let page = fake.hold_section_page(FakeSection::Backlog(31), 1);

    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(backlog_view(&harness).board, Some(2));
    heads.release();
    harness.settle_until(|_| backlog_view(&harness).board == Some(31));
    awaiting_the_first_page(&harness);
    page.release();
    backlog_loaded(&harness);
    assert_eq!(backlog_view(&harness).board, Some(31));
    assert_eq!(kanban_keys(&harness), std::slice::from_ref(&rank.started));
}

#[test]
fn a_refresh_that_resolves_to_a_scrum_board_lands_on_board_with_no_backlog_read_for_it() {
    let (fake, _) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    set_boards(
        &fake,
        "CASE1",
        vec![BoardDef::new(
            41,
            "CASE1 sprints",
            "scrum",
            &[("To Do", &["To Do"])],
        )],
    );
    let heads = fake.hold(Call::Boards);

    harness.send(Intent::Refresh);
    harness.settle();
    fake.clear_requests();
    heads.release();
    harness.settle_until(|snapshot| backlog_of(snapshot).is_none());
    board_loaded(&harness);

    assert_eq!(tab_strip(&harness), Some((BoardTab::Board, Some(None))));
    assert_eq!(count(&harness, Call::BoardBacklog), 0);
}

#[test]
fn choosing_backlog_keeps_the_board_line_and_board_returns_unchanged() {
    let (fake, _) = ranked();
    let harness = board_open(&fake, "CASE1");
    let columns = drawn_columns(&harness);
    assert_eq!(
        sent_calls(&fake),
        [Call::Boards, Call::BoardConfiguration, Call::BoardIssues]
    );

    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);

    assert_eq!(drawn_columns(&harness), columns);
    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
}

#[test]
fn another_projects_backlog_never_shows_and_the_kept_one_returns() {
    let (fake, flow, _) = two_kanban_boards();
    let rank = kanban_rank(&fake);
    let harness = backlog_open(&fake, "CASE1");
    let late = fake.hold(Call::BoardBacklog);
    harness.send(Intent::Refresh);
    await_sent(&harness, Call::BoardBacklog, 2);
    let _ = harness.published();

    select_project(&harness, "MULTI");
    board_loaded(&harness);
    choose_board(&harness, "MULTI flow");
    board_loaded(&harness);
    let held = fake.hold(Call::BoardBacklog);
    show_backlog(&harness);
    await_sent(&harness, Call::BoardBacklog, 3);

    awaiting_the_first_page(&harness);
    late.release();
    harness.settle();
    awaiting_the_first_page(&harness);
    held.release();
    backlog_loaded(&harness);
    assert_eq!(kanban_keys(&harness), [flow]);
    let seen: Vec<_> = harness
        .published()
        .iter()
        .filter_map(|snapshot| backlog_of(snapshot).cloned())
        .collect();
    assert!(seen.iter().any(|view| view.project_key == "MULTI"));
    for view in seen {
        assert_eq!(view.project_key, "MULTI");
        for key in kanban_keys_of(&view.content) {
            assert!(key.starts_with("MULTI-"), "{key}");
        }
    }

    select_project(&harness, "CASE1");
    board_loaded(&harness);
    let held = fake.hold(Call::BoardBacklog);
    show_backlog(&harness);
    harness.settle();

    assert_eq!(kanban_keys(&harness), three(&rank));
    held.release();
    backlog_loaded(&harness);
}

#[test]
fn a_backlog_left_while_it_loads_finishes_in_the_background_and_changes_only_the_tab_count() {
    let (fake, rank) = ranked();
    let harness = board_open(&fake, "CASE1");
    let columns = drawn_columns(&harness);
    let held = fake.hold(Call::BoardBacklog);
    show_backlog(&harness);
    harness.settle();
    harness.send_without_settling(show_tab(BoardTab::Board));

    held.release();
    board_loaded(&harness);

    assert_eq!(drawn_columns(&harness), columns);
    assert_eq!(shown_count(&harness).as_deref(), Some("3"));
    let held = fake.hold(Call::BoardBacklog);
    show_backlog(&harness);
    harness.settle();
    assert_eq!(kanban_keys(&harness), three(&rank));
    held.release();
    backlog_loaded(&harness);
}

#[test]
fn a_429_on_each_backlog_read_waits_and_recovers_and_the_fourth_fails() {
    for (call, refused) in [
        (Call::BoardBacklog, false),
        (Call::Filter, true),
        (Call::Search, true),
    ] {
        for refusals in [3, 4] {
            let (fake, rank) = ranked();
            if refused {
                fault(&fake, 400, 0);
            }
            let harness = board_open(&fake, "CASE1");
            fake.clear_requests();
            for _ in 0..refusals {
                fake.fail_next(call, rate_limited(Some(2)));
            }
            show_backlog(&harness);
            harness.settle_until(|_| count(&harness, call) >= 1);
            harness.settle();
            harness.advance(Duration::from_millis(1_999));
            assert_eq!(count(&harness, call), 1, "{call:?} waits at least 2 s");

            for sent in 2..=3 {
                harness.advance(Duration::from_secs(40));
                harness.settle_until(|_| count(&harness, call) >= sent);
                harness.settle();
            }
            harness.advance(Duration::from_secs(3));
            harness.settle();
            assert_eq!(count(&harness, call), 3, "{call:?} grows the third wait");
            harness.advance(Duration::from_secs(40));
            backlog_loaded(&harness);

            assert_eq!(count(&harness, call), 4, "{call:?} {refusals}");
            if refusals == 4 && call == Call::Filter {
                let _ = failed_with_nothing(&harness);
            } else if refusals == 4 {
                assert_eq!(
                    end_of(&kanban_backlog(&harness)),
                    Some(backlog_page_failed(0)),
                    "{call:?}"
                );
                assert_eq!(kanban_keys(&harness), Vec::<String>::new(), "{call:?}");
            } else {
                assert_eq!(kanban_keys(&harness), three(&rank), "{call:?}");
            }
        }
    }
}

#[test]
fn a_429_then_a_400_on_the_backlog_list_falls_back() {
    let (fake, rank) = ranked();
    fault(&fake, 400, 0);
    let harness = board_open(&fake, "CASE1");
    fake.clear_requests();
    fake.fail_next(Call::BoardBacklog, rate_limited(Some(1)));

    show_backlog(&harness);
    harness.settle_until(|_| count(&harness, Call::BoardBacklog) >= 1);
    harness.settle();
    harness.advance(Duration::from_secs(10));
    backlog_loaded(&harness);

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(count(&harness, Call::BoardBacklog), 2);
    assert_eq!(count(&harness, Call::Filter), 1);
}

#[test]
fn a_filter_read_that_fails_after_a_second_refresh_started_over_changes_nothing() {
    let (fake, rank) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    fault(&fake, 400, 0);
    fake.clear_requests();
    let held = fake.hold(Call::Filter);
    fake.refuse_next(Call::Filter, 500);

    harness.send(Intent::Refresh);
    await_sent(&harness, Call::Filter, 1);
    harness.send(Intent::Refresh);
    await_sent(&harness, Call::Filter, 2);
    held.release();
    settle_refresh(&harness);

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(shown_count(&harness).as_deref(), Some("3"));
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(backlog_view(&harness).banner, None);
}

#[test]
fn a_refresh_whose_filter_read_fails_keeps_the_rows_under_the_failure() {
    let (fake, rank) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    fault(&fake, 400, 0);
    fake.refuse_next(Call::Filter, 500);

    harness.send(Intent::Refresh);
    settle_refresh(&harness);

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
    assert_eq!(shown_count(&harness).as_deref(), Some("3"));
}

#[test]
fn a_board_reload_that_lands_after_the_failed_filter_read_keeps_the_failure() {
    let (fake, rank) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    fault(&fake, 400, 0);
    fake.refuse_next(Call::Filter, 500);
    let reload = fake.hold(Call::Boards);

    harness.send(Intent::Refresh);
    await_sent(&harness, Call::Filter, 1);
    harness.settle();
    reload.release();
    settle_refresh(&harness);

    assert_eq!(kanban_keys(&harness), three(&rank));
    assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
    assert!(backlog_view(&harness).banner.is_some());
}

#[test]
fn a_board_reload_that_rereads_the_list_drops_the_earlier_failure() {
    let (fake, rank) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    fault(&fake, 400, 0);
    fake.refuse_next(Call::Filter, 500);
    let reload = fake.hold(Call::Boards);

    harness.send(Intent::Refresh);
    await_sent(&harness, Call::Filter, 1);
    harness.settle();
    let columns: [(&str, &[&str]); 2] =
        [("Backlog", &["To Do", "In Progress"]), ("Done", &["Done"])];
    set_boards(
        &fake,
        "CASE1",
        vec![BoardDef::new(2, BOARD, "kanban", &columns)],
    );
    reload.release();
    settle_refresh(&harness);

    assert!(kanban_keys(&harness).contains(&rank.started));
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(backlog_view(&harness).banner, None);
}

#[test]
fn opening_falling_back_and_retrying_send_only_reads() {
    let (fake, _) = ranked();
    let harness = backlog_open(&fake, "CASE1");
    fault(&fake, 400, 0);
    refresh_done(&harness);
    fault(&fake, 500, 0);
    refresh_done(&harness);
    clear_fault(&fake);
    retry(&harness);

    let reads = [
        Call::Boards,
        Call::BoardConfiguration,
        Call::BoardBacklog,
        Call::BoardIssues,
        Call::Filter,
        Call::Search,
    ];
    let sent = sent_calls(&fake);
    assert!(sent.iter().all(|call| reads.contains(call)), "{sent:?}");
}

#[test]
fn the_token_is_in_no_kanban_backlog_failure_line_snapshot_or_log() {
    let log = captured_log();
    let (fake, _) = ranked();
    let harness = board_open(&fake, "CASE1");
    let _ = harness.published();
    for call in [
        Call::BoardConfiguration,
        Call::BoardBacklog,
        Call::Filter,
        Call::Search,
    ] {
        for error in token_echoes() {
            if matches!(call, Call::Filter | Call::Search) {
                fake.fail_next(
                    Call::BoardBacklog,
                    JiraError::status(400, vec![json!(TEST_TOKEN).to_string()]),
                );
            }
            fake.fail_next(call, error);
            assert_backlog_failure_hides_the_token(&harness, call);
        }
    }

    assert_token_stays_out(&harness, log.path());
}
