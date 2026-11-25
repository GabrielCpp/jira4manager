use jira_api::{IssueDetail, IssueSummary, JiraError, SummaryFields};
use serde_json::json;

use super::{
    answered, detail, done_cmd, done_rows, later, main, page, paged, request, settled, toggle,
};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{Intent, MessageView, PaneView, RowView, Screen, TitleControl};

const OLD: &str = "Summary of A-1";
const NEW: &str = "Fix login page";
const NOW: i64 = 1_000_000;

fn screen_holding(key: &str, title: &str) -> IssueDetail {
    let mut read = detail(key, title);
    read.editmeta = serde_json::from_value(json!({"fields": {
        "summary": {"name": "Summary", "schema": {"type": "string", "system": "summary"}},
    }}))
    .unwrap();
    read
}

fn send(model: &mut AppModel, intent: Intent) -> Vec<Cmd> {
    model.update(Msg::Intent(intent))
}

fn select(model: &mut AppModel, key: &str) -> u64 {
    send(
        model,
        Intent::SelectIssue {
            key: key.to_owned(),
        },
    );
    model.pane.as_ref().unwrap().generation
}

fn answer_read(model: &mut AppModel, generation: u64, result: Result<IssueDetail, JiraError>) {
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result,
    });
}

fn open(model: &mut AppModel, key: &str, title: &str) {
    let generation = select(model, key);
    answer_read(model, generation, Ok(screen_holding(key, title)));
}

fn ready() -> AppModel {
    let mut model = settled(&["A-1", "A-2"]);
    model.set_now(NOW);
    open(&mut model, "A-1", OLD);
    model
}

fn start(model: &mut AppModel, key: &str) {
    send(
        model,
        Intent::StartTitleEdit {
            key: key.to_owned(),
        },
    );
}

fn submit(model: &mut AppModel, key: &str, text: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::SubmitTitle {
            key: key.to_owned(),
            text: text.to_owned(),
        },
    )
}

fn save(model: &mut AppModel, key: &str, text: &str) -> Vec<Cmd> {
    start(model, key);
    submit(model, key, text)
}

fn saving() -> AppModel {
    let mut model = ready();
    save(&mut model, "A-1", NEW);
    model
}

fn sent(model: &mut AppModel, key: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
    model.update(Msg::TitleSent {
        epoch: model.epoch,
        key: key.to_owned(),
        result,
    })
}

fn summary_of(key: &str, summary: Option<&str>) -> IssueSummary {
    IssueSummary {
        key: key.to_owned(),
        fields: SummaryFields {
            summary: summary.map(str::to_owned),
            updated: String::new(),
        },
    }
}

fn read_back(model: &mut AppModel, key: &str, result: Result<IssueSummary, JiraError>) {
    model.update(Msg::TitleRead {
        epoch: model.epoch,
        key: key.to_owned(),
        result,
    });
}

fn confirm(model: &mut AppModel, key: &str, title: &str) {
    sent(model, key, Ok(()));
    read_back(model, key, Ok(summary_of(key, Some(title))));
}

fn pane(model: &AppModel) -> PaneView {
    main(model).pane.unwrap()
}

fn row(model: &AppModel, key: &str) -> RowView {
    super::groups(model)
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.key == key)
        .unwrap()
}

fn message(model: &AppModel) -> Option<MessageView> {
    model.snapshot().message
}

fn open_control(model: &AppModel) -> (String, Option<String>) {
    match pane(model).title_control {
        TitleControl::Open { text, required, .. } => (text, required),
        other => panic!("expected the open field, got {other:?}"),
    }
}

fn server_error() -> JiraError {
    JiraError::status(503, vec!["Down for maintenance.".to_owned()])
}

#[test]
fn a_title_off_the_edit_screen_is_plain_and_no_edit_starts() {
    for editmeta in [json!({"fields": {}}), json!({})] {
        let mut model = settled(&["A-1"]);
        let generation = select(&mut model, "A-1");
        let mut read = detail("A-1", OLD);
        read.editmeta = serde_json::from_value(editmeta).unwrap();
        answer_read(&mut model, generation, Ok(read));

        start(&mut model, "A-1");
        let cmds = submit(&mut model, "A-1", NEW);

        assert!(cmds.is_empty());
        assert_eq!(pane(&model).title_control, TitleControl::Plain);
    }
}

#[test]
fn a_title_is_absent_while_loading_then_editable() {
    let mut model = settled(&["A-1"]);
    let generation = select(&mut model, "A-1");
    assert_eq!(pane(&model).title_control, TitleControl::Absent);

    start(&mut model, "A-1");
    answer_read(&mut model, generation, Ok(screen_holding("A-1", OLD)));

    assert_eq!(pane(&model).title_control, TitleControl::Editable);
}

#[test]
fn starting_opens_the_field_on_the_shown_title_and_sends_nothing() {
    let mut model = ready();

    let cmds = send(
        &mut model,
        Intent::StartTitleEdit {
            key: "A-1".to_owned(),
        },
    );

    assert!(cmds.is_empty());
    assert_eq!(open_control(&model), (OLD.to_owned(), None));
}

#[test]
fn each_open_of_the_field_gets_a_new_revision_and_a_second_start_keeps_it() {
    let mut model = ready();
    start(&mut model, "A-1");
    let first = pane(&model).title_control;
    start(&mut model, "A-1");
    assert_eq!(pane(&model).title_control, first);

    send(
        &mut model,
        Intent::CancelTitleEdit {
            key: "A-1".to_owned(),
        },
    );
    assert_eq!(pane(&model).title_control, TitleControl::Editable);
    start(&mut model, "A-1");

    assert_ne!(pane(&model).title_control, first);
}

#[test]
fn an_empty_submit_asks_for_a_title_until_the_text_changes() {
    let mut model = ready();
    start(&mut model, "A-1");

    for text in ["", "   "] {
        let cmds = submit(&mut model, "A-1", text);
        assert!(cmds.is_empty());
        assert_eq!(
            open_control(&model).1.as_deref(),
            Some("A title is required.")
        );
    }
    send(
        &mut model,
        Intent::SetTitleText {
            key: "A-1".to_owned(),
        },
    );

    assert_eq!(open_control(&model).1, None);
    assert_eq!(message(&model), None);
}

#[test]
fn an_unchanged_submit_closes_the_field_and_sends_nothing() {
    let mut model = ready();

    let cmds = save(&mut model, "A-1", &format!("  {OLD} "));

    assert!(cmds.is_empty());
    assert_eq!(pane(&model).title_control, TitleControl::Editable);
    assert_eq!(pane(&model).title.as_deref(), Some(OLD));
}

#[test]
fn a_changed_submit_sends_the_summary_alone_and_shows_it_pending_with_a_lock() {
    let mut model = ready();

    let cmds = save(&mut model, "A-1", "  Fix login page  ");

    let [Cmd::SaveTitle { key, edit, .. }] = cmds.as_slice() else {
        panic!("expected one save");
    };
    assert_eq!(key, "A-1");
    assert_eq!(edit.body(), json!({"fields": {"summary": NEW}}));
    assert_eq!(pane(&model).title.as_deref(), Some(NEW));
    assert_eq!(pane(&model).title_control, TitleControl::Saving);
    assert_eq!(row(&model, "A-1").summary, NEW);
    assert!(row(&model, "A-1").saving);
    assert!(!pane(&model).saving);
    start(&mut model, "A-1");
    assert!(submit(&mut model, "A-1", "Another").is_empty());
    assert_eq!(pane(&model).title_control, TitleControl::Saving);
}

#[test]
fn two_issues_save_apart_and_each_result_lands_on_its_own_issue() {
    let mut model = saving();
    open(&mut model, "A-2", "Summary of A-2");
    assert_eq!(pane(&model).title_control, TitleControl::Editable);
    assert!(!row(&model, "A-2").saving);
    let cmds = save(&mut model, "A-2", "Second title");
    assert!(matches!(cmds.as_slice(), [Cmd::SaveTitle { .. }]));

    sent(&mut model, "A-1", Err(server_error()));

    assert_eq!(pane(&model).title.as_deref(), Some("Second title"));
    assert!(row(&model, "A-2").saving);
    assert!(!row(&model, "A-1").saving);
    assert_eq!(row(&model, "A-1").summary, OLD);
    assert!(message(&model).unwrap().text.starts_with("A-1 Summary"));
}

#[test]
fn a_204_stamps_the_time_and_reads_the_summary_back_with_the_mark_kept() {
    let mut model = saving();

    let cmds = sent(&mut model, "A-1", Ok(()));

    assert!(matches!(cmds.as_slice(), [Cmd::ReadTitle { key, .. }] if key == "A-1"));
    assert!(row(&model, "A-1").saving);
    assert_eq!(pane(&model).title_control, TitleControl::Saving);
}

#[test]
fn the_read_back_title_replaces_the_pending_one_with_now_and_no_toast() {
    let mut model = saving();
    sent(&mut model, "A-1", Ok(()));
    model.set_now(NOW + 30);

    read_back(&mut model, "A-1", Ok(summary_of("A-1", Some("Kept"))));

    assert_eq!(pane(&model).title.as_deref(), Some("Kept"));
    assert_eq!(pane(&model).title_control, TitleControl::Editable);
    assert_eq!(pane(&model).note, None);
    assert_eq!(row(&model, "A-1").summary, "Kept");
    assert_eq!(row(&model, "A-1").age, "now");
    assert!(!row(&model, "A-1").saving);
    assert_eq!(message(&model), None);
    model.set_now(NOW + 61);
    assert_eq!(row(&model, "A-1").age, "1m");
}

#[test]
fn a_pane_read_asked_before_the_end_never_replaces_the_confirmed_title() {
    let mut model = saving();
    select(&mut model, "A-2");
    let generation = select(&mut model, "A-1");
    confirm(&mut model, "A-1", "Kept");
    assert_eq!(pane(&model).title_control, TitleControl::Held);

    answer_read(&mut model, generation, Ok(screen_holding("A-1", OLD)));

    assert_eq!(pane(&model).title.as_deref(), Some("Kept"));
    assert_eq!(pane(&model).title_control, TitleControl::Editable);
}

#[test]
fn a_pane_reopened_after_the_end_shows_what_its_read_answers() {
    let mut model = saving();
    confirm(&mut model, "A-1", "Kept");
    select(&mut model, "A-2");

    open(&mut model, "A-1", "Changed again in Jira");

    assert_eq!(pane(&model).title.as_deref(), Some("Changed again in Jira"));
}

#[test]
fn a_retried_pane_read_after_the_end_shows_what_it_answers() {
    let mut model = saving();
    select(&mut model, "A-2");
    let generation = select(&mut model, "A-1");
    confirm(&mut model, "A-1", "Kept");
    answer_read(&mut model, generation, Err(server_error()));
    assert_eq!(pane(&model).title_control, TitleControl::Held);
    assert_eq!(pane(&model).title.as_deref(), Some("Kept"));

    send(&mut model, Intent::RetryIssue);
    answer_read(&mut model, generation, Ok(screen_holding("A-1", "Fresh")));

    assert_eq!(pane(&model).title.as_deref(), Some("Fresh"));
}

#[test]
fn a_pane_reopened_during_the_save_shows_the_pending_title_while_loading_and_failed() {
    let mut model = saving();
    select(&mut model, "A-2");

    let generation = select(&mut model, "A-1");
    assert_eq!(pane(&model).title.as_deref(), Some(NEW));
    assert_eq!(pane(&model).title_control, TitleControl::Saving);
    answer_read(&mut model, generation, Err(server_error()));

    assert_eq!(pane(&model).title.as_deref(), Some(NEW));
    assert_eq!(pane(&model).title_control, TitleControl::Saving);
}

#[test]
fn a_pane_read_during_the_save_keeps_the_pending_title() {
    let mut model = saving();
    select(&mut model, "A-2");
    let generation = select(&mut model, "A-1");

    answer_read(&mut model, generation, Ok(screen_holding("A-1", "Older")));

    assert_eq!(pane(&model).title.as_deref(), Some(NEW));
}

fn refresh(model: &mut AppModel, title: &str, ask_after: impl FnOnce(&mut AppModel)) {
    send(
        model,
        Intent::SelectProject {
            key: "B".to_owned(),
        },
    );
    send(
        model,
        Intent::SelectProject {
            key: "A".to_owned(),
        },
    );
    let generation = model.issues.as_ref().unwrap().generation;
    ask_after(model);
    let mut rows = page(&["A-1", "A-2"]);
    rows.rows[0].fields.summary = title.to_owned();
    super::answer(model, "A", generation, rows);
}

#[test]
fn a_list_read_asked_before_the_end_keeps_the_confirmed_title_and_time() {
    let mut model = saving();

    refresh(&mut model, "Older", |model| confirm(model, "A-1", "Kept"));

    assert_eq!(row(&model, "A-1").summary, "Kept");
    assert_eq!(row(&model, "A-1").age, "now");
}

#[test]
fn a_later_page_asked_before_the_end_keeps_the_confirmed_title_and_time() {
    let mut model = saving();
    send(
        &mut model,
        Intent::SelectProject {
            key: "B".to_owned(),
        },
    );
    send(
        &mut model,
        Intent::SelectProject {
            key: "A".to_owned(),
        },
    );
    let generation = model.issues.as_ref().unwrap().generation;
    answered(&mut model, "A", generation, paged(&["A-2"], "t2"));
    confirm(&mut model, "A-1", "Kept");

    let mut second = page(&["A-1"]);
    second.rows[0].fields.summary = "Older".to_owned();
    later(&mut model, "A", generation, &request("t2"), second);

    assert_eq!(row(&model, "A-1").summary, "Kept");
    assert_eq!(row(&model, "A-1").age, "now");
}

#[test]
fn a_confirmed_save_of_a_done_issue_retitles_its_done_row() {
    let mut model = ready();
    let (generation, done_page) = done_cmd(&toggle(&mut model));
    later(&mut model, "A", generation, &done_page, done_rows(&["A-9"]));
    open(&mut model, "A-9", "Summary of A-9");
    save(&mut model, "A-9", NEW);

    confirm(&mut model, "A-9", "Kept");

    assert_eq!(row(&model, "A-9").summary, "Kept");
    assert_eq!(row(&model, "A-9").age, "now");
}

#[test]
fn a_list_read_asked_after_the_end_shows_what_jira_holds() {
    let mut model = saving();
    confirm(&mut model, "A-1", "Kept");

    refresh(&mut model, "Changed again in Jira", |_| {});

    assert_eq!(row(&model, "A-1").summary, "Changed again in Jira");
}

#[test]
fn a_list_read_during_the_save_keeps_the_pending_title_on_the_row() {
    let mut model = saving();

    refresh(&mut model, "Older", |_| {});

    assert_eq!(row(&model, "A-1").summary, NEW);
    assert!(row(&model, "A-1").saving);
}

#[test]
fn a_list_read_asked_before_a_refusal_shows_what_it_answered() {
    let mut model = saving();

    refresh(&mut model, "Seen by the read", |model| {
        sent(model, "A-1", Err(server_error()));
    });

    assert_eq!(row(&model, "A-1").summary, "Seen by the read");
}

#[test]
fn a_refused_second_save_keeps_the_confirmed_title_over_an_older_list_read() {
    let mut model = saving();

    refresh(&mut model, "Older", |model| {
        confirm(model, "A-1", "Kept");
        open(model, "A-1", "Kept");
        save(model, "A-1", "Second title");
        sent(model, "A-1", Err(server_error()));
    });

    assert_eq!(row(&model, "A-1").summary, "Kept");
    assert_eq!(row(&model, "A-1").age, "now");
}

#[test]
fn a_refusal_restores_the_title_shown_at_enter_even_after_a_read_saw_another() {
    let mut model = saving();
    refresh(&mut model, "Seen during the save", |_| {});

    sent(&mut model, "A-1", Err(server_error()));

    assert_eq!(row(&model, "A-1").summary, OLD);
}

#[test]
fn a_refusal_restores_the_title_shows_the_toast_for_four_seconds_and_reads_nothing() {
    let mut model = saving();

    let cmds = sent(&mut model, "A-1", Err(server_error()));

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::StartTimer { duration, .. }] if *duration == copy::SAVE_FAILURE_TIME
    ));
    assert_eq!(pane(&model).title.as_deref(), Some(OLD));
    assert_eq!(pane(&model).title_control, TitleControl::Editable);
    assert_eq!(row(&model, "A-1").summary, OLD);
    assert!(!row(&model, "A-1").saving);
    assert_eq!(row(&model, "A-1").age, "");
    let shown = message(&model).unwrap();
    assert_eq!(
        shown.text,
        "A-1 Summary not saved: Down for maintenance. (HTTP 503)"
    );
    assert!(shown.dismiss);
    send(&mut model, Intent::DismissMessage);
    assert_eq!(message(&model), None);
}

#[test]
fn a_newer_failure_replaces_the_toast_and_the_older_timer_does_not_clear_it() {
    let mut model = saving();
    open(&mut model, "A-2", "Summary of A-2");
    save(&mut model, "A-2", "Second title");
    let older = sent(&mut model, "A-1", Err(server_error()));
    sent(&mut model, "A-2", Err(server_error()));
    let [Cmd::StartTimer { generation, .. }] = older.as_slice() else {
        panic!("expected a timer");
    };

    model.update(Msg::Timer {
        generation: *generation,
    });

    assert!(message(&model).unwrap().text.starts_with("A-2 "));
}

#[test]
fn a_failed_read_back_keeps_the_sent_title_with_the_note_and_no_toast() {
    for result in [
        Err(server_error()),
        Err(JiraError::Unreachable),
        Ok(summary_of("A-1", None)),
    ] {
        let mut model = saving();
        sent(&mut model, "A-1", Ok(()));

        read_back(&mut model, "A-1", result);

        assert_eq!(pane(&model).title.as_deref(), Some(NEW));
        assert_eq!(pane(&model).note.as_deref(), Some(copy::TITLE_REREAD));
        assert_eq!(row(&model, "A-1").summary, NEW);
        assert_eq!(row(&model, "A-1").age, "now");
        assert!(!row(&model, "A-1").saving);
        assert_eq!(message(&model), None);
    }
}

#[test]
fn the_note_clears_when_the_field_opens_or_the_issue_is_opened_again() {
    let mut model = saving();
    sent(&mut model, "A-1", Ok(()));
    read_back(&mut model, "A-1", Err(server_error()));
    send(
        &mut model,
        Intent::SelectIssue {
            key: "A-1".to_owned(),
        },
    );
    assert!(pane(&model).note.is_some());
    start(&mut model, "A-1");
    assert_eq!(pane(&model).note, None);

    let mut model = saving();
    sent(&mut model, "A-1", Ok(()));
    read_back(&mut model, "A-1", Err(server_error()));
    select(&mut model, "A-2");
    open(&mut model, "A-1", NEW);
    assert_eq!(pane(&model).note, None);
}

#[test]
fn a_failed_read_back_with_the_pane_elsewhere_shows_no_note() {
    let mut model = saving();
    sent(&mut model, "A-1", Ok(()));
    open(&mut model, "A-2", "Summary of A-2");

    read_back(&mut model, "A-1", Err(server_error()));

    assert_eq!(pane(&model).note, None);
    assert_eq!(row(&model, "A-1").summary, NEW);
}

#[test]
fn a_401_on_the_edit_or_the_read_back_ends_the_session_without_a_toast() {
    let refused = || JiraError::status(401, Vec::new());
    let mut on_edit = saving();
    let mut on_read = saving();
    sent(&mut on_read, "A-1", Ok(()));

    sent(&mut on_edit, "A-1", Err(refused()));
    read_back(&mut on_read, "A-1", Err(refused()));

    for model in [on_edit, on_read] {
        let snapshot = model.snapshot();
        assert!(matches!(snapshot.screen, Screen::SignIn(_)));
        assert_eq!(snapshot.message, None);
        assert!(!model.title_saves.contains("A-1"));
    }
}

#[test]
fn an_answer_from_an_ended_session_changes_nothing() {
    let mut model = saving();
    let epoch = model.epoch;
    send(&mut model, Intent::SignOut);

    let cmds = model.update(Msg::TitleSent {
        epoch,
        key: "A-1".to_owned(),
        result: Ok(()),
    });

    assert!(cmds.is_empty());
}

#[test]
fn a_refusal_after_a_project_switch_names_the_issue_and_the_way_back_shows_the_prior_title() {
    let mut model = saving();
    send(
        &mut model,
        Intent::SelectProject {
            key: "B".to_owned(),
        },
    );

    sent(&mut model, "A-1", Err(server_error()));

    assert!(message(&model).unwrap().text.starts_with("A-1 Summary"));
    send(
        &mut model,
        Intent::SelectProject {
            key: "A".to_owned(),
        },
    );
    assert_eq!(row(&model, "A-1").summary, OLD);
}
