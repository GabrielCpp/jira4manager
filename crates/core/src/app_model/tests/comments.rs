use jira_api::{Comment, CommentAuthor, JiraError, format_jira_time};

use super::{main, pane, screen_holding, send, settled};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{CommentsView, Intent, PaneBody, Screen};
use crate::state::comments::{CommentList, CommentsState};

const NOW: i64 = 1_800_000_000;

fn comment(id: &str, name: Option<&str>, age_seconds: i64, edited: bool) -> Comment {
    let created = format_jira_time(NOW - age_seconds);
    let updated = if edited {
        format_jira_time(NOW - age_seconds + 10)
    } else {
        created.clone()
    };
    Comment {
        id: id.to_owned(),
        author: Some(CommentAuthor {
            account_id: Some("a".to_owned()),
            display_name: name.map(str::to_owned),
        }),
        body: Some(serde_json::json!({"type": "doc", "version": 1, "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": id}]}
        ]})),
        created: Some(created),
        updated: Some(updated),
    }
}

fn list(total: u32, comments: Vec<Comment>) -> CommentList {
    CommentList { total, comments }
}

fn asked(cmds: &[Cmd]) -> (String, u64) {
    cmds.iter()
        .find_map(|cmd| match cmd {
            Cmd::ReadComments {
                key, generation, ..
            } => Some((key.clone(), *generation)),
            _ => None,
        })
        .expect("no comment read was sent")
}

fn open(model: &mut AppModel, key: &str) -> (String, u64) {
    let cmds = send(
        model,
        Intent::SelectIssue {
            key: key.to_owned(),
        },
    );
    asked(&cmds)
}

fn answer_issue(model: &mut AppModel, key: &str) {
    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(screen_holding(key, "Title")),
    });
}

fn answer(model: &mut AppModel, read: &(String, u64), result: Result<CommentList, JiraError>) {
    model.update(Msg::CommentsRead {
        epoch: model.epoch,
        key: read.0.clone(),
        generation: read.1,
        result,
    });
}

fn section(model: &AppModel) -> CommentsView {
    match pane(model).body {
        PaneBody::Shown { comments, .. } => comments,
        other => panic!("the pane body is {other:?}"),
    }
}

fn ready() -> AppModel {
    let mut model = settled(&["A-1", "A-2"]);
    model.set_now(NOW);
    model
}

fn rows_of(view: &CommentsView) -> Vec<(String, Option<String>, bool, String)> {
    match view {
        CommentsView::Listed { rows, .. } => rows
            .iter()
            .map(|row| {
                (
                    row.author.clone(),
                    row.age.clone(),
                    row.edited,
                    row.label.clone(),
                )
            })
            .collect(),
        other => panic!("the section is {other:?}"),
    }
}

#[test]
fn opening_an_issue_pane_sends_the_comment_read_beside_the_issue_read_under_one_generation() {
    let mut model = ready();

    let cmds = send(
        &mut model,
        Intent::SelectIssue {
            key: "A-1".to_owned(),
        },
    );

    let generation = model.pane.as_ref().unwrap().generation;
    assert!(matches!(
        cmds.as_slice(),
        [
            Cmd::ReadIssue { key: read, generation: first, .. },
            Cmd::LoadTransitions { generation: second, .. },
            Cmd::ReadComments { key: comments, generation: third, .. },
        ] if read == "A-1" && comments == "A-1"
            && [*first, *second, *third] == [generation; 3]
    ));
}

#[test]
fn the_section_is_loading_until_an_answer_and_the_fields_do_not_wait_for_it() {
    let mut model = ready();
    open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");

    assert_eq!(section(&model), CommentsView::Loading);
    assert_eq!(pane(&model).title.as_deref(), Some("Title"));
}

#[test]
fn an_answer_that_arrives_before_the_issue_read_is_kept_and_drawn_with_the_column() {
    let mut model = ready();
    let read = open(&mut model, "A-1");

    answer(
        &mut model,
        &read,
        Ok(list(1, vec![comment("1", Some("Ana"), 90, false)])),
    );
    assert!(matches!(pane(&model).body, PaneBody::Loading));
    answer_issue(&mut model, "A-1");

    assert_eq!(rows_of(&section(&model)).len(), 1);
}

#[test]
fn the_header_counts_the_total_of_the_answer_and_the_rows_keep_their_order() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");

    answer(
        &mut model,
        &read,
        Ok(list(
            4,
            vec![
                comment("1", Some("Ana"), 7_200, false),
                comment("2", Some("Riley"), 600, true),
                comment("3", Some("Ana"), 20, false),
            ],
        )),
    );

    let view = section(&model);
    let CommentsView::Listed { header, .. } = &view else {
        panic!("the section is {view:?}");
    };
    assert_eq!(header, "Comments \u{b7} 4");
    let rows = rows_of(&view);
    assert_eq!(
        rows,
        [
            (
                "Ana".to_owned(),
                Some("2h".to_owned()),
                false,
                "Ana, 2h".to_owned()
            ),
            (
                "Riley".to_owned(),
                Some("10m".to_owned()),
                true,
                "Riley, 10m, edited".to_owned()
            ),
            (
                "Ana".to_owned(),
                Some("now".to_owned()),
                false,
                "Ana, now".to_owned()
            ),
        ]
    );
}

#[test]
fn an_answer_with_no_comment_is_the_empty_state() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");

    answer(&mut model, &read, Ok(list(0, Vec::new())));

    assert_eq!(section(&model), CommentsView::Empty);
}

#[test]
fn the_age_is_computed_when_the_snapshot_is_drawn_so_time_passing_moves_it() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");
    answer(
        &mut model,
        &read,
        Ok(list(1, vec![comment("1", Some("Ana"), 30, false)])),
    );
    assert_eq!(rows_of(&section(&model))[0].1.as_deref(), Some("now"));

    model.set_now(NOW + 3_600);

    assert_eq!(rows_of(&section(&model))[0].1.as_deref(), Some("1h"));
}

#[test]
fn a_comment_with_no_readable_created_shows_no_time_and_keeps_its_place() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");
    let mut odd = comment("2", Some("Ana"), 30, false);
    odd.created = Some("last week".to_owned());
    odd.updated = odd.created.clone();

    answer(
        &mut model,
        &read,
        Ok(list(2, vec![comment("1", Some("Ana"), 30, false), odd])),
    );

    let rows = rows_of(&section(&model));
    assert_eq!(
        (rows[1].1.clone(), rows[1].3.clone()),
        (None, "Ana".to_owned())
    );
}

#[test]
fn each_failure_but_a_401_shows_its_status_and_a_401_ends_the_session() {
    for (error, line) in [
        (JiraError::status(403, Vec::new()), "HTTP 403"),
        (JiraError::status(404, vec!["Gone".to_owned()]), "HTTP 404"),
        (JiraError::status(500, Vec::new()), "HTTP 500"),
        (JiraError::status(503, Vec::new()), "HTTP 503"),
        (JiraError::rate_limited(Some(1)), "HTTP 429"),
        (JiraError::Decode("bad".to_owned()), "HTTP 200"),
        (JiraError::Unreachable, "Jira could not be reached"),
    ] {
        let mut model = ready();
        let read = open(&mut model, "A-1");
        answer_issue(&mut model, "A-1");

        answer(&mut model, &read, Err(error));

        assert_eq!(
            section(&model),
            CommentsView::Failed {
                status: line.to_owned()
            }
        );
    }
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");

    answer(&mut model, &read, Err(JiraError::status(401, Vec::new())));

    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn a_failure_never_hides_the_issue_fields_and_never_holds_the_token() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");

    answer(
        &mut model,
        &read,
        Err(JiraError::Plain {
            code: 502,
            line: "bad gateway secret".to_owned(),
        }),
    );

    let CommentsView::Failed { status } = section(&model) else {
        panic!("the section is not failed");
    };
    assert!(!status.contains("secret"));
    assert_eq!(pane(&model).title.as_deref(), Some("Title"));
}

#[test]
fn try_again_clears_the_error_reads_again_from_the_start_and_then_lists() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");
    answer(&mut model, &read, Err(JiraError::status(503, Vec::new())));

    let cmds = send(&mut model, Intent::RetryComments);

    assert_eq!(section(&model), CommentsView::Loading);
    let again = asked(&cmds);
    assert_eq!(again.0, "A-1");
    assert_ne!(again.1, read.1);
    answer(
        &mut model,
        &read,
        Ok(list(1, vec![comment("9", Some("Ana"), 5, false)])),
    );
    assert_eq!(section(&model), CommentsView::Loading);
    answer(
        &mut model,
        &again,
        Ok(list(1, vec![comment("1", Some("Ana"), 5, false)])),
    );
    assert_eq!(rows_of(&section(&model)).len(), 1);
}

#[test]
fn try_again_does_nothing_unless_the_section_failed() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");

    assert!(send(&mut model, Intent::RetryComments).is_empty());
    answer(&mut model, &read, Ok(list(0, Vec::new())));
    assert!(send(&mut model, Intent::RetryComments).is_empty());
    assert_eq!(section(&model), CommentsView::Empty);
}

#[test]
fn an_answer_for_another_issue_or_an_earlier_generation_changes_nothing() {
    let mut model = ready();
    let first = open(&mut model, "A-1");
    let second = open(&mut model, "A-2");
    answer_issue(&mut model, "A-2");

    answer(
        &mut model,
        &first,
        Ok(list(1, vec![comment("1", Some("Ana"), 5, false)])),
    );
    assert_eq!(section(&model), CommentsView::Loading);
    answer(
        &mut model,
        &(second.0.clone(), second.1 - 1),
        Ok(list(1, vec![comment("1", Some("Ana"), 5, false)])),
    );
    assert_eq!(section(&model), CommentsView::Loading);
    answer(&mut model, &(first.0, second.1), Ok(list(0, Vec::new())));
    assert_eq!(section(&model), CommentsView::Loading);
    answer(&mut model, &second, Ok(list(0, Vec::new())));
    assert_eq!(section(&model), CommentsView::Empty);
}

#[test]
fn an_answer_after_the_pane_closed_changes_nothing() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    send(&mut model, Intent::ClosePane);

    answer(&mut model, &read, Ok(list(0, Vec::new())));

    assert!(main(&model).pane.is_none());
}

#[test]
fn opening_an_issue_again_after_another_starts_a_new_read_and_drops_the_old_rows() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");
    answer(
        &mut model,
        &read,
        Ok(list(1, vec![comment("1", Some("Ana"), 5, false)])),
    );
    open(&mut model, "A-2");

    let again = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");

    assert_ne!(again.1, read.1);
    assert_eq!(section(&model), CommentsView::Loading);
}

#[test]
fn closing_the_pane_while_the_comments_load_stops_the_reads() {
    let mut model = ready();
    open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");

    let cmds = send(&mut model, Intent::ClosePane);

    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::StopRead)));
}

#[test]
fn a_failed_issue_read_retried_starts_a_new_comment_read_too() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer(
        &mut model,
        &read,
        Ok(list(1, vec![comment("1", Some("Ana"), 5, false)])),
    );
    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Err(JiraError::status(503, Vec::new())),
    });

    let cmds = send(&mut model, Intent::RetryIssue);

    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::ReadIssue { .. })));
    let again = asked(&cmds);
    assert_ne!(again.1, read.1);
    assert_eq!(
        model.pane.as_ref().unwrap().comments.state,
        CommentsState::Loading
    );
}

#[test]
fn a_save_in_the_pane_never_starts_a_comment_read() {
    let mut model = ready();
    let read = open(&mut model, "A-1");
    answer_issue(&mut model, "A-1");
    answer(
        &mut model,
        &read,
        Ok(list(1, vec![comment("1", Some("Ana"), 5, false)])),
    );

    let cmds = send(
        &mut model,
        Intent::SubmitTitle {
            key: "A-1".to_owned(),
            text: "New".to_owned(),
        },
    );

    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::ReadComments { .. }))
    );
    assert_eq!(rows_of(&section(&model)).len(), 1);
}

#[test]
fn the_comment_read_counts_as_a_jira_call() {
    assert!(
        Cmd::ReadComments {
            epoch: 1,
            key: "A-1".to_owned(),
            generation: 1
        }
        .uses_jira()
    );
}

#[test]
fn the_copy_names_the_section_in_the_words_of_the_story() {
    assert_eq!(copy::COMMENTS, "Comments");
    assert_eq!(copy::NO_COMMENTS, "No comments on this issue.");
    assert_eq!(copy::COMMENTS_FAILED, "Comments could not be loaded");
    assert_eq!(copy::UNKNOWN_USER, "Unknown user");
    assert_eq!(copy::ADD_COMMENT_IN_BROWSER, "Add a comment in the browser");
}
