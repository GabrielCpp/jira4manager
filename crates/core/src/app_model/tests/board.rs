use jira_api::{BoardColumn, BoardIssueQuery, CardList, IssueRow, JiraError};

use super::{failure_line, main, model, row, select, send, server_error, sign_in};
use crate::app_model::board_lists::BOARD_RUN;
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{
    BoardContent, BoardIntent, BoardView, ColumnView, Indicator, Intent, ListId, Screen, ViewKind,
};
use crate::state::board::{
    BoardAnswer, BoardCards, BoardHead, BoardKind, BoardLine, BoardResult, ShownSprint, chosen,
    landing,
};
use crate::state::board_query::BoardQuery;
use crate::state::kept_list::KeptList;
use crate::state::paged_list::Phase;
use crate::test_support::{board_columns, board_line_of, board_of, named_columns};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum In {
    Loading,
    Kept,
    Failed,
    Refreshing,
    RefreshFailed,
}

pub(super) const EVERY_STATE: [In; 5] = [
    In::Loading,
    In::Kept,
    In::Failed,
    In::Refreshing,
    In::RefreshFailed,
];

pub(super) fn line(id: u64, kind: BoardKind) -> BoardLine {
    BoardLine {
        id,
        name: format!("Team {id}"),
        kind,
    }
}

pub(super) fn line_text(id: u64, kind: &str) -> String {
    format!("Jira board Team {id} \u{b7} {kind}")
}

pub(super) fn cards(id: u64, keys: &[&str]) -> BoardResult {
    held_cards(line(id, BoardKind::Kanban), keys, None)
}

pub(super) const NO_BOARD: Option<BoardResult> = None;

pub(super) fn landed_list(
    query: BoardQuery,
    rows: Vec<IssueRow>,
    more: bool,
) -> KeptList<BoardQuery> {
    let (mut kept, _) = KeptList::started_with(query, 1, BOARD_RUN);
    let next = more.then(|| "more".to_owned());
    let _ = kept.page(1, None, Ok((rows, next)));
    kept
}

pub(super) fn held_cards(
    line: BoardLine,
    keys: &[&str],
    sprint: Option<ShownSprint>,
) -> BoardResult {
    let rows = keys.iter().map(|key| row(key, "To Do")).collect();
    let column = |name: &str| BoardColumn::new(name, &[name]);
    let query = BoardQuery::Cards {
        query: BoardIssueQuery {
            clauses: Vec::new(),
            list: CardList::Board {
                board_id: line.id,
                sub_query: None,
            },
            status_ids: vec!["To Do".to_owned(), "Done".to_owned()],
        },
        kind: line.kind,
        filter: crate::state::issue_filter::IssueFilter::default(),
    };
    BoardResult::Cards(Box::new(BoardCards {
        head: BoardHead {
            line,
            columns: vec![column("To Do"), column("Done")],
            sprint,
        },
        next: None,
        kept: landed_list(query, rows, false),
    }))
}

pub(super) fn empty_columns(line: String, movable: bool) -> BoardContent {
    BoardContent::Columns {
        columns: ["To Do", "Done"]
            .into_iter()
            .map(|name| ColumnView {
                name: name.to_owned(),
                count: "0".to_owned(),
                count_quiet: false,
                cards: Vec::new(),
                drop_line: None,
            })
            .collect(),
        empty: Some(line),
        end: None,
        added: None,
        no_match: None,
        movable,
    }
}

pub(super) fn drawn(keys: &[&str]) -> Vec<(String, Vec<String>)> {
    named_columns(&[("To Do", keys), ("Done", &[])])
}

pub(super) fn load_of(cmds: &[Cmd]) -> (String, u64) {
    match cmds
        .iter()
        .filter(|cmd| {
            !matches!(
                cmd,
                Cmd::StopIssues { .. } | Cmd::StopList { .. } | Cmd::ListPage { .. }
            )
        })
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            Cmd::LoadBoard {
                project,
                generation,
                ..
            },
        ] => (project.clone(), *generation),
        other => panic!("expected one board load, got {} commands", other.len()),
    }
}

pub(super) fn show(model: &mut AppModel, view: ViewKind) -> Vec<Cmd> {
    send(model, Intent::ShowView { view })
}

pub(super) fn show_board(model: &mut AppModel) -> u64 {
    load_of(&show(model, ViewKind::Board)).1
}

pub(super) fn retry(model: &mut AppModel) -> Vec<Cmd> {
    send(model, Intent::Board(BoardIntent::Retry))
}

pub(super) fn refresh(model: &mut AppModel) -> Vec<Cmd> {
    send(model, Intent::Refresh)
}

pub(super) fn open_card(model: &mut AppModel, key: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::Board(BoardIntent::OpenCard {
            key: key.to_owned(),
        }),
    )
}

pub(super) fn listed(model: &mut AppModel, project: &str, generation: u64, line: BoardLine) {
    listed_of(model, project, generation, &[line]);
}

pub(super) fn listed_of(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    boards: &[BoardLine],
) {
    let choice = model.board_choices.get(project).copied();
    let cmds = model.update(Msg::BoardListed {
        epoch: model.epoch,
        project: project.to_owned(),
        generation,
        boards: boards.to_vec(),
        chosen: chosen(boards, choice).cloned(),
    });
    assert!(cmds.is_empty());
}

pub(super) fn sprint_read(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    board: u64,
    sprint: Option<ShownSprint>,
) {
    let cmds = model.update(Msg::BoardSprintRead {
        epoch: model.epoch,
        project: project.to_owned(),
        generation,
        board,
        sprint,
    });
    assert!(cmds.is_empty());
}

pub(super) fn pending_page(
    model: &AppModel,
    project: &str,
    board: u64,
    list: ListId,
) -> Option<(u64, Option<String>)> {
    let kept = model.board_memories.get(project)?.list(board, list)?;
    let chain = kept.restart.as_ref().unwrap_or(&kept.shown);
    match &chain.phase {
        Phase::Running { token, .. } => Some((chain.generation, token.clone())),
        _ => None,
    }
}

pub(super) fn more_of(kept: &KeptList<BoardQuery>) -> Option<String> {
    matches!(kept.shown.phase, Phase::CutOff { .. }).then(|| "more".to_owned())
}

pub(super) fn deliver_page(
    model: &mut AppModel,
    at: (&str, u64, ListId),
    asked: u64,
    rows: Vec<IssueRow>,
) -> Vec<Cmd> {
    deliver_more(model, at, asked, (rows, None))
}

pub(super) fn deliver_more(
    model: &mut AppModel,
    (project, board, list): (&str, u64, ListId),
    asked: u64,
    page: (Vec<IssueRow>, Option<String>),
) -> Vec<Cmd> {
    let Some((generation, token)) = pending_page(model, project, board, list) else {
        return Vec::new();
    };
    model.update(Msg::ListPage {
        epoch: model.epoch,
        project: project.to_owned(),
        list,
        generation,
        asked,
        token,
        result: Ok(page),
    })
}

fn board_answer_lands(
    model: &AppModel,
    project: &str,
    board: Option<u64>,
    generation: u64,
) -> bool {
    let Some(load) = model.board.as_ref().filter(|load| load.project == project) else {
        return false;
    };
    let mut loads = load.loads.clone();
    landing(
        load.full,
        &mut loads,
        load.shown.as_ref(),
        board,
        generation,
    )
    .is_some_and(|landed| landed.current)
}

pub(super) fn answer_of(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    board: Option<u64>,
    result: Result<BoardResult, JiraError>,
) -> Vec<Cmd> {
    let lands = board_answer_lands(model, project, board, generation);
    let failed = result.is_err();
    let (answer, page) = match result {
        Ok(BoardResult::NoSprint(line)) => (Ok(BoardAnswer::NoSprint(line)), (Vec::new(), None)),
        Ok(BoardResult::Cards(cards)) => {
            let query = cards.kept.shown.query.clone();
            let rows = cards.kept.shown.rows.rows().to_vec();
            let page = (rows, more_of(&cards.kept));
            (
                Ok(BoardAnswer::Cards(cards.head, Some(Box::new(query)))),
                page,
            )
        }
        Err(error) => (Err(error), (Vec::new(), None)),
    };
    let cards_of = match &answer {
        Ok(BoardAnswer::Cards(head, _)) => Some(head.line.id),
        _ => None,
    };
    let mut cmds = model.update(Msg::BoardLoaded {
        epoch: model.epoch,
        project: project.to_owned(),
        generation,
        board,
        result: answer,
    });
    if let (true, Some(id)) = (lands, cards_of) {
        cmds.retain(|cmd| !matches!(cmd, Cmd::ListPage { .. }));
        let at = (project, id, ListId::Board);
        cmds.extend(deliver_more(model, at, generation, page));
    }
    if lands && failed {
        reread_pages(model, project, generation);
    }
    cmds
}

fn reread_pages(model: &mut AppModel, project: &str, asked: u64) {
    let held: Vec<(u64, Vec<IssueRow>)> = model
        .board_memories
        .get(project)
        .map(|memory| {
            memory
                .kept
                .iter()
                .filter_map(|(board, result)| match result {
                    BoardResult::Cards(cards) => {
                        Some((*board, cards.kept.shown.rows.rows().to_vec()))
                    }
                    BoardResult::NoSprint(_) => None,
                })
                .collect()
        })
        .unwrap_or_default();
    for (board, rows) in held {
        deliver_page(model, (project, board, ListId::Board), asked, rows);
    }
}

pub(super) fn counts_loud(mut content: BoardContent) -> BoardContent {
    if let BoardContent::Columns { columns, .. } = &mut content {
        for column in columns {
            column.count_quiet = false;
        }
    }
    content
}

pub(super) fn no_board_of(model: &mut AppModel, project: &str, generation: u64) -> Vec<Cmd> {
    model.update(Msg::BoardLoaded {
        epoch: model.epoch,
        project: project.to_owned(),
        generation,
        board: None,
        result: Ok(BoardAnswer::NoBoard),
    })
}

pub(super) fn answer_kind(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    kind: Option<BoardResult>,
) {
    match kind {
        Some(result) => loaded(model, project, generation, Ok(result)),
        None => {
            no_board_of(model, project, generation);
        }
    }
}

pub(super) fn loaded(
    model: &mut AppModel,
    project: &str,
    generation: u64,
    result: Result<BoardResult, JiraError>,
) {
    let held = model.board.as_ref();
    let board = match &result {
        Ok(answer) => Some(answer.line().id),
        Err(_) => held.and_then(|load| {
            let asked: Vec<u64> = load
                .loads
                .iter()
                .filter(|(_, asked)| **asked == generation)
                .map(|(board, _)| *board)
                .collect();
            assert!(asked.len() <= 1, "name the failed board: {asked:?}");
            asked.first().copied()
        }),
    };
    if let Ok(answer) = &result
        && held.is_some_and(|load| {
            load.full == Some(generation) && load.loads.get(&answer.line().id) != Some(&generation)
        })
    {
        listed(model, project, generation, answer.line().clone());
    }
    answer_of(model, project, generation, board, result);
}

fn every_late_answer(model: &mut AppModel, project: &str, generation: u64) {
    listed(model, project, generation, line(9, BoardKind::Scrum));
    sprint_read(model, project, generation, 9, None);
    loaded(model, project, generation, Ok(cards(9, &["Z-9"])));
    loaded(model, project, generation, Err(server_error()));
    answer_of(model, project, generation, None, Err(server_error()));
    answer_of(model, project, generation, Some(9), Ok(cards(9, &["Z-9"])));
    answer_of(model, project, generation, Some(1), Err(server_error()));
}

pub(super) fn model_in(state: In) -> (AppModel, u64) {
    let mut model = model();
    let mut generation = show_board(&mut model);
    match state {
        In::Loading => return (model, generation),
        In::Failed => {
            loaded(&mut model, "A", generation, Err(server_error()));
            return (model, generation);
        }
        In::Kept | In::Refreshing | In::RefreshFailed => {
            loaded(&mut model, "A", generation, Ok(cards(1, &["A-1"])));
        }
    }
    if state != In::Kept {
        generation = load_of(&refresh(&mut model)).1;
    }
    if state == In::RefreshFailed {
        loaded(&mut model, "A", generation, Err(server_error()));
    }
    (model, generation)
}

pub(super) fn board(model: &AppModel) -> BoardView {
    board_of(&model.snapshot()).cloned().unwrap()
}

pub(super) fn content(model: &AppModel) -> BoardContent {
    board(model).content
}

pub(super) fn columns(model: &AppModel) -> Vec<(String, Vec<String>)> {
    board_columns(&content(model))
}

pub(super) fn header_line(model: &AppModel) -> Option<String> {
    board_line_of(&model.snapshot())
}

pub(super) fn sync(model: &AppModel) -> Option<Indicator> {
    main(model).header.unwrap().sync
}

#[derive(Debug, PartialEq)]
struct Shown {
    body: Body,
    banner: Option<String>,
    line: Option<String>,
    sync: Option<Indicator>,
}

#[derive(Debug, PartialEq)]
enum Body {
    Skeleton,
    Cards(Vec<(String, Vec<String>)>),
    Failed(String),
}

fn shown(model: &AppModel) -> Shown {
    let view = board(model);
    let body = match view.content {
        BoardContent::Loading => Body::Skeleton,
        BoardContent::Failed(line) => Body::Failed(line),
        content @ BoardContent::Columns { .. } => Body::Cards(board_columns(&content)),
        other => panic!("unexpected board content {other:?}"),
    };
    Shown {
        body,
        banner: view.banner,
        line: header_line(model),
        sync: sync(model),
    }
}

fn skeleton() -> Shown {
    Shown {
        body: Body::Skeleton,
        banner: None,
        line: None,
        sync: Some(Indicator::Refreshing),
    }
}

fn kept_refreshing() -> Shown {
    Shown {
        body: Body::Cards(drawn(&["A-1"])),
        banner: None,
        line: Some(line_text(1, "Kanban")),
        sync: Some(Indicator::Refreshing),
    }
}

fn expected(state: In) -> Shown {
    match state {
        In::Loading => skeleton(),
        In::Kept => Shown {
            sync: Some(Indicator::Updated),
            ..kept_refreshing()
        },
        In::Failed => Shown {
            body: Body::Failed(failure_line(503)),
            sync: Some(Indicator::RefreshFailed),
            ..skeleton()
        },
        In::Refreshing => kept_refreshing(),
        In::RefreshFailed => Shown {
            banner: Some(failure_line(503)),
            sync: Some(Indicator::RefreshFailed),
            ..kept_refreshing()
        },
    }
}

#[test]
fn each_board_state_draws_its_body_board_line_and_indicator() {
    for state in EVERY_STATE {
        let (model, _) = model_in(state);

        assert_eq!(shown(&model), expected(state), "{state:?}");
        assert_eq!(board(&model).project_key, "A");
        assert_eq!(main(&model).view, ViewKind::Board);
        assert!(main(&model).issues.is_none() && main(&model).epics.is_none());
    }
}

#[test]
fn opening_board_for_the_first_time_asks_for_one_load_of_the_current_project() {
    let mut model = model();
    assert!(retry(&mut model).is_empty());
    assert!(open_card(&mut model, "A-1").is_empty());
    assert_eq!(main(&model).board, None);

    let cmds = show(&mut model, ViewKind::Board);

    assert_eq!(load_of(&cmds).0, "A");
    assert_eq!(shown(&model), skeleton());
}

#[test]
fn opening_board_while_it_shows_sends_nothing_in_any_state() {
    for state in EVERY_STATE {
        let (mut model, _) = model_in(state);
        let before = model.snapshot();

        let cmds = show(&mut model, ViewKind::Board);

        assert!(cmds.is_empty(), "{state:?}");
        assert_eq!(model.snapshot(), before, "{state:?}");
    }
}

#[test]
fn choosing_the_current_project_sends_nothing_in_any_state() {
    for state in EVERY_STATE {
        let (mut model, _) = model_in(state);
        let before = model.snapshot();

        select(&mut model, "A");

        assert_eq!(model.snapshot(), before, "{state:?}");
    }
}

#[test]
fn try_again_does_nothing_where_no_failure_message_shows() {
    for state in [In::Loading, In::Kept, In::Refreshing] {
        let (mut model, _) = model_in(state);
        let before = model.snapshot();

        let cmds = retry(&mut model);

        assert!(cmds.is_empty(), "{state:?}");
        assert_eq!(model.snapshot(), before, "{state:?}");
    }
}

#[test]
fn refresh_during_a_first_load_sends_nothing_and_the_load_still_lands() {
    let (mut model, generation) = model_in(In::Loading);
    let before = model.snapshot();

    let cmds = refresh(&mut model);

    assert!(cmds.is_empty());
    assert_eq!(model.snapshot(), before);
    loaded(&mut model, "A", generation, Ok(cards(1, &["A-1"])));
    assert_eq!(shown(&model), expected(In::Kept));
}

#[test]
fn refresh_of_a_drawn_result_keeps_it_while_one_new_load_runs() {
    let (mut model, first) = model_in(In::Kept);

    let (project, generation) = load_of(&refresh(&mut model));

    assert_eq!(project, "A");
    assert_ne!(generation, first);
    assert_eq!(shown(&model), kept_refreshing());
}

#[test]
fn a_second_refresh_drops_the_answers_of_the_first() {
    let (mut model, first) = model_in(In::Refreshing);
    let second = load_of(&refresh(&mut model)).1;
    assert_ne!(second, first);

    every_late_answer(&mut model, "A", first);

    assert_eq!(shown(&model), kept_refreshing());
    loaded(&mut model, "A", second, Ok(cards(1, &["A-2"])));
    assert_eq!(columns(&model), drawn(&["A-2"]));
    assert_eq!(sync(&model), Some(Indicator::Updated));
    every_late_answer(&mut model, "A", first);
    assert_eq!(columns(&model), drawn(&["A-2"]));
    assert_eq!(header_line(&model), Some(line_text(1, "Kanban")));
}

#[test]
fn try_again_after_a_failed_first_load_reads_again_under_the_skeleton() {
    for again in [retry, refresh] {
        for succeeds in [true, false] {
            let (mut model, first) = model_in(In::Failed);

            let (project, generation) = load_of(&again(&mut model));

            assert_eq!(project, "A");
            assert_ne!(generation, first);
            assert_eq!(shown(&model), skeleton());
            if succeeds {
                loaded(&mut model, "A", generation, Ok(cards(1, &["A-1"])));
                assert_eq!(shown(&model), expected(In::Kept));
            } else {
                loaded(&mut model, "A", generation, Err(server_error()));
                assert_eq!(shown(&model), expected(In::Failed));
            }
        }
    }
}

#[test]
fn try_again_after_a_failed_refresh_keeps_the_result_drawn_and_drops_the_message() {
    for again in [retry, refresh] {
        for succeeds in [true, false] {
            let (mut model, first) = model_in(In::RefreshFailed);

            let generation = load_of(&again(&mut model)).1;

            assert_ne!(generation, first);
            assert_eq!(shown(&model), kept_refreshing());
            if succeeds {
                loaded(&mut model, "A", generation, Ok(cards(1, &["A-2"])));
                assert_eq!(columns(&model), drawn(&["A-2"]));
                assert_eq!(board(&model).banner, None);
                assert_eq!(sync(&model), Some(Indicator::Updated));
            } else {
                loaded(&mut model, "A", generation, Err(server_error()));
                assert_eq!(shown(&model), expected(In::RefreshFailed));
            }
        }
    }
}

#[test]
fn a_first_load_draws_each_kind_of_result_whole_and_reads_updated() {
    let empty = empty_columns(copy::BOARD_EMPTY.to_owned(), true);
    for (result, drawn_as, drawn_line) in [
        (Some(cards(1, &[])), empty, Some(line_text(1, "Kanban"))),
        (NO_BOARD, BoardContent::NoBoard, None),
        (
            Some(BoardResult::NoSprint(line(2, BoardKind::Scrum))),
            BoardContent::NoSprint,
            Some(line_text(2, "Scrum")),
        ),
    ] {
        let (mut model, generation) = model_in(In::Loading);

        answer_kind(&mut model, "A", generation, result);

        assert_eq!(content(&model), drawn_as);
        assert_eq!(board(&model).banner, None);
        assert_eq!(header_line(&model), drawn_line);
        assert_eq!(sync(&model), Some(Indicator::Updated));
    }
}

#[test]
fn the_board_line_shows_from_the_list_answer_and_stays_over_a_failed_first_load() {
    for (kind, text) in [(BoardKind::Kanban, "Kanban"), (BoardKind::Simple, "Kanban")] {
        let (mut model, generation) = model_in(In::Loading);
        assert_eq!(header_line(&model), None);

        listed(&mut model, "A", generation, line(4, kind));

        assert_eq!(content(&model), BoardContent::Loading);
        assert_eq!(header_line(&model), Some(line_text(4, text)));
        loaded(&mut model, "A", generation, Err(server_error()));
        assert_eq!(content(&model), BoardContent::Failed(failure_line(503)));
        assert_eq!(header_line(&model), Some(line_text(4, text)));
    }
}

#[test]
fn a_refresh_replaces_the_kept_result_whole_when_its_kind_changes() {
    let shown = |model: &AppModel| {
        let mut page = board(model);
        if let Some(bar) = &mut page.bar {
            bar.filters.text.revision = 0;
            bar.count_quiet = false;
        }
        page.content = counts_loud(page.content);
        (page, header_line(model))
    };
    let kinds = || {
        [
            Some(cards(1, &["A-1"])),
            Some(cards(3, &["A-3"])),
            Some(BoardResult::NoSprint(line(2, BoardKind::Scrum))),
            NO_BOARD,
        ]
    };
    for before in kinds() {
        for after in kinds() {
            let mut fresh = model();
            let generation = show_board(&mut fresh);
            answer_kind(&mut fresh, "A", generation, after.clone());
            let wanted = shown(&fresh);
            let (mut model, first) = model_in(In::Loading);
            answer_kind(&mut model, "A", first, before.clone());
            let generation = load_of(&refresh(&mut model)).1;

            answer_kind(&mut model, "A", generation, after.clone());

            assert_eq!(shown(&model), wanted, "{before:?}");
            assert_eq!(sync(&model), Some(Indicator::Updated));
            show(&mut model, ViewKind::Issues);
            show(&mut model, ViewKind::Board);
            assert_eq!(shown(&model), wanted, "{before:?}");
        }
    }
}

#[test]
fn a_failed_refresh_keeps_each_kind_of_result_and_its_board_line() {
    for kept in [
        Some(cards(1, &["A-1"])),
        Some(cards(1, &[])),
        Some(BoardResult::NoSprint(line(2, BoardKind::Scrum))),
        NO_BOARD,
    ] {
        let mut model = model();
        let generation = show_board(&mut model);
        answer_kind(&mut model, "A", generation, kept.clone());
        let before = (content(&model), header_line(&model));
        let generation = load_of(&refresh(&mut model)).1;

        let shown = |model: &AppModel| (counts_loud(content(model)), header_line(model));
        listed(&mut model, "A", generation, line(7, BoardKind::Kanban));
        assert_eq!(shown(&model), before, "{kept:?}");
        answer_of(&mut model, "A", generation, Some(7), Err(server_error()));

        assert_eq!(shown(&model), before, "{kept:?}");
        assert_eq!(board(&model).banner, Some(failure_line(503)));
        assert_eq!(sync(&model), Some(Indicator::RefreshFailed));
    }
}

#[test]
fn leaving_during_a_first_load_drops_its_answers_and_keeps_no_result() {
    for away in [ViewKind::Issues, ViewKind::Epics] {
        let (mut model, generation) = model_in(In::Loading);
        listed(&mut model, "A", generation, line(1, BoardKind::Kanban));

        show(&mut model, away);
        let left = model.snapshot();
        every_late_answer(&mut model, "A", generation);

        assert_eq!(model.snapshot(), left);
        assert_eq!(main(&model).board, None);
        let again = show_board(&mut model);
        assert_ne!(again, generation);
        let held = Shown {
            line: Some(line_text(1, "Kanban")),
            ..skeleton()
        };
        assert_eq!(shown(&model), held);
        every_late_answer(&mut model, "A", generation);
        assert_eq!(shown(&model), held);
    }
}

#[test]
fn a_revisit_shows_what_was_kept_in_the_same_step_and_refreshes_it() {
    for left_in in [In::Kept, In::Refreshing, In::RefreshFailed] {
        for away in [ViewKind::Issues, ViewKind::Epics] {
            let (mut model, generation) = model_in(left_in);

            show(&mut model, away);
            every_late_answer(&mut model, "A", generation);
            assert_eq!(main(&model).board, None);
            let (project, again) = load_of(&show(&mut model, ViewKind::Board));

            assert_eq!(project, "A");
            assert_ne!(again, generation);
            assert_eq!(shown(&model), kept_refreshing(), "{left_in:?} {away:?}");
        }
    }
}

#[test]
fn a_revisit_of_a_result_with_no_card_shows_it_with_no_skeleton() {
    for kept in [
        Some(BoardResult::NoSprint(line(2, BoardKind::Scrum))),
        NO_BOARD,
        Some(cards(1, &[])),
    ] {
        let (mut model, generation) = model_in(In::Loading);
        answer_kind(&mut model, "A", generation, kept);
        let before = (content(&model), header_line(&model));
        show(&mut model, ViewKind::Issues);

        show(&mut model, ViewKind::Board);

        assert_ne!(before.0, BoardContent::Loading);
        assert_eq!((counts_loud(content(&model)), header_line(&model)), before);
        assert_eq!(sync(&model), Some(Indicator::Refreshing));
    }
}

#[test]
fn a_view_whose_only_load_failed_reopens_under_the_skeleton() {
    let (mut model, generation) = model_in(In::Failed);
    show(&mut model, ViewKind::Issues);

    let again = show_board(&mut model);

    assert_ne!(again, generation);
    assert_eq!(shown(&model), skeleton());
}

#[test]
fn leaving_board_closes_the_pane_a_card_opened() {
    let (mut model, _) = model_in(In::Kept);
    open_card(&mut model, "A-1");
    assert!(main(&model).pane.is_some() && main(&model).nav.is_some());

    show(&mut model, ViewKind::Issues);

    assert_eq!(main(&model).pane, None);
    assert_eq!(main(&model).nav, None);
    show(&mut model, ViewKind::Board);
    assert_eq!(main(&model).pane, None);
    assert_eq!(main(&model).nav, None);
}

#[test]
fn switching_project_shows_nothing_of_the_prior_board_and_drops_its_late_answers() {
    for state in EVERY_STATE {
        let (mut model, of_a) = model_in(state);
        if state == In::Kept {
            open_card(&mut model, "A-1");
        }

        let cmds = send(
            &mut model,
            Intent::SelectProject {
                key: "B".to_owned(),
            },
        );

        let of_b = cmds
            .iter()
            .find_map(|cmd| match cmd {
                Cmd::LoadBoard {
                    project,
                    generation,
                    ..
                } if project == "B" => Some(*generation),
                _ => None,
            })
            .unwrap();
        assert_eq!(board(&model).project_key, "B", "{state:?}");
        assert_eq!(shown(&model), skeleton(), "{state:?}");
        assert_eq!(main(&model).pane, None);
        let switched = model.snapshot();
        every_late_answer(&mut model, "A", of_a);
        assert_eq!(model.snapshot(), switched, "{state:?}");
        loaded(&mut model, "B", of_b, Err(server_error()));
        assert_eq!(content(&model), BoardContent::Failed(failure_line(503)));
        assert_eq!(header_line(&model), None);

        select(&mut model, "A");

        let wanted = match state {
            In::Loading | In::Failed => skeleton(),
            In::Kept | In::Refreshing | In::RefreshFailed => kept_refreshing(),
        };
        assert_eq!(shown(&model), wanted, "{state:?}");
    }
}

#[test]
fn switching_to_a_project_with_a_kept_board_shows_that_board_at_once() {
    let (mut model, _) = model_in(In::Kept);
    select(&mut model, "B");
    let of_b = model.board.as_ref().unwrap().full.unwrap();
    loaded(&mut model, "B", of_b, Ok(cards(2, &["B-1"])));
    select(&mut model, "A");

    select(&mut model, "B");

    assert_eq!(board(&model).project_key, "B");
    assert_eq!(columns(&model), drawn(&["B-1"]));
    assert_eq!(header_line(&model), Some(line_text(2, "Kanban")));
    assert_eq!(sync(&model), Some(Indicator::Refreshing));
}

#[test]
fn an_answer_of_another_session_changes_nothing() {
    let (mut model, generation) = model_in(In::Loading);
    let before = model.snapshot();
    let epoch = model.epoch + 1;

    model.update(Msg::BoardListed {
        epoch,
        project: "A".to_owned(),
        generation,
        boards: vec![line(1, BoardKind::Kanban)],
        chosen: Some(line(1, BoardKind::Kanban)),
    });
    model.update(Msg::BoardSprintRead {
        epoch,
        project: "A".to_owned(),
        generation,
        board: 1,
        sprint: None,
    });
    let head = match cards(1, &["A-1"]) {
        BoardResult::Cards(held) => held.head,
        BoardResult::NoSprint(_) => unreachable!("cards holds cards"),
    };
    for result in [
        Ok(BoardAnswer::Cards(head, None)),
        Err(JiraError::status(401, Vec::new())),
    ] {
        model.update(Msg::BoardLoaded {
            epoch,
            project: "A".to_owned(),
            generation,
            board: Some(1),
            result,
        });
    }

    assert_eq!(model.snapshot(), before);
}

#[test]
fn a_401_on_a_board_load_signs_out_and_keeps_no_board() {
    for state in [In::Loading, In::Refreshing] {
        let (mut model, generation) = model_in(state);

        loaded(
            &mut model,
            "A",
            generation,
            Err(JiraError::status(401, Vec::new())),
        );

        assert!(
            matches!(model.snapshot().screen, Screen::SignIn(_)),
            "{state:?}"
        );
        sign_in(&mut model);
        show_board(&mut model);
        assert_eq!(shown(&model), skeleton(), "{state:?}");
    }
}

#[test]
fn sign_out_drops_the_kept_board() {
    let (mut model, generation) = model_in(In::Refreshing);

    send(&mut model, Intent::SignOut);
    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
    every_late_answer(&mut model, "A", generation);
    sign_in(&mut model);
    show_board(&mut model);

    assert_eq!(shown(&model), skeleton());
}

#[test]
fn the_board_line_and_the_board_indicator_leave_with_the_board_view() {
    for state in EVERY_STATE {
        let (mut model, _) = model_in(state);

        show(&mut model, ViewKind::Issues);
        let issues = main(&model);
        let header = issues.header.unwrap();
        assert_eq!((header.board_line, header.sync), (None, None), "{state:?}");
        assert_eq!(issues.board, None);

        show(&mut model, ViewKind::Epics);
        let epics = main(&model);
        assert_eq!(epics.header.unwrap().board_line, None, "{state:?}");
        assert_eq!(epics.board, None);
    }
}

#[test]
fn arrow_and_highlight_intents_change_nothing_in_board() {
    for open in [false, true] {
        let (mut model, _) = model_in(In::Kept);
        if open {
            open_card(&mut model, "A-1");
        }
        let before = model.snapshot();

        for intent in [
            Intent::HighlightNext,
            Intent::HighlightPrevious,
            Intent::OpenHighlighted,
        ] {
            let cmds = send(&mut model, intent.clone());

            assert!(cmds.is_empty(), "{intent:?}");
            assert_eq!(model.snapshot(), before, "{intent:?}");
        }
    }
}

#[test]
fn a_card_opens_only_where_the_board_draws_it() {
    for state in EVERY_STATE {
        let (mut model, _) = model_in(state);

        let missing = open_card(&mut model, "A-2");
        assert!(missing.is_empty(), "{state:?}");
        assert_eq!(main(&model).pane, None);
        open_card(&mut model, "A-1");

        let draws = matches!(state, In::Kept | In::Refreshing | In::RefreshFailed);
        assert_eq!(main(&model).pane.is_some(), draws, "{state:?}");
    }
}

#[test]
fn a_load_that_replaces_the_result_leaves_the_open_pane_and_reads_nothing() {
    let (mut model, _) = model_in(In::Kept);
    open_card(&mut model, "A-1");
    let pane = main(&model).pane;
    let generation = load_of(&refresh(&mut model)).1;

    loaded(&mut model, "A", generation, Ok(cards(1, &["A-2"])));

    assert_eq!(columns(&model), drawn(&["A-2"]));
    assert_eq!(main(&model).pane, pane);
}

fn cut_off_cards(rows: usize) -> BoardResult {
    let BoardResult::Cards(mut held) = cards(1, &[]) else {
        unreachable!("cards holds cards")
    };
    let rows = crate::test_rows::to_do_rows(0, rows);
    held.kept = landed_list(held.kept.shown.query.clone(), rows, true);
    BoardResult::Cards(held)
}

fn to_do_count(model: &AppModel) -> String {
    match content(model) {
        BoardContent::Columns { columns, .. } => columns[0].count.clone(),
        other => panic!("expected columns, got {other:?}"),
    }
}

#[test]
fn a_list_cut_off_at_the_run_limit_counts_open_and_a_list_that_ended_counts_whole() {
    let (mut model, generation) = model_in(In::Loading);
    loaded(&mut model, "A", generation, Ok(cut_off_cards(1000)));
    assert_eq!(to_do_count(&model), "1,000+");
    assert_eq!(
        board(&model).bar.unwrap().count.as_deref(),
        Some("1,000+ issues")
    );

    let (mut model, generation) = model_in(In::Loading);
    loaded(&mut model, "A", generation, Ok(cards(1, &["A-1", "A-2"])));
    assert_eq!(to_do_count(&model), "2");
    assert_eq!(
        board(&model).bar.unwrap().count.as_deref(),
        Some("2 issues")
    );
}

#[test]
fn a_refresh_draws_the_counts_quiet_until_its_list_lands() {
    let (mut model, _) = model_in(In::Kept);
    let quiet = |model: &AppModel| match content(model) {
        BoardContent::Columns { columns, .. } => columns.iter().all(|column| column.count_quiet),
        other => panic!("expected columns, got {other:?}"),
    };
    assert!(!quiet(&model));

    let generation = load_of(&refresh(&mut model)).1;
    assert!(quiet(&model));

    loaded(&mut model, "A", generation, Ok(cards(1, &["A-1", "A-2"])));
    assert!(!quiet(&model));
    assert_eq!(columns(&model), drawn(&["A-1", "A-2"]));
}
