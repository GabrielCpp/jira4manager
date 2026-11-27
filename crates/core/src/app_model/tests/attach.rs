use jira_api::{FieldError, IssueRow, IssueType, JiraError, ParentRef};

use super::create_child::{
    EPIC, answer_children, answer_progress, child, children_of, counted, epic_parts, epics_listed,
    gathered, offered, offering_sections, pane_generation, pane_open, pane_with, progress_of,
    queried, query_of, refresh_children, section, section_keys, section_progress, selected,
};
use super::create_epic::{listing as epics_answer, load_of as epics_load, rows};
use super::{send, server_error};
use crate::app_model::{AppModel, Candidates, Cmd, Msg};
use crate::copy;
use crate::snapshot::{ChildrenView, Intent, ListView, MessageKind, ProgressView, Screen};
use crate::state::issues::ISSUE_CAP;
use crate::test_rows::status;

const OTHER: &str = "A-2";
const LOOSE: &str = "A-12";
const MOVED: &str = "A-31";

fn under(key: &str, category: &str, parent: Option<&str>) -> IssueRow {
    let mut row = child(key, category);
    row.fields.parent = parent.map(|parent| ParentRef {
        key: parent.to_owned(),
        fields: None,
    });
    row
}

fn target_rows() -> Vec<IssueRow> {
    vec![
        under("A-3", "done", Some(EPIC)),
        under("A-4", "indeterminate", Some(EPIC)),
        under("A-5", "new", Some(EPIC)),
    ]
}

fn other_rows() -> Vec<IssueRow> {
    vec![
        under("A-30", "new", Some(OTHER)),
        under(MOVED, "indeterminate", Some(OTHER)),
    ]
}

fn candidates() -> Vec<IssueRow> {
    vec![
        under(LOOSE, "new", None),
        under(MOVED, "indeterminate", Some(OTHER)),
    ]
}

fn opened_on(target: Vec<IssueRow>, others: Vec<IssueRow>) -> AppModel {
    let mut all = target.clone();
    all.extend(others);
    pane_with(all, target, false)
}

fn opened() -> AppModel {
    opened_on(target_rows(), other_rows())
}

fn load_of(cmds: &[Cmd]) -> (u64, Option<Vec<String>>, Vec<String>) {
    match cmds {
        [
            Cmd::LoadCandidates {
                serial,
                type_ids,
                excluded,
                ..
            },
        ] => (*serial, type_ids.clone(), excluded.clone()),
        other => panic!("expected one candidate read, got {} commands", other.len()),
    }
}

fn open_picker(model: &mut AppModel) -> u64 {
    load_of(&send(model, Intent::OpenAttachPicker)).0
}

fn loaded(model: &mut AppModel, serial: u64, result: Result<(Vec<IssueRow>, bool), JiraError>) {
    model.update(Msg::CandidatesLoaded {
        epoch: model.epoch,
        project: "A".to_owned(),
        epic: EPIC.to_owned(),
        serial,
        result: result.map(|(rows, more)| Candidates {
            rows,
            more,
            type_ids: vec!["1".to_owned()],
        }),
    });
}

fn listing(model: &mut AppModel, rows: Vec<IssueRow>) {
    let serial = open_picker(model);
    loaded(model, serial, Ok((rows, false)));
}

fn picker(model: &AppModel) -> Option<ListView> {
    epic_parts(model)
        .and_then(|parts| parts.picker)
        .map(|view| *view)
}

fn offered_keys(model: &AppModel) -> Vec<String> {
    picker(model)
        .map(|view| view.rows.into_iter().map(|row| row.token).collect())
        .unwrap_or_default()
}

fn highlighted(model: &AppModel) -> Option<String> {
    picker(model)?
        .rows
        .into_iter()
        .find(|row| row.highlighted)
        .map(|row| row.token)
}

fn choose(model: &mut AppModel, key: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::ChooseAttachRow {
            token: key.to_owned(),
        },
    )
}

fn pick(model: &mut AppModel, key: &str) -> Vec<Cmd> {
    listing(model, candidates());
    choose(model, key)
}

fn attach_of(cmds: &[Cmd]) -> Option<(String, String)> {
    cmds.iter().find_map(|cmd| match cmd {
        Cmd::AttachChild { key, epic, .. } => Some((key.clone(), epic.clone())),
        _ => None,
    })
}

fn edit_answered(model: &mut AppModel, key: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
    model.update(Msg::AttachSent {
        epoch: model.epoch,
        key: key.to_owned(),
        result,
    })
}

fn read_answered(model: &mut AppModel, key: &str, result: Result<IssueRow, JiraError>) -> Vec<Cmd> {
    model.update(Msg::MembershipRead {
        epoch: model.epoch,
        key: key.to_owned(),
        result,
    })
}

fn confirm(model: &mut AppModel, key: &str, category: &str, parent: Option<&str>) -> Vec<Cmd> {
    edit_answered(model, key, Ok(()));
    read_answered(model, key, Ok(under(key, category, parent)))
}

fn toast(model: &AppModel) -> Option<(String, MessageKind)> {
    model.snapshot().message.map(|view| (view.text, view.kind))
}

fn marked(model: &AppModel) -> Vec<String> {
    match section(model) {
        ChildrenView::Listed { rows, .. } => rows
            .into_iter()
            .filter(|row| row.saving)
            .map(|row| row.key)
            .collect(),
        _ => Vec::new(),
    }
}

fn marked_epics(model: &AppModel) -> Vec<String> {
    rows(model)
        .into_iter()
        .filter(|row| row.saving)
        .map(|row| row.key)
        .collect()
}

fn membership(model: &AppModel) -> (Vec<String>, Option<ProgressView>, [ProgressView; 2]) {
    (
        section_keys(model),
        section_progress(model),
        [progress_of(model, EPIC), progress_of(model, OTHER)],
    )
}

fn before() -> (Vec<String>, Option<ProgressView>, [ProgressView; 2]) {
    membership(&opened())
}

#[test]
fn add_existing_opens_a_picker_exactly_where_the_section_offers_it() {
    let (mut model, _) = epics_listed();
    let first = selected(&mut model);
    assert!(!offered(&model));
    assert!(send(&mut model, Intent::OpenAttachPicker).is_empty());
    answer_children(&mut model, EPIC, first, Err(server_error()));
    assert!(!offered(&model));
    assert!(send(&mut model, Intent::OpenAttachPicker).is_empty());
    assert!(picker(&model).is_none());

    for (rows, capped) in offering_sections() {
        let mut model = pane_open(rows, capped);
        assert!(offered(&model), "{capped}");
        assert!(picker(&model).is_none());
        open_picker(&mut model);
        assert!(picker(&model).is_some());
    }

    let mut model = opened();
    let again = refresh_children(&mut model);
    open_picker(&mut model);
    answer_children(&mut model, EPIC, again, Err(server_error()));
    assert!(offered(&model));
    assert!(picker(&model).is_some());
}

#[test]
fn the_picker_shows_loading_then_the_failure_and_try_again_reads_with_what_was_typed() {
    let mut model = opened();
    let first = open_picker(&mut model);
    let view = picker(&model).unwrap();
    assert_eq!(view.title.as_deref(), Some("Add an open A issue to A-1"));
    assert_eq!(view.search_label, copy::FIND_AN_ISSUE);
    assert_eq!(
        (
            view.loading,
            view.loading_label,
            view.rows.len(),
            view.nothing
        ),
        (true, copy::LOADING_ISSUES, 0, None)
    );
    send(
        &mut model,
        Intent::SetAttachSearch {
            text: "a-31".to_owned(),
        },
    );
    assert!(send(&mut model, Intent::RetryAttachPicker).is_empty());

    loaded(
        &mut model,
        first,
        Err(JiraError::status(500, vec!["Boom secret".to_owned()])),
    );
    let view = picker(&model).unwrap();
    assert_eq!(view.error.as_deref(), Some("HTTP 500: Boom [token hidden]"));
    assert_eq!((view.loading, view.rows.len()), (false, 0));

    let second = load_of(&send(&mut model, Intent::RetryAttachPicker)).0;
    assert_ne!(first, second);
    assert!(picker(&model).unwrap().loading);
    loaded(&mut model, first, Ok((candidates(), false)));
    assert!(picker(&model).unwrap().loading, "the older read is dropped");
    loaded(&mut model, second, Ok((candidates(), false)));
    assert_eq!(offered_keys(&model), [MOVED]);
    assert_eq!(highlighted(&model).as_deref(), Some(MOVED));

    let third = open_picker(&mut model);
    loaded(&mut model, third, Err(JiraError::Unreachable));
    assert_eq!(
        picker(&model).unwrap().error.as_deref(),
        Some("no response from Jira.")
    );
}

#[test]
fn the_picker_says_why_it_lists_nothing_and_notes_a_cut_list() {
    let mut model = opened();
    let serial = open_picker(&mut model);
    loaded(
        &mut model,
        serial,
        Ok((vec![under("A-3", "new", Some(EPIC))], false)),
    );
    for text in ["", "zzz"] {
        send(
            &mut model,
            Intent::SetAttachSearch {
                text: text.to_owned(),
            },
        );
        let view = picker(&model).unwrap();
        assert_eq!(
            view.nothing.as_deref(),
            Some(copy::NO_OPEN_ISSUE_TO_ADD),
            "{text:?}"
        );
        assert_eq!(view.footer, None);
    }

    let serial = open_picker(&mut model);
    loaded(&mut model, serial, Ok((candidates(), true)));
    send(
        &mut model,
        Intent::SetAttachSearch {
            text: "zzz".to_owned(),
        },
    );

    let view = picker(&model).unwrap();
    assert_eq!(view.nothing.as_deref(), Some(copy::NO_MATCHING_ISSUES));
    let footer = view.footer.unwrap();
    assert_eq!(
        (footer.text.as_str(), footer.clear),
        (copy::CANDIDATE_CAP_NOTE, false)
    );
}

#[test]
fn rows_carry_their_group_and_the_arrows_cross_the_groups_in_screen_order() {
    let mut model = opened();
    listing(&mut model, candidates());

    let view = picker(&model).unwrap();

    let drawn: Vec<(&str, &str, &str, Option<&str>)> = view
        .rows
        .iter()
        .map(|row| {
            let issue = row.issue.as_ref().unwrap();
            (
                row.group.as_ref().unwrap().name,
                row.token.as_str(),
                row.label.as_str(),
                issue.from.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        drawn,
        [
            ("In no epic", LOOSE, "Task A-12 Summary of A-12", None),
            (
                "In another epic",
                MOVED,
                "Task A-31 Summary of A-31, from A-2",
                Some("from A-2")
            ),
        ]
    );
    assert_eq!(highlighted(&model).as_deref(), Some(LOOSE));
    for (down, expected) in [(true, MOVED), (true, MOVED), (false, LOOSE), (false, LOOSE)] {
        send(&mut model, Intent::MoveAttachHighlight { down });
        assert_eq!(highlighted(&model).as_deref(), Some(expected));
    }
    send(&mut model, Intent::MoveAttachHighlight { down: true });
    let cmds = send(&mut model, Intent::ChooseAttachHighlight);
    assert_eq!(attach_of(&cmds), Some((MOVED.to_owned(), EPIC.to_owned())));
}

#[test]
fn typing_keeps_the_highlight_on_its_row_while_that_row_stays_shown() {
    let mut model = opened();
    let mut rows = candidates();
    rows.push(under("A-13", "new", None));
    listing(&mut model, rows);
    send(&mut model, Intent::MoveAttachHighlight { down: true });
    assert_eq!(highlighted(&model).as_deref(), Some("A-13"));

    for (text, expected) in [
        ("a-1", Some("A-13")),
        ("a-13", Some("A-13")),
        ("", Some("A-13")),
        ("a-3", Some(MOVED)),
        ("", Some(MOVED)),
        ("zzz", None),
        ("", Some(LOOSE)),
    ] {
        send(
            &mut model,
            Intent::SetAttachSearch {
                text: text.to_owned(),
            },
        );
        assert_eq!(highlighted(&model).as_deref(), expected, "{text:?}");
    }

    send(&mut model, Intent::MoveAttachHighlight { down: true });
    send(
        &mut model,
        Intent::SetAttachSearch {
            text: "a-1".to_owned(),
        },
    );
    let cmds = send(&mut model, Intent::ChooseAttachHighlight);
    assert_eq!(attach_of(&cmds), Some(("A-13".to_owned(), EPIC.to_owned())));
}

#[test]
fn closing_the_picker_or_opening_a_pane_control_changes_nothing() {
    let mut model = opened();
    listing(&mut model, candidates());

    assert!(send(&mut model, Intent::CloseAttachPicker).is_empty());

    assert!(picker(&model).is_none());
    assert_eq!(membership(&model), before());
    assert!(choose(&mut model, LOOSE).is_empty());
}

#[test]
fn a_sub_task_or_a_type_outside_the_search_is_never_sent() {
    let mut subtask = under("A-40", "new", None);
    subtask.fields.issuetype = Some(IssueType {
        id: "1".to_owned(),
        name: "Sub-task".to_owned(),
        hierarchy_level: Some(-1),
        subtask: true,
    });
    let mut story = under("A-41", "new", None);
    story.fields.issuetype = Some(super::kind("77", "Story"));
    let mut model = opened();
    listing(&mut model, vec![subtask, story, under("B-1", "new", None)]);

    for key in ["A-40", "A-41", "B-1"] {
        assert!(choose(&mut model, key).is_empty(), "{key}");
    }
    assert_eq!(membership(&model), before());
}

#[test]
fn a_pick_moves_the_issue_at_once_and_marks_it_and_both_epics() {
    let mut model = opened();

    let cmds = pick(&mut model, MOVED);

    assert_eq!(attach_of(&cmds), Some((MOVED.to_owned(), EPIC.to_owned())));
    assert_eq!(cmds.len(), 1);
    assert!(picker(&model).is_none());
    assert_eq!(
        membership(&model),
        (
            ["A-4", MOVED, "A-5", "A-3"].map(str::to_owned).to_vec(),
            Some(counted(1, 2, 4)),
            [counted(1, 2, 4), counted(0, 0, 1)],
        )
    );
    assert_eq!(marked(&model), [MOVED]);
    assert_eq!(marked_epics(&model), [EPIC, OTHER]);
    assert!(toast(&model).is_none());
}

#[test]
fn the_toast_waits_for_the_read_back_and_the_counts_are_read_again() {
    let mut model = opened();
    pick(&mut model, LOOSE);

    let cmds = edit_answered(&mut model, LOOSE, Ok(()));

    assert!(matches!(cmds.as_slice(), [Cmd::ReadMembership { key, .. }] if key == LOOSE));
    assert!(toast(&model).is_none());
    assert_eq!(marked(&model), [LOOSE]);

    let cmds = read_answered(&mut model, LOOSE, Ok(under(LOOSE, "new", Some(EPIC))));

    assert_eq!(
        toast(&model),
        Some(("A-12 added to A-1".to_owned(), MessageKind::Confirmation))
    );
    assert_eq!(queried(&cmds), [[EPIC, OTHER]]);
    pane_generation(&cmds);
    assert_eq!(marked(&model), Vec::<String>::new());
    assert_eq!(marked_epics(&model), Vec::<String>::new());
    assert_eq!(section_progress(&model), Some(counted(1, 1, 4)));
}

#[test]
fn each_category_counts_as_the_epic_counts_it_and_the_read_status_wins() {
    for (category, expected) in [
        ("new", counted(0, 0, 1)),
        ("indeterminate", counted(0, 1, 1)),
        ("done", counted(1, 0, 1)),
        ("mystery", counted(0, 0, 1)),
        ("", counted(0, 0, 1)),
    ] {
        let mut candidate = under(LOOSE, "new", None);
        candidate.fields.status = if category.is_empty() {
            status("Parked")
        } else {
            super::listed(category, category)
        };
        let mut model = opened_on(Vec::new(), Vec::new());
        listing(&mut model, vec![candidate]);

        choose(&mut model, LOOSE);

        assert_eq!(section_keys(&model), [LOOSE], "{category:?}");
        assert_eq!(
            section_progress(&model),
            Some(expected.clone()),
            "{category:?}"
        );
        assert_eq!(progress_of(&model, EPIC), expected, "{category:?}");
    }

    let mut model = opened_on(Vec::new(), Vec::new());
    listing(&mut model, vec![under(LOOSE, "new", None)]);
    choose(&mut model, LOOSE);
    confirm(&mut model, LOOSE, "done", Some(EPIC));
    assert_eq!(section_progress(&model), Some(counted(1, 0, 1)));
    assert_eq!(progress_of(&model, EPIC), counted(1, 0, 1));
}

#[test]
fn a_read_back_naming_another_epic_moves_the_issue_there_without_a_toast() {
    for parent in [Some(OTHER), None] {
        let mut model = opened();
        pick(&mut model, MOVED);

        confirm(&mut model, MOVED, "indeterminate", parent);

        assert!(toast(&model).is_none(), "{parent:?}");
        assert_eq!(
            section_progress(&model),
            Some(counted(1, 1, 3)),
            "{parent:?}"
        );
        let other = if parent.is_some() {
            counted(0, 1, 2)
        } else {
            counted(0, 0, 1)
        };
        assert_eq!(progress_of(&model, OTHER), other, "{parent:?}");
        assert_eq!(marked_epics(&model), Vec::<String>::new());
    }
}

#[test]
fn a_failed_read_back_keeps_the_issue_and_says_jira_did_not_confirm_it() {
    for (error, status) in [
        (server_error(), "503"),
        (JiraError::rate_limited(None), "429"),
        (JiraError::Unreachable, "no response from Jira"),
    ] {
        let mut model = opened();
        pick(&mut model, MOVED);
        edit_answered(&mut model, MOVED, Ok(()));

        let cmds = read_answered(&mut model, MOVED, Err(error));

        assert_eq!(
            toast(&model),
            Some((
                format!(
                    "A-31 added to A-1, but Jira did not confirm it: {status}. Refresh to check."
                ),
                MessageKind::Failure
            ))
        );
        assert_eq!(section_progress(&model), Some(counted(1, 2, 4)));
        assert_eq!(progress_of(&model, OTHER), counted(0, 0, 1));
        assert_eq!(marked(&model), Vec::<String>::new());
        assert_eq!(queried(&cmds), [[EPIC, OTHER]]);
    }
}

#[test]
fn a_refusal_puts_both_epics_back_and_reads_nothing() {
    for key in [LOOSE, MOVED] {
        let mut model = opened();
        pick(&mut model, key);

        let cmds = edit_answered(&mut model, key, Err(JiraError::status(403, Vec::new())));

        assert!(matches!(cmds.as_slice(), [Cmd::StartTimer { .. }]), "{key}");
        assert_eq!(membership(&model), before(), "{key}");
        assert_eq!(marked_epics(&model), Vec::<String>::new());
        assert_eq!(
            toast(&model),
            Some((
                format!("Couldn't add {key} to A-1: Jira answered 403. Your change was undone."),
                MessageKind::Failure
            ))
        );
        listing(&mut model, candidates());
        assert_eq!(offered_keys(&model), [LOOSE, MOVED]);
    }
}

#[test]
fn an_only_child_leaves_its_epic_empty_and_a_refusal_gives_it_back() {
    let only = vec![under(MOVED, "indeterminate", Some(OTHER))];
    let mut model = opened_on(Vec::new(), only);
    pick(&mut model, MOVED);
    assert_eq!(progress_of(&model, OTHER), ProgressView::NoIssues);

    edit_answered(&mut model, MOVED, Err(server_error()));

    assert_eq!(
        section(&model),
        ChildrenView::Empty(copy::NO_CHILDREN.to_owned())
    );
    assert_eq!(progress_of(&model, EPIC), ProgressView::NoIssues);
    assert_eq!(progress_of(&model, OTHER), counted(0, 1, 1));
}

#[test]
fn the_refusal_names_jiras_words_or_its_status() {
    let fields = vec![
        FieldError {
            id: "summary".to_owned(),
            text: "Summary is odd.".to_owned(),
        },
        FieldError {
            id: "parent".to_owned(),
            text: "Issue does not exist.".to_owned(),
        },
    ];
    for (error, reason) in [
        (
            JiraError::Status {
                code: 400,
                messages: vec!["Try later.".to_owned()],
                fields,
            },
            "Issue does not exist.; Try later.; summary: Summary is odd",
        ),
        (JiraError::status(400, Vec::new()), "Jira answered 400"),
        (
            JiraError::status(500, vec!["Boom".to_owned()]),
            "Jira answered 500",
        ),
        (JiraError::rate_limited(None), "Jira answered 429"),
        (JiraError::Unreachable, "no response from Jira"),
    ] {
        let mut model = opened();
        pick(&mut model, LOOSE);

        edit_answered(&mut model, LOOSE, Err(error));

        assert_eq!(
            toast(&model).unwrap().0,
            format!("Couldn't add A-12 to A-1: {reason}. Your change was undone.")
        );
    }
}

#[test]
fn an_issue_in_flight_is_left_out_of_the_next_picker() {
    let mut model = opened();
    pick(&mut model, LOOSE);

    let (serial, cached, excluded) = load_of(&send(&mut model, Intent::OpenAttachPicker));
    loaded(&mut model, serial, Ok((candidates(), false)));

    assert_eq!(cached, Some(vec!["1".to_owned()]));
    assert_eq!(excluded, [LOOSE]);
    assert_eq!(offered_keys(&model), [MOVED]);
    assert!(attach_of(&choose(&mut model, MOVED)).is_some());
    edit_answered(&mut model, MOVED, Err(server_error()));
    assert_eq!(marked(&model), [LOOSE]);
    assert_eq!(section_progress(&model), Some(counted(1, 1, 4)));
}

#[test]
fn answers_asked_before_jira_took_the_edit_show_the_issue_once_in_its_new_epic() {
    for former_counted in [true, false] {
        let mut model = opened();
        pick(&mut model, LOOSE);
        let asked = confirm(&mut model, LOOSE, "new", Some(EPIC));
        let held = membership(&model);
        pick(&mut model, MOVED);
        let moved = membership(&model);
        let mut section_rows = target_rows();
        section_rows.push(under(LOOSE, "new", Some(EPIC)));

        let again = pane_generation(&asked);
        answer_children(
            &mut model,
            EPIC,
            again,
            Ok(gathered(section_rows.clone(), false)),
        );
        assert_eq!(membership(&model), moved, "{former_counted}");

        let mut counted_rows = section_rows;
        counted_rows.push(other_rows()[0].clone());
        if former_counted {
            counted_rows.push(other_rows()[1].clone());
        }
        answer_progress(&mut model, &query_of(&asked), counted_rows);
        assert_eq!(membership(&model), moved, "{former_counted}");

        edit_answered(&mut model, MOVED, Err(server_error()));
        assert_eq!(membership(&model), held, "{former_counted}");
    }
}

#[test]
fn a_late_attach_lands_on_the_cached_counts_while_another_epic_is_shown() {
    let mut model = opened();
    let serial = open_picker(&mut model);
    send(&mut model, Intent::CloseAttachPicker);
    loaded(&mut model, serial, Ok((candidates(), false)));
    assert!(picker(&model).is_none());
    pick(&mut model, MOVED);
    let cmds = send(
        &mut model,
        Intent::SelectEpic {
            key: OTHER.to_owned(),
        },
    );
    let generation = pane_generation(&cmds);
    assert!(picker(&model).is_none());
    answer_children(
        &mut model,
        OTHER,
        generation,
        Ok(gathered(other_rows(), false)),
    );
    assert_eq!(section_keys(&model), ["A-30"]);

    edit_answered(&mut model, MOVED, Err(server_error()));

    assert_eq!(section_keys(&model), [MOVED, "A-30"]);
    assert_eq!(progress_of(&model, EPIC), counted(1, 1, 3));
    assert_eq!(progress_of(&model, OTHER), counted(0, 1, 2));
    assert!(toast(&model).is_some());
}

#[test]
fn a_target_counted_at_the_cap_turns_unavailable_until_it_is_read_again() {
    let mut model = pane_open(children_of(ISSUE_CAP), false);
    pick(&mut model, LOOSE);

    assert_eq!(progress_of(&model, EPIC), ProgressView::CountUnavailable);
    assert_eq!(section_keys(&model).len(), ISSUE_CAP);
}

struct Asked {
    section: u64,
    progress: (u64, u64, Vec<String>),
}

fn refreshed(model: &mut AppModel) -> Asked {
    let cmds = send(model, Intent::Refresh);
    let listed = model.update(Msg::EpicsOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: epics_load(&cmds).unwrap(),
        result: Ok(epics_answer(
            [EPIC, OTHER]
                .map(|key| crate::test_rows::row_with(key, key, "To Do"))
                .to_vec(),
            false,
        )),
    });
    Asked {
        section: pane_generation(&cmds),
        progress: query_of(&listed),
    }
}

fn leave_for_the_other_epic(model: &mut AppModel) {
    send(
        model,
        Intent::SelectEpic {
            key: OTHER.to_owned(),
        },
    );
}

#[test]
fn a_refused_pick_into_a_full_epic_gives_its_count_back() {
    for held in [ISSUE_CAP - 1, ISSUE_CAP] {
        for reads in ["none", "section", "progress", "both"] {
            for left in [false, true] {
                let case = format!("{held} {reads} {left}");
                let mut model = pane_open(children_of(held), false);
                let asked = refreshed(&mut model);
                pick(&mut model, LOOSE);
                let pending = if held < ISSUE_CAP {
                    counted(0, 0, held + 1)
                } else {
                    ProgressView::CountUnavailable
                };
                assert_eq!(progress_of(&model, EPIC), pending, "{case}");

                if ["section", "both"].contains(&reads) {
                    let answer = Ok(gathered(children_of(held), false));
                    answer_children(&mut model, EPIC, asked.section, answer);
                }
                if left {
                    leave_for_the_other_epic(&mut model);
                }
                if ["progress", "both"].contains(&reads) {
                    answer_progress(&mut model, &asked.progress, children_of(held));
                }
                assert_eq!(progress_of(&model, EPIC), pending, "{case}");

                edit_answered(&mut model, LOOSE, Err(server_error()));

                assert_eq!(progress_of(&model, EPIC), counted(0, 0, held), "{case}");
                if !left {
                    assert_eq!(section_keys(&model).len(), held, "{case}");
                    assert!(!section_keys(&model).contains(&LOOSE.to_owned()));
                    assert_eq!(section_progress(&model), Some(counted(0, 0, held)));
                }
            }
        }
    }
}

#[test]
fn two_picks_into_a_full_epic_refused_in_either_order_give_its_count_back() {
    for held in [ISSUE_CAP - 1, ISSUE_CAP] {
        for order in [[LOOSE, MOVED], [MOVED, LOOSE]] {
            let case = format!("{held} {order:?}");
            let mut model = pane_open(children_of(held), false);
            pick(&mut model, LOOSE);
            pick(&mut model, MOVED);

            edit_answered(&mut model, order[0], Err(server_error()));
            leave_for_the_other_epic(&mut model);
            edit_answered(&mut model, order[1], Err(server_error()));

            assert_eq!(progress_of(&model, EPIC), counted(0, 0, held), "{case}");
        }
    }
}

#[test]
fn a_confirmed_pick_into_a_full_epic_stays_uncounted_until_a_read_says_otherwise() {
    let mut model = pane_open(children_of(ISSUE_CAP), false);
    pick(&mut model, LOOSE);
    let asked = confirm(&mut model, LOOSE, "new", Some(EPIC));
    assert_eq!(progress_of(&model, EPIC), ProgressView::CountUnavailable);

    pick(&mut model, MOVED);
    edit_answered(&mut model, MOVED, Err(server_error()));
    assert_eq!(progress_of(&model, EPIC), ProgressView::CountUnavailable);
    answer_children(
        &mut model,
        EPIC,
        pane_generation(&asked),
        Err(server_error()),
    );
    assert_eq!(progress_of(&model, EPIC), ProgressView::CountUnavailable);
}

#[test]
fn a_revoked_token_on_any_attach_call_ends_the_session_without_a_toast() {
    let revoked = || JiraError::status(401, Vec::new());
    for step in 0..3 {
        let mut model = opened();
        let serial = open_picker(&mut model);
        if step == 0 {
            loaded(&mut model, serial, Err(revoked()));
        } else {
            loaded(&mut model, serial, Ok((candidates(), false)));
            choose(&mut model, LOOSE);
            if step == 1 {
                edit_answered(&mut model, LOOSE, Err(revoked()));
            } else {
                edit_answered(&mut model, LOOSE, Ok(()));
                read_answered(&mut model, LOOSE, Err(revoked()));
            }
        }

        let snapshot = model.snapshot();
        assert!(matches!(snapshot.screen, Screen::SignIn(_)), "{step}");
        assert!(snapshot.message.is_none(), "{step}");
    }
}
