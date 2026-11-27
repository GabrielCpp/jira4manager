use jira_api::{IssueContent, IssueRow, JiraError};
use serde_json::{Value, json};

use super::create_child::{
    EPIC, answer_children, answer_progress, children_of, counted, epic_parts, epics_listed,
    gathered, offered, pane_generation, pane_open, pane_with, progress_of, refresh_children,
    section, section_keys, section_progress, selected,
};
use super::members::{OTHER, dimmed_epics, marked_epics, membership, toast, under};
use super::{send, server_error};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{
    ChildFocus, ChildRowView, ChildrenView, Intent, MessageKind, ProgressView, RemoveView, Screen,
};
use crate::state::issues::ISSUE_CAP;

const TO_DO: &str = "A-3";
const DOING: &str = "A-4";
const SHIPPED: &str = "A-5";

fn section_rows() -> Vec<IssueRow> {
    vec![
        under(TO_DO, "new", Some(EPIC)),
        under(DOING, "indeterminate", Some(EPIC)),
        under(SHIPPED, "done", Some(EPIC)),
    ]
}

fn other_rows() -> Vec<IssueRow> {
    vec![under("A-30", "new", Some(OTHER))]
}

fn opened_on(section: Vec<IssueRow>) -> AppModel {
    let mut all = section.clone();
    all.extend(other_rows());
    pane_with(all, section, false)
}

fn opened() -> AppModel {
    opened_on(section_rows())
}

fn remove(model: &mut AppModel, key: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::RemoveChild {
            key: key.to_owned(),
            keyboard: false,
        },
    )
}

fn remove_by_key(model: &mut AppModel, key: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::RemoveChild {
            key: key.to_owned(),
            keyboard: true,
        },
    )
}

fn clears(cmds: &[Cmd]) -> Vec<String> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::ClearParent { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect()
}

fn only_timers(cmds: &[Cmd]) -> bool {
    cmds.iter().all(|cmd| matches!(cmd, Cmd::StartTimer { .. }))
}

fn cleared(model: &mut AppModel, key: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
    model.update(Msg::ParentCleared {
        epoch: model.epoch,
        key: key.to_owned(),
        result,
    })
}

fn read(model: &mut AppModel, key: &str, result: Result<Value, JiraError>) -> Vec<Cmd> {
    let result = result.map(|fields| IssueContent {
        key: key.to_owned(),
        fields: serde_json::from_value(fields).unwrap(),
    });
    model.update(Msg::RemovalRead {
        epoch: model.epoch,
        key: key.to_owned(),
        result,
    })
}

fn no_parent() -> Value {
    json!({"updated": "2026-11-27T10:00:00.000+0000"})
}

fn parent_is(epic: &str) -> Value {
    json!({"parent": {"key": epic}, "updated": "2026-11-27T10:00:00.000+0000"})
}

fn confirm(model: &mut AppModel, key: &str) -> Vec<Cmd> {
    cleared(model, key, Ok(()));
    read(model, key, Ok(no_parent()))
}

fn refuse(model: &mut AppModel, key: &str) -> Vec<Cmd> {
    cleared(model, key, Err(server_error()))
}

fn rows_of(model: &AppModel) -> Vec<ChildRowView> {
    match section(model) {
        ChildrenView::Listed { rows, .. } => rows,
        _ => Vec::new(),
    }
}

fn action_of(model: &AppModel, key: &str) -> Option<RemoveView> {
    rows_of(model)
        .into_iter()
        .find(|row| row.key == key)
        .and_then(|row| row.remove)
}

fn focus(model: &AppModel) -> Option<(u64, ChildFocus, Option<ChildFocus>)> {
    epic_parts(model)?
        .focus
        .map(|focus| (focus.serial, focus.to, focus.only_from))
}

fn on_remove(key: &str) -> ChildFocus {
    ChildFocus::Remove(key.to_owned())
}

fn failure(text: &str) -> (String, MessageKind) {
    (text.to_owned(), MessageKind::Failure)
}

#[test]
fn each_listed_child_offers_a_remove_action_naming_it_and_the_epic() {
    let (mut model, _) = epics_listed();
    let generation = selected(&mut model);
    assert!(!offered(&model));
    assert_eq!(clears(&remove(&mut model, TO_DO)), Vec::<String>::new());
    answer_children(&mut model, EPIC, generation, Err(server_error()));
    assert_eq!(clears(&remove(&mut model, TO_DO)), Vec::<String>::new());

    for (section, capped) in [(section_rows(), false), (children_of(ISSUE_CAP), true)] {
        let model = pane_open(section, capped);
        for row in rows_of(&model) {
            assert_eq!(
                row.remove,
                Some(RemoveView {
                    label: format!("Remove {} from {EPIC}", row.key),
                    enabled: true,
                }),
                "{capped}"
            );
        }
    }
}

#[test]
fn cached_rows_behind_a_refresh_keep_the_action_and_so_does_a_failed_refresh() {
    let mut model = opened();
    let again = refresh_children(&mut model);
    assert!(action_of(&model, TO_DO).is_some());
    answer_children(&mut model, EPIC, again, Err(server_error()));

    assert_eq!(
        action_of(&model, TO_DO).map(|action| action.enabled),
        Some(true)
    );
    assert_eq!(clears(&remove(&mut model, TO_DO)), [TO_DO]);
}

#[test]
fn an_unlisted_key_and_a_row_with_a_parent_write_in_flight_send_nothing() {
    let mut model = opened();
    assert!(remove(&mut model, "A-99").is_empty());
    assert!(remove(&mut model, "A-30").is_empty());
    let serial = send(&mut model, Intent::OpenAttachPicker)
        .iter()
        .find_map(|cmd| match cmd {
            Cmd::LoadCandidates { serial, .. } => Some(*serial),
            _ => None,
        })
        .unwrap();
    model.update(Msg::CandidatesLoaded {
        epoch: model.epoch,
        project: "A".to_owned(),
        epic: EPIC.to_owned(),
        serial,
        result: Ok(crate::app_model::Candidates {
            rows: vec![under("A-31", "new", Some(OTHER))],
            more: false,
            type_ids: vec!["1".to_owned()],
        }),
    });
    send(
        &mut model,
        Intent::ChooseAttachRow {
            token: "A-31".to_owned(),
        },
    );

    assert_eq!(
        action_of(&model, "A-31").map(|action| action.enabled),
        Some(false)
    );
    assert!(remove(&mut model, "A-31").is_empty());
    assert_eq!(
        action_of(&model, TO_DO).map(|action| action.enabled),
        Some(true)
    );
}

#[test]
fn a_removal_takes_the_row_and_its_count_at_once_and_sends_one_clear() {
    let mut model = opened();

    let cmds = remove(&mut model, DOING);

    assert_eq!(clears(&cmds), [DOING]);
    assert_eq!(cmds.len(), 1);
    assert_eq!(section_keys(&model), [TO_DO, SHIPPED]);
    assert_eq!(section_progress(&model), Some(counted(1, 0, 2)));
    assert_eq!(progress_of(&model, EPIC), counted(1, 0, 2));
    assert_eq!(progress_of(&model, OTHER), counted(0, 0, 1));
    assert_eq!(marked_epics(&model), [EPIC]);
    assert!(rows_of(&model).iter().all(|row| !row.saving));
    assert_eq!(toast(&model), None);
    assert!(remove(&mut model, DOING).is_empty());
}

#[test]
fn a_removal_dims_the_row_of_the_epic_it_leaves_until_it_ends() {
    for refused in [false, true] {
        let mut model = opened();
        assert_eq!(dimmed_epics(&model), Vec::<String>::new());

        remove(&mut model, DOING);
        remove(&mut model, TO_DO);
        assert_eq!(dimmed_epics(&model), [EPIC]);
        confirm(&mut model, TO_DO);
        assert_eq!(dimmed_epics(&model), [EPIC]);

        if refused {
            refuse(&mut model, DOING);
        } else {
            confirm(&mut model, DOING);
        }

        assert_eq!(dimmed_epics(&model), Vec::<String>::new(), "{refused}");
    }
}

#[test]
fn each_status_category_leaves_its_own_part_of_the_count() {
    for (category, after) in [
        ("new", counted(1, 1, 4)),
        ("indeterminate", counted(1, 0, 4)),
        ("done", counted(0, 1, 4)),
        ("mystery", counted(1, 1, 4)),
        ("", counted(1, 1, 4)),
    ] {
        let rows = [
            ("A-3", "new"),
            ("A-4", "indeterminate"),
            ("A-5", "done"),
            ("A-6", "mystery"),
            ("A-7", ""),
        ]
        .map(|(key, category)| under(key, category, Some(EPIC)));
        let gone = rows
            .iter()
            .find(|row| row.fields.status.name == category)
            .unwrap()
            .key
            .clone();
        let mut model = opened_on(rows.to_vec());
        assert_eq!(section_progress(&model), Some(counted(1, 1, 5)));

        remove(&mut model, &gone);

        assert_eq!(section_progress(&model), Some(after.clone()), "{category}");
        assert_eq!(progress_of(&model, EPIC), after, "{category}");
        refuse(&mut model, &gone);
        assert_eq!(progress_of(&model, EPIC), counted(1, 1, 5), "{category}");
    }
}

#[test]
fn an_only_child_leaves_the_empty_text_and_a_refusal_gives_its_bar_back() {
    let mut model = opened_on(vec![under(DOING, "indeterminate", Some(EPIC))]);
    let before = membership(&model);

    remove(&mut model, DOING);

    assert_eq!(
        section(&model),
        ChildrenView::Empty(copy::NO_CHILDREN.to_owned())
    );
    assert_eq!(progress_of(&model, EPIC), ProgressView::NoIssues);
    assert!(offered(&model));
    refuse(&mut model, DOING);
    assert_eq!(membership(&model), before);
}

#[test]
fn the_removed_toast_waits_for_the_read_and_nothing_is_searched_again() {
    let mut model = opened();
    remove(&mut model, DOING);

    let asked = cleared(&mut model, DOING, Ok(()));

    assert!(matches!(asked.as_slice(), [Cmd::ReadRemoval { key, .. }] if key == DOING));
    assert_eq!(toast(&model), None);
    assert_eq!(marked_epics(&model), [EPIC]);

    let cmds = read(&mut model, DOING, Ok(no_parent()));

    assert!(only_timers(&cmds), "{}", cmds.len());
    assert_eq!(
        toast(&model),
        Some(("A-4 removed from A-1".to_owned(), MessageKind::Confirmation))
    );
    assert_eq!(marked_epics(&model), Vec::<String>::new());
    assert_eq!(section_keys(&model), [TO_DO, SHIPPED]);
    assert_eq!(progress_of(&model, EPIC), counted(1, 0, 2));
}

#[test]
fn a_read_that_still_names_the_epic_puts_everything_back_as_a_refusal_does() {
    let mut model = opened();
    let before = membership(&model);
    remove(&mut model, DOING);
    cleared(&mut model, DOING, Ok(()));

    let cmds = read(&mut model, DOING, Ok(parent_is(EPIC)));

    assert!(only_timers(&cmds));
    assert_eq!(membership(&model), before);
    assert_eq!(marked_epics(&model), Vec::<String>::new());
    assert_eq!(
        toast(&model),
        Some(failure(
            "Couldn't remove A-4 from A-1: Jira accepted the removal but still holds the issue in the epic. Your change was undone."
        ))
    );
}

#[test]
fn a_read_that_names_another_epic_moves_the_child_there_and_says_nothing() {
    let mut model = opened();
    remove(&mut model, DOING);
    cleared(&mut model, DOING, Ok(()));

    read(&mut model, DOING, Ok(parent_is(OTHER)));

    assert_eq!(toast(&model), None);
    assert_eq!(section_keys(&model), [TO_DO, SHIPPED]);
    assert_eq!(progress_of(&model, EPIC), counted(1, 0, 2));
    assert_eq!(progress_of(&model, OTHER), counted(0, 1, 2));
}

#[test]
fn a_failed_read_keeps_the_row_out_and_asks_for_a_refresh() {
    for (error, reason) in [
        (JiraError::status(500, Vec::new()), "Jira answered 500."),
        (JiraError::Unreachable, "no response from Jira."),
        (
            JiraError::status(403, vec!["Not yours secret".to_owned()]),
            "Not yours [token hidden].",
        ),
    ] {
        let mut model = opened();
        remove(&mut model, DOING);
        cleared(&mut model, DOING, Ok(()));

        let cmds = read(&mut model, DOING, Err(error));

        assert!(only_timers(&cmds));
        assert_eq!(
            toast(&model),
            Some(failure(&format!(
                "A-4 removed from A-1, but Jira did not confirm it: {reason} Refresh to check."
            )))
        );
        assert_eq!(section_keys(&model), [TO_DO, SHIPPED]);
        assert_eq!(progress_of(&model, EPIC), counted(1, 0, 2));
        assert_eq!(marked_epics(&model), Vec::<String>::new());
    }
    let mut model = opened();
    remove(&mut model, DOING);
    cleared(&mut model, DOING, Ok(()));
    read(&mut model, DOING, Ok(json!({"parent": "A-1"})));
    assert_eq!(
        toast(&model),
        Some(failure(
            "A-4 removed from A-1, but Jira did not confirm it: Jira answered 200. Refresh to check."
        ))
    );
}

#[test]
fn a_refusal_restores_the_former_membership_and_reads_nothing() {
    for (error, reason) in [
        (
            JiraError::status(400, vec!["Try later.".to_owned()]),
            "Try later.",
        ),
        (
            jira_api::fake::status_400(&[], &[("parent", "Issue does not exist")]),
            "parent: Issue does not exist.",
        ),
        (
            jira_api::fake::status_400(&["First."], &[("parent", "Second.")]),
            "First.",
        ),
        (JiraError::status(400, Vec::new()), "Jira answered 400."),
        (
            JiraError::status(403, vec!["Hidden secret".to_owned()]),
            "Hidden [token hidden].",
        ),
        (JiraError::status(200, Vec::new()), "Jira answered 200."),
        (JiraError::status(500, Vec::new()), "Jira answered 500."),
        (JiraError::rate_limited(None), "Jira answered 429."),
        (JiraError::Unreachable, "no response from Jira."),
    ] {
        let mut model = opened();
        let before = membership(&model);
        remove(&mut model, DOING);

        let cmds = cleared(&mut model, DOING, Err(error));

        assert!(only_timers(&cmds), "{reason}");
        assert_eq!(membership(&model), before, "{reason}");
        assert_eq!(marked_epics(&model), Vec::<String>::new());
        assert_eq!(
            toast(&model),
            Some(failure(&format!(
                "Couldn't remove A-4 from A-1: {reason} Your change was undone."
            )))
        );
        assert_eq!(clears(&remove(&mut model, DOING)), [DOING]);
    }
}

#[test]
fn a_401_on_the_clear_or_the_read_ends_the_session_without_a_toast() {
    for on_read in [false, true] {
        let mut model = opened();
        remove(&mut model, DOING);
        let unauthorized = JiraError::status(401, Vec::new());
        if on_read {
            cleared(&mut model, DOING, Ok(()));
            read(&mut model, DOING, Err(unauthorized));
        } else {
            cleared(&mut model, DOING, Err(unauthorized));
        }

        assert!(
            matches!(model.snapshot().screen, Screen::SignIn(_)),
            "{on_read}"
        );
        assert_eq!(toast(&model), None, "{on_read}");
    }
}

#[test]
fn an_over_cap_section_loses_and_regains_the_row_and_changes_nothing_else() {
    let mut model = pane_open(children_of(ISSUE_CAP), true);
    let before = membership(&model);
    let gone = section_keys(&model)[3].clone();

    remove(&mut model, &gone);

    assert_eq!(section_keys(&model).len(), ISSUE_CAP - 1);
    assert!(!section_keys(&model).contains(&gone));
    assert_eq!(section_progress(&model), None);
    assert_eq!(progress_of(&model, EPIC), ProgressView::CountUnavailable);
    assert!(matches!(
        section(&model),
        ChildrenView::Listed {
            notice: Some(_),
            ..
        }
    ));

    refuse(&mut model, &gone);
    assert_eq!(membership(&model), before);
}

#[test]
fn a_children_read_asked_before_the_click_never_returns_the_removed_child() {
    for end in ["pending", "confirmed", "unconfirmed", "refused", "kept"] {
        let mut model = opened();
        let again = refresh_children(&mut model);
        remove(&mut model, DOING);
        match end {
            "confirmed" => {
                confirm(&mut model, DOING);
            }
            "unconfirmed" => {
                cleared(&mut model, DOING, Ok(()));
                read(&mut model, DOING, Err(server_error()));
            }
            "refused" => {
                refuse(&mut model, DOING);
            }
            "kept" => {
                cleared(&mut model, DOING, Ok(()));
                read(&mut model, DOING, Ok(parent_is(EPIC)));
            }
            _ => {}
        }

        answer_children(&mut model, EPIC, again, Ok(gathered(section_rows(), false)));

        let back = matches!(end, "refused" | "kept");
        assert_eq!(
            section_keys(&model).contains(&DOING.to_owned()),
            back,
            "{end}"
        );
        let expected = if back {
            counted(1, 1, 3)
        } else {
            counted(1, 0, 2)
        };
        assert_eq!(section_progress(&model), Some(expected.clone()), "{end}");
        assert_eq!(progress_of(&model, EPIC), expected, "{end}");
    }
}

#[test]
fn a_progress_query_asked_before_the_click_never_counts_the_removed_child() {
    for end in ["pending", "confirmed", "refused"] {
        let (mut model, query) = epics_listed();
        let generation = selected(&mut model);
        answer_children(
            &mut model,
            EPIC,
            generation,
            Ok(gathered(section_rows(), false)),
        );
        remove(&mut model, DOING);
        match end {
            "confirmed" => {
                confirm(&mut model, DOING);
            }
            "refused" => {
                refuse(&mut model, DOING);
            }
            _ => {}
        }
        let mut all = section_rows();
        all.extend(other_rows());

        answer_progress(&mut model, &query, all);

        let expected = if end == "refused" {
            counted(1, 1, 3)
        } else {
            counted(1, 0, 2)
        };
        assert_eq!(progress_of(&model, EPIC), expected, "{end}");
        assert_eq!(progress_of(&model, OTHER), counted(0, 0, 1), "{end}");
    }
}

#[test]
fn a_read_asked_after_the_end_shows_what_jira_answers() {
    let mut model = opened();
    remove(&mut model, DOING);
    confirm(&mut model, DOING);
    let again = refresh_children(&mut model);

    answer_children(&mut model, EPIC, again, Ok(gathered(section_rows(), false)));

    assert!(section_keys(&model).contains(&DOING.to_owned()));
}

#[test]
fn a_retried_children_read_is_asked_anew() {
    let (mut model, _) = epics_listed();
    let first = selected(&mut model);
    answer_children(&mut model, EPIC, first, Ok(gathered(section_rows(), false)));
    remove(&mut model, DOING);
    let reread = refresh_children(&mut model);
    answer_children(&mut model, EPIC, reread, Err(server_error()));
    cleared(&mut model, DOING, Ok(()));
    read(&mut model, DOING, Err(server_error()));
    send(
        &mut model,
        Intent::SelectEpic {
            key: OTHER.to_owned(),
        },
    );
    let again = pane_generation(&send(
        &mut model,
        Intent::SelectEpic {
            key: EPIC.to_owned(),
        },
    ));
    answer_children(&mut model, EPIC, again, Err(server_error()));
    let retried = pane_generation(&send(&mut model, Intent::RetryEpicChildren));

    answer_children(
        &mut model,
        EPIC,
        retried,
        Ok(gathered(section_rows(), false)),
    );

    assert!(section_keys(&model).contains(&DOING.to_owned()));
}

#[test]
fn overlapping_removals_end_each_on_its_own_in_either_order() {
    for refused_first in [true, false] {
        let mut model = opened();
        remove(&mut model, TO_DO);
        remove(&mut model, DOING);
        assert_eq!(section_keys(&model), [SHIPPED]);
        assert_eq!(progress_of(&model, EPIC), counted(1, 0, 1));
        if refused_first {
            refuse(&mut model, TO_DO);
            assert_eq!(marked_epics(&model), [EPIC]);
            confirm(&mut model, DOING);
        } else {
            confirm(&mut model, DOING);
            assert_eq!(marked_epics(&model), [EPIC]);
            refuse(&mut model, TO_DO);
        }

        assert_eq!(section_keys(&model), [TO_DO, SHIPPED], "{refused_first}");
        assert_eq!(progress_of(&model, EPIC), counted(1, 0, 2));
        assert_eq!(marked_epics(&model), Vec::<String>::new());
        assert_eq!(
            toast(&model).unwrap().0,
            "Couldn't remove A-3 from A-1: Down for maintenance. Your change was undone."
        );
    }
}

#[test]
fn a_keyboard_removal_moves_focus_to_the_next_row_the_row_before_or_the_heading() {
    let mut model = opened();
    assert_eq!(focus(&model), None);
    remove_by_key(&mut model, TO_DO);
    let (first, to, only_from) = focus(&model).unwrap();
    assert_eq!((to, only_from), (on_remove(SHIPPED), None));

    remove_by_key(&mut model, SHIPPED);
    let (second, to, _) = focus(&model).unwrap();
    assert_ne!(first, second);
    assert_eq!(to, on_remove(DOING));

    remove_by_key(&mut model, DOING);
    assert_eq!(focus(&model).unwrap().1, ChildFocus::Heading);
}

#[test]
fn the_order_of_the_rows_decides_the_place_not_the_order_they_came_in() {
    let mut model = opened_on(vec![
        under("A-9", "done", Some(EPIC)),
        under("A-8", "new", Some(EPIC)),
    ]);
    assert_eq!(section_keys(&model), ["A-8", "A-9"]);

    remove_by_key(&mut model, "A-8");

    assert_eq!(focus(&model).unwrap().1, on_remove("A-9"));
}

#[test]
fn a_restored_row_asks_for_focus_only_from_where_the_removal_put_it() {
    for kept in [false, true] {
        let mut model = opened();
        remove_by_key(&mut model, TO_DO);
        let (put, to, _) = focus(&model).unwrap();
        if kept {
            cleared(&mut model, TO_DO, Ok(()));
            read(&mut model, TO_DO, Ok(parent_is(EPIC)));
        } else {
            refuse(&mut model, TO_DO);
        }

        let (back, restored, only_from) = focus(&model).unwrap();
        assert_ne!(put, back, "{kept}");
        assert_eq!(restored, on_remove(TO_DO), "{kept}");
        assert_eq!(only_from, Some(to), "{kept}");
    }
}

#[test]
fn a_pointer_removal_and_a_confirmed_end_move_no_focus() {
    let mut model = opened();
    remove(&mut model, TO_DO);
    assert_eq!(focus(&model), None);
    refuse(&mut model, TO_DO);
    assert_eq!(focus(&model), None);

    remove_by_key(&mut model, TO_DO);
    let put = focus(&model);
    confirm(&mut model, TO_DO);
    assert_eq!(focus(&model), put);
}

#[test]
fn a_focus_move_belongs_to_the_epic_it_was_made_in() {
    let mut model = opened();
    remove_by_key(&mut model, TO_DO);
    send(
        &mut model,
        Intent::SelectEpic {
            key: OTHER.to_owned(),
        },
    );

    refuse(&mut model, TO_DO);

    assert_eq!(focus(&model), None);
}

#[test]
fn a_late_end_lands_on_the_cached_counts_while_another_epic_is_shown() {
    let mut model = opened();
    remove(&mut model, DOING);
    let cmds = send(
        &mut model,
        Intent::SelectEpic {
            key: OTHER.to_owned(),
        },
    );
    let generation = pane_generation(&cmds);
    answer_children(
        &mut model,
        OTHER,
        generation,
        Ok(gathered(other_rows(), false)),
    );

    refuse(&mut model, DOING);

    assert_eq!(section_keys(&model), ["A-30"]);
    assert_eq!(progress_of(&model, EPIC), counted(1, 1, 3));
}

#[test]
fn the_removed_toast_is_dropped_under_a_refusal_and_a_second_refusal_waits() {
    let mut model = opened();
    remove(&mut model, TO_DO);
    confirm(&mut model, TO_DO);
    remove(&mut model, DOING);
    let replaced = refuse(&mut model, DOING);
    assert!(matches!(replaced.as_slice(), [Cmd::StartTimer { .. }]));
    assert!(toast(&model).unwrap().0.starts_with("Couldn't remove A-4"));
    remove(&mut model, SHIPPED);
    confirm(&mut model, SHIPPED);
    assert!(toast(&model).unwrap().0.starts_with("Couldn't remove A-4"));
    remove(&mut model, DOING);
    assert!(refuse(&mut model, DOING).is_empty());

    send(&mut model, Intent::DismissMessage);

    assert!(toast(&model).unwrap().0.starts_with("Couldn't remove A-4"));
    send(&mut model, Intent::DismissMessage);
    assert_eq!(toast(&model), None);
}
