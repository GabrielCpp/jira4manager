use jira_api::{IssueRow, IssueType, JiraError, Project};

use super::{main, model, send, settled};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::jql::PaletteQuery;
use crate::snapshot::{
    Intent, ListId, ListNote, ListRowView, PaletteContext, PaletteIntent, PaletteMode, PaletteView,
    Screen, ViewKind,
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

fn choose(model: &mut AppModel, token: &str) -> Vec<Cmd> {
    palette_intent(
        model,
        PaletteIntent::Choose {
            token: token.to_owned(),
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

fn searches(cmds: &[Cmd]) -> Vec<(PaletteQuery, u64)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::SearchPalette { query, serial, .. } => Some((query.clone(), *serial)),
            _ => None,
        })
        .collect()
}

fn pause_over(model: &mut AppModel, cmds: &[Cmd]) -> Vec<Cmd> {
    let generation = cmds
        .iter()
        .rev()
        .find_map(|cmd| match cmd {
            Cmd::StartTimer { generation, .. } => Some(*generation),
            _ => None,
        })
        .expect("the typed text started the pause");
    model.update(Msg::Timer { generation })
}

fn search_answered(
    model: &mut AppModel,
    serial: u64,
    result: Result<Vec<IssueRow>, JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::PaletteSearched {
        epoch: model.epoch,
        serial,
        result,
    })
}

fn searched(model: &mut AppModel, text: &str, answer: Vec<IssueRow>) -> u64 {
    let typed = type_text(model, text);
    let sent = searches(&pause_over(model, &typed));
    assert_eq!(sent.len(), 1, "{text:?}");
    let serial = sent[0].1;
    search_answered(model, serial, Ok(answer));
    serial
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

fn lookup_row(model: &AppModel) -> (String, bool) {
    let row = palette(model)
        .list
        .rows
        .into_iter()
        .find(|row| row.token == "lookup")
        .unwrap();
    (row.label, row.busy)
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
    assert_eq!(lookup_row(&model), (copy::looking_up("A-812"), true));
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
    let mut model = settled(&["A-1", "A-2"]);
    open(&mut model);
    assert_eq!(
        tokens(&settled_after(&["A-1", "A-2"], "a-2")),
        Vec::<String>::new()
    );
    searched(&mut model, "a-2", Vec::new());
    assert_eq!(tokens(&model), ["A-2"]);
}

fn settled_after(keys: &[&str], text: &str) -> AppModel {
    let mut model = settled(keys);
    open(&mut model);
    type_text(&mut model, text);
    model
}

#[test]
fn a_text_that_matches_nothing_says_so_and_keeps_its_text() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    searched(&mut model, "zzz", Vec::new());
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
        assert_eq!(lookup_row(&model), (copy::no_issue_under("Z-1"), false));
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
        (copy::lookup_failed("A-9", Some(503)), false)
    );
    let cmds = choose(&mut model, "lookup-retry");
    let again = lookups(&cmds);
    assert_eq!(again.len(), 1);
    assert_ne!(again[0].1, serial);
    assert_eq!(lookup_row(&model), (copy::looking_up("A-9"), true));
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
    assert!(lookup_row(&model).1);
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
    let retried = lookups(&choose(&mut model, "lookup-retry"));
    answered(&mut model, &key, serial, Ok(in_project("A-9", "A")));
    assert!(lookup_row(&model).1);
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
    assert_eq!(group.id, "recent");
    assert_eq!(group.name, copy::palette_recent_issues("Alpha"));
    assert_eq!(
        shown.list.footer.unwrap().text,
        copy::palette_searching("Alpha")
    );
    assert_eq!(shown.placeholder, copy::PALETTE_ISSUE_PLACEHOLDER);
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
    searched(&mut model, "A-2", Vec::new());
    let opened = enter(&mut model);
    assert!(
        opened
            .iter()
            .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == "A-2"))
    );
    open(&mut model);
    searched(&mut model, "A-2", Vec::new());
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
        searched(&mut model, "A-2", Vec::new());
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

fn matches_of(keys: &[&str]) -> Vec<IssueRow> {
    keys.iter()
        .map(|key| row_with(key, &format!("Export {key}"), "To Do"))
        .collect()
}

fn notes(model: &AppModel) -> Vec<(&'static str, String)> {
    palette(model)
        .list
        .notes
        .into_iter()
        .map(|note| (note.id, note.text))
        .collect()
}

fn loading(model: &AppModel) -> bool {
    palette(model).list.loading
}

#[test]
fn one_search_goes_out_after_the_pause_for_the_last_text() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let first = type_text(&mut model, "e");
    let second = type_text(&mut model, "ex");
    let last = type_text(&mut model, "export tim");
    assert_eq!(searches(&first).len() + searches(&second).len(), 0);
    no_cmds(&pause_over(&mut model, &first));
    no_cmds(&pause_over(&mut model, &second));
    let sent = searches(&pause_over(&mut model, &last));
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].0.jql(),
        "project = A AND text ~ \"export\" AND text ~ \"tim*\" ORDER BY updated DESC"
    );
}

#[test]
fn a_held_key_leads_even_when_jiras_answer_leaves_it_out() {
    let mut model = settled(&["A-81", "A-1"]);
    open(&mut model);
    let typed = type_text(&mut model, "a-81");
    assert_eq!(lookups(&typed).len(), 0);
    let serial = searches(&pause_over(&mut model, &typed))[0].1;
    assert_eq!(tokens(&model).len(), 0);
    let others: Vec<String> = (100..120).map(|n| format!("A-{n}")).collect();
    let others: Vec<&str> = others.iter().map(String::as_str).collect();
    search_answered(&mut model, serial, Ok(matches_of(&others)));
    let shown = tokens(&model);
    assert_eq!(shown.len(), 21);
    assert_eq!(shown[0], "A-81");

    let mut model = settled(&["A-81"]);
    open(&mut model);
    searched(&mut model, "a-81", matches_of(&["A-5", "A-81"]));
    assert_eq!(tokens(&model), ["A-81", "A-5"]);

    let mut model = settled(&["A-81"]);
    open(&mut model);
    searched(&mut model, "a-81", Vec::new());
    assert_eq!(tokens(&model), ["A-81"]);
    assert_eq!(palette(&model).list.nothing, None);
}

#[test]
fn an_issue_only_jira_matched_is_listed_and_no_more_than_the_answer_is() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let mut found = row_with("A-7", "Export timeout on the claims report", "To Do");
    found.fields.project = None;
    searched(&mut model, "export \"timeout", vec![found]);
    assert_eq!(tokens(&model), ["A-7"]);
}

#[test]
fn the_list_is_empty_and_busy_from_the_first_changed_key_and_enter_sends_nothing() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    searched(&mut model, "export", matches_of(&["A-5"]));
    assert_eq!(tokens(&model), ["A-5"]);
    let typed = type_text(&mut model, "exports");
    assert_eq!(tokens(&model).len(), 0);
    assert!(loading(&model));
    assert_eq!(
        notes(&model),
        [("option-search", copy::SEARCHING_JIRA.to_owned())]
    );
    assert_eq!(palette(&model).list.nothing, None);
    pause_over(&mut model, &typed);
    assert!(loading(&model));
    assert_eq!(tokens(&model), Vec::<String>::new());
    no_cmds(&enter(&mut model));
    assert!(main(&model).palette.is_some());
}

#[test]
fn each_ending_takes_the_busy_state_away() {
    for result in [
        Ok(matches_of(&["A-5"])),
        Ok(Vec::new()),
        Err(JiraError::status(500, Vec::new())),
    ] {
        let mut model = settled(&["A-1"]);
        open(&mut model);
        let typed = type_text(&mut model, "export");
        let serial = searches(&pause_over(&mut model, &typed))[0].1;
        assert!(loading(&model));
        search_answered(&mut model, serial, result.clone());
        assert!(!loading(&model));
        assert!(notes(&model).iter().all(|(id, _)| *id != "option-search"));
    }
}

#[test]
fn the_keys_row_stands_in_for_the_searching_line() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let typed = type_text(&mut model, "a-9");
    let (key, read) = lookups(&typed).remove(0);
    let serial = searches(&pause_over(&mut model, &typed))[0].1;
    assert_eq!(tokens(&model), ["lookup"]);
    assert_eq!(notes(&model).len(), 0);
    assert!(loading(&model));
    no_cmds(&enter(&mut model));

    search_answered(&mut model, serial, Ok(matches_of(&["A-30", "A-31"])));
    assert_eq!(tokens(&model), ["lookup", "A-30", "A-31"]);
    assert!(loading(&model));
    assert_eq!(palette(&model).list.nothing, None);

    let cmds = answered(&mut model, &key, read, Ok(in_project("A-9", "A")));
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == "A-9"))
    );
    assert!(main(&model).palette.is_none());
}

#[test]
fn each_answer_of_the_read_keeps_the_matches_beneath_it() {
    let cases = [
        (Ok(in_project("A-9", "A")), vec!["A-9", "A-30", "A-31"]),
        (Err(not_found()), vec!["lookup", "A-30", "A-31"]),
        (
            Err(JiraError::status(503, Vec::new())),
            vec!["lookup", "lookup-retry", "A-30", "A-31"],
        ),
    ];
    for (result, expected) in cases {
        let mut model = settled(&["A-1"]);
        open(&mut model);
        let typed = type_text(&mut model, "a-9");
        let (key, read) = lookups(&typed).remove(0);
        let serial = searches(&pause_over(&mut model, &typed))[0].1;
        search_answered(&mut model, serial, Ok(matches_of(&["A-30", "A-31"])));
        answered(&mut model, &key, read, result);
        assert_eq!(tokens(&model), expected);
        assert_eq!(palette(&model).list.nothing, None);
        assert!(!loading(&model));
    }
}

#[test]
fn a_key_whose_search_finds_nothing_lists_the_keys_part_alone() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let typed = type_text(&mut model, "a-9");
    let (key, read) = lookups(&typed).remove(0);
    let serial = searches(&pause_over(&mut model, &typed))[0].1;
    search_answered(&mut model, serial, Ok(Vec::new()));
    assert_eq!(palette(&model).list.nothing, None);
    answered(&mut model, &key, read, Err(not_found()));
    assert_eq!(tokens(&model), ["lookup"]);
    assert_eq!(palette(&model).list.nothing, None);
}

#[test]
fn a_list_that_loads_the_issue_meanwhile_leaves_the_keys_row_until_the_read_answers() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let (key, read) = started(&mut model, "a-9");
    super::answer(
        &mut model,
        "A",
        1,
        super::IssuesPage {
            rows: vec![row_with("A-9", "Loaded", "To Do")],
        },
    );
    assert_eq!(lookup_row(&model), (copy::looking_up("A-9"), true));
    answered(&mut model, &key, read, Ok(in_project("A-9", "A")));
    assert_eq!(tokens(&model), ["A-9"]);
}

#[test]
fn two_failures_show_two_messages_and_each_try_again_sends_its_own_request_alone() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let typed = type_text(&mut model, "a-9");
    let (key, read) = lookups(&typed).remove(0);
    let serial = searches(&pause_over(&mut model, &typed))[0].1;
    answered(
        &mut model,
        &key,
        read,
        Err(JiraError::status(503, Vec::new())),
    );
    search_answered(&mut model, serial, Err(JiraError::Unreachable));
    assert_eq!(tokens(&model), ["lookup", "lookup-retry", "search-retry"]);
    assert_eq!(
        notes(&model),
        [
            ("error", copy::lookup_failed("A-9", Some(503))),
            ("search-error", copy::search_failed(None)),
        ]
    );
    let cmds = choose(&mut model, "search-retry");
    assert_eq!(searches(&cmds).len(), 1);
    assert_eq!(lookups(&cmds).len(), 0);
    assert_eq!(notes(&model)[0].0, "error");
    assert_eq!(notes(&model).len(), 1);
    let again = searches(&cmds)[0].1;
    search_answered(&mut model, again, Err(JiraError::Unreachable));
    let cmds = choose(&mut model, "lookup-retry");
    assert_eq!(lookups(&cmds).len(), 1);
    assert_eq!(searches(&cmds).len(), 0);
    assert_eq!(notes(&model)[0].0, "search-error");
}

#[test]
fn try_again_sends_the_same_text_with_no_pause_and_a_changed_text_clears_the_failure() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let typed = type_text(&mut model, "export");
    let serial = searches(&pause_over(&mut model, &typed))[0].1;
    search_answered(&mut model, serial, Err(JiraError::status(500, Vec::new())));
    assert_eq!(tokens(&model), ["search-retry"]);
    assert_eq!(notes(&model)[0].1, copy::search_failed(Some(500)));
    let cmds = choose(&mut model, "search-retry");
    let sent = searches(&cmds);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].0.jql(),
        PaletteQuery::read("A", "export").unwrap().jql()
    );
    assert!(loading(&model));
    assert_eq!(
        notes(&model),
        [("option-search", copy::SEARCHING_JIRA.to_owned())]
    );
    search_answered(&mut model, sent[0].1, Ok(matches_of(&["A-5"])));
    assert_eq!(tokens(&model), ["A-5"]);

    let typed = type_text(&mut model, "exportx");
    let serial = searches(&pause_over(&mut model, &typed))[0].1;
    search_answered(&mut model, serial, Err(JiraError::status(500, Vec::new())));
    type_text(&mut model, "exportxy");
    assert_eq!(tokens(&model).len(), 0);
    assert_eq!(notes(&model)[0].0, "option-search");
}

#[test]
fn a_late_answer_is_never_listed() {
    let changes: [fn(&mut AppModel); 6] = [
        |model| {
            type_text(model, "exports");
        },
        |model| {
            type_text(model, "");
        },
        |model| {
            type_text(model, "   ");
        },
        |model| {
            type_text(model, "\"");
        },
        |model| {
            palette_intent(model, PaletteIntent::Close);
        },
        |model| {
            palette_intent(
                model,
                PaletteIntent::Chord {
                    mode: PaletteMode::Commands,
                },
            );
        },
    ];
    for change in changes {
        for result in [Ok(matches_of(&["A-5"])), Err(JiraError::Unreachable)] {
            let mut model = settled(&["A-1"]);
            open(&mut model);
            let typed = type_text(&mut model, "export");
            let serial = searches(&pause_over(&mut model, &typed))[0].1;
            change(&mut model);
            let before = main(&model)
                .palette
                .map(|view| (view.list.rows, view.list.notes));
            search_answered(&mut model, serial, result);
            let after = main(&model)
                .palette
                .map(|view| (view.list.rows, view.list.notes));
            assert_eq!(before, after);
            assert!(!tokens_of(after.as_ref()).contains(&"A-5".to_owned()));
        }
    }
}

fn tokens_of(view: Option<&(Vec<ListRowView>, Vec<ListNote>)>) -> Vec<String> {
    view.iter()
        .flat_map(|(rows, _)| rows.iter().map(|row| row.token.clone()))
        .collect()
}

#[test]
fn a_blank_box_lists_the_recent_issues_and_sends_nothing_when_the_old_pause_ends() {
    for blank in ["", "   "] {
        let mut model = settled(&["A-1", "A-2"]);
        open(&mut model);
        let typed = type_text(&mut model, "export");
        type_text(&mut model, blank);
        no_cmds(&pause_over(&mut model, &typed));
        assert!(!loading(&model));
        let shown = palette(&model);
        if blank.is_empty() {
            assert_eq!(shown.list.rows.len(), 2);
            assert_eq!(shown.list.rows[0].group.as_ref().unwrap().id, "recent");
        }
    }
}

#[test]
fn nothing_to_find_and_nothing_to_search_read_the_same() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    searched(&mut model, "payroll", Vec::new());
    assert_eq!(
        palette(&model).list.nothing,
        Some(copy::nothing_matches("payroll"))
    );
    assert_eq!(notes(&model).len(), 0);
    let typed = type_text(&mut model, "\"");
    assert_eq!(searches(&typed).len(), 0);
    assert_eq!(
        palette(&model).list.nothing,
        Some(copy::nothing_matches("\""))
    );
    assert!(notes(&model).is_empty() && !loading(&model));
    no_cmds(&enter(&mut model));
    assert!(main(&model).palette.is_some());
}

#[test]
fn the_failure_names_the_status_when_jira_gave_one() {
    for (error, text) in [
        (
            JiraError::status(500, Vec::new()),
            "Searching Jira failed · HTTP 500",
        ),
        (JiraError::Unreachable, "Searching Jira failed"),
        (
            JiraError::status(400, Vec::new()),
            "Searching Jira failed · HTTP 400",
        ),
    ] {
        let mut model = settled(&["A-1"]);
        open(&mut model);
        let typed = type_text(&mut model, "export");
        let serial = searches(&pause_over(&mut model, &typed))[0].1;
        search_answered(&mut model, serial, Err(error));
        assert_eq!(notes(&model), [("search-error", text.to_owned())]);
    }
}

#[test]
fn a_session_ended_by_a_401_on_a_search_is_revoked_like_any_read() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let typed = type_text(&mut model, "export");
    let sent = searches(&pause_over(&mut model, &typed));
    let refused = JiraError::status(401, Vec::new());
    search_answered(&mut model, sent[0].1, Err(refused));
    let screen = model.snapshot().screen;
    assert!(matches!(screen, Screen::SignIn(_)));
}

#[test]
fn the_chosen_match_the_app_does_not_hold_opens_its_pane() {
    let mut model = settled(&["A-1"]);
    open(&mut model);
    let mut found = row_with("A-812", "Export timeout", "To Do");
    found.fields.project = Some(in_project("A-812", "A").fields.project.unwrap());
    searched(&mut model, "export tim", vec![found]);
    assert_eq!(tokens(&model), ["A-812"]);
    let cmds = enter(&mut model);
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == "A-812"))
    );
    assert_eq!(lookups(&cmds).len(), 0);
    assert!(main(&model).palette.is_none());
}

#[test]
fn a_held_key_stays_listed_first_and_openable_when_the_search_fails() {
    let mut model = settled(&["A-81", "A-1"]);
    open(&mut model);
    let typed = type_text(&mut model, "a-81");
    let serial = searches(&pause_over(&mut model, &typed))[0].1;
    assert_eq!(tokens(&model), Vec::<String>::new());
    search_answered(&mut model, serial, Err(JiraError::status(500, Vec::new())));
    assert_eq!(tokens(&model), ["A-81", "search-retry"]);
    assert_eq!(
        notes(&model),
        [("search-error", copy::search_failed(Some(500)))]
    );
    let cmds = enter(&mut model);
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == "A-81"))
    );
    assert!(main(&model).palette.is_none());

    let mut model = settled(&["A-81", "A-1"]);
    open(&mut model);
    let typed = type_text(&mut model, "export");
    let serial = searches(&pause_over(&mut model, &typed))[0].1;
    search_answered(&mut model, serial, Err(JiraError::Unreachable));
    assert_eq!(tokens(&model), ["search-retry"]);
}
