use jira_api::{
    IssueRow, IssueStatus, IssueSummary, JiraError, StatusFields, SummaryFields, Transition,
};

use super::create_child::{answer_children, gathered, pane_generation};
use super::create_epic::{Listing, listing, load_answered, load_of, rows, typed_epics};
use super::{listed, main, pane, screen_holding, send};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{Category, EpicRowView, Intent, ListId};
use crate::state::groups::ListKind;
use crate::test_rows::row_with;

const EARLIER: &str = "2026-01-01T10:00:00.000+0000";
const NOW: i64 = 1_800_000_000;
pub(super) const OPENED: &str = "A-2";

fn epic(key: &str, title: &str) -> IssueRow {
    let mut row = row_with(key, title, "To Do");
    row.fields.updated = EARLIER.to_owned();
    row
}

fn first_list() -> Listing {
    listing(vec![epic("A-1", "First"), epic(OPENED, "Second")], false)
}

pub(super) fn opened() -> (AppModel, Vec<Cmd>) {
    let (mut model, generation) = typed_epics();
    model.set_now(NOW);
    load_answered(&mut model, "A", generation, Ok(first_list()));
    let cmds = send(
        &mut model,
        Intent::SelectEpic {
            key: OPENED.to_owned(),
        },
    );
    (model, cmds)
}

fn read() -> AppModel {
    let (mut model, _) = opened();
    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(screen_holding(OPENED, "Second")),
    });
    model
}

fn refresh(model: &mut AppModel) -> u64 {
    load_of(&send(model, Intent::Refresh)).unwrap()
}

fn retitle(model: &mut AppModel, title: &str) {
    for intent in [
        Intent::StartTitleEdit {
            key: OPENED.to_owned(),
        },
        Intent::SubmitTitle {
            key: OPENED.to_owned(),
            text: title.to_owned(),
        },
    ] {
        send(model, intent);
    }
    model.update(Msg::TitleSent {
        epoch: model.epoch,
        key: OPENED.to_owned(),
        result: Ok(()),
    });
    model.update(Msg::TitleRead {
        epoch: model.epoch,
        key: OPENED.to_owned(),
        result: Ok(IssueSummary {
            key: OPENED.to_owned(),
            fields: SummaryFields {
                summary: Some(title.to_owned()),
                updated: String::new(),
            },
        }),
    });
}

fn send_done(model: &mut AppModel) {
    pick_done(model);
    transition_ran(model);
}

pub(super) fn pick_done(model: &mut AppModel) {
    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::TransitionsLoaded {
        epoch: model.epoch,
        generation,
        result: Ok(vec![Transition {
            id: "31".to_owned(),
            name: "Done".to_owned(),
            to: listed("Done", "done"),
            has_screen: false,
            is_available: true,
            fields: Vec::new(),
        }]),
    });
    send(
        model,
        Intent::PickStatus {
            key: OPENED.to_owned(),
            status_id: "Done".to_owned(),
        },
    );
}

pub(super) fn transition_ran(model: &mut AppModel) {
    model.update(Msg::TransitionRan {
        epoch: model.epoch,
        key: OPENED.to_owned(),
        result: Ok(()),
    });
}

fn finish(model: &mut AppModel) {
    send_done(model);
    answer_status(model);
}

fn answer_status(model: &mut AppModel) -> Vec<Cmd> {
    model.update(Msg::StatusRead {
        epoch: model.epoch,
        key: OPENED.to_owned(),
        result: Ok(IssueStatus {
            key: OPENED.to_owned(),
            fields: StatusFields {
                status: listed("Done", "done"),
                updated: String::new(),
            },
        }),
    })
}

fn shown(model: &AppModel) -> Vec<(String, String, String)> {
    rows(model)
        .into_iter()
        .map(
            |EpicRowView {
                 key, summary, age, ..
             }| (key, summary, age),
        )
        .collect()
}

#[test]
fn opening_an_epic_reads_it_as_an_issue_and_searches_its_children_alone() {
    let (model, cmds) = opened();
    let generation = model.pane.as_ref().unwrap().generation;

    let sent: Vec<(&str, u64)> = cmds
        .iter()
        .map(|cmd| match cmd {
            Cmd::ReadIssue { generation, .. } => ("read", *generation),
            Cmd::LoadTransitions { generation, .. } => ("transitions", *generation),
            Cmd::ReadComments { generation, .. } => ("comments", *generation),
            Cmd::ListPage {
                list: ListId::Children,
                generation,
                ..
            } => ("children", *generation),
            _ => ("other", 0),
        })
        .collect();

    assert_eq!(
        sent,
        [
            ("read", generation),
            ("transitions", generation),
            ("comments", generation),
            (
                "children",
                model.epic_pane.as_ref().unwrap().children.shown.generation
            ),
        ]
    );
    assert_eq!(pane(&model).title.as_deref(), Some("Second"));
}

#[test]
fn a_children_restart_never_drops_the_epics_own_read() {
    let (mut model, cmds) = opened();
    let generation = model.pane.as_ref().unwrap().generation;
    answer_children(
        &mut model,
        OPENED,
        pane_generation(&cmds),
        Ok(gathered(Vec::new(), false)),
    );

    let restart = send(&mut model, Intent::Refresh);

    assert!(restart.iter().any(|cmd| matches!(
        cmd,
        Cmd::ListPage {
            list: ListId::Children,
            ..
        }
    )));
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(screen_holding(OPENED, "Second")),
    });

    assert!(matches!(
        pane(&model).body,
        crate::snapshot::PaneBody::Shown { .. }
    ));
}

#[test]
fn a_list_read_asked_before_a_title_confirm_keeps_the_new_title_and_place() {
    let mut model = read();
    let asked = refresh(&mut model);
    retitle(&mut model, "Intake revamp");

    load_answered(&mut model, "A", asked, Ok(first_list()));

    assert_eq!(
        shown(&model)[0],
        (
            OPENED.to_owned(),
            "Intake revamp".to_owned(),
            "just now".to_owned()
        )
    );
    assert_eq!(pane(&model).title.as_deref(), Some("Intake revamp"));
}

#[test]
fn a_list_read_asked_before_a_done_confirm_cannot_bring_the_epic_back() {
    let mut model = read();
    let asked = refresh(&mut model);
    finish(&mut model);

    load_answered(&mut model, "A", asked, Ok(first_list()));

    let keys: Vec<String> = shown(&model).into_iter().map(|row| row.0).collect();
    assert_eq!(keys, ["A-1"]);
    assert_eq!(pane(&model).status, "Done");
}

#[test]
fn a_list_read_asked_after_a_confirm_is_shown_as_jira_answers_it() {
    let mut model = read();
    retitle(&mut model, "Intake revamp");
    let asked = refresh(&mut model);

    load_answered(
        &mut model,
        "A",
        asked,
        Ok(listing(vec![epic(OPENED, "Renamed in Jira")], false)),
    );

    assert_eq!(shown(&model)[0].1, "Renamed in Jira");
}

#[test]
fn a_refresh_puts_the_lists_summary_on_a_pane_with_nothing_of_its_own() {
    let mut model = read();
    let asked = refresh(&mut model);

    load_answered(
        &mut model,
        "A",
        asked,
        Ok(listing(vec![epic(OPENED, "Renamed in Jira")], false)),
    );

    assert_eq!(pane(&model).title.as_deref(), Some("Renamed in Jira"));
    assert_eq!(main(&model).pane.unwrap().key, OPENED);
}

#[test]
fn a_status_confirmed_for_an_epic_no_list_holds_searches_no_other_epics_children() {
    let mut model = read();
    send_done(&mut model);
    let generation = refresh(&mut model);
    load_answered(
        &mut model,
        "A",
        generation,
        Ok(listing(vec![epic("A-1", "First")], false)),
    );
    send(
        &mut model,
        Intent::SelectEpic {
            key: "A-1".to_owned(),
        },
    );
    let before = model.epic_pane.as_ref().unwrap().children.shown.generation;

    let cmds = answer_status(&mut model);

    assert!(!cmds.iter().any(|cmd| matches!(
        cmd,
        Cmd::ListPage {
            list: ListId::Children,
            ..
        }
    )));
    assert_eq!(
        model.epic_pane.as_ref().unwrap().children.shown.generation,
        before
    );
}

#[test]
fn an_issues_answer_keeps_the_confirm_a_later_epics_answer_still_needs() {
    let mut model = read();
    let asked = refresh(&mut model);
    retitle(&mut model, "Renamed");
    model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: asked + 100,
        result: Err(JiraError::Unreachable),
    });

    load_answered(&mut model, "A", asked, Ok(first_list()));

    assert_eq!(shown(&model)[0].1, "Renamed");
}

#[test]
fn a_done_read_asked_after_a_confirm_is_shown_as_jira_answers_it() {
    let mut model = read();
    finish(&mut model);
    retitle(&mut model, "Renamed");
    let cmds = send(&mut model, Intent::ToggleShowDone);
    let mut outside = epic(OPENED, "Retitled in Jira");
    outside.fields.status = listed("Done", "done");

    answer_done(&mut model, &cmds, vec![outside]);

    assert_eq!(row_of(&model, OPENED).summary, "Retitled in Jira");
}

fn answer_done(model: &mut AppModel, cmds: &[Cmd], rows: Vec<IssueRow>) {
    let (generation, asked) = cmds
        .iter()
        .find_map(|cmd| match cmd {
            Cmd::ListPage {
                list: ListId::Epics(ListKind::Done),
                generation,
                asked,
                token: None,
                ..
            } => Some((*generation, *asked)),
            _ => None,
        })
        .unwrap();
    model.update(Msg::ListPage {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::Epics(ListKind::Done),
        generation,
        asked,
        token: None,
        result: Ok((rows, None)),
    });
}

fn row_of(model: &AppModel, key: &str) -> EpicRowView {
    rows(model).into_iter().find(|row| row.key == key).unwrap()
}

#[test]
fn a_done_read_asked_before_a_done_confirm_lists_the_epic_it_left_out() {
    let mut model = read();
    let cmds = send(&mut model, Intent::ToggleShowDone);
    finish(&mut model);

    answer_done(&mut model, &cmds, Vec::new());

    assert_eq!(row_of(&model, OPENED).category, Category::Done);
}

#[test]
fn a_done_read_asked_before_a_retitle_keeps_the_new_title() {
    let mut model = read();
    finish(&mut model);
    let cmds = send(&mut model, Intent::ToggleShowDone);
    retitle(&mut model, "Renamed");
    let mut before = epic(OPENED, "Second");
    before.fields.status = listed("Done", "done");

    answer_done(&mut model, &cmds, vec![before]);

    assert_eq!(row_of(&model, OPENED).summary, "Renamed");
}

#[test]
fn a_list_read_asked_after_a_retitle_leaves_the_panes_confirmed_title() {
    let mut model = read();
    retitle(&mut model, "Renamed");
    let asked = refresh(&mut model);

    load_answered(
        &mut model,
        "A",
        asked,
        Ok(listing(vec![epic(OPENED, "Renamed in Jira")], false)),
    );

    assert_eq!(pane(&model).title.as_deref(), Some("Renamed"));
}

#[test]
fn an_issue_read_older_than_a_confirmed_write_keeps_the_updated_time() {
    let (mut model, _) = opened();
    finish(&mut model);
    let mut older = screen_holding(OPENED, "Second");
    older
        .fields
        .values
        .insert("updated".to_owned(), EARLIER.into());
    let generation = model.pane.as_ref().unwrap().generation;

    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(older),
    });

    let updated = pane(&model).epic_parts.unwrap().updated;
    assert_eq!(updated.as_deref(), Some(copy::UPDATED_JUST_NOW));
}

#[test]
fn a_duplicate_status_pick_keeps_the_running_save_start() {
    let mut model = read();
    pick_done(&mut model);
    for intent in [
        Intent::StartTitleEdit {
            key: OPENED.to_owned(),
        },
        Intent::SubmitTitle {
            key: OPENED.to_owned(),
            text: "Refused".to_owned(),
        },
    ] {
        send(&mut model, intent);
    }
    model.update(Msg::TitleSent {
        epoch: model.epoch,
        key: OPENED.to_owned(),
        result: Err(JiraError::status(500, Vec::new())),
    });
    let failure_toast = model.snapshot().message.map(|message| message.text);
    assert!(failure_toast.is_some());

    send(
        &mut model,
        Intent::PickStatus {
            key: OPENED.to_owned(),
            status_id: "Done".to_owned(),
        },
    );
    transition_ran(&mut model);
    answer_status(&mut model);

    assert_eq!(
        model.snapshot().message.map(|message| message.text),
        failure_toast
    );
}
