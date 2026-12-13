#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::test_support::{MachineTime, budget_guard};

use j4m_core::snapshot::{
    ListView, PaletteContext, PaletteIntent, PaletteMode, PaletteView, RowMark, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, backlog_open, backlog_sections, backlog_view, board_open, card_keys, epics_open,
    jira_with_open_issues, show_board,
};
use j4m_core::{Intent, copy};
use jira_api::LOOKUP_FIELDS;
use jira_api::fake::scenarios::{self, add_issue};
use jira_api::fake::{Call, FakeJira};
use support::backlog::{mix_world, toggle};
use support::issues_open as issues;
use support::{core_budget, main_view, row_keys};

fn palette_intent(harness: &CoreHarness, intent: PaletteIntent) {
    harness.send(Intent::Palette(intent));
}

fn open(harness: &CoreHarness) {
    open_with(harness, PaletteContext::default());
}

fn open_with(harness: &CoreHarness, context: PaletteContext) {
    palette_intent(
        harness,
        PaletteIntent::Open {
            context,
            mode: PaletteMode::Issues,
        },
    );
}

fn palette(harness: &CoreHarness) -> PaletteView {
    main_view(harness).palette.unwrap()
}

fn type_text(harness: &CoreHarness, text: &str) {
    let revision = palette(harness).revision;
    palette_intent(
        harness,
        PaletteIntent::Search {
            text: text.to_owned(),
            revision,
        },
    );
}

fn enter(harness: &CoreHarness) {
    palette_intent(harness, PaletteIntent::ChooseHighlighted);
}

fn tokens(harness: &CoreHarness) -> Vec<String> {
    palette(harness)
        .list
        .rows
        .into_iter()
        .map(|row| row.token)
        .collect()
}

fn list(harness: &CoreHarness) -> ListView {
    palette(harness).list
}

fn reads(fake: &FakeJira) -> usize {
    fake.requests()
        .iter()
        .filter(|request| request.call == Call::ReadRow)
        .count()
}

fn summary_of(harness: &CoreHarness, key: &str) -> String {
    support::row_view(harness, key).summary
}

#[test]
fn ctrl_p_opens_go_to_issue_with_its_labels_and_sends_nothing() {
    let (fake, harness) = issues("CASE");
    let before = fake.requests().len();
    open(&harness);
    let shown = palette(&harness);
    assert_eq!(shown.mode, PaletteMode::Issues);
    assert_eq!(shown.placeholder, copy::PALETTE_ISSUE_PLACEHOLDER);
    assert_eq!(shown.list.name, copy::PALETTE_ISSUES);
    assert_eq!(shown.list.hint, copy::PALETTE_ISSUE_HINT);
    assert_eq!(
        shown.list.footer.unwrap().text,
        copy::palette_searching("Case Platform")
    );
    assert_eq!(fake.requests().len(), before);
}

#[test]
fn a_word_of_a_loaded_summary_lists_the_issue_with_its_four_parts_and_enter_opens_its_pane() {
    let (fake, harness) = issues("CASE");
    let key = row_keys(&harness).remove(0);
    let summary = summary_of(&harness, &key);
    let before = fake.requests().len();
    open(&harness);
    type_text(&harness, &summary);
    let rows = list(&harness).rows;
    let row = rows.iter().find(|row| row.token == key).unwrap();
    let issue = row.issue.as_ref().unwrap();
    assert_eq!(issue.key, key);
    assert_eq!(issue.summary, summary);
    assert!(issue.status.is_some());
    assert!(row.label.contains(&key) && row.label.contains(&summary));
    assert_eq!(fake.requests().len(), before);
    palette_intent(&harness, PaletteIntent::Choose { token: key.clone() });
    assert!(main_view(&harness).palette.is_none());
    harness.settle();
    assert_eq!(main_view(&harness).pane.unwrap().key, key);
}

#[test]
fn the_exact_key_is_first_in_any_case_and_sends_no_read() {
    let (fake, harness) = issues("CASE");
    let key = row_keys(&harness).remove(0);
    open(&harness);
    type_text(&harness, &key.to_lowercase());
    assert_eq!(tokens(&harness)[0], key);
    assert_eq!(reads(&fake), 0);
}

#[test]
fn issues_loaded_on_the_epics_board_and_backlog_views_are_searchable_with_no_request() {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    let epic = support::epics::epic_keys(&harness);
    assert_eq!(epic.len(), 5);
    open(&harness);
    type_text(&harness, &epic[0]);
    assert_eq!(tokens(&harness)[0], epic[0]);
    assert_eq!(reads(&fake), 0);

    let fake = FakeJira::mockup_world();
    add_issue(&fake, "CASE1", "Task", "Portal card", "To Do");
    let harness = board_open(&fake, "CASE1");
    let card = card_keys(&harness).remove(0);
    open(&harness);
    type_text(&harness, &card);
    assert_eq!(tokens(&harness)[0], card);
    assert_eq!(reads(&fake), 0);

    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    open(&harness);
    type_text(&harness, &mix.keys[5]);
    assert_eq!(tokens(&harness)[0], mix.keys[5]);
    assert_eq!(reads(&fake), 0);
}

#[test]
fn a_complete_key_no_view_holds_reads_the_row_fields_and_the_project_once() {
    let (fake, harness) = issues("CASE");
    let key = add_issue(&fake, "CASE", "Task", "Checkout timeout", "To Do");
    open(&harness);
    type_text(&harness, &key.to_lowercase());
    harness.settle();
    let sent: Vec<_> = fake
        .requests()
        .into_iter()
        .filter(|request| request.call == Call::ReadRow)
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].target, key);
    assert_eq!(sent[0].detail, LOOKUP_FIELDS.join(","));
    assert_eq!(tokens(&harness), std::slice::from_ref(&key));
    type_text(&harness, "zz");
    type_text(&harness, &key);
    assert_eq!(reads(&fake), 1);
    assert!(
        fake.requests()
            .iter()
            .all(|request| !matches!(request.call, Call::EditIssue | Call::CreateIssue))
    );
}

#[test]
fn enter_on_a_looked_up_issue_opens_the_pane_over_a_list_that_has_no_row_for_it() {
    let (fake, harness) = issues("CASE");
    let key = add_issue(&fake, "CASE", "Task", "Checkout timeout", "To Do");
    open(&harness);
    type_text(&harness, &key);
    harness.settle();
    enter(&harness);
    harness.settle();
    let shown = main_view(&harness);
    assert_eq!(shown.pane.unwrap().key, key);
    assert!(!row_keys(&harness).contains(&key));
}

#[test]
fn enter_on_a_looked_up_epic_opens_the_epic_pane_with_its_children_read() {
    let (fake, harness) = issues("CASE");
    let epic = add_issue(&fake, "CASE", "Epic", "Portal rebuild", "To Do");
    open(&harness);
    type_text(&harness, &epic);
    harness.settle();
    enter(&harness);
    harness.settle();
    let pane = main_view(&harness).pane.unwrap();
    assert_eq!(pane.key, epic);
    assert!(pane.epic_parts.is_some());
}

#[test]
fn enter_on_a_loaded_epic_of_the_epics_view_opens_the_epic_pane() {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    let epic = support::epics::epic_keys(&harness).remove(0);
    open(&harness);
    type_text(&harness, &epic);
    enter(&harness);
    harness.settle();
    let pane = main_view(&harness).pane.unwrap();
    assert_eq!(pane.key, epic);
    assert!(pane.epic_parts.is_some());
}

#[test]
fn a_key_of_another_sidebar_project_switches_its_issues_view_and_opens_the_pane() {
    let fake = FakeJira::mockup_world();
    let harness = board_open(&fake, "CASE");
    let key = add_issue(&fake, "CASE1", "Task", "Portal claim page", "To Do");
    open(&harness);
    type_text(&harness, &key);
    harness.settle();
    let row = list(&harness).rows.remove(0);
    assert_eq!(row.issue.unwrap().from.as_deref(), Some("CASE1"));
    enter(&harness);
    harness.settle();
    let shown = main_view(&harness);
    assert_eq!(shown.view, ViewKind::Issues);
    assert_eq!(shown.issues.unwrap().project_key, "CASE1");
    assert_eq!(shown.pane.unwrap().key, key);
}

#[test]
fn an_unknown_key_reads_as_not_found_with_the_key_in_upper_case() {
    let (fake, harness) = issues("CASE");
    open(&harness);
    type_text(&harness, "case-999999");
    harness.settle();
    let row = list(&harness).rows.remove(0);
    assert_eq!(row.label, copy::no_issue_under("CASE-999999"));
    assert_eq!(row.mark, None);
    assert_eq!(reads(&fake), 1);
    enter(&harness);
    assert!(main_view(&harness).palette.is_some());
}

#[test]
fn a_refused_lookup_shows_its_status_and_try_again_that_succeeds_shows_the_row() {
    let (fake, harness) = issues("CASE");
    let key = add_issue(&fake, "CASE", "Task", "Checkout timeout", "To Do");
    fake.refuse_next_on(Call::ReadRow, &key, 503);
    open(&harness);
    type_text(&harness, &key);
    harness.settle();
    let row = list(&harness).rows.remove(0);
    assert_eq!(row.label, copy::lookup_failed(&key, Some(503)));
    assert_eq!(row.mark, Some(RowMark::Failed));
    palette_intent(&harness, PaletteIntent::Retry);
    harness.settle();
    assert_eq!(reads(&fake), 2);
    assert_eq!(tokens(&harness), [key]);
    assert!(main_view(&harness).pane.is_none());
}

#[test]
fn a_jump_and_a_view_switch_keep_the_ticked_backlog_rows() {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    for key in &mix.keys[..3] {
        toggle(&harness, key);
    }
    let count = |harness: &CoreHarness| backlog_view(harness).selection.map(|held| held.count);
    assert_eq!(count(&harness), Some(3));
    open(&harness);
    type_text(&harness, &mix.keys[5]);
    enter(&harness);
    harness.settle();
    assert_eq!(count(&harness), Some(3));
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle();
    show_board(&harness);
    harness.settle();
    harness.send(j4m_core::test_support::show_tab(
        j4m_core::snapshot::BoardTab::Backlog,
    ));
    harness.settle();
    assert_eq!(count(&harness), Some(3));
    let ticked = backlog_sections(&harness)
        .into_iter()
        .flat_map(|section| section.rows)
        .filter(|row| row.checkbox == Some(true))
        .count();
    assert_eq!(ticked, 3);
}

#[test]
fn a_keystroke_on_a_thousand_loaded_issues_ranks_within_the_core_budget() {
    let _budget = budget_guard();
    let fake = jira_with_open_issues("CASE", 1000);
    let harness = support::signed_in_to_a_thousand(&fake);
    open(&harness);
    let mut slowest = Duration::ZERO;
    let mut typed = String::new();
    for character in "case-12".chars() {
        typed.push(character);
        let started = MachineTime::now();
        type_text(&harness, &typed);
        slowest = slowest.max(started.elapsed());
    }
    assert_eq!(tokens(&harness)[0], "CASE-12");
    assert!(slowest < core_budget(), "{slowest:?}");
}
