use jira_api::{IssueRow, SectionList, SectionQuery, StatusCategory};

use super::board::{
    board, columns, content, deliver_page, drawn, header_line, held_cards, landed_list, line,
    line_text, load_of, loaded, refresh, show, show_board, sync,
};
use super::{model, send, server_error};
use crate::Intent;
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{
    BacklogContent, BacklogView, BoardContent, BoardIntent, BoardTab, Indicator, ListId,
    SectionKey, ViewKind,
};
use crate::state::backlog::{
    BacklogAnswer, BacklogLists, BacklogResult, HeadLists, Section, SprintHead,
};
use crate::state::board::{BoardKind, BoardLine, BoardRead, ShownSprint, landing};
use crate::state::board_query::BoardQuery;
use crate::test_rows::{dated_sprint, row_with};
use crate::test_support::{backlog_of, picker_of, section_keys, sections_of, show_tab, tabs_of};

const NOW: i64 = 1_795_867_200;

fn open_row(key: &str) -> IssueRow {
    let mut row = row_with(key, key, "To Do");
    row.fields.status.status_category = Some(StatusCategory {
        key: "new".to_owned(),
    });
    row
}

fn head() -> SprintHead {
    SprintHead::of(&dated_sprint(
        14,
        "Sprint 14",
        "active",
        "2026-11-14T12:00:00.000Z",
        "2026-11-30T09:00:00.000Z",
    ))
}

fn scrum(id: u64) -> BoardLine {
    line(id, BoardKind::Scrum)
}

fn section_of(
    board: u64,
    key: SectionKey,
    sprint: Option<SprintHead>,
    rows: Vec<IssueRow>,
) -> Section {
    let list = match key {
        SectionKey::Sprint(id) => SectionList::Sprint(id),
        SectionKey::Backlog => SectionList::Backlog(board),
    };
    let query = BoardQuery::Section {
        query: SectionQuery {
            clauses: Vec::new(),
            list,
            project_key: "A".to_owned(),
        },
        filter: crate::state::issue_filter::IssueFilter::default(),
    };
    Section::new(key, sprint, landed_list(query, rows, false))
}

fn result(board: u64, backlog: Vec<IssueRow>) -> BacklogResult {
    BacklogResult {
        line: scrum(board),
        active: Some(ShownSprint::of_head(&head())),
        lists: BacklogLists::Sections(vec![
            section_of(board, SectionKey::Sprint(14), Some(head()), Vec::new()),
            section_of(board, SectionKey::Backlog, None, backlog),
        ]),
    }
}

fn holding(keys: &[&str]) -> BacklogResult {
    result(1, keys.iter().map(|key| open_row(key)).collect())
}

fn on_board() -> AppModel {
    let mut model = model();
    model.set_now(NOW);
    let generation = show_board(&mut model);
    let cards = held_cards(scrum(1), &["A-1"], None);
    loaded(&mut model, "A", generation, Ok(cards));
    model
}

fn load(cmds: &[Cmd]) -> (BoardRead, u64) {
    let loads: Vec<&Cmd> = cmds
        .iter()
        .filter(|cmd| !matches!(cmd, Cmd::ListPage { .. } | Cmd::StopList { .. }))
        .collect();
    match loads.as_slice() {
        [
            Cmd::LoadBacklog {
                read, generation, ..
            },
        ] => (read.clone(), *generation),
        other => panic!("expected one backlog load, got {} commands", other.len()),
    }
}

fn tab(model: &mut AppModel, tab: BoardTab) -> Vec<Cmd> {
    send(model, show_tab(tab))
}

fn open_backlog(model: &mut AppModel) -> u64 {
    load(&tab(model, BoardTab::Backlog)).1
}

fn listed(model: &mut AppModel, generation: u64, boards: &[BoardLine]) -> Vec<Cmd> {
    model.update(Msg::BacklogListed {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        boards: boards.to_vec(),
        chosen: boards.first().cloned(),
    })
}

fn sprints_read(model: &mut AppModel, generation: u64, sprint: Option<ShownSprint>) {
    let cmds = model.update(Msg::BacklogSprintsRead {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        board: 1,
        sprint,
    });
    assert!(cmds.is_empty());
}

fn answer_lands(model: &AppModel, board: Option<u64>, generation: u64) -> bool {
    let Some(load) = model.board.as_ref() else {
        return false;
    };
    let mut loads = load.backlog.loads.clone();
    landing(
        load.backlog.full,
        &mut loads,
        load.shown.as_ref(),
        board,
        generation,
    )
    .is_some()
}

fn answer_of(held: &BacklogResult) -> BacklogAnswer {
    BacklogAnswer {
        line: held.line.clone(),
        active: held.active.clone(),
        lists: HeadLists::Sections(held.heads()),
    }
}

fn answered(
    model: &mut AppModel,
    generation: u64,
    board: Option<u64>,
    result: Result<BacklogResult, jira_api::JiraError>,
) {
    let lands = answer_lands(model, board, generation);
    let (answer, held) = match result {
        Ok(held) => (Ok(answer_of(&held)), Some(held)),
        Err(error) => (Err(error), None),
    };
    model.update(Msg::BacklogLoaded {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        board,
        result: answer,
    });
    if let (true, Some(held)) = (lands, held) {
        for section in held.sections() {
            let at = ("A", held.line.id, ListId::Section(section.key));
            let rows = section.kept.shown.rows.rows().to_vec();
            deliver_page(model, at, generation, rows);
        }
    }
}

fn succeed(model: &mut AppModel, generation: u64, held: BacklogResult) {
    answered(model, generation, Some(held.line.id), Ok(held));
}

fn shown_backlog(keys: &[&str]) -> AppModel {
    let mut model = on_board();
    let generation = open_backlog(&mut model);
    succeed(&mut model, generation, holding(keys));
    model
}

fn view(model: &AppModel) -> BacklogView {
    backlog_of(&model.snapshot()).cloned().unwrap()
}

fn rows(model: &AppModel) -> Vec<String> {
    section_keys(sections_of(&view(model).content))
        .into_iter()
        .flat_map(|(_, keys)| keys)
        .collect()
}

fn count(model: &AppModel) -> Option<String> {
    tabs_of(&model.snapshot()).and_then(|tabs| tabs.backlog.as_ref()?.count.clone())
}

fn picker_focus(model: &AppModel) -> Option<u64> {
    picker_of(&model.snapshot()).and_then(|picker| picker.focused)
}

#[test]
fn the_tab_asks_one_load_by_the_choice_and_choosing_it_again_asks_nothing() {
    let mut model = on_board();

    let (read, _) = load(&tab(&mut model, BoardTab::Backlog));

    assert!(matches!(read, BoardRead::Full { .. }), "{read:?}");
    assert_eq!(view(&model).content, BacklogContent::Loading);
    assert_eq!(sync(&model), Some(Indicator::Refreshing));
    assert!(tab(&mut model, BoardTab::Backlog).is_empty());
    assert!(
        send(&mut model, Intent::Refresh).is_empty(),
        "a first load already runs"
    );
}

#[test]
fn the_tab_is_not_offered_before_the_board_list_answers() {
    let mut model = model();
    show_board(&mut model);

    assert!(tabs_of(&model.snapshot()).is_none());
    assert!(tab(&mut model, BoardTab::Backlog).is_empty());
}

fn count_quiet(model: &AppModel) -> Option<bool> {
    tabs_of(&model.snapshot()).and_then(|tabs| Some(tabs.backlog.as_ref()?.count_quiet))
}

#[test]
fn a_hidden_refresh_keeps_the_count_quiet_until_it_lands_and_then_counts_what_it_read() {
    let mut model = shown_backlog(&["A-7"]);
    assert_eq!(count_quiet(&model), Some(false));
    let generation = load(&send(&mut model, Intent::Refresh)).1;
    tab(&mut model, BoardTab::Board);

    assert_eq!(count(&model).as_deref(), Some("1"));
    assert_eq!(count_quiet(&model), Some(true));
    succeed(&mut model, generation, holding(&[]));

    assert_eq!(count(&model).as_deref(), Some("0"));
    assert_eq!(count_quiet(&model), Some(false));
    tab(&mut model, BoardTab::Backlog);
    assert_eq!(rows(&model), Vec::<String>::new());
}

#[test]
fn a_first_success_that_lands_hidden_has_no_count_before_it_and_counts_its_rows_after() {
    let mut model = on_board();
    let generation = open_backlog(&mut model);
    tab(&mut model, BoardTab::Board);
    assert_eq!(count(&model), None);

    succeed(&mut model, generation, holding(&["A-7"]));

    assert_eq!(count(&model).as_deref(), Some("1"));
    assert_eq!(count_quiet(&model), Some(false));
    assert_eq!(sync(&model), Some(Indicator::Refreshing));
    assert_eq!(columns(&model), drawn(&["A-1"]));
    tab(&mut model, BoardTab::Backlog);
    assert_eq!(rows(&model), ["A-7"]);
}

#[test]
fn a_hidden_failure_changes_nothing() {
    let mut model = shown_backlog(&["A-7"]);
    let generation = load(&send(&mut model, Intent::Refresh)).1;
    tab(&mut model, BoardTab::Board);
    let before = model.snapshot();

    answered(&mut model, generation, Some(1), Err(server_error()));

    assert_eq!(model.snapshot().screen, before.screen);
    tab(&mut model, BoardTab::Backlog);
    assert_eq!(view(&model).banner, None);
    assert_eq!(rows(&model), ["A-7"]);
}

#[test]
fn a_superseded_load_answers_nothing() {
    let mut model = shown_backlog(&["A-7"]);
    let first = load(&send(&mut model, Intent::Refresh)).1;
    let second = load(&send(&mut model, Intent::Refresh)).1;

    succeed(&mut model, first, holding(&["A-8"]));
    answered(&mut model, first, None, Err(server_error()));
    let more = listed(&mut model, first, &[line(1, BoardKind::Kanban)]);

    assert!(more.is_empty());
    assert_eq!(rows(&model), ["A-7"]);
    assert_eq!(view(&model).banner, None);
    assert_eq!(sync(&model), Some(Indicator::Refreshing));
    succeed(&mut model, second, holding(&["A-9"]));
    assert_eq!(rows(&model), ["A-9"]);
    assert_eq!(sync(&model), Some(Indicator::Updated));
}

fn failed_board() -> AppModel {
    let mut model = model();
    model.set_now(NOW);
    let generation = show_board(&mut model);
    super::board::listed(&mut model, "A", generation, scrum(1));
    super::board::answer_of(&mut model, "A", generation, Some(1), Err(server_error()));
    model
}

#[test]
fn the_board_line_waits_for_the_sprint_list_on_backlog() {
    let mut model = failed_board();
    let generation = open_backlog(&mut model);
    listed(&mut model, generation, &[scrum(1)]);
    assert_eq!(header_line(&model), None);

    sprints_read(&mut model, generation, Some(ShownSprint::of_head(&head())));

    let suffix = [
        copy::sprint_suffix("Sprint 14"),
        copy::sprint_end_suffix("Nov 30"),
    ]
    .concat();
    let wanted = format!("{}{suffix}", line_text(1, "Scrum"));
    assert_eq!(header_line(&model), Some(wanted.clone()));
    answered(&mut model, generation, Some(1), Err(server_error()));
    assert_eq!(header_line(&model), Some(wanted));
    assert!(tabs_of(&model.snapshot()).is_some());
}

#[test]
fn a_failed_board_list_keeps_the_tabs_and_the_backlog_message() {
    let mut model = failed_board();
    let generation = open_backlog(&mut model);

    answered(&mut model, generation, None, Err(server_error()));

    assert!(matches!(view(&model).content, BacklogContent::Failed(_)));
    assert!(tabs_of(&model.snapshot()).is_some());
    assert_eq!(sync(&model), Some(Indicator::RefreshFailed));
    assert_eq!(header_line(&model), None);
    let (read, _) = load(&send(&mut model, Intent::Board(BoardIntent::Retry)));
    assert!(matches!(read, BoardRead::Full { .. }));
    assert_eq!(view(&model).content, BacklogContent::Loading);
}

#[test]
fn a_backlog_list_that_resolves_to_a_kanban_board_moves_to_board_and_reads_it() {
    let mut model = shown_backlog(&["A-7"]);
    let generation = load(&send(&mut model, Intent::Refresh)).1;
    model.update(Msg::BoardConfigured {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        board: 2,
        backlog: None,
    });

    let cmds = listed(&mut model, generation, &[line(2, BoardKind::Kanban)]);

    match cmds.as_slice() {
        [
            Cmd::LoadBoard {
                read: BoardRead::Board(read),
                ..
            },
        ] => assert_eq!(read, &line(2, BoardKind::Kanban)),
        other => panic!("expected one board read, got {} commands", other.len()),
    }
    assert!(backlog_of(&model.snapshot()).is_none());
    assert!(tabs_of(&model.snapshot()).is_some_and(|tabs| tabs.backlog.is_none()));
}

#[test]
fn a_backlog_list_with_no_board_shows_the_no_board_view() {
    let mut model = shown_backlog(&["A-7"]);
    let generation = load(&send(&mut model, Intent::Refresh)).1;

    listed(&mut model, generation, &[]);

    assert!(backlog_of(&model.snapshot()).is_none());
    assert!(tabs_of(&model.snapshot()).is_none());
    assert_eq!(board(&model).content, BoardContent::NoBoard);
    assert_eq!(sync(&model), Some(Indicator::Updated));
}

#[test]
fn a_backlog_list_that_resolves_to_another_scrum_board_replaces_the_kept_one_on_success() {
    let mut model = shown_backlog(&["A-7"]);
    let generation = load(&send(&mut model, Intent::Refresh)).1;

    listed(&mut model, generation, &[scrum(2)]);
    assert_eq!(view(&model).board, Some(1));
    assert_eq!(rows(&model), ["A-7"]);
    succeed(&mut model, generation, result(2, vec![open_row("A-9")]));

    assert_eq!(view(&model).board, Some(2));
    assert_eq!(rows(&model), ["A-9"]);
}

#[test]
fn a_toggle_changes_nothing_while_the_skeleton_shows() {
    let mut model = on_board();
    let generation = open_backlog(&mut model);

    send(
        &mut model,
        Intent::Board(BoardIntent::ToggleSection {
            section: SectionKey::Backlog,
        }),
    );
    succeed(&mut model, generation, holding(&["A-7"]));

    assert_eq!(rows(&model), ["A-7"]);
}

#[test]
fn leaving_board_drops_the_load_and_a_revisit_opens_the_board_tab() {
    let mut model = on_board();
    let generation = open_backlog(&mut model);
    show(&mut model, ViewKind::Issues);
    show(&mut model, ViewKind::Board);

    succeed(&mut model, generation, holding(&["A-7"]));

    assert!(backlog_of(&model.snapshot()).is_none());
    assert_eq!(count(&model), None);
    tab(&mut model, BoardTab::Backlog);
    assert_eq!(view(&model).content, BacklogContent::Loading);
}

#[test]
fn a_backlog_row_ages_as_an_issue_row_does() {
    let ages = [
        59,
        60,
        3_599,
        3_600,
        86_399,
        86_400,
        7 * 86_400,
        8 * 86_400,
        364 * 86_400,
        365 * 86_400,
    ];
    let held: Vec<IssueRow> = ages
        .iter()
        .map(|age| {
            let mut row = open_row(&format!("A-{age}"));
            row.fields.updated = jira_api::format_jira_time(NOW - age);
            row
        })
        .collect();
    let mut model = on_board();
    let generation = open_backlog(&mut model);

    succeed(&mut model, generation, result(1, held));

    let shown: Vec<String> = sections_of(&view(&model).content)[1]
        .rows
        .iter()
        .map(|row| row.age.clone())
        .collect();
    let wanted: Vec<String> = ages.iter().map(|age| copy::age(NOW - age, NOW)).collect();
    assert_eq!(shown, wanted);
}

#[test]
fn a_late_board_answer_still_lands_while_the_backlog_shows() {
    let mut model = on_board();
    let board_generation = load_of(&refresh(&mut model)).1;
    let generation = open_backlog(&mut model);

    loaded(
        &mut model,
        "A",
        board_generation,
        Ok(held_cards(scrum(1), &["A-2"], None)),
    );
    succeed(&mut model, generation, holding(&["A-7"]));

    assert_eq!(rows(&model), ["A-7"]);
    assert_eq!(view(&model).board, Some(1));
}

#[test]
fn a_backlog_refresh_that_drops_the_focused_board_focuses_the_one_it_lands_on() {
    let mut model = shown_backlog(&["A-7"]);
    let three = [scrum(1), scrum(2), scrum(3)];
    let generation = load(&send(&mut model, Intent::Refresh)).1;
    listed(&mut model, generation, &three);
    succeed(&mut model, generation, holding(&["A-7"]));
    let generation = load(&send(&mut model, Intent::Refresh)).1;
    send(&mut model, Intent::Board(BoardIntent::OpenPicker));
    assert_eq!(picker_focus(&model), Some(1));

    listed(&mut model, generation, &three[1..]);
    succeed(&mut model, generation, result(2, vec![open_row("A-9")]));

    assert_eq!(picker_focus(&model), Some(2));
}

#[test]
fn a_failed_board_list_on_board_keeps_the_tabs_and_the_kept_backlog() {
    let mut model = failed_board();
    let generation = open_backlog(&mut model);
    listed(&mut model, generation, &[scrum(1)]);
    succeed(&mut model, generation, holding(&["A-7"]));
    let generation = load_of(&tab(&mut model, BoardTab::Board)).1;

    super::board::answer_of(&mut model, "A", generation, None, Err(server_error()));

    assert!(matches!(content(&model), BoardContent::Failed(_)));
    assert!(tabs_of(&model.snapshot()).is_some());
    assert_eq!(count(&model).as_deref(), Some("1"));
    assert_eq!(header_line(&model), None);
    show(&mut model, ViewKind::Issues);
    show(&mut model, ViewKind::Board);
    assert!(tabs_of(&model.snapshot()).is_some());
    tab(&mut model, BoardTab::Backlog);
    assert_eq!(rows(&model), ["A-7"]);
}

#[test]
fn a_failed_board_list_after_a_failed_first_load_keeps_the_tabs() {
    let mut model = failed_board();
    let generation = load_of(&send(&mut model, Intent::Board(BoardIntent::Retry))).1;

    super::board::answer_of(&mut model, "A", generation, None, Err(server_error()));

    assert!(matches!(content(&model), BoardContent::Failed(_)));
    assert!(tabs_of(&model.snapshot()).is_some());
    assert_eq!(header_line(&model), None);
    let (read, generation) = load(&tab(&mut model, BoardTab::Backlog));
    assert!(matches!(read, BoardRead::Full { .. }), "{read:?}");
    listed(&mut model, generation, &[scrum(1)]);
    sprints_read(&mut model, generation, None);
    assert!(header_line(&model).is_some());
}
