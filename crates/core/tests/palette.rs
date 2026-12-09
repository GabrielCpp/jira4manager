#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::snapshot::{
    BoardIntent, BoardTab, Lead, PaletteContext, PaletteIntent, PaletteMode, PaletteView, Screen,
    Trailing, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, backlog_open, backlog_sections, board_loaded, board_open, epics_open, sent_calls,
    show_backlog, show_board,
};
use j4m_core::{CoreEvent, Intent, copy};
use jira_api::fake::scenarios::{self, BacklogMix, add_issue};
use jira_api::fake::{Call, FakeJira};
use support::backlog::{mix_world, row};
use support::issues_open as issues;
use support::{main_view, select_project};

fn palette_intent(harness: &CoreHarness, intent: PaletteIntent) {
    harness.send(Intent::Palette(intent));
}

fn open_with(harness: &CoreHarness, context: PaletteContext) {
    palette_intent(
        harness,
        PaletteIntent::Open {
            context,
            mode: PaletteMode::Commands,
        },
    );
}

fn open(harness: &CoreHarness) {
    open_with(harness, PaletteContext::default());
}

fn open_with_box(harness: &CoreHarness) {
    open_with(
        harness,
        PaletteContext {
            filter_box: true,
            ..PaletteContext::default()
        },
    );
}

fn open_on_row(harness: &CoreHarness, key: &str) {
    open_with(
        harness,
        PaletteContext {
            row: Some(key.to_owned()),
            ..PaletteContext::default()
        },
    );
}

fn search(harness: &CoreHarness, text: &str) {
    let revision = palette(harness).revision;
    palette_intent(
        harness,
        PaletteIntent::Search {
            text: text.to_owned(),
            revision,
        },
    );
}

#[test]
fn a_search_typed_before_the_mode_changed_does_not_overwrite_the_new_text() {
    let (_fake, harness) = issues("CASE");
    open(&harness);
    search(&harness, "go to project");
    let stale = palette(&harness).revision;
    enter(&harness);
    palette_intent(
        &harness,
        PaletteIntent::Search {
            text: "go to project".to_owned(),
            revision: stale,
        },
    );
    let shown = palette(&harness);
    assert_eq!(shown.mode, PaletteMode::Projects);
    assert_eq!(shown.text, "");
}

fn step(harness: &CoreHarness, down: bool) {
    palette_intent(harness, PaletteIntent::Step { down });
}

fn enter(harness: &CoreHarness) {
    palette_intent(harness, PaletteIntent::ChooseHighlighted);
}

fn choose(harness: &CoreHarness, token: &str) {
    palette_intent(
        harness,
        PaletteIntent::Choose {
            token: token.to_owned(),
        },
    );
}

fn palette(harness: &CoreHarness) -> PaletteView {
    main_view(harness).palette.unwrap()
}

fn closed(harness: &CoreHarness) -> bool {
    main_view(harness).palette.is_none()
}

fn tokens(harness: &CoreHarness) -> Vec<String> {
    palette(harness)
        .list
        .rows
        .into_iter()
        .map(|row| row.token)
        .collect()
}

fn labels(harness: &CoreHarness) -> Vec<String> {
    palette(harness)
        .list
        .rows
        .into_iter()
        .map(|row| row.label)
        .collect()
}

fn highlighted(harness: &CoreHarness) -> Option<String> {
    palette(harness)
        .list
        .rows
        .into_iter()
        .find(|row| row.highlighted)
        .map(|row| row.token)
}

fn offers(harness: &CoreHarness, command: &str) -> bool {
    tokens(harness).iter().any(|token| token == command)
}

fn run(harness: &CoreHarness, command: &str) {
    open_with_box(harness);
    choose(harness, command);
}

fn view(harness: &CoreHarness) -> ViewKind {
    main_view(harness).view
}

fn calls_in_any_order(fake: &FakeJira) -> Vec<Call> {
    let mut calls = sent_calls(fake);
    calls.sort_by_key(|call| format!("{call:?}"));
    calls
}

fn requests(fake: &FakeJira) -> usize {
    fake.requests().len()
}

fn on_the_board(project: &str) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    let harness = board_open(&fake, project);
    (fake, harness)
}

fn scrum_backlog() -> (FakeJira, BacklogMix, CoreHarness) {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    (fake, mix, harness)
}

#[test]
fn it_opens_from_every_view_with_the_first_command_highlighted_and_sends_nothing() {
    let (fake, harness) = issues("CASE");
    let before = requests(&fake);
    open(&harness);
    let shown = palette(&harness);
    assert_eq!(shown.mode, PaletteMode::Commands);
    assert_eq!(shown.text, "");
    assert_eq!(shown.placeholder, copy::PALETTE_COMMAND_PLACEHOLDER);
    assert_eq!(highlighted(&harness).as_deref(), Some("go-project"));
    assert_eq!(requests(&fake), before);

    let fake = FakeJira::mockup_world();
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    open(&harness);
    assert_eq!(view(&harness), ViewKind::Epics);
    assert!(offers(&harness, "go-project"));

    let (_, board) = on_the_board("CASE");
    open(&board);
    assert!(offers(&board, "go-board"));

    let (_, _, backlog) = scrum_backlog();
    open(&backlog);
    assert!(offers(&backlog, "go-backlog"));
}

#[test]
fn issues_lists_its_commands_in_registry_order_with_the_shortcuts_on_the_right() {
    let (_, harness) = issues("CASE");
    open_with_box(&harness);

    assert_eq!(
        labels(&harness),
        [
            "Go to project",
            "Go to Issues",
            "Go to Epics",
            "Go to Board",
            "New issue",
            "Show done",
            "Focus filter",
            "Switch theme",
            "Sign out",
        ]
    );
    let rows = palette(&harness).list.rows;
    let trailing = |token: &str| {
        rows.iter()
            .find(|row| row.token == token)
            .and_then(|row| row.trailing.clone())
    };
    assert_eq!(
        trailing("new-issue"),
        Some(Trailing::Shortcut("C".to_owned()))
    );
    assert_eq!(
        trailing("focus-filter"),
        Some(Trailing::Shortcut("/".to_owned()))
    );
    assert_eq!(trailing("go-board"), None);
    assert!(rows.iter().all(|row| row.group.is_some()));
}

#[test]
fn the_epics_view_offers_new_epic_with_the_c_and_no_new_issue() {
    let fake = FakeJira::mockup_world();
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    open(&harness);

    assert!(offers(&harness, "new-epic"));
    assert!(!offers(&harness, "new-issue"));
    let rows = palette(&harness).list.rows;
    let epic = rows.iter().find(|row| row.token == "new-epic").unwrap();
    assert_eq!(epic.trailing, Some(Trailing::Shortcut("C".to_owned())));
}

#[test]
fn clear_filters_is_listed_only_while_a_filter_is_on_and_clears_it() {
    let (_, harness) = issues("CASE");
    open(&harness);
    assert!(!offers(&harness, "clear-filters"));
    palette_intent(&harness, PaletteIntent::Close);

    harness.send(Intent::SetFilterText {
        text: "zzz".to_owned(),
    });
    open(&harness);
    assert!(offers(&harness, "clear-filters"));
    choose(&harness, "clear-filters");

    assert!(closed(&harness));
    assert_eq!(support::issues_view(&harness).toolbar.filters.text, "");
    open(&harness);
    assert!(!offers(&harness, "clear-filters"));
}

#[test]
fn go_to_backlog_follows_the_boards_backlog_tab() {
    let (_, scrum) = on_the_board("CASE");
    open(&scrum);
    assert!(offers(&scrum, "go-backlog"));

    let (_, kanban) = on_the_board("CASE1");
    open(&kanban);
    assert!(offers(&kanban, "go-backlog"));

    let (_, without) = on_the_board("OPS");
    open(&without);
    assert!(!offers(&without, "go-backlog"));
}

#[test]
fn go_to_backlog_is_offered_from_issues_only_after_the_board_was_read() {
    let (_, harness) = issues("CASE");
    open(&harness);
    assert!(!offers(&harness, "go-backlog"));
    palette_intent(&harness, PaletteIntent::Close);

    show_board(&harness);
    board_loaded(&harness);
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle();
    open(&harness);
    assert!(offers(&harness, "go-backlog"));
    choose(&harness, "go-backlog");
    harness.settle();

    let main = main_view(&harness);
    assert_eq!(main.view, ViewKind::Board);
    assert!(main.backlog.is_some());
}

#[test]
fn go_to_board_from_the_backlog_returns_to_the_board_tab() {
    let (_, _, harness) = scrum_backlog();
    open(&harness);
    choose(&harness, "go-board");
    harness.settle();

    let main = main_view(&harness);
    assert!(main.backlog.is_none());
    assert!(main.board.is_some());
}

#[test]
fn open_in_browser_needs_a_selected_issue_and_runs_the_browser_path() {
    let (_, harness) = issues("CASE");
    open(&harness);
    assert!(!offers(&harness, "open-in-browser"));
    assert!(palette(&harness).list.footer.is_none());
    palette_intent(&harness, PaletteIntent::Close);

    let key = match support::group_views(&harness)
        .first()
        .and_then(|group| group.rows.first())
    {
        Some(row) => row.key.clone(),
        None => panic!("no issue rows"),
    };
    harness.send(Intent::SelectIssue { key: key.clone() });
    open(&harness);
    assert!(offers(&harness, "open-in-browser"));
    assert_eq!(
        palette(&harness).list.footer.map(|footer| footer.text),
        Some(copy::palette_context(&key))
    );
    choose(&harness, "open-in-browser");

    let opened: Vec<String> = harness
        .events()
        .into_iter()
        .filter_map(|event| match event {
            CoreEvent::OpenUrl(url) => Some(url),
            _ => None,
        })
        .collect();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].ends_with(&format!("/browse/{key}")), "{opened:?}");
}

#[test]
fn open_in_browser_follows_a_card_and_a_row_the_app_names() {
    let fake = FakeJira::mockup_world();
    add_issue(&fake, "CASE1", "Task", "Shown", "To Do");
    let board = board_open(&fake, "CASE1");
    let card = j4m_core::test_support::card_keys(&board)[0].clone();
    open_with(
        &board,
        PaletteContext {
            card: Some(card.clone()),
            ..PaletteContext::default()
        },
    );
    assert!(offers(&board, "open-in-browser"));
    assert_eq!(
        palette(&board).list.footer.map(|footer| footer.text),
        Some(copy::palette_context(&card))
    );

    let (_, mix, backlog) = scrum_backlog();
    open_on_row(&backlog, &mix.keys[0]);
    assert!(offers(&backlog, "open-in-browser"));

    palette_intent(&board, PaletteIntent::Close);
    open_with(
        &board,
        PaletteContext {
            card: Some("NOPE-1".to_owned()),
            ..PaletteContext::default()
        },
    );
    assert!(!offers(&board, "open-in-browser"));
}

#[test]
fn the_done_toggle_is_named_from_its_state_in_issues_and_epics_and_absent_on_the_board() {
    let (_, harness) = issues("CASE");
    open(&harness);
    assert_eq!(labels(&harness)[5], "Show done");
    choose(&harness, "show-done");
    harness.settle();
    open(&harness);
    assert!(labels(&harness).contains(&"Hide done".to_owned()));

    let fake = FakeJira::mockup_world();
    let epics = epics_open(&fake, "CASE");
    epics.settle();
    open(&epics);
    assert!(labels(&epics).contains(&"Show done".to_owned()));
    choose(&epics, "show-done");
    epics.settle();
    open(&epics);
    assert!(labels(&epics).contains(&"Hide done".to_owned()));

    let (_, board) = on_the_board("CASE");
    open(&board);
    assert!(!offers(&board, "show-done"));
}

#[test]
fn move_to_and_select_are_offered_in_a_scrum_backlog_with_a_row_and_run_as_the_keys_do() {
    let (_, mix, harness) = scrum_backlog();
    open(&harness);
    assert!(!offers(&harness, "move-to"));
    assert!(!offers(&harness, "select"));
    palette_intent(&harness, PaletteIntent::Close);

    let key = mix.keys[0].clone();
    open_on_row(&harness, &key);
    let rows = palette(&harness).list.rows;
    let trailing = |token: &str| {
        rows.iter()
            .find(|row| row.token == token)
            .and_then(|row| row.trailing.clone())
    };
    assert_eq!(
        trailing("move-to"),
        Some(Trailing::Shortcut("M".to_owned()))
    );
    assert_eq!(trailing("select"), Some(Trailing::Shortcut("X".to_owned())));

    choose(&harness, "select");
    assert_eq!(row(&harness, &key).checkbox, Some(true));
    open_on_row(&harness, &key);
    choose(&harness, "select");
    assert_eq!(row(&harness, &key).checkbox, Some(false));

    open_on_row(&harness, &key);
    choose(&harness, "move-to");
    let by_key = main_view(&harness).backlog.unwrap().menu.unwrap();

    let (_, other_mix, other) = scrum_backlog();
    other.send(Intent::Board(BoardIntent::OpenMoveMenu {
        key: other_mix.keys[0].clone(),
        by_key: true,
    }));
    let by_press = main_view(&other).backlog.unwrap().menu.unwrap();
    assert_eq!(by_key, by_press);
}

#[test]
fn move_to_with_a_ticked_selection_opens_the_selection_menu() {
    let (_, mix, harness) = scrum_backlog();
    harness.send(Intent::Board(BoardIntent::ToggleSelect {
        key: mix.keys[0].clone(),
    }));
    harness.send(Intent::Board(BoardIntent::ToggleSelect {
        key: mix.keys[1].clone(),
    }));
    open(&harness);
    assert!(offers(&harness, "move-to"));
    choose(&harness, "move-to");

    let menu = main_view(&harness).backlog.unwrap().menu.unwrap();
    assert!(menu.by_key);
    assert!(matches!(
        menu.subject,
        j4m_core::snapshot::MenuSubject::Selection { .. }
    ));
}

#[test]
fn move_to_and_select_are_absent_outside_the_scrum_backlog() {
    let (_, issues) = issues("CASE");
    open_on_row(&issues, "CASE-1");
    assert!(!offers(&issues, "move-to"));
    assert!(!offers(&issues, "select"));

    let (_, board) = on_the_board("CASE");
    open_on_row(&board, "CASE-1");
    assert!(!offers(&board, "move-to"));
    assert!(!offers(&board, "select"));

    let (_, kanban_key) = on_the_board("CASE1");
    kanban_key.send(Intent::Board(BoardIntent::ShowTab {
        tab: BoardTab::Backlog,
    }));
    j4m_core::test_support::backlog_loaded(&kanban_key);
    let first = j4m_core::test_support::kanban_keys(&kanban_key)[0].clone();
    open_on_row(&kanban_key, &first);
    assert!(offers(&kanban_key, "select"));
    assert!(!offers(&kanban_key, "move-to"));
}

#[test]
fn focus_filter_needs_a_filter_box_and_notifies_the_app() {
    let (_, harness) = issues("CASE");
    open(&harness);
    assert!(!offers(&harness, "focus-filter"));
    palette_intent(&harness, PaletteIntent::Close);

    open_with_box(&harness);
    choose(&harness, "focus-filter");

    assert!(closed(&harness));
    assert_eq!(harness.events(), [CoreEvent::FocusFilter]);
}

#[test]
fn switch_theme_notifies_the_app_and_sends_nothing() {
    let (fake, harness) = issues("CASE");
    let before = requests(&fake);
    open(&harness);
    choose(&harness, "switch-theme");

    assert!(closed(&harness));
    assert_eq!(harness.events(), [CoreEvent::SwitchTheme]);
    assert_eq!(requests(&fake), before);
}

#[test]
fn the_footer_is_absent_without_a_selected_issue_and_in_the_project_list() {
    let (_, harness) = issues("CASE");
    open(&harness);
    assert!(palette(&harness).list.footer.is_none());
    choose(&harness, "go-project");
    assert!(palette(&harness).list.footer.is_none());
}

#[test]
fn typing_boa_lists_go_to_board_first() {
    let (_, harness) = issues("CASE");
    open(&harness);
    search(&harness, "boa");
    assert_eq!(tokens(&harness), ["go-board"]);
    assert_eq!(highlighted(&harness).as_deref(), Some("go-board"));
    search(&harness, "BOA");
    assert_eq!(tokens(&harness), ["go-board"]);
    search(&harness, "boa ");
    assert_eq!(tokens(&harness), ["go-board"]);
    assert_eq!(palette(&harness).text, "boa ");
    assert!(
        palette(&harness)
            .list
            .rows
            .iter()
            .all(|row| row.group.is_none())
    );
}

#[test]
fn the_earliest_hit_ranks_new_epic_above_go_to_epics_in_the_epics_view() {
    let fake = FakeJira::mockup_world();
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    open(&harness);
    search(&harness, "ep");
    assert_eq!(tokens(&harness)[..2], ["new-epic", "go-epics"]);
}

#[test]
fn an_inner_space_must_appear_in_the_name() {
    let (_, harness) = on_the_board("CASE");
    open(&harness);
    search(&harness, "go b");
    assert_eq!(tokens(&harness), ["go-board", "go-backlog"]);
}

#[test]
fn text_that_matches_nothing_says_so_keeps_the_text_and_runs_nothing() {
    let (fake, harness) = issues("CASE");
    open(&harness);
    search(&harness, "zzz");

    let shown = palette(&harness);
    assert_eq!(shown.list.rows.len(), 0);
    assert_eq!(shown.list.nothing, Some(copy::nothing_matches("zzz")));
    assert_eq!(shown.text, "zzz");
    let before = requests(&fake);
    enter(&harness);
    step(&harness, true);
    assert_eq!(palette(&harness).text, "zzz");
    assert_eq!(requests(&fake), before);

    search(&harness, "   ");
    assert_ne!(palette(&harness).list.rows.len(), 0);
    assert_eq!(palette(&harness).list.nothing, None);
}

#[test]
fn a_long_text_and_a_symbol_match_nothing_without_failing() {
    let (_, harness) = issues("CASE");
    open(&harness);
    search(&harness, &"x".repeat(200));
    assert_eq!(tokens(&harness), Vec::<String>::new());
    search(&harness, "…");
    assert_eq!(tokens(&harness), Vec::<String>::new());
    search(&harness, "é");
    assert_eq!(tokens(&harness), Vec::<String>::new());
}

#[test]
fn the_arrows_move_the_highlight_and_clamp_and_enter_runs_it() {
    let (_, harness) = issues("CASE");
    open(&harness);
    step(&harness, false);
    assert_eq!(highlighted(&harness).as_deref(), Some("go-project"));
    step(&harness, true);
    step(&harness, true);
    assert_eq!(highlighted(&harness).as_deref(), Some("go-epics"));
    for _ in 0..30 {
        step(&harness, true);
    }
    assert_eq!(highlighted(&harness).as_deref(), Some("sign-out"));

    palette_intent(&harness, PaletteIntent::Close);
    open(&harness);
    step(&harness, true);
    step(&harness, true);
    enter(&harness);
    harness.settle();

    assert!(closed(&harness));
    assert_eq!(view(&harness), ViewKind::Epics);
}

#[test]
fn typing_moves_the_highlight_back_to_the_first_row() {
    let (_, harness) = issues("CASE");
    open(&harness);
    step(&harness, true);
    search(&harness, "go");
    assert_eq!(highlighted(&harness).as_deref(), Some("go-project"));
}

#[test]
fn a_click_runs_the_row_it_names_whatever_the_highlight() {
    let (_, harness) = issues("CASE");
    open(&harness);
    choose(&harness, "go-board");
    harness.settle();
    assert!(closed(&harness));
    assert_eq!(view(&harness), ViewKind::Board);
}

#[test]
fn go_to_project_lists_the_sidebar_projects_narrows_them_and_switches_as_a_click_does() {
    let (fake, harness) = issues("CASE");
    open(&harness);
    choose(&harness, "go-project");

    let shown = palette(&harness);
    assert_eq!(shown.mode, PaletteMode::Projects);
    assert_eq!(shown.placeholder, copy::PALETTE_PROJECT_PLACEHOLDER);
    assert_eq!(shown.list.title.as_deref(), Some("Go to project"));
    assert_eq!(shown.text, "");
    assert_eq!(tokens(&harness), ["CASE", "CASE1", "OPS", "MULTI"]);
    assert_eq!(highlighted(&harness).as_deref(), Some("CASE"));
    let current: Vec<bool> = shown.list.rows.iter().map(|row| row.chosen).collect();
    assert_eq!(current, [true, false, false, false]);
    assert_eq!(
        shown.list.rows[2].trailing,
        Some(Trailing::Key("OPS".to_owned()))
    );

    search(&harness, "ops");
    assert_eq!(tokens(&harness), ["OPS"]);
    fake.clear_requests();
    enter(&harness);
    harness.settle();
    let by_palette = calls_in_any_order(&fake);

    assert!(closed(&harness));
    let (other, click) = issues("CASE");
    other.clear_requests();
    select_project(&click, "OPS");
    click.settle();
    assert_eq!(by_palette, calls_in_any_order(&other));
    assert_eq!(
        support::current_projects(&harness),
        support::current_projects(&click)
    );
}

#[test]
fn picking_the_current_project_sends_nothing() {
    let (fake, harness) = issues("CASE");
    open(&harness);
    choose(&harness, "go-project");
    fake.clear_requests();
    choose(&harness, "CASE");
    harness.settle();

    assert!(closed(&harness));
    assert_eq!(requests(&fake), 0);
}

#[test]
fn a_project_whose_key_matches_stays_in_the_narrowed_list() {
    let (_, harness) = issues("CASE");
    open(&harness);
    choose(&harness, "go-project");
    search(&harness, "case1");
    assert_eq!(tokens(&harness), ["CASE1"]);
    search(&harness, "zzz");
    assert_eq!(
        palette(&harness).list.nothing,
        Some(copy::nothing_matches("zzz"))
    );
}

#[test]
fn the_recent_commands_come_first_newest_first_without_repeats() {
    let (_, harness) = issues("CASE");
    open(&harness);
    choose(&harness, "switch-theme");
    harness.settle();
    open(&harness);
    choose(&harness, "go-epics");
    harness.settle();
    open(&harness);

    let rows = palette(&harness).list.rows;
    assert_eq!(rows[0].token, "go-epics");
    assert_eq!(rows[1].token, "switch-theme");
    assert_eq!(
        rows[0].group.as_ref().map(|group| group.name.as_ref()),
        Some("Recent")
    );
    assert_eq!(
        rows[2].group.as_ref().map(|group| group.name.as_ref()),
        Some("Commands")
    );
    let tokens: Vec<_> = rows.iter().map(|row| row.token.as_str()).collect();
    assert_eq!(
        tokens
            .iter()
            .filter(|token| **token == "switch-theme")
            .count(),
        1
    );
}

#[test]
fn a_command_run_again_moves_to_the_front_and_the_list_keeps_five() {
    let (_, harness) = issues("CASE");
    for command in ["go-issues", "go-epics", "go-issues", "switch-theme"] {
        run(&harness, command);
        harness.settle();
    }
    open(&harness);
    assert_eq!(
        tokens(&harness)[..3],
        ["switch-theme", "go-issues", "go-epics"]
    );
    palette_intent(&harness, PaletteIntent::Close);

    for command in ["go-board", "show-done", "new-issue"] {
        run(&harness, command);
        harness.settle();
        if command == "new-issue" {
            harness.send(Intent::CloseCreate);
        }
    }
    open(&harness);
    let recent: Vec<_> = palette(&harness)
        .list
        .rows
        .into_iter()
        .filter(|row| {
            row.group
                .as_ref()
                .is_some_and(|group| group.name == "Recent")
        })
        .collect();
    assert!(recent.len() <= 5);
}

#[test]
fn a_command_that_is_not_offered_now_leaves_the_recent_list_and_comes_back_with_its_slot() {
    let (_, harness) = issues("CASE");
    harness.send(Intent::SetFilterText {
        text: "zzz".to_owned(),
    });
    run(&harness, "clear-filters");
    harness.settle();
    open(&harness);
    assert!(!offers(&harness, "clear-filters"));
    palette_intent(&harness, PaletteIntent::Close);

    harness.send(Intent::SetFilterText {
        text: "zzz".to_owned(),
    });
    open(&harness);
    assert_eq!(tokens(&harness)[0], "clear-filters");
}

#[test]
fn a_sign_out_and_a_new_sign_in_start_the_recent_list_empty() {
    let (_, harness) = issues("CASE");
    run(&harness, "go-epics");
    harness.settle();
    harness.send(Intent::SignOut);
    harness.settle();
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    harness.sign_in();
    harness.settle();
    open(&harness);
    assert!(palette(&harness).list.rows.iter().all(|row| {
        row.group
            .as_ref()
            .is_none_or(|group| group.name == "Commands")
    }));
}

#[test]
fn the_palette_sends_no_request_while_it_opens_types_moves_and_closes() {
    for project in ["CASE", "CASE1"] {
        let (fake, harness) = issues(project);
        let before = requests(&fake);
        open(&harness);
        search(&harness, "bo");
        step(&harness, true);
        search(&harness, "zzz");
        enter(&harness);
        palette_intent(&harness, PaletteIntent::Close);
        open(&harness);
        choose(&harness, "go-project");
        search(&harness, "o");
        palette_intent(&harness, PaletteIntent::Close);
        assert_eq!(requests(&fake), before);
    }
}

#[test]
fn a_command_adds_only_the_requests_its_button_adds() {
    let (fake, harness) = issues("CASE");
    fake.clear_requests();
    open(&harness);
    choose(&harness, "go-epics");
    harness.settle();
    let by_palette = sent_calls(&fake);

    let (other_fake, other) = issues("CASE");
    other_fake.clear_requests();
    other.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    other.settle();
    assert_eq!(by_palette, sent_calls(&other_fake));
}

#[test]
fn open_close_and_a_second_open_work_and_a_close_without_a_palette_does_nothing() {
    let (_, harness) = issues("CASE");
    palette_intent(&harness, PaletteIntent::Close);
    assert!(closed(&harness));
    open(&harness);
    search(&harness, "bo");
    open(&harness);
    assert_eq!(palette(&harness).text, "bo");
    palette_intent(&harness, PaletteIntent::Close);
    open(&harness);
    assert_eq!(palette(&harness).text, "");
}

#[test]
fn it_opens_nowhere_but_the_main_window_and_never_over_the_create_dialog() {
    let (_, harness) = issues("CASE");
    harness.send(Intent::OpenCreate);
    open(&harness);
    assert!(closed(&harness));
}

#[test]
fn a_place_change_under_an_open_palette_keeps_the_text_and_recomputes_the_rows() {
    let (_, harness) = issues("CASE");
    open(&harness);
    search(&harness, "go");
    harness.send(Intent::SetFilterText {
        text: "zzz".to_owned(),
    });
    assert_eq!(palette(&harness).text, "go");
    search(&harness, "cl");
    assert_eq!(tokens(&harness), ["clear-filters"]);
}

#[test]
fn the_backlog_row_the_app_names_is_dropped_when_the_view_no_longer_lists_it() {
    let (_, _, harness) = scrum_backlog();
    open_on_row(&harness, "NOPE-9");
    assert!(!offers(&harness, "select"));
    assert!(!offers(&harness, "move-to"));
    assert!(!offers(&harness, "open-in-browser"));
    let _ = backlog_sections(&harness);
    show_backlog(&harness);
}

const ISSUE_COMMANDS: [&str; 5] = [
    "change-status",
    "assign",
    "change-priority",
    "set-epic",
    "edit-labels",
];

fn first_key(harness: &CoreHarness) -> String {
    match support::group_views(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.selected)
    {
        Some(row) => row.key,
        None => panic!("no highlighted row"),
    }
}

fn highlighted_issue() -> (FakeJira, CoreHarness, String) {
    let (fake, harness) = issues("CASE");
    harness.send(Intent::HighlightNext);
    let key = first_key(&harness);
    (fake, harness, key)
}

fn group_name(harness: &CoreHarness, token: &str) -> Option<String> {
    palette(harness)
        .list
        .rows
        .into_iter()
        .find(|row| row.token == token)
        .and_then(|row| row.group)
        .map(|group| group.name.into_owned())
}

fn status_ask(harness: &CoreHarness) -> u64 {
    support::pane_view(harness).status_ask
}

fn property_labels(harness: &CoreHarness) -> Option<Vec<String>> {
    match support::pane_view(harness).body {
        j4m_core::snapshot::PaneBody::Shown { properties, .. } => properties
            .list
            .map(|list| list.rows.into_iter().map(|row| row.label).collect()),
        _ => None,
    }
}

#[test]
fn a_highlighted_row_lists_the_five_issue_commands_under_its_key_above_the_view_commands() {
    let (_, harness, key) = highlighted_issue();
    open(&harness);

    let rows = palette(&harness).list.rows;
    let first: Vec<_> = rows.iter().take(5).map(|row| row.token.as_str()).collect();
    assert_eq!(first, ISSUE_COMMANDS);
    assert_eq!(
        rows.iter()
            .take(5)
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        [
            "Change status",
            "Assign",
            "Change priority",
            "Set epic",
            "Edit labels"
        ]
    );
    let shortcuts: Vec<_> = rows
        .iter()
        .take(5)
        .map(|row| row.trailing.clone())
        .collect();
    assert_eq!(
        shortcuts,
        ["S", "A", "P", "E", "L"].map(|key| Some(Trailing::Shortcut(key.to_owned())))
    );
    assert_eq!(
        group_name(&harness, "assign"),
        Some(copy::palette_issue_group(&key))
    );
    assert_eq!(
        group_name(&harness, "go-issues").as_deref(),
        Some("Commands")
    );
    assert_eq!(
        palette(&harness).list.footer.map(|footer| footer.text),
        Some(copy::palette_context(&key))
    );
}

#[test]
fn no_issue_command_is_listed_without_an_issue_whatever_is_typed() {
    let (_, harness) = issues("CASE");
    open(&harness);
    assert!(
        ISSUE_COMMANDS
            .iter()
            .all(|command| !offers(&harness, command))
    );
    search(&harness, "status");
    assert!(!offers(&harness, "change-status"));
    search(&harness, "assign");
    assert!(!offers(&harness, "assign"));
    assert!(palette(&harness).list.footer.is_none());
}

#[test]
fn typing_ranks_an_issue_command_by_its_name() {
    let (_, harness, _) = highlighted_issue();
    open(&harness);
    search(&harness, "status");
    assert_eq!(highlighted(&harness).as_deref(), Some("change-status"));
    search(&harness, " Assig ");
    assert_eq!(highlighted(&harness).as_deref(), Some("assign"));
    search(&harness, "labels");
    assert_eq!(highlighted(&harness).as_deref(), Some("edit-labels"));
}

#[test]
fn running_an_issue_command_sends_what_enter_on_the_row_sends_and_nothing_more() {
    let (fake, harness, key) = highlighted_issue();
    fake.clear_requests();
    open(&harness);
    assert_eq!(sent_calls(&harness.jira), Vec::<Call>::new());
    choose(&harness, "change-status");

    assert!(closed(&harness));
    assert_eq!(support::pane_view(&harness).key, key);
    assert!(status_ask(&harness) > 0);
    let calls = sent_calls(&harness.jira);
    assert_eq!(
        calls
            .iter()
            .filter(|call| **call == Call::ReadIssue)
            .count(),
        1
    );
    assert!(!calls.contains(&Call::RunTransition));
    assert!(!calls.contains(&Call::EditIssue));
}

#[test]
fn change_status_on_a_shown_pane_asks_for_the_status_control_each_time() {
    let (_, harness, _) = highlighted_issue();
    harness.send(Intent::OpenHighlighted);
    let before = status_ask(&harness);
    open(&harness);
    choose(&harness, "change-status");
    let first = status_ask(&harness);
    open(&harness);
    choose(&harness, "change-status");
    assert!(first > before);
    assert!(status_ask(&harness) > first);
}

#[test]
fn a_lead_command_opens_the_list_its_key_opens_with_the_same_requests() {
    for (command, lead) in [
        ("assign", Lead::Assignee),
        ("change-priority", Lead::Priority),
        ("edit-labels", Lead::Labels),
    ] {
        let (fake, harness, key) = highlighted_issue();
        harness.send(Intent::SelectIssue { key: key.clone() });
        fake.clear_requests();
        open(&harness);
        choose(&harness, command);
        let by_command = (property_labels(&harness), sent_calls(&harness.jira));

        let (fake, harness, key) = highlighted_issue();
        harness.send(Intent::SelectIssue { key });
        fake.clear_requests();
        harness.send(Intent::OpenLead { lead });
        let by_key = (property_labels(&harness), sent_calls(&harness.jira));

        assert!(by_command.0.is_some(), "{command}");
        assert_eq!(by_command, by_key, "{command}");
    }
}

#[test]
fn the_commands_act_on_the_open_pane_when_another_backlog_row_is_focused() {
    let (_, mix, harness) = scrum_backlog();
    let (open_key, other) = (mix.keys[0].clone(), mix.keys[1].clone());
    harness.send(Intent::Board(BoardIntent::OpenRow {
        key: open_key.clone(),
    }));
    open_on_row(&harness, &other);
    assert_eq!(
        palette(&harness).list.footer.map(|footer| footer.text),
        Some(copy::palette_context(&open_key))
    );
    choose(&harness, "assign");
    assert_eq!(support::pane_view(&harness).key, open_key);
    assert!(property_labels(&harness).is_some());
}

#[test]
fn ticked_backlog_rows_change_nothing_and_the_focused_row_is_the_target() {
    let (fake, mix, harness) = scrum_backlog();
    for key in &mix.keys[..3] {
        harness.send(Intent::Board(BoardIntent::ToggleSelect {
            key: key.clone(),
        }));
    }
    let target = mix.keys[3].clone();
    fake.clear_requests();
    open_on_row(&harness, &target);
    assert_eq!(
        palette(&harness).list.footer.map(|footer| footer.text),
        Some(copy::palette_context(&target))
    );
    choose(&harness, "assign");
    assert_eq!(support::pane_view(&harness).key, target);
    assert!(property_labels(&harness).is_some());
    assert_eq!(
        main_view(&harness)
            .backlog
            .and_then(|backlog| backlog.selection)
            .map(|selection| selection.count),
        Some(3)
    );
    assert!(!sent_calls(&harness.jira).contains(&Call::EditIssue));
}

#[test]
fn a_lead_command_on_a_row_waits_for_the_pane_read_then_opens_its_list() {
    let (fake, harness, key) = highlighted_issue();
    let held = fake.hold_on(Call::ReadIssue, &key);
    open(&harness);
    choose(&harness, "assign");

    assert!(closed(&harness));
    assert_eq!(support::pane_view(&harness).key, key);
    assert_eq!(
        support::pane_view(&harness).body,
        j4m_core::snapshot::PaneBody::Loading
    );
    held.release();
    harness.settle();
    assert!(property_labels(&harness).is_some());
}

#[test]
fn a_waiting_pick_is_dropped_when_the_pane_closes_or_another_command_replaces_it() {
    let (fake, harness, key) = highlighted_issue();
    let held = fake.hold_on(Call::ReadIssue, &key);
    open(&harness);
    choose(&harness, "assign");
    harness.send(Intent::ClosePane);
    held.release();
    harness.settle();
    assert!(main_view(&harness).pane.is_none());

    let (fake, harness, key) = highlighted_issue();
    let held = fake.hold_on(Call::ReadIssue, &key);
    open(&harness);
    choose(&harness, "assign");
    open(&harness);
    choose(&harness, "change-status");
    let before = status_ask(&harness);
    held.release();
    harness.settle();
    assert!(property_labels(&harness).is_none());
    assert!(status_ask(&harness) > before);
}

#[test]
fn a_waiting_pick_is_dropped_when_the_read_fails() {
    let (fake, harness, key) = highlighted_issue();
    fake.refuse_next(Call::ReadIssue, 404);
    let held = fake.hold_on(Call::ReadIssue, &key);
    open(&harness);
    choose(&harness, "change-status");
    held.release();
    harness.settle();
    assert!(matches!(
        support::pane_view(&harness).body,
        j4m_core::snapshot::PaneBody::Failed(_)
    ));
    assert_eq!(status_ask(&harness), 0);
}

#[test]
fn a_pane_that_failed_to_read_offers_none_but_still_names_its_issue() {
    let (fake, harness, key) = highlighted_issue();
    fake.refuse_next(Call::ReadIssue, 404);
    harness.send(Intent::SelectIssue { key: key.clone() });
    open(&harness);
    assert!(
        ISSUE_COMMANDS
            .iter()
            .all(|command| !offers(&harness, command))
    );
    assert_eq!(
        palette(&harness).list.footer.map(|footer| footer.text),
        Some(copy::palette_context(&key))
    );
}

#[test]
fn set_epic_is_not_listed_for_an_epic_and_the_other_four_are() {
    let fake = FakeJira::mockup_world();
    let epics = scenarios::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    let key = epics.with_children;
    harness.send(Intent::SelectEpic { key: key.clone() });
    open(&harness);
    assert_eq!(
        palette(&harness).list.footer.map(|footer| footer.text),
        Some(copy::palette_context(&key))
    );
    assert!(!offers(&harness, "set-epic"));
    for command in ["change-status", "assign", "change-priority", "edit-labels"] {
        assert!(offers(&harness, command), "{command}");
    }
}

#[test]
fn an_issue_command_run_is_remembered_and_the_two_view_commands_keep_their_rows() {
    let (_, harness, _) = highlighted_issue();
    open(&harness);
    choose(&harness, "change-status");
    open(&harness);
    let rows = palette(&harness).list.rows;
    assert_eq!(rows[0].token, "change-status");
    assert_eq!(
        rows[0].group.as_ref().map(|group| group.name.as_ref()),
        Some("Recent")
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row.token == "change-status")
            .count(),
        1
    );
    assert!(offers(&harness, "go-issues"));
}
