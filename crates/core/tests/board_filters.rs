#![allow(clippy::unwrap_used)]

mod session_support;
mod support;

use std::time::{Duration, Instant};

use j4m_core::test_support::{MachineTime, budget_guard};

use j4m_core::Intent;
use j4m_core::snapshot::{
    BacklogContent, BoardBarView, BoardContent, BoardTab, CardView, ClearView, Indicator,
    LabelMode, Pill, PillList, PillView, RowView, SectionKey, SectionView, Snapshot, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, await_sent, backlog_loaded, backlog_of, backlog_open, backlog_sections,
    backlog_view, board_card, board_content, board_end, board_loaded, board_of, board_open,
    board_ready, board_sync, board_view, card_keys, choose_board, column_counts, drawn_columns,
    drawn_section, edit_issue_record, empty_line, kanban_backlog, kanban_keys, named_columns,
    open_board_card, retry_board, section_keys, sent_calls, show_backlog, show_board, show_tab,
    tab_label, toggle_of,
};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario::{
    BacklogShape, backlog_cap, backlog_shape, bug_run, cap_issues, close_first_sprint, filter_cap,
    filter_world, kanban_empty, kanban_filter_world, listed_boards, section_cap, set_boards,
    sprint_unmapped, squad_world,
};
use session_support::{assert_revoked_screen, config_builder, saved_config};
use support::property::{self, done};
use support::{
    core_budget, count, filter_type, open_row, option_id, pick_status, pill_list, refresh_done,
    row_keys, select_project, settle_refresh, ticked_types, type_id, type_text, value_token,
};

const BOARD_NO_MATCH: &str = "No card on this board matches the filters.";
const SECTION_NO_MATCH: &str = "No issue here matches the filters.";
const KANBAN_NO_MATCH: &str = "No backlog issue matches the filters.";
const SPRINT_EMPTY: &str = "No issue in Sprint 14 is in a board column yet";
const KANBAN_EMPTY: &str = "The backlog is empty. Every open issue is on the board.";
const BACKLOG_SCOPE: &str =
    "(sprint in openSprints() OR (sprint is EMPTY AND statusCategory != Done))";
const PILLS: [Pill; 5] = [
    Pill::Epic,
    Pill::Label,
    Pill::Assignee,
    Pill::Priority,
    Pill::Status,
];
const IDLE_PILLS: [&str; 5] = ["Epic", "Label", "Assignee", "Priority", "Status"];
const ROW_CAP: usize = 1_000;
const TO_DO_ID: &str = "20011";

fn capped_sprint_15(count: usize) -> (FakeJira, Vec<String>) {
    let fake = FakeJira::mockup_world();
    let keys = backlog_cap(&fake, count);
    bug_run(&fake, &keys);
    (fake, keys)
}

fn on_ops_first(fake: &FakeJira) -> CoreHarness {
    let harness = config_builder(fake, saved_config(Some("OPS"))).start();
    harness.settle();
    show_board(&harness);
    board_loaded(&harness);
    fake.clear_requests();
    harness
}

fn board_first(fake: &FakeJira, project: &str) -> CoreHarness {
    let harness = on_ops_first(fake);
    select_project(&harness, project);
    board_loaded(&harness);
    harness
}

fn to_board(harness: &CoreHarness) {
    harness.send(show_tab(BoardTab::Board));
    board_loaded(harness);
}

fn to_backlog(harness: &CoreHarness) {
    show_backlog(harness);
    backlog_loaded(harness);
}

fn to_issues(harness: &CoreHarness) {
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
}

fn bar_of(snapshot: &Snapshot) -> Option<&BoardBarView> {
    match backlog_of(snapshot) {
        Some(view) => view.bar.as_ref(),
        None => board_of(snapshot)?.bar.as_ref(),
    }
}

fn bar(harness: &CoreHarness) -> BoardBarView {
    bar_of(&harness.snapshot())
        .cloned()
        .unwrap_or_else(|| panic!("no filter bar"))
}

fn tally(harness: &CoreHarness) -> String {
    bar(harness).count.unwrap_or_else(|| panic!("no count"))
}

fn jql(harness: &CoreHarness) -> String {
    bar(harness)
        .filters
        .jql
        .unwrap_or_else(|| panic!("no tooltip"))
}

fn chips(harness: &CoreHarness) -> Vec<String> {
    bar(harness)
        .filters
        .types
        .into_iter()
        .map(|chip| chip.name)
        .collect()
}

fn selected_types(harness: &CoreHarness) -> Vec<String> {
    bar(harness)
        .filters
        .types
        .into_iter()
        .filter(|chip| chip.selected)
        .map(|chip| chip.name)
        .collect()
}

fn pill_labels(harness: &CoreHarness) -> Vec<String> {
    bar(harness)
        .filters
        .pills
        .into_iter()
        .map(|pill| pill.label)
        .collect()
}

fn typed(harness: &CoreHarness) -> String {
    bar(harness).filters.text
}

fn clear(harness: &CoreHarness) -> Option<ClearView> {
    bar(harness).filters.clear
}

fn assert_unfiltered(harness: &CoreHarness) {
    assert_eq!(selected_types(harness), ["All types"]);
    assert_eq!(typed(harness), "");
    assert_eq!(pill_labels(harness), IDLE_PILLS);
    assert_eq!(clear(harness), None);
}

fn choose(harness: &CoreHarness, name: &str) {
    let id = type_id(bar(harness).filters, name);
    harness.send(Intent::ChooseType { id });
}

fn open_list(harness: &CoreHarness, pill: Pill) -> PillList {
    harness.send(Intent::TogglePill { pill });
    pill_list(bar(harness).filters, pill)
}

fn values_of(list: &PillList) -> Vec<(&str, usize)> {
    list.values
        .iter()
        .map(|value| (value.text.as_str(), value.count.unwrap()))
        .collect()
}

fn ticked_of(list: &PillList) -> Vec<&str> {
    list.values
        .iter()
        .filter(|value| value.ticked)
        .map(|value| value.text.as_str())
        .collect()
}

fn assert_listed(harness: &CoreHarness, pill: Pill, expected: &[(&str, usize)]) {
    let list = open_list(harness, pill);
    assert_eq!(values_of(&list), expected, "{pill:?}");
    harness.send(Intent::ClosePill);
}

fn tick(harness: &CoreHarness, pill: Pill, text: &str) {
    let token = value_token(open_list(harness, pill), text);
    harness.send(Intent::ToggleValue { pill, token });
    harness.send(Intent::ClosePill);
}

fn tick_label(harness: &CoreHarness, label: &str) {
    harness.send(Intent::TickLabel {
        label: label.to_owned(),
    });
}

fn no_match_line(harness: &CoreHarness) -> Option<String> {
    match board_content(harness) {
        BoardContent::Columns { no_match, .. } => no_match,
        other => panic!("expected columns, got {other:?}"),
    }
}

fn cards(harness: &CoreHarness) -> Vec<CardView> {
    match board_content(harness) {
        BoardContent::Columns { columns, .. } => columns
            .into_iter()
            .flat_map(|column| column.cards)
            .collect(),
        other => panic!("expected columns, got {other:?}"),
    }
}

fn section_texts(harness: &CoreHarness) -> Vec<(String, String)> {
    backlog_sections(harness)
        .into_iter()
        .map(|section| (section.name, section.count_text))
        .collect()
}

fn texts(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
        .collect()
}

fn categories(section: &SectionView) -> Vec<&str> {
    section
        .counts
        .iter()
        .map(|held| held.count.as_str())
        .collect()
}

fn section_lines(harness: &CoreHarness) -> Vec<(Option<String>, Option<String>)> {
    backlog_sections(harness)
        .into_iter()
        .map(|section| (section.empty, section.no_match))
        .collect()
}

fn row_keys_of(harness: &CoreHarness, section: &str) -> Vec<String> {
    drawn_section(harness, section)
        .rows
        .into_iter()
        .map(|row| row.key)
        .collect()
}

fn drawn_backlog(harness: &CoreHarness) -> Vec<(String, Vec<String>)> {
    section_keys(&backlog_sections(harness))
}

fn numbered(project: &str, from: usize, count: usize) -> Vec<String> {
    (from..from + count)
        .map(|n| format!("{project}-{n}"))
        .collect()
}

#[test]
fn one_type_is_chosen_at_a_time_and_every_other_picker_counts_what_it_leaves() {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let harness = backlog_open(&fake, "CASE");
    assert_eq!(chips(&harness), ["All types", "Bug", "Story", "Task"]);

    choose(&harness, "Story");

    assert_eq!(selected_types(&harness), ["Story"]);
    assert_eq!(
        drawn_backlog(&harness),
        [
            (
                "Sprint 14".to_owned(),
                vec![keys[0].clone(), keys[3].clone()]
            ),
            ("Sprint 15".to_owned(), vec![keys[5].clone()]),
            ("Sprint 16".to_owned(), Vec::new()),
            ("Backlog".to_owned(), Vec::new()),
        ]
    );
    assert_listed(
        &harness,
        Pill::Label,
        &[("No label", 2), ("audit", 1), ("intake", 1), ("urgent", 0)],
    );
    assert_listed(
        &harness,
        Pill::Priority,
        &[("Highest", 0), ("Medium", 2), ("Low", 1)],
    );
    assert_listed(
        &harness,
        Pill::Status,
        &[("Done", 0), ("In Progress", 1), ("To Do", 2)],
    );

    choose(&harness, "Bug");

    assert_eq!(selected_types(&harness), ["Bug"]);
    assert_eq!(row_keys_of(&harness, "Sprint 14"), [keys[1].clone()]);
    assert_eq!(
        row_keys_of(&harness, "Sprint 15"),
        std::slice::from_ref(&mix.backlog.working)
    );
    assert_eq!(tally(&harness), "2 of 8 issues");
    choose(&harness, "All types");
    assert_eq!(tally(&harness), "8 issues");
}

#[test]
fn the_text_matches_the_key_or_summary_ignoring_case_and_surrounding_blanks() {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let harness = backlog_open(&fake, "CASE");

    type_text(&harness, &format!("  {}  ", keys[1].to_lowercase()));

    assert_eq!(row_keys_of(&harness, "Sprint 14"), [keys[1].clone()]);
    assert_eq!(tally(&harness), "1 of 8 issues");

    type_text(&harness, "  QUEUE ");

    assert_eq!(row_keys_of(&harness, "Sprint 14"), [keys[0].clone()]);
    assert_eq!(
        row_keys_of(&harness, "Sprint 15"),
        std::slice::from_ref(&mix.backlog.working)
    );
    assert_eq!(tally(&harness), "2 of 8 issues");

    type_text(&harness, "   ");

    assert_eq!(tally(&harness), "8 issues");
    assert_eq!(clear(&harness), None);
}

#[test]
fn values_of_one_pill_union_pills_intersect_and_has_all_of_requires_every_label() {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let working = &mix.backlog.working;
    let harness = backlog_open(&fake, "CASE");

    tick(&harness, Pill::Label, "intake");
    tick(&harness, Pill::Label, "urgent");

    assert_eq!(
        row_keys_of(&harness, "Sprint 14"),
        std::slice::from_ref(&keys[0])
    );
    assert_eq!(
        row_keys_of(&harness, "Sprint 15"),
        std::slice::from_ref(working)
    );
    assert_eq!(tally(&harness), "2 of 8 issues");
    assert_eq!(pill_labels(&harness)[1], "Label: 2 labels");

    tick(&harness, Pill::Priority, "Low");

    assert_eq!(tally(&harness), "1 of 8 issues");
    assert_eq!(row_keys_of(&harness, "Sprint 14"), [keys[0].clone()]);
    tick(&harness, Pill::Priority, "Low");

    harness.send(Intent::SetLabelMode {
        mode: LabelMode::All,
    });

    assert_eq!(tally(&harness), "0 of 8 issues");
    assert_eq!(pill_labels(&harness)[1], "Label: 2 labels, all");
    let list = open_list(&harness, Pill::Label);
    assert_eq!(list.mode, Some(LabelMode::All));
    assert_eq!(ticked_of(&list), ["intake", "urgent"]);
    assert_eq!(
        list.values
            .iter()
            .map(|value| value.text.as_str())
            .collect::<Vec<_>>(),
        ["No label", "audit", "intake", "urgent"]
    );
    let token = value_token(list, "urgent");
    harness.send(Intent::ToggleValue {
        pill: Pill::Label,
        token,
    });
    harness.send(Intent::ClosePill);
    tick(&harness, Pill::Label, "audit");

    assert_eq!(row_keys_of(&harness, "Sprint 14"), [keys[0].clone()]);
    assert_eq!(tally(&harness), "1 of 8 issues");
}

#[test]
fn no_epic_no_label_and_unassigned_are_offered_counted_and_match() {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let epic = format!("{} Intake v2", mix.backlog.epic);
    let harness = backlog_open(&fake, "CASE");
    assert_listed(&harness, Pill::Epic, &[("No epic", 7), (epic.as_str(), 1)]);
    assert_listed(
        &harness,
        Pill::Label,
        &[("No label", 6), ("audit", 1), ("intake", 1), ("urgent", 1)],
    );
    assert_listed(
        &harness,
        Pill::Assignee,
        &[("Unassigned", 7), ("Ana Ruiz", 1)],
    );
    assert_listed(
        &harness,
        Pill::Priority,
        &[("Highest", 1), ("Medium", 6), ("Low", 1)],
    );
    assert_listed(
        &harness,
        Pill::Status,
        &[("Done", 1), ("In Progress", 2), ("To Do", 5)],
    );

    tick(&harness, Pill::Epic, "No epic");

    assert_eq!(tally(&harness), "7 of 8 issues");
    assert_eq!(row_keys_of(&harness, "Sprint 14"), keys[1..5]);
    tick(&harness, Pill::Label, "No label");
    assert_eq!(tally(&harness), "6 of 8 issues");
    tick(&harness, Pill::Assignee, "Unassigned");
    assert_eq!(tally(&harness), "6 of 8 issues");
    assert_eq!(
        pill_labels(&harness),
        [
            "Epic: No epic",
            "Label: No label",
            "Assignee: Unassigned",
            "Priority",
            "Status"
        ]
    );
}

#[test]
fn each_picker_searches_its_values_and_keeps_their_counts() {
    let (fake, mix) = filter_world();
    let epic = format!("{} Intake v2", mix.backlog.epic);
    let harness = backlog_open(&fake, "CASE");

    for (pill, search, expected) in [
        (Pill::Epic, "INTAKE", (epic.as_str(), 1)),
        (Pill::Label, " aud ", ("audit", 1)),
        (Pill::Assignee, "ruiz", ("Ana Ruiz", 1)),
        (Pill::Priority, "med", ("Medium", 6)),
        (Pill::Status, "progress", ("In Progress", 2)),
    ] {
        let _ = open_list(&harness, pill);
        harness.send(Intent::SetPillSearch {
            text: search.to_owned(),
        });

        let list = pill_list(bar(&harness).filters, pill);
        assert_eq!(values_of(&list), [expected], "{pill:?}");
        harness.send(Intent::ClosePill);
    }
}

#[test]
fn board_status_and_epic_list_only_what_its_cards_carry_and_opening_sends_nothing() {
    let (fake, mix) = filter_world();
    let epic = format!("{} Intake v2", mix.backlog.epic);
    let harness = board_open(&fake, "CASE");
    fake.clear_requests();

    assert_listed(
        &harness,
        Pill::Status,
        &[("Done", 1), ("In Progress", 1), ("To Do", 3)],
    );
    assert_listed(&harness, Pill::Epic, &[("No epic", 4), (epic.as_str(), 1)]);
    assert_listed(
        &harness,
        Pill::Label,
        &[("No label", 4), ("audit", 1), ("intake", 1)],
    );

    assert_eq!(sent_calls(&fake), []);
    assert_eq!(tally(&harness), "5 issues");
}

#[test]
fn opening_any_pill_after_a_board_first_scrum_session_reads_no_project_status_list() {
    let (fake, mix) = filter_world();
    let epic = format!("{} Intake v2", mix.backlog.epic);
    let harness = board_first(&fake, "CASE");

    for pill in PILLS {
        let _ = open_list(&harness, pill);
        harness.send(Intent::ClosePill);
    }
    assert_listed(
        &harness,
        Pill::Status,
        &[("Done", 1), ("In Progress", 1), ("To Do", 3)],
    );
    to_backlog(&harness);
    let loaded = sent_calls(&fake);
    for pill in PILLS {
        let _ = open_list(&harness, pill);
        harness.send(Intent::ClosePill);
    }

    assert_listed(&harness, Pill::Epic, &[("No epic", 7), (epic.as_str(), 1)]);
    assert_eq!(sent_calls(&fake), loaded);
    assert_eq!(count(&harness, Call::ProjectStatuses), 0);
    assert_eq!(count(&harness, Call::SearchOpen), 0);
}

#[test]
fn a_kanban_status_pill_lists_the_loaded_statuses_though_the_project_defines_more() {
    let (fake, _) = kanban_filter_world();
    let harness = board_first(&fake, "CASE1");
    fake.clear_requests();

    for pill in PILLS {
        let _ = open_list(&harness, pill);
        harness.send(Intent::ClosePill);
    }
    assert_listed(&harness, Pill::Status, &[("To Do", 4)]);

    assert_eq!(sent_calls(&fake), []);
}

#[test]
fn a_ticked_label_the_board_lacks_stays_listed_at_nought_with_the_filtered_line() {
    let (fake, _) = filter_world();
    let harness = backlog_open(&fake, "CASE");
    tick(&harness, Pill::Label, "urgent");

    to_board(&harness);

    assert_eq!(pill_labels(&harness)[1], "Label: urgent");
    let list = open_list(&harness, Pill::Label);
    assert_eq!(
        values_of(&list),
        [("No label", 4), ("audit", 1), ("intake", 1), ("urgent", 0)]
    );
    assert_eq!(ticked_of(&list), ["urgent"]);
    harness.send(Intent::ClosePill);
    assert_eq!(no_match_line(&harness).as_deref(), Some(BOARD_NO_MATCH));
    assert_eq!(card_keys(&harness), Vec::<String>::new());
    assert_eq!(tally(&harness), "0 of 5 issues");

    tick(&harness, Pill::Label, "urgent");

    assert_listed(
        &harness,
        Pill::Label,
        &[("No label", 4), ("audit", 1), ("intake", 1)],
    );
    assert_eq!(no_match_line(&harness), None);
    assert_eq!(tally(&harness), "5 issues");
}

#[test]
fn the_empty_boards_and_backlogs_keep_their_message_and_an_operable_bar_under_a_filter() {
    let scrum_board = board_open(&FakeJira::mockup_world(), "CASE");
    let fake = FakeJira::mockup_world();
    kanban_empty(&fake);
    let kanban = backlog_open(&fake, "CASE1");
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.remove_project_issues("CASE"));
    let sections = backlog_open(&fake, "CASE");

    for harness in [&scrum_board, &kanban, &sections] {
        assert!(bar(harness).filters.enabled);
        type_text(harness, "login");
        tick_label(harness, "intake");

        assert_eq!(typed(harness), "login");
        assert_eq!(pill_labels(harness)[1], "Label: intake");
        assert_eq!(clear(harness), Some(ClearView { enabled: true }));
        assert!(bar(harness).filters.enabled);
        assert_eq!(tally(harness), "0 issues");
    }

    assert_eq!(empty_line(&scrum_board).as_deref(), Some(SPRINT_EMPTY));
    assert_eq!(no_match_line(&scrum_board), None);
    assert_eq!(column_counts(&scrum_board), ["0", "0", "0", "0"]);
    let held_backlog = kanban_backlog(&kanban);
    assert_eq!(held_backlog.empty.as_deref(), Some(KANBAN_EMPTY));
    assert_eq!((held_backlog.no_match, held_backlog.line), (None, None));
    assert_eq!(
        section_lines(&sections),
        [
            (Some("No issues in the sprint yet".to_owned()), None),
            (Some("No issues in the sprint yet".to_owned()), None),
            (Some("No issues in the sprint yet".to_owned()), None),
            (Some("Every open issue is in a sprint".to_owned()), None),
        ]
    );
    assert_eq!(
        section_texts(&sections),
        texts(&[
            ("Sprint 14", "0 issues"),
            ("Sprint 15", "0 issues"),
            ("Sprint 16", "0 issues"),
            ("Backlog", "0 issues"),
        ])
    );
}

#[test]
fn the_cached_board_narrows_while_a_refresh_is_in_flight_and_after_it_fails() {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let harness = board_open(&fake, "CASE");
    let pending = fake.hold(Call::Boards);
    harness.send(Intent::Refresh);
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));

    choose(&harness, "Story");

    assert!(bar(&harness).filters.enabled);
    assert_eq!(card_keys(&harness), [keys[0].clone(), keys[3].clone()]);
    assert_eq!(tally(&harness), "2 of 5 issues");
    pending.release();
    settle_refresh(&harness);
    fake.refuse_next(Call::Sprints, 500);
    refresh_done(&harness);
    assert_eq!(
        board_view(&harness).banner.as_deref(),
        Some("Jira answered with 500 Internal Server Error")
    );

    type_text(&harness, "queue");
    tick_label(&harness, "intake");

    assert!(bar(&harness).filters.enabled);
    assert_eq!(card_keys(&harness), [keys[0].clone()]);
    assert_eq!(tally(&harness), "1 of 5 issues");
    assert!(board_view(&harness).banner.is_some());
}

#[test]
fn a_tab_with_no_loaded_issue_reads_nought_and_offers_only_the_leading_values() {
    let scrum_board = board_open(&FakeJira::mockup_world(), "CASE");
    let fake = FakeJira::mockup_world();
    kanban_empty(&fake);
    let kanban = backlog_open(&fake, "CASE1");

    for harness in [&scrum_board, &kanban] {
        assert_eq!(tally(harness), "0 issues");
        assert_eq!(clear(harness), None);

        choose(harness, "Bug");

        assert_eq!(tally(harness), "0 issues");
        assert_eq!(clear(harness), Some(ClearView { enabled: true }));
        assert_listed(harness, Pill::Epic, &[("No epic", 0)]);
        assert_listed(harness, Pill::Label, &[("No label", 0)]);
        assert_listed(harness, Pill::Assignee, &[("Unassigned", 0)]);
        for (pill, line) in [
            (Pill::Priority, "No priorities in the loaded issues"),
            (Pill::Status, "No statuses in the loaded issues"),
        ] {
            let list = open_list(harness, pill);
            assert_eq!(values_of(&list), []);
            assert_eq!(list.empty.as_deref(), Some(line));
            harness.send(Intent::ClosePill);
        }
    }
    assert_eq!(empty_line(&scrum_board).as_deref(), Some(SPRINT_EMPTY));
    assert_eq!(no_match_line(&scrum_board), None);
    assert_eq!(kanban_backlog(&kanban).empty.as_deref(), Some(KANBAN_EMPTY));
    assert_eq!(kanban_backlog(&kanban).no_match, None);

    for harness in [&scrum_board, &kanban] {
        harness.send(Intent::ClearFilters);

        assert_unfiltered(harness);
        assert_eq!(tally(harness), "0 issues");
    }
}

#[test]
fn a_project_with_no_board_draws_no_bar() {
    let (fake, _) = filter_world();
    set_boards(&fake, "CASE", Vec::new());

    let harness = board_open(&fake, "CASE");

    assert_eq!(board_content(&harness), BoardContent::NoBoard);
    assert_eq!(board_view(&harness).bar, None);
}

#[test]
fn a_board_with_no_active_sprint_draws_no_bar_and_holds_the_filters_for_backlog() {
    let (fake, mix) = filter_world();
    backlog_shape(&fake, &mix.backlog, BacklogShape::NoActive);
    let harness = backlog_open(&fake, "CASE");
    assert_eq!(tally(&harness), "7 issues");
    choose(&harness, "Story");
    let scoped =
        format!("project = CASE AND {BACKLOG_SCOPE} AND issuetype = \"Story\" ORDER BY Rank ASC");
    assert_eq!(jql(&harness), scoped);

    to_board(&harness);

    assert_eq!(board_content(&harness), BoardContent::NoSprint);
    assert_eq!(board_view(&harness).bar, None);
    harness.send(Intent::ClearFilters);
    harness.send(Intent::ChooseType { id: None });
    type_text(&harness, "zzz");
    to_backlog(&harness);
    assert_eq!(selected_types(&harness), ["Story"]);
    assert_eq!(typed(&harness), "");
    assert_eq!(tally(&harness), "3 of 7 issues");
    assert_eq!(jql(&harness), scoped);
}

#[test]
fn a_sprint_that_closes_removes_the_board_bar_and_keeps_the_set() {
    let (fake, _) = filter_world();
    let harness = board_open(&fake, "CASE");
    choose(&harness, "Story");
    close_first_sprint(&fake);

    refresh_done(&harness);

    assert_eq!(board_view(&harness).bar, None);
    to_backlog(&harness);
    assert_eq!(selected_types(&harness), ["Story"]);
}

fn assert_disabled_with_the_set(harness: &CoreHarness) {
    let drawn = bar(harness);
    assert_eq!(drawn.count, None);
    assert_eq!(drawn.filters.jql, None);
    assert!(!drawn.filters.enabled);
    assert_eq!(drawn.filters.clear, Some(ClearView { enabled: false }));
    assert_eq!(drawn.filters.text, "login");
    assert_eq!(selected_types(harness), ["Bug"]);
    assert_eq!(
        pill_labels(harness),
        ["Epic", "Label: intake", "Assignee", "Priority", "Status"]
    );
    let controls: Vec<(bool, bool, Option<PillList>)> = drawn
        .filters
        .pills
        .into_iter()
        .map(
            |PillView {
                 enabled,
                 open,
                 list,
                 ..
             }| (enabled, open, list),
        )
        .collect();
    assert_eq!(controls, vec![(false, false, None); 5]);
}

fn send_every_bar_intent(harness: &CoreHarness) {
    harness.send(Intent::ChooseType { id: None });
    type_text(harness, "zzz");
    harness.send(Intent::ClearFilters);
    harness.send(Intent::TogglePill { pill: Pill::Label });
    harness.send(Intent::SetLabelMode {
        mode: LabelMode::All,
    });
    harness.send(Intent::ClearPill { pill: Pill::Label });
    harness.send(Intent::RemovePill { pill: Pill::Label });
    tick_label(harness, "audit");
}

#[test]
fn a_loading_or_failed_backlog_draws_the_set_disabled_and_applies_it_once_drawn() {
    let (fake, mix) = filter_world();
    let login = mix.backlog.keys[1].clone();
    edit_issue_record(&fake, &login, |issue| {
        "Fix the login button".clone_into(&mut issue.summary);
        issue.labels = vec!["intake".to_owned()];
    });
    let harness = board_open(&fake, "CASE");
    choose(&harness, "Bug");
    type_text(&harness, "login");
    tick(&harness, Pill::Label, "intake");
    assert_eq!(tally(&harness), "1 of 5 issues");
    fake.refuse_next(Call::Sprints, 500);
    let pending = fake.hold(Call::Sprints);

    show_backlog(&harness);

    assert_eq!(backlog_view(&harness).content, BacklogContent::Loading);
    assert_disabled_with_the_set(&harness);
    let loading = bar(&harness);
    send_every_bar_intent(&harness);
    assert_eq!(bar(&harness), loading);

    pending.release();
    backlog_loaded(&harness);

    assert!(matches!(
        backlog_view(&harness).content,
        BacklogContent::Failed(_)
    ));
    assert_disabled_with_the_set(&harness);
    send_every_bar_intent(&harness);
    assert_disabled_with_the_set(&harness);

    retry_board(&harness);
    backlog_loaded(&harness);

    assert!(bar(&harness).filters.enabled);
    assert_eq!(clear(&harness), Some(ClearView { enabled: true }));
    assert_eq!(tally(&harness), "1 of 8 issues");
    assert_eq!(row_keys_of(&harness, "Sprint 14"), [login]);
}

#[test]
fn a_loading_or_failed_board_draws_a_disabled_idle_bar_until_its_cards_arrive() {
    let (fake, _) = filter_world();
    let harness = board_ready(&fake, "CASE");
    fake.refuse_next(Call::Boards, 500);
    let pending = fake.hold(Call::Boards);

    show_board(&harness);

    assert_eq!(board_content(&harness), BoardContent::Loading);
    let loading = bar(&harness);
    assert_eq!(chips(&harness), ["All types", "Bug", "Story", "Task"]);
    assert_unfiltered(&harness);
    assert!(!loading.filters.enabled);
    assert_eq!((loading.count, loading.filters.jql), (None, None));

    pending.release();
    board_loaded(&harness);

    assert!(matches!(board_content(&harness), BoardContent::Failed(_)));
    assert!(!bar(&harness).filters.enabled);
    assert_eq!(bar(&harness).count, None);
    retry_board(&harness);
    board_loaded(&harness);
    assert!(bar(&harness).filters.enabled);
    assert_eq!(tally(&harness), "5 issues");
}

#[test]
fn board_columns_read_n_of_m_and_an_unmatched_column_stays_with_an_empty_body() {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let harness = board_open(&fake, "CASE");
    assert_eq!(column_counts(&harness), ["3", "1", "0", "1"]);

    choose(&harness, "Story");

    assert_eq!(
        drawn_columns(&harness),
        named_columns(&[
            ("To Do", &[&keys[0]]),
            ("In Progress", &[&keys[3]]),
            ("In Review", &[]),
            ("Done", &[]),
        ])
    );
    assert_eq!(column_counts(&harness), ["1 of 3", "1 of 1", "0", "0 of 1"]);
    assert_eq!(empty_line(&harness), None);
    assert_eq!(no_match_line(&harness), None);
}

#[test]
fn a_filtered_column_keeps_jiras_rank_order_over_key_and_priority_order() {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    fake.with_world(|world| world.rank_before(&keys[2], &keys[0]));
    let harness = board_open(&fake, "CASE");

    tick(&harness, Pill::Priority, "Low");
    tick(&harness, Pill::Priority, "Medium");

    assert_eq!(
        drawn_columns(&harness)[0].1,
        [keys[2].clone(), keys[0].clone()]
    );
    tick(&harness, Pill::Priority, "Medium");
    tick(&harness, Pill::Priority, "Highest");
    assert_eq!(
        drawn_columns(&harness)[0].1,
        [keys[0].clone(), keys[1].clone()]
    );
}

#[test]
fn a_board_with_loaded_cards_and_no_match_keeps_its_headers_over_the_filtered_line() {
    let (fake, _) = filter_world();
    let harness = board_open(&fake, "CASE");

    type_text(&harness, "no card holds this");

    assert_eq!(
        drawn_columns(&harness),
        named_columns(&[
            ("To Do", &[]),
            ("In Progress", &[]),
            ("In Review", &[]),
            ("Done", &[]),
        ])
    );
    assert_eq!(column_counts(&harness), ["0 of 3", "0 of 1", "0", "0 of 1"]);
    assert_eq!(no_match_line(&harness).as_deref(), Some(BOARD_NO_MATCH));
    assert_eq!(empty_line(&harness), None);
    assert_eq!(clear(&harness), Some(ClearView { enabled: true }));

    harness.send(Intent::ClearFilters);

    assert_eq!(no_match_line(&harness), None);
    assert_eq!(column_counts(&harness), ["3", "1", "0", "1"]);
}

#[test]
fn scrum_sections_narrow_their_rows_and_header_counts_and_stay_collapsed() {
    let (fake, mix) = filter_world();
    let keys = &mix.backlog.keys;
    let harness = backlog_open(&fake, "CASE");
    harness.send(toggle_of(SectionKey::Sprint(15)));
    let unfiltered = backlog_sections(&harness);

    choose(&harness, "Story");

    assert_eq!(
        section_texts(&harness),
        texts(&[
            ("Sprint 14", "2 of 5 issues"),
            ("Sprint 15", "1 of 2 issues"),
            ("Sprint 16", "0 issues"),
            ("Backlog", "0 of 1 issue"),
        ])
    );
    assert_eq!(
        section_lines(&harness),
        [
            (None, None),
            (None, None),
            (Some("No issues in the sprint yet".to_owned()), None),
            (None, Some(SECTION_NO_MATCH.to_owned())),
        ]
    );
    let sections = backlog_sections(&harness);
    assert_eq!(categories(&sections[0]), ["1", "1", "0"]);
    assert_eq!(categories(&sections[1]), ["1", "0", "0"]);
    assert_eq!(categories(&sections[3]), ["0", "0", "0"]);
    assert_eq!(
        sections[0].label,
        "Sprint 14, Active, Nov 14 to Nov 28, Intake v2 on staging, To do 1, In progress 1, \
         Done 0, 2 of 5 issues"
    );
    assert_eq!(
        row_keys_of(&harness, "Sprint 14"),
        [keys[0].clone(), keys[3].clone()]
    );
    assert!(!sections[1].expanded);
    assert_eq!(sections[1].rows, Vec::<RowView>::new());
    for (drawn, before) in sections.iter().zip(&unfiltered) {
        assert_eq!(
            (&drawn.name, &drawn.state, &drawn.dates, &drawn.goal),
            (&before.name, &before.state, &before.dates, &before.goal)
        );
        assert_eq!(drawn.expanded, before.expanded);
    }

    choose(&harness, "Task");
    assert!(!drawn_section(&harness, "Sprint 15").expanded);
    assert_eq!(drawn_section(&harness, "Sprint 15").no_match, None);
    harness.send(toggle_of(SectionKey::Sprint(15)));
    assert_eq!(
        drawn_section(&harness, "Sprint 15").no_match.as_deref(),
        Some(SECTION_NO_MATCH)
    );
    assert_eq!(
        drawn_section(&harness, "Sprint 15").count_text,
        "0 of 2 issues"
    );
}

#[test]
fn the_kanban_backlog_narrows_its_rows_and_line_then_shows_the_filtered_line() {
    let (fake, mix) = kanban_filter_world();
    let harness = backlog_open(&fake, "CASE1");
    assert_eq!(kanban_keys(&harness), mix.backlog);
    assert_eq!(tally(&harness), "3 issues");

    choose(&harness, "Bug");

    assert_eq!(kanban_keys(&harness), [mix.backlog[1].clone()]);
    let drawn = kanban_backlog(&harness);
    assert_eq!(
        drawn.line.as_deref(),
        Some("1 issue in the Backlog status, in the order Jira ranks them.")
    );
    assert_eq!((drawn.empty, drawn.no_match), (None, None));
    assert_eq!(tally(&harness), "1 of 3 issues");

    tick(&harness, Pill::Label, "intake");

    let drawn = kanban_backlog(&harness);
    assert_eq!(drawn.rows, Vec::<RowView>::new());
    assert_eq!((drawn.line, drawn.empty), (None, None));
    assert_eq!(drawn.no_match.as_deref(), Some(KANBAN_NO_MATCH));
    assert_eq!(clear(&harness), Some(ClearView { enabled: true }));
    assert_eq!(tally(&harness), "0 of 3 issues");

    to_board(&harness);

    assert_eq!(no_match_line(&harness).as_deref(), Some(BOARD_NO_MATCH));
    assert_eq!(tally(&harness), "0 of 4 issues");
}

#[test]
fn the_filtered_kanban_backlog_keeps_jiras_rank_order() {
    let (fake, mix) = kanban_filter_world();
    fake.with_world(|world| world.rank_before(&mix.backlog[2], &mix.backlog[0]));
    let harness = backlog_open(&fake, "CASE1");

    choose(&harness, "Task");

    assert_eq!(
        kanban_keys(&harness),
        [mix.backlog[2].clone(), mix.backlog[0].clone()]
    );
    assert_eq!(
        kanban_backlog(&harness).line.as_deref(),
        Some("2 issues in the Backlog status, in the order Jira ranks them.")
    );
}

#[test]
fn the_backlog_count_includes_an_unmapped_status_row_that_the_board_leaves_out() {
    let (fake, _) = filter_world();
    let blocked = sprint_unmapped(&fake);
    let harness = backlog_open(&fake, "CASE");
    assert_eq!(drawn_section(&harness, "Sprint 14").count_text, "6 issues");
    assert_eq!(tally(&harness), "9 issues");
    assert_listed(
        &harness,
        Pill::Status,
        &[
            ("Blocked", 1),
            ("Done", 1),
            ("In Progress", 2),
            ("To Do", 5),
        ],
    );

    choose(&harness, "Task");

    assert_eq!(
        drawn_section(&harness, "Sprint 14").count_text,
        "3 of 6 issues"
    );
    assert_eq!(tally(&harness), "4 of 9 issues");
    assert!(row_keys_of(&harness, "Sprint 14").contains(&blocked));

    to_board(&harness);

    assert_eq!(tally(&harness), "2 of 5 issues");
    harness.send(Intent::ClearFilters);
    assert_eq!(tally(&harness), "5 issues");
    assert_listed(
        &harness,
        Pill::Status,
        &[("Done", 1), ("In Progress", 1), ("To Do", 3)],
    );
}

#[test]
fn the_scrum_backlog_count_sums_every_section_under_each_filter() {
    let (fake, mix) = filter_world();
    let epic = format!("{} Intake v2", mix.backlog.epic);
    let harness = backlog_open(&fake, "CASE");

    choose(&harness, "Story");
    assert_eq!(tally(&harness), "3 of 8 issues");
    tick(&harness, Pill::Epic, &epic);

    assert_eq!(tally(&harness), "1 of 8 issues");
    assert_eq!(
        section_texts(&harness),
        texts(&[
            ("Sprint 14", "1 of 5 issues"),
            ("Sprint 15", "0 of 2 issues"),
            ("Sprint 16", "0 issues"),
            ("Backlog", "0 of 1 issue"),
        ])
    );
}

#[test]
fn the_count_reads_the_singular_and_nought_forms() {
    let fake = FakeJira::mockup_world();
    let harness = backlog_open(&fake, "CASE1");
    assert_eq!(tally(&harness), "1 issue");

    choose(&harness, "Story");
    assert_eq!(tally(&harness), "1 of 1 issue");
    choose(&harness, "Bug");
    assert_eq!(tally(&harness), "0 of 1 issue");

    to_board(&harness);

    assert_eq!(tally(&harness), "0 issues");
    harness.send(Intent::ClearFilters);
    assert_eq!(tally(&harness), "0 issues");
}

#[test]
fn the_tooltip_writes_each_scrum_tabs_scope_before_the_narrowing_clauses() {
    let (fake, _) = filter_world();
    let harness = board_open(&fake, "CASE");
    assert_eq!(
        jql(&harness),
        "project = CASE AND sprint = 14 AND issuetype in standardIssueTypes() ORDER BY Rank ASC"
    );

    choose(&harness, "Bug");
    type_text(&harness, " queue ");
    tick_label(&harness, "intake");
    tick(&harness, Pill::Priority, "Medium");

    let narrowed = "issuetype = \"Bug\" AND labels in (\"intake\") AND priority in (\"Medium\") AND \
                    text ~ \"queue\" ORDER BY Rank ASC";
    assert_eq!(
        jql(&harness),
        format!("project = CASE AND sprint = 14 AND {narrowed}")
    );
    to_backlog(&harness);
    assert_eq!(
        jql(&harness),
        format!("project = CASE AND {BACKLOG_SCOPE} AND {narrowed}")
    );
}

#[test]
fn the_tooltip_names_the_statuses_of_the_kanban_columns_in_column_order() {
    let (fake, _) = squad_world();
    let harness = board_open(&fake, "MULTI");
    let all = "AND issuetype in standardIssueTypes() ORDER BY Rank ASC";

    choose_board(&harness, "MULTI flow");
    board_loaded(&harness);
    assert_eq!(
        jql(&harness),
        format!("project = MULTI AND status in (\"To Do\", \"In Progress\", \"Done\") {all}")
    );
    to_backlog(&harness);
    assert_eq!(
        jql(&harness),
        format!("project = MULTI AND status in (\"Backlog\") {all}")
    );

    to_board(&harness);
    choose_board(&harness, "MULTI lite");
    board_loaded(&harness);
    assert_eq!(
        jql(&harness),
        format!("project = MULTI AND status in (\"Backlog\", \"To Do\", \"Done\") {all}")
    );
}

#[test]
fn a_board_first_kanban_tooltip_names_the_column_statuses_no_card_carries() {
    let (fake, _) = kanban_filter_world();

    let harness = board_first(&fake, "CASE1");

    assert_eq!(
        jql(&harness),
        "project = CASE1 AND status in (\"To Do\", \"In Progress\", \"Done\") AND issuetype in \
         standardIssueTypes() ORDER BY Rank ASC"
    );
}

#[test]
fn the_tooltip_reads_the_storys_four_examples() {
    let (fake, _) = filter_world();
    let harness = backlog_open(&fake, "CASE");
    assert_eq!(
        jql(&harness),
        "project = CASE AND (sprint in openSprints() OR (sprint is EMPTY AND statusCategory != \
         Done)) AND issuetype in standardIssueTypes() ORDER BY Rank ASC"
    );
    choose(&harness, "Bug");
    tick(&harness, Pill::Label, "intake");
    assert_eq!(
        jql(&harness),
        "project = CASE AND (sprint in openSprints() OR (sprint is EMPTY AND statusCategory != \
         Done)) AND issuetype = \"Bug\" AND labels in (\"intake\") ORDER BY Rank ASC"
    );

    let (fake, _) = kanban_filter_world();
    let harness = board_open(&fake, "CASE1");
    choose(&harness, "Bug");
    assert_eq!(
        jql(&harness),
        "project = CASE1 AND status in (\"To Do\", \"In Progress\", \"Done\") AND issuetype = \
         \"Bug\" ORDER BY Rank ASC"
    );
    to_backlog(&harness);
    assert_eq!(
        jql(&harness),
        "project = CASE1 AND status in (\"Backlog\") AND issuetype = \"Bug\" ORDER BY Rank ASC"
    );
}

#[test]
fn a_capped_board_keeps_its_plus_and_its_line_under_a_filter() {
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let harness = board_open(&fake, "CASE");
    assert_eq!(column_counts(&harness), ["1,000+", "0+", "0+", "0+"]);
    assert_eq!(tally(&harness), "1,000+ issues");
    assert!(board_end(&harness).is_some());

    choose(&harness, "Bug");

    assert_eq!(column_counts(&harness), ["100 of 1,000+", "0+", "0+", "0+"]);
    assert_eq!(tally(&harness), "100 of 1,000+ issues");
    assert_eq!(card_keys(&harness), numbered("CASE", 1001, 100));
    assert!(board_end(&harness).is_some());

    harness.send(Intent::ClearFilters);

    assert_eq!(column_counts(&harness), ["1,000+", "0+", "0+", "0+"]);
    assert_eq!(tally(&harness), "1,000+ issues");
    assert!(board_end(&harness).is_some());
}

#[test]
fn a_capped_sprint_section_keeps_its_plus_and_its_line_under_a_filter() {
    let (fake, keys) = capped_sprint_15(1_250);
    let harness = backlog_open(&fake, "CASE");
    let section = |harness: &CoreHarness| {
        let held = drawn_section(harness, "Sprint 15");
        (held.count_text, held.end.is_some())
    };
    assert_eq!(section(&harness), ("1,000+ issues".to_owned(), true));
    assert_eq!(tally(&harness), "1,000+ issues");

    choose(&harness, "Bug");

    assert_eq!(section(&harness), ("100 of 1,000+ issues".to_owned(), true));
    assert_eq!(tally(&harness), "100 of 1,000+ issues");
    assert_eq!(row_keys_of(&harness, "Sprint 15"), keys[..100]);

    harness.send(Intent::ClearFilters);

    assert_eq!(section(&harness), ("1,000+ issues".to_owned(), true));
    assert_eq!(tally(&harness), "1,000+ issues");
}

#[test]
fn a_capped_kanban_backlog_keeps_its_plus_and_its_line_under_a_filter() {
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let harness = backlog_open(&fake, "CASE1");
    assert_eq!(tally(&harness), "1,000+ issues");
    assert!(kanban_backlog(&harness).end.is_some());

    choose(&harness, "Bug");

    assert_eq!(tally(&harness), "100 of 1,000+ issues");
    assert_eq!(kanban_keys(&harness), numbered("CASE1", 101, 100));
    assert!(kanban_backlog(&harness).end.is_some());

    harness.send(Intent::ClearFilters);

    assert_eq!(tally(&harness), "1,000+ issues");
    assert!(kanban_backlog(&harness).end.is_some());
}

#[test]
fn a_row_that_leaves_a_capped_list_keeps_the_count_at_the_cap() {
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let harness = backlog_open(&fake, "CASE1");
    let key = kanban_keys(&harness)[0].clone();

    open_row(&harness, &key);
    pick_status(&harness, &key, TO_DO_ID);

    assert!(!kanban_keys(&harness).contains(&key), "{key}");
    assert_eq!(tally(&harness), "999+ issues");
}

#[test]
fn a_card_that_leaves_a_capped_board_leaves_its_count_and_keeps_the_plus() {
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let _ = sprint_unmapped(&fake);
    let harness = board_open(&fake, "CASE");
    let key = card_keys(&harness)[0].clone();

    open_board_card(&harness, &key);
    harness.settle();
    let blocked = option_id(&harness, "Blocked");
    pick_status(&harness, &key, &blocked);
    harness.settle();

    assert!(!card_keys(&harness).contains(&key), "{key}");
    assert_eq!(column_counts(&harness), ["999+", "0+", "0+", "0+"]);
    assert_eq!(tally(&harness), "999+ issues");

    choose(&harness, "Bug");

    assert_eq!(tally(&harness), "99 of 999+ issues");
}

#[test]
fn the_scrum_sum_carries_the_plus_of_any_capped_section() {
    let (fake, _) = capped_sprint_15(1_250);
    let loose = section_cap(&fake, 150, Some(16));
    bug_run(&fake, &loose);
    let harness = backlog_open(&fake, "CASE");
    assert_eq!(tally(&harness), "1,150+ issues");

    choose(&harness, "Bug");

    assert_eq!(tally(&harness), "200 of 1,150+ issues");
    assert_eq!(
        section_texts(&harness),
        texts(&[
            ("Sprint 14", "0 issues"),
            ("Sprint 15", "100 of 1,000+ issues"),
            ("Sprint 16", "100 of 150 issues"),
            ("Backlog", "0 issues"),
        ])
    );
}

#[test]
fn exactly_a_thousand_issues_show_no_plus_and_no_cap_line_filtered_or_not() {
    let (fake, _) = capped_sprint_15(ROW_CAP);
    let harness = backlog_open(&fake, "CASE");
    let shown = |harness: &CoreHarness| {
        let held = drawn_section(harness, "Sprint 15");
        (held.count_text, held.end.is_some(), tally(harness))
    };
    let whole = ("1,000 issues".to_owned(), false, "1,000 issues".to_owned());
    assert_eq!(shown(&harness), whole);

    choose(&harness, "Bug");

    assert_eq!(
        shown(&harness),
        (
            "100 of 1,000 issues".to_owned(),
            false,
            "100 of 1,000 issues".to_owned()
        )
    );
    harness.send(Intent::ClearFilters);
    assert_eq!(shown(&harness), whole);
}

#[test]
fn the_scrum_tab_label_keeps_the_loaded_count_under_a_filter_on_both_tabs() {
    let (fake, _) = filter_world();
    let harness = backlog_open(&fake, "CASE");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));

    choose(&harness, "Story");

    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));
    assert_eq!(
        drawn_section(&harness, "Backlog").count_text,
        "0 of 1 issue"
    );
    to_board(&harness);
    assert_eq!(tally(&harness), "2 of 5 issues");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));
    choose(&harness, "Bug");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));
}

#[test]
fn the_kanban_tab_label_keeps_the_loaded_count_under_a_filter_on_both_tabs() {
    let (fake, _) = kanban_filter_world();
    let harness = backlog_open(&fake, "CASE1");

    choose(&harness, "Bug");

    assert_eq!(tally(&harness), "1 of 3 issues");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 3"));
    to_board(&harness);
    assert_eq!(tally(&harness), "1 of 4 issues");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 3"));
}

#[test]
fn a_capped_backlog_section_keeps_its_tab_label_under_a_filter_on_both_tabs() {
    let (fake, _) = filter_world();
    let loose = cap_issues(&fake, 1_250, None);
    bug_run(&fake, &loose);
    let harness = backlog_open(&fake, "CASE");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1,097+"));

    choose(&harness, "Bug");

    assert_eq!(tally(&harness), "102 of 1,104+ issues");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1,097+"));
    to_board(&harness);
    assert_eq!(tally(&harness), "1 of 5 issues");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1,097+"));
}

#[test]
fn one_filter_set_narrows_board_and_backlog_and_clears_on_both() {
    let (fake, mix) = filter_world();
    let working_set = [mix.backlog.keys[0].clone()];
    let harness = board_open(&fake, "CASE");
    choose(&harness, "Story");
    type_text(&harness, "queue");
    tick(&harness, Pill::Label, "audit");
    assert_eq!(card_keys(&harness), working_set);
    assert_eq!(tally(&harness), "1 of 5 issues");
    assert_listed(
        &harness,
        Pill::Label,
        &[("No label", 0), ("audit", 1), ("intake", 1)],
    );
    let on_board = (
        selected_types(&harness),
        typed(&harness),
        pill_labels(&harness),
    );

    to_backlog(&harness);

    assert_eq!(
        (
            selected_types(&harness),
            typed(&harness),
            pill_labels(&harness)
        ),
        on_board
    );
    assert_eq!(row_keys_of(&harness, "Sprint 14"), working_set);
    assert_eq!(tally(&harness), "1 of 8 issues");
    assert_listed(
        &harness,
        Pill::Label,
        &[("No label", 0), ("audit", 1), ("intake", 1), ("urgent", 0)],
    );

    harness.send(Intent::ClearFilters);

    assert_unfiltered(&harness);
    assert_eq!(tally(&harness), "8 issues");
    assert_listed(
        &harness,
        Pill::Label,
        &[("No label", 6), ("audit", 1), ("intake", 1), ("urgent", 1)],
    );
    to_board(&harness);
    assert_unfiltered(&harness);
    assert_eq!(tally(&harness), "5 issues");
}

#[test]
fn the_set_survives_a_refresh_the_pane_and_issues_but_not_a_relaunch() {
    let (fake, mix) = filter_world();
    let first = mix.backlog.keys[0].clone();
    let harness = board_ready(&fake, "CASE");
    filter_type(&harness, "Task");
    let issues = (ticked_types(&harness), row_keys(&harness));
    show_board(&harness);
    board_loaded(&harness);
    choose(&harness, "Story");
    type_text(&harness, "queue");
    tick(&harness, Pill::Label, "audit");
    tick(&harness, Pill::Label, "intake");
    harness.send(Intent::SetLabelMode {
        mode: LabelMode::All,
    });
    let set = bar(&harness);
    assert_eq!(card_keys(&harness), std::slice::from_ref(&first));
    assert_eq!(pill_labels(&harness)[1], "Label: 2 labels, all");

    refresh_done(&harness);
    assert_eq!(bar(&harness), set);
    open_board_card(&harness, &first);
    harness.settle();
    assert_eq!(bar(&harness), set);
    harness.send(Intent::ClosePane);
    to_issues(&harness);
    harness.settle();
    assert_eq!((ticked_types(&harness), row_keys(&harness)), issues);
    show_board(&harness);
    board_loaded(&harness);

    assert_eq!(bar(&harness), set);
    assert_eq!(card_keys(&harness), [first]);
    assert_eq!(open_list(&harness, Pill::Label).mode, Some(LabelMode::All));

    let harness = harness.relaunch();
    show_board(&harness);
    board_loaded(&harness);

    assert_unfiltered(&harness);
    assert_eq!(tally(&harness), "5 issues");
}

fn on_multi_scrum_with_filters() -> (FakeJira, CoreHarness) {
    let (fake, _) = squad_world();
    let harness = board_ready(&fake, "MULTI");
    filter_type(&harness, "Task");
    show_board(&harness);
    board_loaded(&harness);
    choose(&harness, "Task");
    type_text(&harness, "check");
    assert_eq!(tally(&harness), "1 of 3 issues");
    (fake, harness)
}

fn assert_issues_still_on_task(harness: &CoreHarness) {
    to_issues(harness);
    harness.settle();
    assert_eq!(ticked_types(harness), ["Task"]);
}

#[test]
fn picking_another_board_clears_the_board_set_and_leaves_the_issues_filters() {
    let (_fake, harness) = on_multi_scrum_with_filters();

    choose_board(&harness, "MULTI flow");
    board_loaded(&harness);

    assert_unfiltered(&harness);
    assert_eq!(tally(&harness), "4 issues");
    choose_board(&harness, "MULTI scrum");
    board_loaded(&harness);
    assert_unfiltered(&harness);
    assert_issues_still_on_task(&harness);
}

#[test]
fn a_refresh_that_resolves_to_another_board_clears_the_board_set() {
    let (fake, harness) = on_multi_scrum_with_filters();
    choose_board(&harness, "MULTI flow");
    board_loaded(&harness);
    type_text(&harness, "check");
    refresh_done(&harness);
    assert_eq!(typed(&harness), "check");
    assert_eq!(tally(&harness), "1 of 4 issues");
    set_boards(&fake, "MULTI", listed_boards(&fake, &[4, 6]));

    refresh_done(&harness);

    assert_eq!(board_view(&harness).board, Some(4));
    assert_unfiltered(&harness);
    assert_eq!(tally(&harness), "3 issues");
    assert_issues_still_on_task(&harness);
}

#[test]
fn another_project_clears_the_board_set_and_returning_stays_unfiltered() {
    let (fake, _) = filter_world();
    let harness = board_open(&fake, "CASE");
    choose(&harness, "Story");
    type_text(&harness, "queue");
    tick_label(&harness, "audit");

    select_project(&harness, "CASE1");
    board_loaded(&harness);

    assert_unfiltered(&harness);
    select_project(&harness, "CASE");
    board_loaded(&harness);
    assert_unfiltered(&harness);
    assert_eq!(tally(&harness), "5 issues");
    assert_eq!(column_counts(&harness), ["3", "1", "0", "1"]);
}

#[test]
fn board_filters_never_narrow_issues_and_issues_filters_never_narrow_board_or_backlog() {
    let (fake, _) = filter_world();
    let harness = board_ready(&fake, "CASE");
    let all_issues = row_keys(&harness);
    filter_type(&harness, "Task");
    let tasks = row_keys(&harness);
    assert!(tasks.len() < all_issues.len());

    show_board(&harness);
    board_loaded(&harness);
    assert_unfiltered(&harness);
    assert_eq!(tally(&harness), "5 issues");
    to_backlog(&harness);
    assert_unfiltered(&harness);
    assert_eq!(tally(&harness), "8 issues");
    choose(&harness, "Story");
    type_text(&harness, "queue");
    tick_label(&harness, "intake");
    to_issues(&harness);
    harness.settle();

    assert_eq!(row_keys(&harness), tasks);
    harness.send(Intent::ClearFilters);
    support::after_pause(&harness);
    harness.settle();
    assert_eq!(row_keys(&harness), all_issues);
    show_board(&harness);
    board_loaded(&harness);
    assert_eq!(selected_types(&harness), ["Story"]);
    assert_eq!(typed(&harness), "queue");
    assert_eq!(pill_labels(&harness)[1], "Label: intake");
}

fn act(harness: &CoreHarness, intent: Intent) {
    let before = bar(harness);
    let sent = harness.jira.requests().len();
    let named = format!("{intent:?}");

    harness.send(intent);

    assert_ne!(bar(harness), before, "{named} changed nothing");
    assert_eq!(harness.jira.requests().len(), sent, "{named}");
}

fn act_through_every_filter_control(harness: &CoreHarness) {
    let pill = Pill::Label;
    let token = |text: &str| value_token(pill_list(bar(harness).filters, pill), text);
    act(
        harness,
        Intent::SetFilterText {
            text: "queue".to_owned(),
        },
    );
    let id = type_id(bar(harness).filters, "Story");
    act(harness, Intent::ChooseType { id });
    act(harness, Intent::TogglePill { pill });
    act(harness, Intent::MoveValueHighlight { down: true });
    act(harness, Intent::ToggleHighlightedValue);
    act(
        harness,
        Intent::HighlightValue {
            token: token("intake"),
        },
    );
    let audit = token("audit");
    act(
        harness,
        Intent::ToggleValue {
            pill,
            token: audit.clone(),
        },
    );
    act(harness, Intent::ToggleValue { pill, token: audit });
    act(
        harness,
        Intent::SetPillSearch {
            text: "int".to_owned(),
        },
    );
    act(
        harness,
        Intent::SetLabelMode {
            mode: LabelMode::All,
        },
    );
    act(
        harness,
        Intent::SetLabelMode {
            mode: LabelMode::Any,
        },
    );
    act(harness, Intent::ClearPill { pill });
    act(harness, Intent::ClosePill);
    act(
        harness,
        Intent::TickLabel {
            label: "intake".to_owned(),
        },
    );
    act(harness, Intent::RemovePill { pill });
    act(harness, Intent::ClearFilters);
}

#[test]
fn no_filter_action_sends_a_request_on_board_or_backlog() {
    let (fake, _) = filter_world();
    let harness = board_open(&fake, "CASE");
    fake.clear_requests();

    act_through_every_filter_control(&harness);

    assert_eq!(sent_calls(&fake), []);
    to_backlog(&harness);
    fake.clear_requests();

    act_through_every_filter_control(&harness);

    assert_eq!(sent_calls(&fake), []);
}

fn switch_requests(filtered: bool) -> Vec<(Call, String, String)> {
    let (fake, _) = filter_world();
    let harness = backlog_open(&fake, "CASE");
    fake.clear_requests();
    if filtered {
        choose(&harness, "Story");
        type_text(&harness, "queue");
        tick_label(&harness, "audit");
    }
    to_board(&harness);
    to_backlog(&harness);
    to_board(&harness);
    if filtered {
        assert_eq!(tally(&harness), "1 of 5 issues");
    }
    let mut sent: Vec<(Call, String, String)> = fake
        .requests()
        .into_iter()
        .map(|request| (request.call, request.target, request.detail))
        .collect();
    sent.sort_by_key(|request| format!("{request:?}"));
    sent
}

#[test]
fn a_tab_switch_with_filters_sends_what_the_same_switch_sends_without() {
    let plain = switch_requests(false);

    assert_ne!(plain, []);
    assert_eq!(switch_requests(true), plain);
}

fn without_cards_other_than(
    content: BoardContent,
    keys: &[String],
) -> Vec<(String, Vec<CardView>)> {
    let BoardContent::Columns { columns, .. } = content else {
        panic!("expected columns");
    };
    columns
        .into_iter()
        .map(|column| {
            let kept = column
                .cards
                .into_iter()
                .filter(|card| keys.contains(&card.key))
                .collect();
            (column.name, kept)
        })
        .collect()
}

#[test]
fn filtering_the_board_changes_only_which_cards_show_and_writes_nothing() {
    let (fake, mix) = filter_world();
    let harness = board_open(&fake, "CASE");
    let unfiltered = board_content(&harness);
    let bugs = [mix.backlog.keys[1].clone()];
    fake.clear_requests();

    choose(&harness, "Bug");

    assert_eq!(
        without_cards_other_than(board_content(&harness), &bugs),
        without_cards_other_than(unfiltered.clone(), &bugs)
    );
    assert_eq!(card_keys(&harness), bugs);
    assert_eq!(column_counts(&harness), ["1 of 3", "0 of 1", "0", "0 of 1"]);
    harness.send(Intent::ClearFilters);
    assert_eq!(board_content(&harness), unfiltered);
    assert_eq!(sent_calls(&fake), []);
}

#[test]
fn filtering_the_backlog_changes_only_which_rows_show_and_writes_nothing() {
    let (fake, mix) = filter_world();
    let harness = backlog_open(&fake, "CASE");
    let unfiltered = backlog_sections(&harness);
    let stories = [0, 3, 5].map(|at| mix.backlog.keys[at].clone());
    fake.clear_requests();

    choose(&harness, "Story");

    let drawn: Vec<Vec<RowView>> = backlog_sections(&harness)
        .into_iter()
        .map(|section| section.rows)
        .collect();
    let expected: Vec<Vec<RowView>> = unfiltered
        .iter()
        .map(|section| {
            section
                .rows
                .iter()
                .filter(|row| stories.contains(&row.key))
                .cloned()
                .collect()
        })
        .collect();
    assert_eq!(drawn, expected);
    assert_eq!(drawn.iter().map(Vec::len).sum::<usize>(), 3);
    harness.send(Intent::ClearFilters);
    assert_eq!(backlog_sections(&harness), unfiltered);
    assert_eq!(sent_calls(&fake), []);
}

#[test]
fn filtering_capped_lists_keeps_their_content_cap_lines_and_totals() {
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let harness = board_open(&fake, "CASE");
    let board = cards(&harness);
    assert_eq!(board.len(), ROW_CAP);
    fake.clear_requests();
    choose(&harness, "Bug");
    assert_eq!(cards(&harness), board[..100]);
    assert!(board_end(&harness).is_some());
    harness.send(Intent::ClearFilters);
    assert_eq!(cards(&harness), board);
    assert_eq!(sent_calls(&fake), []);

    to_backlog(&harness);
    let sections = backlog_sections(&harness);
    fake.clear_requests();
    choose(&harness, "Bug");
    let narrowed = drawn_section(&harness, "Sprint 14");
    assert_eq!(narrowed.rows, sections[0].rows[..100]);
    assert!(narrowed.end.is_some());
    assert_eq!(narrowed.count_text, "100 of 1,000+ issues");
    harness.send(Intent::ClearFilters);
    assert_eq!(backlog_sections(&harness), sections);
    assert_eq!(sent_calls(&fake), []);

    select_project(&harness, "CASE1");
    board_loaded(&harness);
    to_backlog(&harness);
    let waiting = kanban_backlog(&harness);
    fake.clear_requests();
    choose(&harness, "Bug");
    assert_eq!(kanban_backlog(&harness).rows, waiting.rows[..100]);
    assert!(kanban_backlog(&harness).end.is_some());
    harness.send(Intent::ClearFilters);
    assert_eq!(kanban_backlog(&harness), waiting);
    assert_eq!(sent_calls(&fake), []);
}

fn published_within(
    harness: &CoreHarness,
    intent: Intent,
    reached: impl Fn(&BoardBarView) -> bool,
) -> Duration {
    let started = MachineTime::now();
    let deadline = Instant::now() + Duration::from_secs(10);
    harness.send_without_settling(intent);
    while !bar_of(&harness.snapshot()).is_some_and(&reached) {
        assert!(Instant::now() < deadline, "never published");
        std::thread::yield_now();
    }
    let taken = started.elapsed();
    harness.settle();
    taken
}

fn slowest_filter_action(
    harness: &CoreHarness,
    text: &str,
    bugs: &str,
    ticked: (Pill, &str),
) -> (Duration, String) {
    let mut slowest = Duration::ZERO;
    let mut written = String::new();
    for character in text.chars() {
        written.push(character);
        let intent = Intent::SetFilterText {
            text: written.clone(),
        };
        slowest = slowest.max(published_within(harness, intent, |bar| {
            bar.filters.text == written
        }));
    }
    let matched = tally(harness);
    harness.send(Intent::ClearFilters);

    let id = type_id(bar(harness).filters, "Bug");
    let intent = Intent::ChooseType { id: id.clone() };
    slowest = slowest.max(published_within(harness, intent, |bar| {
        bar.filters
            .types
            .iter()
            .any(|chip| chip.id == id && chip.selected)
    }));
    assert_eq!(tally(harness), bugs);
    harness.send(Intent::ClearFilters);

    let (pill, value) = ticked;
    let token = value_token(open_list(harness, pill), value);
    let intent = Intent::ToggleValue { pill, token };
    slowest = slowest.max(published_within(harness, intent, |bar| {
        bar.filters
            .pills
            .iter()
            .any(|view| view.pill == pill && view.applied)
    }));
    harness.send(Intent::ClearFilters);
    (slowest, matched)
}

#[test]
fn a_keystroke_and_a_tick_on_a_thousand_cards_and_rows_publish_within_the_core_budget() {
    let _budget = budget_guard();
    let fake = FakeJira::mockup_world();
    filter_cap(&fake);
    let harness = board_open(&fake, "CASE");
    assert_eq!(cards(&harness).len(), ROW_CAP);

    let (board, matched) = slowest_filter_action(
        &harness,
        "case-105",
        "100 of 1,000+ issues",
        (Pill::Priority, "Medium"),
    );
    assert_eq!(matched, "10 of 1,000+ issues");

    to_backlog(&harness);
    assert_eq!(drawn_section(&harness, "Sprint 14").rows.len(), ROW_CAP);
    let (sections, matched) = slowest_filter_action(
        &harness,
        "case-105",
        "101 of 1,007+ issues",
        (Pill::Priority, "Medium"),
    );
    assert_eq!(matched, "10 of 1,007+ issues");

    select_project(&harness, "CASE1");
    board_loaded(&harness);
    to_backlog(&harness);
    assert_eq!(kanban_keys(&harness).len(), ROW_CAP);
    let (kanban, matched) = slowest_filter_action(
        &harness,
        "case1-15",
        "100 of 1,000+ issues",
        (Pill::Status, "Backlog"),
    );
    assert_eq!(matched, "10 of 1,000+ issues");

    let budget = core_budget();
    assert!(
        board < budget && sections < budget && kanban < budget,
        "Board {board:?}, scrum Backlog {sections:?}, kanban Backlog {kanban:?}"
    );
}

fn reads(harness: &CoreHarness) -> (usize, usize) {
    (
        count(harness, Call::CreatableTypes),
        count(harness, Call::ProjectStatuses),
    )
}

#[test]
fn a_session_that_came_from_issues_reads_neither_types_nor_statuses() {
    let (fake, _) = kanban_filter_world();
    let harness = board_ready(&fake, "CASE1");

    show_board(&harness);
    board_loaded(&harness);
    to_backlog(&harness);
    refresh_done(&harness);

    assert_eq!(reads(&harness), (0, 0));
    assert_eq!(chips(&harness), ["All types", "Bug", "Story", "Task"]);

    let (fake, _) = filter_world();
    let harness = board_ready(&fake, "CASE");
    show_board(&harness);
    board_loaded(&harness);
    to_backlog(&harness);
    assert_eq!(reads(&harness), (0, 0));
}

#[test]
fn a_first_scrum_board_reads_the_types_once_and_no_statuses() {
    let (fake, _) = filter_world();

    let harness = board_first(&fake, "CASE");

    assert_eq!(reads(&harness), (1, 0));
    assert_eq!(chips(&harness), ["All types", "Bug", "Story", "Task"]);
    to_backlog(&harness);
    refresh_done(&harness);
    to_board(&harness);
    assert_eq!(reads(&harness), (1, 0));
}

#[test]
fn a_first_kanban_load_reads_the_types_and_the_statuses_once() {
    let (fake, _) = kanban_filter_world();

    let harness = board_first(&fake, "CASE1");

    assert_eq!(reads(&harness), (1, 1));
    assert_eq!(chips(&harness), ["All types", "Bug", "Story", "Task"]);
    to_backlog(&harness);
    refresh_done(&harness);
    to_board(&harness);
    assert_eq!(reads(&harness), (1, 1));
}

#[test]
fn a_kanban_backlog_of_one_status_asks_for_the_names_the_session_still_lacks() {
    let (fake, _) = kanban_filter_world();
    let harness = on_ops_first(&fake);
    fake.refuse_next(Call::ProjectStatuses, 500);
    select_project(&harness, "CASE1");
    board_loaded(&harness);
    assert_eq!(count(&harness, Call::ProjectStatuses), 1);

    to_backlog(&harness);

    assert_eq!(count(&harness, Call::ProjectStatuses), 2);
    refresh_done(&harness);
    assert_eq!(count(&harness, Call::ProjectStatuses), 2);
}

#[test]
fn a_failed_types_or_statuses_read_draws_the_board_and_is_asked_again() {
    let (fake, _) = kanban_filter_world();
    let harness = on_ops_first(&fake);
    fake.refuse_next(Call::CreatableTypes, 500);
    fake.refuse_next(Call::ProjectStatuses, 500);

    select_project(&harness, "CASE1");
    board_loaded(&harness);

    assert_eq!(board_view(&harness).banner, None);
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
    assert_eq!(chips(&harness), ["All types"]);
    assert_eq!(tally(&harness), "4 issues");
    assert_eq!(
        jql(&harness),
        "project = CASE1 AND status in (\"To Do\") AND issuetype in standardIssueTypes() ORDER \
         BY Rank ASC"
    );

    refresh_done(&harness);

    assert_eq!(chips(&harness), ["All types", "Bug", "Story", "Task"]);
    assert_eq!(reads(&harness), (2, 2));
}

#[test]
fn the_board_waits_for_the_types_and_statuses_reads_before_it_draws() {
    for call in [Call::CreatableTypes, Call::ProjectStatuses] {
        let (fake, _) = kanban_filter_world();
        let harness = on_ops_first(&fake);
        let held = fake.hold(call);

        select_project(&harness, "CASE1");
        await_sent(&harness, call, 1);

        assert_eq!(board_content(&harness), BoardContent::Loading, "{call:?}");
        assert_eq!(chips(&harness), ["All types"], "{call:?}");

        held.release();
        board_loaded(&harness);

        assert_eq!(chips(&harness), ["All types", "Bug", "Story", "Task"]);
        assert_eq!(reads(&harness), (1, 1));
    }
}

#[test]
fn the_backlog_waits_for_the_types_and_statuses_reads_before_it_draws() {
    for call in [Call::CreatableTypes, Call::ProjectStatuses] {
        let (fake, _) = kanban_filter_world();
        let harness = on_ops_first(&fake);
        fake.refuse_next(call, 500);
        select_project(&harness, "CASE1");
        board_loaded(&harness);
        fake.clear_requests();
        let held = fake.hold(call);

        show_backlog(&harness);
        await_sent(&harness, call, 1);

        assert_eq!(
            backlog_view(&harness).content,
            BacklogContent::Loading,
            "{call:?}"
        );

        held.release();
        backlog_loaded(&harness);

        assert_eq!(chips(&harness), ["All types", "Bug", "Story", "Task"]);
    }
}

#[test]
fn a_401_on_the_types_or_statuses_read_returns_to_sign_in() {
    for call in [Call::CreatableTypes, Call::ProjectStatuses] {
        let (fake, _) = kanban_filter_world();
        let harness = on_ops_first(&fake);
        fake.refuse_next(call, 401);

        select_project(&harness, "CASE1");
        harness.settle();

        assert_eq!(count(&harness, call), 1, "{call:?}");
        assert_revoked_screen(&harness);
    }
}

fn start_label_removal(harness: &CoreHarness, key: &str) {
    open_board_card(harness, key);
    harness.settle();
    property::pick(harness, "Labels", "intake");
}

fn filtered_on_intake() -> (FakeJira, String, CoreHarness) {
    let (fake, mix) = filter_world();
    let key = mix.backlog.keys[0].clone();
    let harness = board_open(&fake, "CASE");
    tick(&harness, Pill::Label, "intake");
    assert_eq!(card_keys(&harness), std::slice::from_ref(&key));
    (fake, key, harness)
}

fn assert_still_matched(harness: &CoreHarness, key: &str, first_label: &str) {
    assert_eq!(card_keys(harness), [key.to_owned()]);
    assert_eq!(board_card(harness, key).label.as_deref(), Some(first_label));
    assert_eq!(column_counts(harness), ["1 of 3", "0 of 1", "0", "0 of 1"]);
    assert_eq!(tally(harness), "1 of 5 issues");
    assert_listed(
        harness,
        Pill::Label,
        &[("No label", 4), ("audit", 1), ("intake", 1)],
    );
}

#[test]
fn a_pending_label_removal_keeps_the_card_until_the_write_is_confirmed() {
    let (fake, key, harness) = filtered_on_intake();
    let pending = fake.hold_on(Call::EditIssue, &key);

    start_label_removal(&harness, &key);

    assert!(property::saving(&harness, "Labels"));
    assert_still_matched(&harness, &key, "audit");

    pending.release();
    done(&harness, "Labels");
    harness.settle();

    assert_eq!(card_keys(&harness), Vec::<String>::new());
    assert_eq!(column_counts(&harness), ["0 of 3", "0 of 1", "0", "0 of 1"]);
    assert_eq!(tally(&harness), "0 of 5 issues");
    assert_eq!(no_match_line(&harness).as_deref(), Some(BOARD_NO_MATCH));
    assert_listed(
        &harness,
        Pill::Label,
        &[("No label", 4), ("audit", 1), ("intake", 0)],
    );
}

#[test]
fn a_refused_label_removal_never_hides_the_card() {
    let (fake, key, harness) = filtered_on_intake();
    fake.refuse_next(Call::EditIssue, 400);
    let pending = fake.hold_on(Call::EditIssue, &key);

    start_label_removal(&harness, &key);

    assert!(property::saving(&harness, "Labels"));
    assert_still_matched(&harness, &key, "audit");

    pending.release();
    done(&harness, "Labels");
    harness.settle();

    assert_still_matched(&harness, &key, "intake");
    assert_eq!(no_match_line(&harness), None);
}
