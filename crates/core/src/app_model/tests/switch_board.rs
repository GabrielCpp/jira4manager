use std::collections::BTreeMap;

use super::board::{
    EVERY_STATE, In, answer_of, board, cards, columns, content, counts_loud, drawn, header_line,
    line, line_text, listed, listed_of, load_of, no_board_of, open_card, refresh, retry, show,
    show_board, sprint_read, sync,
};
use super::{failure_line, main, model, select, send, server_error};
use crate::app_model::{AppModel, Cmd};
use crate::config_store::Config;
use crate::copy;
use crate::snapshot::{BoardContent, BoardIntent, BoardPickerView, Indicator, Intent, ViewKind};
use crate::state::board::{BoardKind, BoardLine, BoardRead, ShownSprint};

fn squad() -> Vec<BoardLine> {
    vec![
        line(1, BoardKind::Kanban),
        line(2, BoardKind::Kanban),
        line(3, BoardKind::Scrum),
    ]
}

fn pick(model: &mut AppModel, board: u64) -> Vec<Cmd> {
    send(model, Intent::Board(BoardIntent::Choose { board }))
}

fn picker_intent(model: &mut AppModel, intent: BoardIntent) -> Vec<Cmd> {
    send(model, Intent::Board(intent))
}

fn board_load(cmds: &[Cmd]) -> (BoardRead, u64) {
    let loads: Vec<(BoardRead, u64)> = cmds
        .iter()
        .filter_map(|cmd| match cmd {
            Cmd::LoadBoard {
                generation, read, ..
            } => Some((read.clone(), *generation)),
            _ => None,
        })
        .collect();
    match loads.as_slice() {
        [load] => load.clone(),
        other => panic!("expected one board load, got {}", other.len()),
    }
}

fn picked(model: &mut AppModel, board: u64) -> u64 {
    let (read, generation) = board_load(&pick(model, board));
    assert!(matches!(read, BoardRead::Board(line) if line.id == board));
    generation
}

fn picker(model: &AppModel) -> Option<BoardPickerView> {
    main(model).header.unwrap().board_line?.picker
}

fn open_row(model: &AppModel) -> Option<u64> {
    picker(model).and_then(|picker| picker.focused)
}

fn listed_ids(model: &AppModel) -> Vec<(u64, bool)> {
    picker(model)
        .map(|picker| {
            picker
                .rows
                .iter()
                .map(|row| (row.id, row.current))
                .collect()
        })
        .unwrap_or_default()
}

fn squad_in(state: In) -> (AppModel, u64) {
    let mut model = model();
    let mut generation = show_board(&mut model);
    listed_of(&mut model, "A", generation, &squad());
    match state {
        In::Loading => return (model, generation),
        In::Failed => {
            answer_of(&mut model, "A", generation, Some(1), Err(server_error()));
            return (model, generation);
        }
        In::Kept | In::Refreshing | In::RefreshFailed => {
            answer_of(&mut model, "A", generation, Some(1), Ok(cards(1, &["A-1"])));
        }
    }
    if state != In::Kept {
        generation = load_of(&refresh(&mut model)).1;
        listed_of(&mut model, "A", generation, &squad());
    }
    if state == In::RefreshFailed {
        answer_of(&mut model, "A", generation, Some(1), Err(server_error()));
    }
    (model, generation)
}

#[test]
fn a_full_load_asks_with_the_remembered_board_and_a_switch_reads_the_board_alone() {
    let mut model = model();
    model.board_choices.insert("A".to_owned(), 2);

    let (read, generation) = board_load(&show(&mut model, ViewKind::Board));
    assert_eq!(read, BoardRead::Full { choice: Some(2) });
    listed_of(&mut model, "A", generation, &squad());

    assert_eq!(listed_ids(&model), [(1, false), (2, true), (3, false)]);
    let (read, _) = board_load(&pick(&mut model, 3));
    assert_eq!(read, BoardRead::Board(line(3, BoardKind::Scrum)));
}

#[test]
fn the_picker_shows_for_several_boards_in_every_view_state() {
    for state in EVERY_STATE {
        let (model, _) = squad_in(state);

        assert_eq!(
            header_line(&model),
            Some(line_text(1, "Kanban")),
            "{state:?}"
        );
        let picker = picker(&model).unwrap();
        assert!(!picker.open && picker.focused.is_none(), "{state:?}");
        let labels: Vec<&str> = picker.rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Team 1 \u{b7} Kanban",
                "Team 2 \u{b7} Kanban",
                "Team 3 \u{b7} Scrum"
            ]
        );
    }
}

#[test]
fn the_picker_intents_do_nothing_without_a_picker() {
    for boards in [None, Some(vec![line(1, BoardKind::Kanban)])] {
        let mut model = model();
        let generation = show_board(&mut model);
        if let Some(boards) = &boards {
            listed_of(&mut model, "A", generation, boards);
        }
        let before = model.snapshot();

        for intent in [
            BoardIntent::OpenPicker,
            BoardIntent::MovePicker { down: true },
            BoardIntent::ChooseFocused,
            BoardIntent::Choose { board: 1 },
            BoardIntent::Choose { board: 2 },
            BoardIntent::ClosePicker,
        ] {
            let cmds = picker_intent(&mut model, intent.clone());

            assert!(cmds.is_empty(), "{intent:?}");
            assert_eq!(model.snapshot(), before, "{intent:?}");
        }
        assert_eq!(picker(&model), None);
    }
}

#[test]
fn a_closed_list_ignores_the_keys_of_an_open_one() {
    let (mut model, _) = squad_in(In::Kept);
    let before = model.snapshot();

    for intent in [
        BoardIntent::MovePicker { down: true },
        BoardIntent::MovePicker { down: false },
        BoardIntent::ChooseFocused,
        BoardIntent::ClosePicker,
        BoardIntent::Choose { board: 99 },
    ] {
        let cmds = picker_intent(&mut model, intent.clone());

        assert!(cmds.is_empty(), "{intent:?}");
        assert_eq!(model.snapshot(), before, "{intent:?}");
    }
}

#[test]
fn the_open_list_starts_on_the_shown_board_and_stops_at_both_ends() {
    for state in EVERY_STATE {
        let (mut model, _) = squad_in(state);
        let body = content(&model);

        assert!(picker_intent(&mut model, BoardIntent::OpenPicker).is_empty());
        assert!(picker(&model).unwrap().open);
        assert_eq!(open_row(&model), Some(1), "{state:?}");
        for (down, row) in [(false, 1), (true, 2), (true, 3), (true, 3), (false, 2)] {
            picker_intent(&mut model, BoardIntent::MovePicker { down });
            assert_eq!(open_row(&model), Some(row), "{state:?}");
        }
        assert!(picker_intent(&mut model, BoardIntent::ClosePicker).is_empty());

        assert!(!picker(&model).unwrap().open);
        assert_eq!(content(&model), body, "{state:?}");
    }
}

#[test]
fn the_list_opens_on_a_shown_board_listed_after_the_first() {
    let mut model = model();
    model.board_choices.insert("A".to_owned(), 3);
    let generation = show_board(&mut model);
    listed_of(&mut model, "A", generation, &squad());

    picker_intent(&mut model, BoardIntent::OpenPicker);

    assert_eq!(open_row(&model), Some(3));
}

#[test]
fn choosing_the_shown_board_closes_the_list_and_sends_nothing() {
    for state in EVERY_STATE {
        for choose in [BoardIntent::ChooseFocused, BoardIntent::Choose { board: 1 }] {
            let (mut model, _) = squad_in(state);
            model.session.as_mut().unwrap().persist = true;
            let before = model.snapshot();
            picker_intent(&mut model, BoardIntent::OpenPicker);

            let cmds = picker_intent(&mut model, choose);

            assert!(cmds.is_empty(), "{state:?}");
            assert_eq!(model.snapshot(), before, "{state:?}");
            assert!(model.board_choices.is_empty());
        }
    }
}

#[test]
fn a_pick_of_a_board_with_nothing_kept_replaces_the_view_with_its_skeleton() {
    for state in EVERY_STATE {
        let (mut model, _) = squad_in(state);
        picker_intent(&mut model, BoardIntent::OpenPicker);
        picker_intent(&mut model, BoardIntent::MovePicker { down: true });

        let cmds = picker_intent(&mut model, BoardIntent::ChooseFocused);

        assert_eq!(
            board_load(&cmds).0,
            BoardRead::Board(line(2, BoardKind::Kanban))
        );
        assert_eq!(content(&model), BoardContent::Loading, "{state:?}");
        assert_eq!(board(&model).banner, None);
        assert_eq!(header_line(&model), Some(line_text(2, "Kanban")));
        assert_eq!(listed_ids(&model), [(1, false), (2, true), (3, false)]);
        assert!(!picker(&model).unwrap().open);
        assert_eq!(sync(&model), Some(Indicator::Refreshing));
    }
}

#[test]
fn a_pick_of_a_kept_board_draws_it_at_once_and_reads_it_again() {
    for succeeds in [true, false] {
        let (mut model, _) = squad_in(In::Kept);
        let second = picked(&mut model, 2);
        answer_of(&mut model, "A", second, Some(2), Ok(cards(2, &["A-2"])));
        let first = picked(&mut model, 1);

        assert_eq!(columns(&model), drawn(&["A-1"]));
        assert_eq!(header_line(&model), Some(line_text(1, "Kanban")));
        assert_eq!(sync(&model), Some(Indicator::Refreshing));
        if succeeds {
            answer_of(&mut model, "A", first, Some(1), Ok(cards(1, &["A-9"])));
            assert_eq!(columns(&model), drawn(&["A-9"]));
            assert_eq!(sync(&model), Some(Indicator::Updated));
        } else {
            answer_of(&mut model, "A", first, Some(1), Err(server_error()));
            assert_eq!(columns(&model), drawn(&["A-1"]));
            assert_eq!(board(&model).banner, Some(failure_line(503)));
            assert_eq!(sync(&model), Some(Indicator::RefreshFailed));
        }
    }
}

#[test]
fn a_failed_switch_keeps_the_picker_and_try_again_reads_the_list_and_that_board() {
    let (mut model, _) = squad_in(In::Kept);
    let second = picked(&mut model, 2);
    answer_of(&mut model, "A", second, Some(2), Err(server_error()));

    assert_eq!(content(&model), BoardContent::Failed(failure_line(503)));
    assert_eq!(header_line(&model), Some(line_text(2, "Kanban")));
    assert_eq!(listed_ids(&model), [(1, false), (2, true), (3, false)]);
    let (read, again) = board_load(&retry(&mut model));
    assert_eq!(read, BoardRead::Full { choice: Some(2) });
    assert_eq!(content(&model), BoardContent::Loading);
    assert_eq!(listed_ids(&model), [(1, false), (2, true), (3, false)]);
    listed_of(&mut model, "A", again, &squad());
    answer_of(&mut model, "A", again, Some(2), Ok(cards(2, &["A-2"])));
    assert_eq!(columns(&model), drawn(&["A-2"]));
}

#[test]
fn a_left_boards_late_answer_changes_nothing_and_a_pick_back_shows_what_was_kept() {
    for state in [In::Loading, In::Refreshing] {
        let (mut model, left) = squad_in(state);
        picked(&mut model, 2);
        let before = model.snapshot();

        sprint_read(&mut model, "A", left, 1, None);
        answer_of(&mut model, "A", left, Some(1), Ok(cards(1, &["A-9"])));

        assert_eq!(model.snapshot(), before, "{state:?}");
        picked(&mut model, 1);
        match state {
            In::Loading => assert_eq!(content(&model), BoardContent::Loading),
            _ => assert_eq!(columns(&model), drawn(&["A-1"])),
        }
        assert_eq!(sync(&model), Some(Indicator::Refreshing));
    }
}

#[test]
fn a_left_boards_failure_shows_nowhere_and_keeps_what_was_there() {
    for state in [In::Loading, In::Refreshing] {
        let (mut model, left) = squad_in(state);
        picked(&mut model, 2);
        let before = model.snapshot();

        answer_of(&mut model, "A", left, Some(1), Err(server_error()));

        assert_eq!(model.snapshot(), before, "{state:?}");
        picked(&mut model, 1);
        assert_eq!(board(&model).banner, None);
        let body = match state {
            In::Loading => BoardContent::Loading,
            _ => content(&squad_in(In::Kept).0),
        };
        assert_eq!(counts_loud(content(&model)), body, "{state:?}");
    }
}

#[test]
fn an_older_load_of_a_board_picked_again_is_dropped() {
    let (mut model, _) = squad_in(In::Kept);
    let older = picked(&mut model, 2);
    picked(&mut model, 3);
    let newer = picked(&mut model, 2);

    answer_of(&mut model, "A", newer, Some(2), Ok(cards(2, &["A-2"])));
    answer_of(&mut model, "A", older, Some(2), Ok(cards(2, &["A-OLD"])));
    answer_of(&mut model, "A", older, Some(2), Err(server_error()));

    assert_eq!(columns(&model), drawn(&["A-2"]));
    assert_eq!(board(&model).banner, None);
    assert_eq!(sync(&model), Some(Indicator::Updated));
}

#[test]
fn an_answer_with_no_pending_load_changes_nothing_with_several_boards() {
    for state in [In::Kept, In::Failed, In::RefreshFailed] {
        let (mut model, answered) = squad_in(state);
        let before = model.snapshot();

        listed(&mut model, "A", answered, line(2, BoardKind::Kanban));
        sprint_read(&mut model, "A", answered, 1, None);
        for result in [Ok(cards(1, &["A-9"])), Err(server_error())] {
            answer_of(&mut model, "A", answered, Some(1), result);
        }
        no_board_of(&mut model, "A", answered);

        assert_eq!(model.snapshot(), before, "{state:?}");
    }
}

#[test]
fn the_sprint_joins_the_picker_label_while_the_first_load_still_runs() {
    let (mut model, _) = squad_in(In::Kept);
    let third = picked(&mut model, 3);
    let sprint = ShownSprint {
        id: 14,
        name: "Sprint 14".to_owned(),
        end: None,
    };
    assert_eq!(header_line(&model), Some(line_text(3, "Scrum")));

    sprint_read(&mut model, "A", third, 3, Some(sprint));

    let suffix = copy::sprint_suffix("Sprint 14");
    let labelled = format!("{}{suffix}", line_text(3, "Scrum"));
    assert_eq!(header_line(&model), Some(labelled.clone()));
    assert_eq!(content(&model), BoardContent::Loading);
    answer_of(&mut model, "A", third, Some(3), Err(server_error()));
    assert_eq!(header_line(&model), Some(labelled));
    picked(&mut model, 1);
    assert_eq!(header_line(&model), Some(line_text(1, "Kanban")));
}

#[test]
fn a_full_load_left_by_a_pick_changes_neither_its_list_nor_its_view() {
    let mut model = model();
    let generation = show_board(&mut model);
    listed_of(&mut model, "A", generation, &squad());
    answer_of(&mut model, "A", generation, Some(1), Ok(cards(1, &["A-1"])));
    let refreshing = load_of(&refresh(&mut model)).1;
    picked(&mut model, 2);
    let before = model.snapshot();

    listed_of(&mut model, "A", refreshing, &[line(9, BoardKind::Kanban)]);

    assert_eq!(model.snapshot(), before);
    answer_of(&mut model, "A", refreshing, Some(1), Ok(cards(1, &["A-8"])));
    assert_eq!(model.snapshot(), before);
    picked(&mut model, 1);
    assert_eq!(columns(&model), drawn(&["A-1"]));
    assert_eq!(listed_ids(&model), [(1, true), (2, false), (3, false)]);
}

#[test]
fn a_refresh_that_resolves_elsewhere_keeps_the_view_until_it_answers() {
    for succeeds in [true, false] {
        let (mut model, _) = squad_in(In::Kept);
        picker_intent(&mut model, BoardIntent::OpenPicker);
        let generation = load_of(&refresh(&mut model)).1;
        let rest = [line(2, BoardKind::Kanban), line(3, BoardKind::Scrum)];

        listed_of(&mut model, "A", generation, &rest);

        assert_eq!(columns(&model), drawn(&["A-1"]));
        assert_eq!(header_line(&model), Some(line_text(1, "Kanban")));
        assert_eq!(listed_ids(&model), [(1, true), (2, false), (3, false)]);
        if succeeds {
            answer_of(&mut model, "A", generation, Some(2), Ok(cards(2, &["A-2"])));
            assert_eq!(columns(&model), drawn(&["A-2"]));
            assert_eq!(header_line(&model), Some(line_text(2, "Kanban")));
            assert_eq!(listed_ids(&model), [(2, true), (3, false)]);
            assert_eq!(open_row(&model), Some(2));
        } else {
            answer_of(&mut model, "A", generation, Some(2), Err(server_error()));
            assert_eq!(columns(&model), drawn(&["A-1"]));
            assert_eq!(header_line(&model), Some(line_text(1, "Kanban")));
            assert_eq!(listed_ids(&model), [(1, true), (2, false), (3, false)]);
            assert_eq!(board(&model).banner, Some(failure_line(503)));
        }
    }
}

#[test]
fn an_open_list_closes_when_a_refresh_leaves_one_board() {
    let (mut model, _) = squad_in(In::Kept);
    picker_intent(&mut model, BoardIntent::OpenPicker);
    let generation = load_of(&refresh(&mut model)).1;
    listed_of(&mut model, "A", generation, &[line(1, BoardKind::Kanban)]);

    answer_of(&mut model, "A", generation, Some(1), Ok(cards(1, &["A-1"])));

    assert_eq!(picker(&model), None);
    assert_eq!(header_line(&model), Some(line_text(1, "Kanban")));
}

#[test]
fn a_failed_list_with_nothing_kept_shows_no_line_through_try_again() {
    let (mut model, _) = squad_in(In::Failed);
    let generation = load_of(&retry(&mut model)).1;
    answer_of(&mut model, "A", generation, None, Err(server_error()));

    assert_eq!(content(&model), BoardContent::Failed(failure_line(503)));
    assert_eq!(header_line(&model), None);
    let again = load_of(&retry(&mut model)).1;
    assert_eq!(content(&model), BoardContent::Loading);
    assert_eq!(header_line(&model), None);
    listed_of(&mut model, "A", again, &squad());
    assert_eq!(listed_ids(&model), [(1, true), (2, false), (3, false)]);
}

#[test]
fn a_failed_list_over_a_kept_board_keeps_its_picker() {
    let (mut model, _) = squad_in(In::Kept);
    let generation = load_of(&refresh(&mut model)).1;

    answer_of(&mut model, "A", generation, None, Err(server_error()));

    assert_eq!(columns(&model), drawn(&["A-1"]));
    assert_eq!(board(&model).banner, Some(failure_line(503)));
    assert_eq!(listed_ids(&model), [(1, true), (2, false), (3, false)]);
}

#[test]
fn each_pick_of_another_board_saves_every_projects_choice_and_nothing_else_does() {
    let (mut model, _) = squad_in(In::Kept);
    model.session.as_mut().unwrap().persist = true;
    model.board_choices.insert("B".to_owned(), 7);
    let saved = |cmds: &[Cmd]| -> Vec<BTreeMap<String, u64>> {
        cmds.iter()
            .filter_map(|cmd| match cmd {
                Cmd::SaveConfig(Config {
                    copy_folder: None,
                    boards,
                    last_project,
                    ..
                }) => {
                    assert_eq!(last_project.as_deref(), Some("A"));
                    Some(boards.clone())
                }
                _ => None,
            })
            .collect()
    };
    let choices = |a: u64| BTreeMap::from([("A".to_owned(), a), ("B".to_owned(), 7)]);

    for intent in [
        BoardIntent::OpenPicker,
        BoardIntent::MovePicker { down: true },
        BoardIntent::ClosePicker,
        BoardIntent::Choose { board: 1 },
    ] {
        assert!(picker_intent(&mut model, intent).is_empty());
    }
    assert_eq!(saved(&pick(&mut model, 2)), [choices(2)]);
    assert!(pick(&mut model, 2).is_empty());
    assert_eq!(saved(&pick(&mut model, 3)), [choices(3)]);
}

#[test]
fn a_pick_in_a_session_that_stores_nothing_is_still_remembered() {
    let (mut model, _) = squad_in(In::Kept);

    let cmds = pick(&mut model, 2);

    assert!(!cmds.iter().any(|cmd| matches!(cmd, Cmd::SaveConfig(_))));
    show(&mut model, ViewKind::Issues);
    let (read, _) = board_load(&show(&mut model, ViewKind::Board));
    assert_eq!(read, BoardRead::Full { choice: Some(2) });
}

#[test]
fn a_pick_closes_the_pane_and_picking_back_opens_none() {
    let (mut model, _) = squad_in(In::Kept);
    open_card(&mut model, "A-1");

    let cmds = pick(&mut model, 2);

    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::StopRead)));
    assert_eq!((main(&model).pane, main(&model).nav), (None, None));
    pick(&mut model, 1);
    assert_eq!((main(&model).pane, main(&model).nav), (None, None));
}

#[test]
fn a_project_switch_closes_the_list_and_each_project_keeps_its_choice() {
    let (mut model, _) = squad_in(In::Kept);
    pick(&mut model, 2);
    picker_intent(&mut model, BoardIntent::OpenPicker);

    select(&mut model, "B");

    assert_eq!(picker(&model), None);
    assert_eq!(model.board_choices.get("B"), None);
    select(&mut model, "A");
    assert_eq!(listed_ids(&model), [(1, false), (2, true), (3, false)]);
    assert!(!picker(&model).unwrap().open);
}
