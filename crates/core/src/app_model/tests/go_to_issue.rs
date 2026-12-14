use jira_api::{IssueRow, IssueType, JiraError, Project};

use super::IssuesPage;
use super::{answer, main, model, send, settled};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{
    Intent, ListId, PaletteContext, PaletteIntent, PaletteMode, PaletteView, RowMark, ViewKind,
};
use crate::test_rows::row_with;

fn palette_intent(model: &mut AppModel, intent: PaletteIntent) -> Vec<Cmd> {
    send(model, Intent::Palette(intent))
}

fn open_in(model: &mut AppModel, mode: PaletteMode) {
    palette_intent(
        model,
        PaletteIntent::Open {
            context: PaletteContext::default(),
            mode,
        },
    );
}

fn open(model: &mut AppModel) {
    open_in(model, PaletteMode::Issues);
}

fn palette(model: &AppModel) -> PaletteView {
    main(model).palette.unwrap()
}

fn type_text(model: &mut AppModel, text: &str) -> Vec<Cmd> {
    let revision = palette(model).revision;
    palette_intent(
        model,
        PaletteIntent::Search {
            text: text.to_owned(),
            revision,
        },
    )
}

fn enter(model: &mut AppModel) -> Vec<Cmd> {
    palette_intent(model, PaletteIntent::ChooseHighlighted)
}

fn tokens(model: &AppModel) -> Vec<String> {
    palette(model)
        .list
        .rows
        .into_iter()
        .map(|row| row.token)
        .collect()
}

fn no_cmds(cmds: &[Cmd]) {
    assert_eq!(cmds.len(), 0);
}

fn lookups(cmds: &[Cmd]) -> Vec<(String, u64)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::LookUpIssue { key, serial, .. } => Some((key.clone(), *serial)),
            _ => None,
        })
        .collect()
}

fn answered(
    model: &mut AppModel,
    key: &str,
    serial: u64,
    result: Result<IssueRow, JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::IssueLookedUp {
        epoch: model.epoch,
        key: key.to_owned(),
        serial,
        result,
    })
}

fn in_project(key: &str, project: &str) -> IssueRow {
    let mut row = row_with(key, &format!("Looked up {key}"), "To Do");
    row.fields.project = Some(Project {
        id: format!("id-{project}"),
        key: project.to_owned(),
        name: format!("{project} name"),
        style: None,
        simplified: None,
    });
    row
}

fn lookup_row(model: &AppModel) -> (String, Option<RowMark>) {
    let row = palette(model)
        .list
        .rows
        .into_iter()
        .find(|row| row.token == "lookup")
        .unwrap();
    (row.label, row.mark)
}

fn not_found() -> JiraError {
    JiraError::status(404, vec!["Issue does not exist".to_owned()])
}

fn started(model: &mut AppModel, text: &str) -> (String, u64) {
    let cmds = type_text(model, text);
    let sent = lookups(&cmds);
    assert_eq!(sent.len(), 1);
    sent.into_iter().next().unwrap()
}

#[test]
fn a_complete_key_no_loaded_issue_holds_is_looked_up_once_in_upper_case() {
    let mut model = settled(&["A-1", "A-2"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "a-812");
    assert_eq!(key, "A-812");
    assert!(serial > 0);
    assert_eq!(
        lookup_row(&model),
        (copy::looking_up("A-812"), Some(RowMark::Busy))
    );
    assert_eq!(lookups(&type_text(&mut model, "A-")), vec![]);
    let again = type_text(&mut model, "A-812");
    assert_eq!(lookups(&again), vec![]);
}

#[test]
fn each_distinct_key_typed_one_character_at_a_time_costs_one_read() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let sent: Vec<String> = ["A-8", "A-81", "A-812"]
        .into_iter()
        .map(|text| started(&mut model, text).0)
        .collect();
    assert_eq!(sent, ["A-8", "A-81", "A-812"]);
}

#[test]
fn an_exact_loaded_key_and_every_other_text_send_no_read() {
    let mut model = settled(&["A-1", "A-2"]);
    open(&mut model);
    for text in [
        "a-2", "A-", "-812", "A-2a", "A--8", "A 2", "A-8-1", "CAŚE-1", "zzz", "812", "",
    ] {
        assert_eq!(lookups(&type_text(&mut model, text)), vec![], "{text:?}");
    }
    assert_eq!(tokens(&settled_after(&["A-1", "A-2"], "a-2")), ["A-2"]);
}

fn settled_after(keys: &[&str], text: &str) -> AppModel {
    let mut model = settled(keys);
    open(&mut model);
    type_text(&mut model, text);
    model
}

#[test]
fn a_text_that_matches_nothing_says_so_and_keeps_its_text() {
    let model = settled_after(&["A-1"], "zzz");
    let shown = palette(&model);
    assert_eq!(shown.list.nothing, Some(copy::nothing_matches("zzz")));
    assert_eq!(shown.text, "zzz");
    assert_eq!(tokens(&model), Vec::<String>::new());
}

#[test]
fn a_found_issue_of_the_current_project_shows_its_row_and_enter_opens_the_pane() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "A-9");
    answered(&mut model, &key, serial, Ok(in_project("A-9", "A")));
    assert_eq!(tokens(&model), ["A-9"]);
    let row = palette(&model).list.rows.remove(0);
    assert_eq!(row.label, "Task A-9, To Do, Looked up A-9");
    assert_eq!(row.issue.unwrap().from, None);
    let cmds = enter(&mut model);
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == "A-9"))
    );
    assert!(main(&model).palette.is_none());
    assert_eq!(main(&model).pane.unwrap().key, "A-9");
}

#[test]
fn a_found_issue_of_another_sidebar_project_shows_its_project_and_enter_switches_to_it() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "B-4");
    answered(&mut model, &key, serial, Ok(in_project("B-4", "B")));
    let row = palette(&model).list.rows.remove(0);
    assert_eq!(row.issue.unwrap().from.as_deref(), Some("B"));
    let cmds = enter(&mut model);
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::LoadIssues { project, .. } if project == "B"))
    );
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == "B-4"))
    );
    let shown = main(&model);
    assert_eq!(shown.view, ViewKind::Issues);
    assert_eq!(shown.issues.unwrap().project_key, "B");
    assert_eq!(shown.pane.unwrap().key, "B-4");
    assert!(shown.palette.is_none());
}

#[test]
fn a_404_and_a_200_outside_the_sidebar_read_as_the_same_not_found_line() {
    for result in [
        Err(not_found()),
        Ok(in_project("Z-1", "Z")),
        Ok(row_with("Z-1", "No project", "To Do")),
    ] {
        let mut model = settled(&["A-1"]);
        open(&mut model);
        let (key, serial) = started(&mut model, "z-1");
        answered(&mut model, &key, serial, result);
        assert_eq!(lookup_row(&model), (copy::no_issue_under("Z-1"), None));
        no_cmds(&enter(&mut model));
        assert!(main(&model).palette.is_some());
    }
}

#[test]
fn another_failure_shows_its_status_and_try_again_asks_once_more_and_clears_the_error() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "A-9");
    answered(
        &mut model,
        &key,
        serial,
        Err(JiraError::status(503, Vec::new())),
    );
    assert_eq!(
        lookup_row(&model),
        (copy::lookup_failed("A-9", Some(503)), Some(RowMark::Failed))
    );
    let cmds = palette_intent(&mut model, PaletteIntent::Retry);
    let again = lookups(&cmds);
    assert_eq!(again.len(), 1);
    assert_ne!(again[0].1, serial);
    assert_eq!(
        lookup_row(&model),
        (copy::looking_up("A-9"), Some(RowMark::Busy))
    );
    answered(&mut model, "A-9", again[0].1, Ok(in_project("A-9", "A")));
    assert_eq!(tokens(&model), ["A-9"]);
    assert!(main(&model).pane.is_none());
}

#[test]
fn enter_on_the_failed_row_is_try_again_and_a_failure_with_no_status_names_none() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "A-9");
    answered(&mut model, &key, serial, Err(JiraError::Unreachable));
    assert_eq!(lookup_row(&model).0, copy::lookup_failed("A-9", None));
    assert_eq!(lookups(&enter(&mut model)).len(), 1);
}

#[test]
fn an_answer_for_text_the_box_no_longer_holds_changes_nothing_and_is_kept() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (first, serial) = started(&mut model, "A-8");
    started(&mut model, "A-9");
    answered(&mut model, &first, serial, Ok(in_project("A-8", "A")));
    assert_eq!(lookup_row(&model).1, Some(RowMark::Busy));
    assert_eq!(tokens(&model), ["lookup"]);
    assert_eq!(lookups(&type_text(&mut model, "A-8")), vec![]);
    assert_eq!(tokens(&model), ["A-8"]);
}

#[test]
fn an_answer_to_a_superseded_request_is_dropped() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "A-9");
    answered(
        &mut model,
        &key,
        serial,
        Err(JiraError::status(500, Vec::new())),
    );
    let retried = lookups(&palette_intent(&mut model, PaletteIntent::Retry));
    answered(&mut model, &key, serial, Ok(in_project("A-9", "A")));
    assert_eq!(lookup_row(&model).1, Some(RowMark::Busy));
    answered(&mut model, &key, retried[0].1, Err(not_found()));
    assert_eq!(lookup_row(&model).0, copy::no_issue_under("A-9"));
}

#[test]
fn closing_and_reopening_drops_the_answers_so_the_key_is_asked_again() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "A-9");
    palette_intent(&mut model, PaletteIntent::Close);
    no_cmds(&answered(
        &mut model,
        &key,
        serial,
        Ok(in_project("A-9", "A")),
    ));
    open(&mut model);
    started(&mut model, "A-9");
}

#[test]
fn enter_on_the_row_that_is_still_looking_queues_the_open_until_a_found_answer() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "A-9");
    no_cmds(&enter(&mut model));
    assert!(main(&model).palette.is_some());
    let cmds = answered(&mut model, &key, serial, Ok(in_project("A-9", "A")));
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == "A-9"))
    );
    assert!(main(&model).palette.is_none());
}

#[test]
fn a_queued_open_dies_with_a_text_change_and_with_an_answer_that_is_not_found() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "A-9");
    enter(&mut model);
    type_text(&mut model, "A-9 ");
    no_cmds(&answered(
        &mut model,
        &key,
        serial,
        Ok(in_project("A-9", "A")),
    ));
    assert!(main(&model).palette.is_some());

    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, serial) = started(&mut model, "A-9");
    enter(&mut model);
    answered(&mut model, &key, serial, Err(not_found()));
    assert!(main(&model).palette.is_some());
    assert!(main(&model).pane.is_none());
}

#[test]
fn the_empty_box_lists_the_most_recently_changed_open_issues_under_its_group() {
    let model = settled_after(&["A-1", "A-2"], "");
    let shown = palette(&model);
    assert_eq!(shown.list.rows.len(), 2);
    let group = shown.list.rows[0].group.clone().unwrap();
    assert_eq!(group.id, "recent-issues");
    assert_eq!(group.name, copy::palette_recent_issues("Alpha"));
    assert_eq!(
        shown.list.footer.unwrap().text,
        copy::palette_searching("Alpha")
    );
    assert_eq!(shown.placeholder, copy::PALETTE_ISSUE_PLACEHOLDER);
}

#[test]
fn the_list_holds_fifty_rows_and_the_lookup_row_is_one_of_them() {
    let keys: Vec<String> = (1..=60).map(|n| format!("A-{n}")).collect();
    let rows: Vec<IssueRow> = keys
        .iter()
        .map(|key| row_with(key, "see A-1000 here", "To Do"))
        .collect();
    let mut model = model();
    answer(&mut model, "A", 1, IssuesPage { rows });
    open(&mut model);
    type_text(&mut model, "a-1000");
    let shown = tokens(&model);
    assert_eq!(shown.len(), 50);
    assert_eq!(shown[0], "lookup");
    type_text(&mut model, "see");
    assert_eq!(tokens(&model).len(), 50);
}

#[test]
fn the_chords_switch_the_mode_empty_the_box_and_close_in_the_same_mode() {
    let mut model = settled(&["A-1"]);
    open_in(&mut model, PaletteMode::Commands);
    palette_intent(
        &mut model,
        PaletteIntent::Chord {
            mode: PaletteMode::Issues,
        },
    );
    let shown = palette(&model);
    assert_eq!(shown.mode, PaletteMode::Issues);
    assert_eq!(shown.text, "");
    type_text(&mut model, "a");
    palette_intent(
        &mut model,
        PaletteIntent::Chord {
            mode: PaletteMode::Commands,
        },
    );
    let shown = palette(&model);
    assert_eq!(shown.mode, PaletteMode::Commands);
    assert_eq!(shown.text, "");
    palette_intent(
        &mut model,
        PaletteIntent::Chord {
            mode: PaletteMode::Issues,
        },
    );
    palette_intent(
        &mut model,
        PaletteIntent::Chord {
            mode: PaletteMode::Issues,
        },
    );
    assert!(main(&model).palette.is_none());
    open_in(&mut model, PaletteMode::Commands);
    palette_intent(
        &mut model,
        PaletteIntent::Chord {
            mode: PaletteMode::Commands,
        },
    );
    assert!(main(&model).palette.is_none());
}

#[test]
fn with_no_project_in_the_sidebar_a_complete_key_reads_not_found_and_sends_nothing() {
    let mut model = model();
    model.update(Msg::ProjectsLoaded {
        epoch: model.epoch,
        result: Ok(Vec::new()),
    });
    open(&mut model);
    assert_eq!(lookups(&type_text(&mut model, "A-9")), vec![]);
    assert_eq!(lookup_row(&model).0, copy::no_issue_under("A-9"));
}

#[test]
fn enter_on_the_issue_the_pane_already_shows_sends_no_read_and_keeps_the_pane() {
    let mut model = settled(&["A-1", "A-2"]);
    open(&mut model);
    type_text(&mut model, "A-2");
    let opened = enter(&mut model);
    assert!(
        opened
            .iter()
            .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == "A-2"))
    );
    open(&mut model);
    type_text(&mut model, "A-2");
    let again = enter(&mut model);
    assert!(!again.iter().any(|cmd| matches!(cmd, Cmd::ReadIssue { .. })));
    assert!(main(&model).palette.is_none());
    assert_eq!(main(&model).pane.unwrap().key, "A-2");
}

fn opened_from(model: &mut AppModel, focused: &str) {
    palette_intent(
        model,
        PaletteIntent::Open {
            context: PaletteContext {
                focused: Some(focused.to_owned()),
                ..PaletteContext::default()
            },
            mode: PaletteMode::Issues,
        },
    );
}

#[test]
fn the_origin_row_is_the_loaded_issue_the_focused_control_belongs_to_and_nothing_else() {
    for (focused, row) in [
        ("issue-A-1", "A-1"),
        ("issue-A-1-epic", "A-1"),
        ("backlog-row-A-1", "A-1"),
        ("backlog-row-A-1-epic", "A-1"),
        ("card-A-1", "A-1"),
        ("card-A-1-epic", "A-1"),
        ("epic-pane-header", ""),
        ("epic-pane-close", ""),
        ("issue-pane-title", ""),
        ("issue-Z-9", ""),
        ("issue-Z-9-epic", ""),
        ("issue-list", ""),
        ("", ""),
    ] {
        let mut model = settled(&["A-1", "A-2"]);
        opened_from(&mut model, focused);
        type_text(&mut model, "A-2");
        enter(&mut model);
        let nav = main(&model).nav.unwrap();
        assert_eq!(nav.origin_id, focused, "{focused:?}");
        assert_eq!(nav.origin_row, row, "{focused:?}");
    }
}

fn epic_row(key: &str, name: &str, level: Option<i32>) -> IssueRow {
    let mut row = in_project(key, "A");
    row.fields.issuetype = Some(IssueType {
        id: "10000".to_owned(),
        name: name.to_owned(),
        hierarchy_level: level,
        subtask: false,
    });
    row
}

#[test]
fn choosing_an_epic_opens_the_epic_pane_whatever_its_type_is_called() {
    for (name, level) in [("Epic", Some(1)), ("Initiative", Some(1)), ("Epic", None)] {
        let mut model = settled(&["A-1"]);
        open(&mut model);
        let (key, serial) = started(&mut model, "A-9");
        answered(&mut model, &key, serial, Ok(epic_row("A-9", name, level)));
        let cmds = enter(&mut model);
        assert!(
            cmds.iter().any(|cmd| matches!(
                cmd,
                Cmd::ListPage {
                    list: ListId::Children,
                    ..
                }
            )),
            "{name} {level:?}"
        );
        let pane = main(&model).pane.unwrap();
        assert_eq!(pane.key, "A-9", "{name} {level:?}");
        assert!(pane.epic_parts.is_some(), "{name} {level:?}");
    }
}

#[test]
fn choosing_a_task_or_a_subtask_opens_the_plain_issue_pane() {
    for (name, level, subtask) in [("Task", Some(0), false), ("Sub-task", Some(-1), true)] {
        let mut model = settled(&["A-1"]);
        open(&mut model);
        let (key, serial) = started(&mut model, "A-9");
        let mut row = epic_row("A-9", name, level);
        row.fields.issuetype.as_mut().unwrap().subtask = subtask;
        answered(&mut model, &key, serial, Ok(row));
        let cmds = enter(&mut model);
        assert!(!cmds.iter().any(|cmd| matches!(
            cmd,
            Cmd::ListPage {
                list: ListId::Children,
                ..
            }
        )));
        let pane = main(&model).pane.unwrap();
        assert_eq!(pane.key, "A-9");
        assert!(pane.epic_parts.is_none());
    }
}

#[test]
fn choosing_the_epic_the_pane_already_shows_keeps_its_epic_pane_and_reads_nothing() {
    let mut model = settled(&["A-1"]);
    for round in 0..2 {
        open(&mut model);
        let (key, serial) = started(&mut model, "A-9");
        answered(
            &mut model,
            &key,
            serial,
            Ok(epic_row("A-9", "Epic", Some(1))),
        );
        let cmds = enter(&mut model);
        let reads = cmds
            .iter()
            .filter(|cmd| {
                matches!(
                    cmd,
                    Cmd::ReadIssue { .. }
                        | Cmd::ListPage {
                            list: ListId::Children,
                            ..
                        }
                )
            })
            .count();
        assert_eq!(reads, if round == 0 { 1 + 1 } else { 0 }, "round {round}");
        assert!(main(&model).palette.is_none());
        let pane = main(&model).pane.unwrap();
        assert_eq!(pane.key, "A-9");
        assert!(pane.epic_parts.is_some());
    }
}
