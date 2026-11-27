use jira_api::{
    IssueDetail, IssueRow, IssueStatus, IssueSummary, JiraError, Status, StatusCategory,
    StatusFields, SummaryFields, Transition,
};
use serde_json::json;

use super::create_epic::{listing, load_of, rows, typed_epics};
use super::{detail, main, pane, send};
use crate::app_model::{AppModel, Cmd, EpicsOpened, Gathered, IssuesPage, Msg};
use crate::snapshot::{EpicRowView, Intent};
use crate::state::issues::IssueList;
use crate::test_rows::{row_with, status};

const EARLIER: &str = "2026-01-01T10:00:00.000+0000";
const NOW: i64 = 1_800_000_000;
const OPENED: &str = "A-2";

fn epic(key: &str, title: &str) -> IssueRow {
    let mut row = row_with(key, title, "To Do");
    row.fields.updated = EARLIER.to_owned();
    row
}

fn first_list() -> EpicsOpened {
    listing(vec![epic("A-1", "First"), epic(OPENED, "Second")], false)
}

fn answer_list(model: &mut AppModel, generation: u64, list: EpicsOpened) -> Vec<Cmd> {
    model.update(Msg::EpicsOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        result: Ok(list),
    })
}

fn screen() -> IssueDetail {
    let mut read = detail(OPENED, "Second");
    read.editmeta = serde_json::from_value(json!({"fields": {
        "summary": {"name": "Summary", "schema": {"type": "string", "system": "summary"}},
    }}))
    .unwrap();
    read
}

fn opened() -> (AppModel, Vec<Cmd>) {
    let (mut model, generation) = typed_epics();
    model.set_now(NOW);
    answer_list(&mut model, generation, first_list());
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
        result: Ok(screen()),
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

fn done_status() -> Status {
    Status {
        status_category: Some(StatusCategory {
            key: "done".to_owned(),
        }),
        ..status("Done")
    }
}

fn send_done(model: &mut AppModel) {
    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::TransitionsLoaded {
        epoch: model.epoch,
        generation,
        result: Ok(vec![Transition {
            id: "31".to_owned(),
            name: "Done".to_owned(),
            to: done_status(),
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
                status: done_status(),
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
            Cmd::LoadChildren { generation, .. } => ("children", *generation),
            _ => ("other", 0),
        })
        .collect();

    assert_eq!(
        sent,
        [
            ("read", generation),
            ("transitions", generation),
            ("children", generation),
        ]
    );
    assert_eq!(pane(&model).title.as_deref(), Some("Second"));
}

#[test]
fn a_children_reread_never_drops_the_epics_own_read() {
    let (mut model, _) = opened();
    let generation = model.pane.as_ref().unwrap().generation;

    model.reread_children();
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(screen()),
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

    answer_list(&mut model, asked, first_list());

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

    answer_list(&mut model, asked, first_list());

    let keys: Vec<String> = shown(&model).into_iter().map(|row| row.0).collect();
    assert_eq!(keys, ["A-1"]);
    assert_eq!(pane(&model).status, "Done");
}

#[test]
fn a_list_read_asked_after_a_confirm_is_shown_as_jira_answers_it() {
    let mut model = read();
    retitle(&mut model, "Intake revamp");
    let asked = refresh(&mut model);

    answer_list(
        &mut model,
        asked,
        listing(vec![epic(OPENED, "Renamed in Jira")], false),
    );

    assert_eq!(shown(&model)[0].1, "Renamed in Jira");
}

#[test]
fn a_refresh_puts_the_lists_summary_on_a_pane_with_nothing_of_its_own() {
    let mut model = read();
    let asked = refresh(&mut model);

    answer_list(
        &mut model,
        asked,
        listing(vec![epic(OPENED, "Renamed in Jira")], false),
    );

    assert_eq!(pane(&model).title.as_deref(), Some("Renamed in Jira"));
    assert_eq!(main(&model).pane.unwrap().key, OPENED);
}

#[test]
fn a_status_confirmed_for_an_epic_no_list_holds_searches_no_other_epics_children() {
    let mut model = read();
    send_done(&mut model);
    let generation = refresh(&mut model);
    answer_list(
        &mut model,
        generation,
        listing(vec![epic("A-1", "First")], false),
    );
    send(
        &mut model,
        Intent::SelectEpic {
            key: "A-1".to_owned(),
        },
    );

    let cmds = answer_status(&mut model);

    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::LoadChildren { .. }))
    );
    assert!(!model.epic_pane.as_ref().unwrap().rereading);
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

    answer_list(&mut model, asked, first_list());

    assert_eq!(shown(&model)[0].1, "Renamed");
}

#[test]
fn a_done_read_asked_after_a_confirm_is_shown_as_jira_answers_it() {
    let mut model = read();
    finish(&mut model);
    retitle(&mut model, "Renamed");
    let cmds = send(&mut model, Intent::ToggleShowDone);
    let (generation, serial) = cmds
        .iter()
        .find_map(|cmd| match cmd {
            Cmd::LoadDoneEpics {
                generation, serial, ..
            } => Some((*generation, *serial)),
            _ => None,
        })
        .unwrap();
    let mut outside = epic(OPENED, "Retitled in Jira");
    outside.fields.status = done_status();
    let mut list = IssueList::default();
    list.append(
        IssuesPage {
            rows: vec![outside],
            next: None,
        },
        0,
    );

    model.update(Msg::DoneEpicsLoaded {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        serial,
        result: Ok(Gathered {
            list,
            capped: false,
        }),
    });

    let row = rows(&model)
        .into_iter()
        .find(|row| row.key == OPENED)
        .unwrap();
    assert_eq!(row.summary, "Retitled in Jira");
}
