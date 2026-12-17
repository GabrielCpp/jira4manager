use jira_api::{IssueContent, IssueRow, IssueStatus, IssueSummary, StatusFields, SummaryFields};
use serde_json::{Map, json};

use super::{detail, row, select_issue, settled, sign_in};
use crate::app_model::{AppModel, Msg, NewRow};
use crate::snapshot::Intent;
use crate::snapshot::ListId;
use crate::state::groups::ListKind;
use crate::test_rows::status;

const BEFORE: &str = "2026-11-19T09:00:00.000+0000";
const GIVEN: &str = "2026-11-19T09:00:11.000+0000";
const ASKED: &str = "A-1";
const MOVED: &str = "B-9";

fn at(key: &str, updated: &str) -> IssueRow {
    let mut row = row(key, "To Do");
    updated.clone_into(&mut row.fields.updated);
    row
}

fn fields() -> Map<String, serde_json::Value> {
    Map::from_iter([("updated".to_owned(), json!(GIVEN))])
}

fn content(key: &str) -> IssueContent {
    IssueContent {
        key: key.to_owned(),
        fields: fields(),
    }
}

#[allow(clippy::too_many_lines)]
fn answers(epoch: u64, pane: u64) -> Vec<(&'static str, Msg)> {
    let asked = || ASKED.to_owned();
    let read = |key: &str| {
        let mut read = detail(key, "Summary");
        read.fields.values = fields();
        read
    };
    vec![
        (
            "a list page",
            Msg::ListPage {
                epoch,
                project: "A".to_owned(),
                list: ListId::Issues(ListKind::Open),
                generation: 0,
                asked: 0,
                token: None,
                result: Ok((vec![at(ASKED, GIVEN)], None)),
            },
        ),
        (
            "a palette search",
            Msg::PaletteSearched {
                epoch,
                serial: 0,
                result: Ok(vec![at(ASKED, GIVEN)]),
            },
        ),
        (
            "a new row",
            Msg::NewRowRead {
                epoch,
                project: "A".to_owned(),
                key: asked(),
                of: NewRow::Epic,
                result: Ok(at(MOVED, GIVEN)),
            },
        ),
        (
            "a looked up issue",
            Msg::IssueLookedUp {
                epoch,
                key: asked(),
                serial: 0,
                result: Ok(at(MOVED, GIVEN)),
            },
        ),
        (
            "a membership read",
            Msg::MembershipRead {
                epoch,
                key: asked(),
                result: Ok(at(MOVED, GIVEN)),
            },
        ),
        (
            "the open pane's issue",
            Msg::IssueRead {
                epoch,
                generation: pane,
                result: Ok(read(MOVED)),
            },
        ),
        (
            "an issue with no pane left",
            Msg::IssueRead {
                epoch,
                generation: pane + 1,
                result: Ok(read(ASKED)),
            },
        ),
        (
            "a content read",
            Msg::ContentRead {
                epoch,
                key: asked(),
                field: "description".to_owned(),
                result: Ok(content(MOVED)),
            },
        ),
        (
            "a property read",
            Msg::PropertyRead {
                epoch,
                key: asked(),
                field: "priority".to_owned(),
                save: 0,
                result: Ok(content(MOVED)),
            },
        ),
        (
            "a removal read",
            Msg::RemovalRead {
                epoch,
                key: asked(),
                result: Ok(content(MOVED)),
            },
        ),
        (
            "a title read",
            Msg::TitleRead {
                epoch,
                key: asked(),
                result: Ok(IssueSummary {
                    key: MOVED.to_owned(),
                    fields: SummaryFields {
                        summary: None,
                        updated: GIVEN.to_owned(),
                    },
                }),
            },
        ),
        (
            "a status read",
            Msg::StatusRead {
                epoch,
                key: asked(),
                result: Ok(IssueStatus {
                    key: MOVED.to_owned(),
                    fields: StatusFields {
                        status: status("Done"),
                        updated: GIVEN.to_owned(),
                    },
                }),
            },
        ),
    ]
}

fn sign_out_and_in(model: &mut AppModel) {
    model.update(Msg::Intent(Intent::SignOut));
    sign_in(model);
}

fn learned_under(key: &str, before_it_lands: fn(&mut AppModel)) -> Vec<&'static str> {
    let mut learned = Vec::new();
    for at_index in 0.. {
        let mut model = settled(&[ASKED]);
        let pane = select_issue(&mut model, ASKED);
        let Some((name, answer)) = answers(model.epoch, pane).into_iter().nth(at_index) else {
            break;
        };

        before_it_lands(&mut model);
        model.update(answer);

        if model.jira_time(&at(key, BEFORE)) == GIVEN {
            learned.push(name);
        }
    }
    learned
}

#[test]
fn every_answer_with_a_time_files_it_under_the_key_that_was_asked_for() {
    let all: Vec<_> = answers(0, 0).into_iter().map(|(name, _)| name).collect();

    assert_eq!(all.len(), 12);
    assert_eq!(learned_under(ASKED, |_| {}), all);
}

#[test]
fn every_answer_with_a_time_files_it_under_the_key_jira_answered_with_too() {
    assert_eq!(
        learned_under(MOVED, |_| {}),
        vec![
            "a new row",
            "a looked up issue",
            "a membership read",
            "the open pane's issue",
            "a content read",
            "a property read",
            "a removal read",
            "a title read",
            "a status read",
        ]
    );
}

#[test]
fn an_answer_from_an_earlier_sign_in_files_no_time() {
    assert_eq!(learned_under(ASKED, sign_out_and_in), Vec::<&str>::new());
    assert_eq!(learned_under(MOVED, sign_out_and_in), Vec::<&str>::new());
}

#[test]
fn a_late_answer_for_the_issue_opened_before_files_nothing_under_the_open_one() {
    let mut model = settled(&[ASKED, MOVED]);
    let earlier = select_issue(&mut model, ASKED);
    select_issue(&mut model, MOVED);
    let mut late = detail(ASKED, "Summary");
    late.fields.values = fields();

    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation: earlier,
        result: Ok(late),
    });

    assert_eq!(model.jira_time(&at(ASKED, BEFORE)), GIVEN);
    assert_eq!(model.jira_time(&at(MOVED, BEFORE)), BEFORE);
}

#[test]
fn signing_out_forgets_the_times_learned() {
    let mut model = settled(&[ASKED]);
    model.update(Msg::PaletteSearched {
        epoch: model.epoch,
        serial: 0,
        result: Ok(vec![at(ASKED, GIVEN)]),
    });

    sign_out_and_in(&mut model);

    assert_eq!(model.jira_time(&at(ASKED, BEFORE)), BEFORE);
}
