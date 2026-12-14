#![allow(clippy::unwrap_used)]

use gpui::{AppContext as _, ListOffset, Role, TestAppContext, px};
use j4m_core::PAUSE;
use j4m_core::copy::{self, ListPlace, cut_off_line};
use j4m_core::snapshot::{BacklogContent, BoardContent, SectionView};
use j4m_core::test_support::{backlog_of, board_of};
use jira_api::local_jira::{Call, FakeJira, FakeSection, Held};
use jira_api::scenario;
use support::board::{
    FILTER, SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED, assert_issue_pane, await_that, card,
    lands_on, replay, row_of, section_counts, signed_in_to_backlog, signed_in_to_board, ticked,
};
use support::epics::{assert_role, focus_is};
use support::{Ui, none, some};

mod support;

const PRESS_SECOND_PAGE: u32 = 12;
const CASE1_BOARD: u32 = 2;

fn site(settings: &[&str]) -> FakeJira {
    let fake = FakeJira::mockup_world();
    for setting in settings {
        scenario::apply(&fake, setting).unwrap();
    }
    fake
}

fn columns(ui: &Ui<'_>) -> Vec<Vec<String>> {
    let snapshot = ui.rig.handle.latest();
    let board = board_of(&snapshot).unwrap();
    match &board.content {
        BoardContent::Columns { columns, .. } => columns
            .iter()
            .map(|column| column.cards.iter().map(|card| card.key.clone()).collect())
            .collect(),
        other => panic!("expected columns, got {other:?}"),
    }
}

fn board_added(ui: &Ui<'_>) -> Option<String> {
    let snapshot = ui.rig.handle.latest();
    match &board_of(&snapshot).unwrap().content {
        BoardContent::Columns { added, .. } => added.as_ref().map(|added| added.key.clone()),
        other => panic!("expected columns, got {other:?}"),
    }
}

fn section(ui: &Ui<'_>, head: &str) -> SectionView {
    let snapshot = ui.rig.handle.latest();
    match &backlog_of(&snapshot).unwrap().content {
        BacklogContent::Sections(sections) => sections
            .iter()
            .find(|section| section.id == head)
            .unwrap()
            .clone(),
        other => panic!("expected sections, got {other:?}"),
    }
}

fn keys_of(ui: &Ui<'_>, head: &str) -> Vec<String> {
    section(ui, head)
        .rows
        .into_iter()
        .map(|row| row.key)
        .collect()
}

fn kanban_keys(ui: &Ui<'_>) -> Vec<String> {
    let snapshot = ui.rig.handle.latest();
    match &backlog_of(&snapshot).unwrap().content {
        BacklogContent::Kanban(held) => held.rows.iter().map(|row| row.key.clone()).collect(),
        other => panic!("expected the kanban list, got {other:?}"),
    }
}

fn await_label(ui: &mut Ui<'_>, id: &str, text: &str) {
    await_that(ui, text, |ui| {
        ui.find(id).is_some_and(|node| node.label == text)
    });
}

fn await_gone(ui: &mut Ui<'_>, id: &str) {
    await_that(ui, id, |ui| !ui.has(id));
}

fn await_has_all(ui: &mut Ui<'_>, ids: &[&str]) {
    await_that(ui, "the ends", |ui| ids.iter().all(|id| ui.has(id)));
}

fn scroll_backlog_to(ui: &mut Ui<'_>, item: usize) {
    let rows = ui
        .cx
        .read_entity(&ui.shell, |shell, _| shell.backlog_rows());
    rows.scroll_to(ListOffset {
        item_ix: item,
        offset_in_item: px(0.),
    });
    ui.redraw();
}

fn scroll_backlog_to_last(ui: &mut Ui<'_>) {
    let items = ui
        .cx
        .read_entity(&ui.shell, |shell, _| shell.backlog_rows().item_count());
    scroll_backlog_to(ui, items - 1);
}

fn open_board<'c>(cx: &'c mut TestAppContext, settings: &[&str]) -> (FakeJira, Ui<'c>) {
    let fake = site(settings);
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    await_has_all(&mut ui, &["board-end"]);
    (fake, ui)
}

fn open_scrum_backlog<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, ends: &[&str]) -> Ui<'c> {
    let mut ui = signed_in_to_backlog(cx, fake, "CASE");
    await_has_all(&mut ui, ends);
    ui
}

fn heard(ui: &mut Ui<'_>, id: &str) -> Role {
    let node = ui.node(id);
    if node.label.is_empty() && ui.has(&format!("{id}-text")) {
        Role::Label
    } else {
        node.role
    }
}

fn roles_of(ui: &mut Ui<'_>, ids: &[&str]) -> Vec<Role> {
    ids.iter().map(|id| heard(ui, id)).collect()
}

fn roles_while_landing(ui: &mut Ui<'_>, held: Held, ids: &[&str]) -> Vec<Vec<Role>> {
    let snapshots = ui.rig.handle.snapshots();
    held.release();
    ui.rig.quiet();
    let mut frames = Vec::new();
    replay(ui, &snapshots, |ui| frames.push(roles_of(ui, ids)));
    ui.settle();
    frames
}

fn assert_label_then_status_once(frames: &[Vec<Role>], ids: &[&str]) {
    assert_ne!(frames.len(), 0, "no frame landed");
    for (at, id) in ids.iter().enumerate() {
        let roles: Vec<Role> = frames.iter().map(|frame| frame[at]).collect();
        let first_status = roles
            .iter()
            .position(|role| *role == Role::Status)
            .unwrap_or_else(|| panic!("{id} never settled to a status: {roles:?}"));
        assert!(
            roles[..first_status]
                .iter()
                .all(|role| *role == Role::Label),
            "{id}: {roles:?}"
        );
        assert!(
            roles[first_status..]
                .iter()
                .all(|role| *role == Role::Status),
            "{id} announced again: {roles:?}"
        );
    }
}

fn last_stop(ui: &mut Ui<'_>, key: &str) -> String {
    let row = row_of(key);
    [format!("{row}-move"), format!("{row}-select")]
        .into_iter()
        .find(|id| ui.has(id))
        .unwrap_or(row)
}

fn focus_board_more(ui: &mut Ui<'_>) {
    ui.focus_node("board-count");
    ui.press("shift-tab");
    focus_is(ui, "board-more");
}

fn assert_busy(ui: &mut Ui<'_>, button: &str) {
    let busy = ui.node(button);
    assert_eq!(
        (busy.role, busy.label.as_str(), busy.pending),
        (Role::Button, copy::LOADING, true)
    );
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_board_of_1001_cards_draws_its_end_under_the_columns_and_no_cap_line(cx: &mut TestAppContext) {
    let (_, mut ui) = open_board(cx, &["large-section=CASE1:Board:1001"]);

    let held: Vec<usize> = columns(&ui).iter().map(Vec::len).collect();
    assert_eq!(held.iter().sum::<usize>(), 1000);
    assert_role(&mut ui, "board-columns", Role::Group, copy::BOARD_COLUMNS);
    for (at, rows) in held.iter().enumerate() {
        let count = ui.label(&format!("board-column-{at}-count"));
        assert_eq!(count, copy::counted(*rows, true));
        assert!(count.ends_with('+'), "{count}");
    }
    assert_eq!(ui.label("board-count"), "1,000+ issues");
    assert_role(&mut ui, "board-end", Role::Label, &cut_off_line(1000));
    assert_role(
        &mut ui,
        "board-more",
        Role::Button,
        &copy::load_more_in(ListPlace::Board, 1000),
    );
    assert!(ui.bounds("board-end").top() >= ui.bounds("board-columns").bottom());
    assert!(ui.bounds("board-more").top() >= ui.bounds("board-columns").bottom());
    none(ui.find("board-cap"));
}

#[gpui::test]
fn a_whole_board_draws_no_end(cx: &mut TestAppContext) {
    let fake = site(&["large-section=CASE1:Board:40"]);

    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    assert_eq!(columns(&ui).iter().map(Vec::len).sum::<usize>(), 40);
    none(ui.find("board-end"));
    none(ui.find("board-more"));
    assert_eq!(ui.label("board-count"), "40 issues");
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn each_backlog_section_draws_its_own_end_under_its_rows_and_a_folded_one_draws_none(
    cx: &mut TestAppContext,
) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:1500",
        "large-section=CASE:Sprint 16:0",
        "large-section=CASE:Backlog:100",
        "section-page-fail=CASE:Backlog:1",
    ]);
    let mut ui = open_scrum_backlog(cx, &fake, &["backlog-sprint-14-end", "backlog-section-end"]);

    assert_role(
        &mut ui,
        "backlog-sprint-14-end",
        Role::Label,
        &cut_off_line(1000),
    );
    assert_role(
        &mut ui,
        "backlog-sprint-14-more",
        Role::Button,
        &copy::load_more_in(ListPlace::Sprint("Sprint 14"), 1000),
    );
    assert_role(
        &mut ui,
        "backlog-sprint-16-empty",
        Role::Status,
        copy::SPRINT_SECTION_EMPTY,
    );
    assert_role(
        &mut ui,
        "backlog-section-end",
        Role::Alert,
        &copy::page_failed_line(0),
    );
    assert_role(
        &mut ui,
        "backlog-section-more",
        Role::Button,
        &copy::try_again_in(ListPlace::Backlog, 0),
    );
    for head in [SPRINT_15, SPRINT_16] {
        none(ui.find(&format!("{head}-end")));
        none(ui.find(&format!("{head}-more")));
    }
    scroll_backlog_to_last(&mut ui);
    let head = ui.bounds(UNPLANNED);
    assert!(ui.bounds("backlog-section-end").top() >= head.bottom());
    assert!(ui.bounds("backlog-section-more").top() >= head.bottom());
    assert!(
        ui.bounds("backlog-section-end").top() >= ui.bounds("backlog-sprint-16-empty").bottom()
    );

    ui.click(SPRINT_14);

    none(ui.find("backlog-sprint-14-end"));
    none(ui.find("backlog-sprint-14-more"));
    some(ui.find("backlog-section-end"));
}

#[gpui::test]
fn a_kanban_backlog_draws_its_sections_region_and_the_end_of_its_list(cx: &mut TestAppContext) {
    let fake = site(&["large-section=CASE1:Backlog:1100"]);
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE1");
    await_has_all(&mut ui, &["backlog-list-end"]);

    some(ui.find("backlog-sections"));
    none(ui.find("backlog-rows"));
    assert_eq!(kanban_keys(&ui).len(), 1000);
    assert_role(
        &mut ui,
        "backlog-list-end",
        Role::Label,
        &cut_off_line(1000),
    );
    assert_role(
        &mut ui,
        "backlog-list-more",
        Role::Button,
        &copy::load_more_in(ListPlace::Backlog, 1000),
    );
    none(ui.find("backlog-list-cap"));
}

#[gpui::test]
fn cards_open_and_the_press_stays_busy_while_the_board_loads_more(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_board(cx, &["large-section=CASE1:Board:2300"]);
    let held = fake.hold_section_page(FakeSection::Cards(CASE1_BOARD), PRESS_SECOND_PAGE);
    let (first, second) = (columns(&ui)[0][0].clone(), columns(&ui)[1][0].clone());
    focus_board_more(&mut ui);

    ui.activate("enter");

    assert_busy(&mut ui, "board-more");
    assert_eq!(ui.label("board-end"), cut_off_line(1000));
    ui.click(&card(&first));
    assert_issue_pane(&mut ui, &first);
    ui.click(&card(&second));
    assert_issue_pane(&mut ui, &second);
    ui.press("shift-tab");
    assert_ne!(ui.focused_id().as_deref(), Some("board-more"));
    assert_busy(&mut ui, "board-more");
    held.release();
    await_label(&mut ui, "board-end", &cut_off_line(2000));

    assert!(!ui.node("board-more").pending);
    assert_issue_pane(&mut ui, &second);
}

#[gpui::test]
fn rows_open_and_tick_and_another_sections_button_works_during_a_press_in_the_backlog(
    cx: &mut TestAppContext,
) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:2300",
        "large-section=CASE:Backlog:2300",
    ]);
    let mut ui = open_scrum_backlog(
        cx,
        &fake,
        &["backlog-sprint-14-more", "backlog-section-more"],
    );
    let rows = keys_of(&ui, SPRINT_14);
    let held = fake.hold_section_page(FakeSection::Sprint(14), PRESS_SECOND_PAGE);

    ui.click("backlog-sprint-14-more");

    assert_busy(&mut ui, "backlog-sprint-14-more");
    ui.click(&row_of(&rows[0]));
    assert_issue_pane(&mut ui, &rows[0]);
    ui.click(&format!("{}-select", row_of(&rows[1])));
    assert_eq!(ticked(&mut ui), [rows[1].clone()]);
    ui.click("backlog-section-more");
    await_label(&mut ui, "backlog-section-end", &cut_off_line(2000));

    assert_eq!(keys_of(&ui, UNPLANNED).len(), 2000);
    assert_busy(&mut ui, "backlog-sprint-14-more");
    assert_eq!(ui.label("backlog-sprint-14-end"), cut_off_line(1000));
    assert_eq!(ticked(&mut ui), [rows[1].clone()]);
    assert_issue_pane(&mut ui, &rows[0]);
    held.release();
    await_label(&mut ui, "backlog-sprint-14-end", &cut_off_line(2000));
    assert!(!ui.node("backlog-sprint-14-more").pending);
    assert_eq!(ticked(&mut ui), [rows[1].clone()]);
}

#[gpui::test]
fn a_failed_board_list_offers_try_again_and_a_failed_first_page_offers_a_failed_end_with_dashes(
    cx: &mut TestAppContext,
) {
    let fake = site(&["large-section=CASE1:Board:1300"]);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CASE1");
    fake.refuse_next(Call::Boards, 500);
    ui.show_board("CASE1");
    await_has_all(&mut ui, &["board-failure"]);

    assert_role(&mut ui, "board-failure", Role::Group, copy::BOARD_FAILED);
    assert_role(
        &mut ui,
        "board-retry",
        Role::Button,
        j4m_app::strings::TRY_AGAIN,
    );
    none(ui.find("board-end"));
    none(ui.find("board-more"));
    none(ui.find("board-columns"));
    scenario::apply(&fake, "section-page-fail=CASE1:Board:1").unwrap();

    ui.click("board-retry");
    await_has_all(&mut ui, &["board-end"]);

    none(ui.find("board-failure"));
    none(ui.find("board-retry"));
    assert_role(
        &mut ui,
        "board-end",
        Role::Alert,
        &copy::page_failed_line(0),
    );
    assert_role(
        &mut ui,
        "board-more",
        Role::Button,
        &copy::try_again_in(ListPlace::Board, 0),
    );
    let shown = columns(&ui);
    let dashes: Vec<String> = (0..shown.len())
        .map(|at| ui.label(&format!("board-column-{at}-count")))
        .collect();
    assert_eq!(dashes, vec![copy::NO_COUNT; shown.len()]);
    assert_eq!(ui.label("board-count"), copy::NO_COUNT);
    assert_eq!(shown.concat(), Vec::<String>::new());
}

#[gpui::test]
fn shift_tab_walks_back_from_the_toolbar_to_the_board_end_and_the_last_card_and_enter_presses(
    cx: &mut TestAppContext,
) {
    let (_, mut ui) = open_board(cx, &["large-section=CASE1:Board:1001"]);
    let last_column = columns(&ui).len() - 1;
    let last = columns(&ui)[last_column].last().unwrap().clone();

    focus_board_more(&mut ui);
    lands_on(&mut ui, "board-more", "board");
    ui.press("shift-tab");
    lands_on(
        &mut ui,
        &card(&last),
        &format!("board-column-{last_column}"),
    );
    ui.press("tab");
    lands_on(&mut ui, "board-more", "board");
    ui.press("tab");
    focus_is(&mut ui, "board-count");
    ui.press("shift-tab");
    ui.activate("enter");
    await_gone(&mut ui, "board-end");

    assert_eq!(columns(&ui).iter().map(Vec::len).sum::<usize>(), 1001);
    none(ui.find("board-more"));
}

#[gpui::test]
fn tab_reaches_each_sections_button_after_its_last_row_and_scrolls_it_into_view(
    cx: &mut TestAppContext,
) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:2300",
        "large-section=CASE:Backlog:1300",
    ]);
    let mut ui = open_scrum_backlog(
        cx,
        &fake,
        &["backlog-sprint-14-more", "backlog-section-more"],
    );
    let last_of_backlog = keys_of(&ui, UNPLANNED).last().unwrap().clone();
    let last_of_sprint = keys_of(&ui, SPRINT_14).last().unwrap().clone();

    scroll_backlog_to_last(&mut ui);
    let stop = last_stop(&mut ui, &last_of_backlog);
    ui.focus_node(&stop);
    scroll_backlog_to(&mut ui, 0);
    ui.press("tab");
    lands_on(&mut ui, "backlog-section-more", "backlog-sections");
    ui.press("shift-tab");
    lands_on(&mut ui, &stop, "backlog-sections");

    scroll_backlog_to(&mut ui, 996);
    let stop = last_stop(&mut ui, &last_of_sprint);
    ui.focus_node(&stop);
    ui.press("tab");
    lands_on(&mut ui, "backlog-sprint-14-more", "backlog-sections");
    ui.press("tab");
    focus_is(&mut ui, SPRINT_15);
    ui.press("shift-tab");
    ui.activate("enter");
    await_label(&mut ui, "backlog-sprint-14-end", &cut_off_line(2000));

    assert_eq!(keys_of(&ui, SPRINT_14).len(), 2000);
}

#[gpui::test]
fn the_scrum_ends_name_their_lists_with_the_rows_shown_cut_off_and_failed(cx: &mut TestAppContext) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:2300",
        "large-section=CASE:Backlog:2100",
        "section-page-fail=CASE:Backlog:12",
    ]);
    let mut ui = open_scrum_backlog(
        cx,
        &fake,
        &["backlog-sprint-14-more", "backlog-section-more"],
    );

    assert_eq!(
        ui.label("backlog-sprint-14-more"),
        "Load more in Sprint 14: 1,000 shown, Jira has more"
    );
    assert_eq!(
        ui.label("backlog-section-more"),
        "Load more in the Backlog: 1,000 shown, Jira has more"
    );
    ui.click("backlog-section-more");
    await_label(
        &mut ui,
        "backlog-section-end",
        &copy::page_failed_line(1100),
    );

    assert_eq!(
        ui.label("backlog-section-more"),
        "Try again in the Backlog: 1,100 shown, a page did not load"
    );
    assert_eq!(ui.node("backlog-section-more").role, Role::Button);
}

#[gpui::test]
fn the_board_and_the_kanban_list_name_their_lists_cut_off_and_failed(cx: &mut TestAppContext) {
    let fake = site(&[
        "large-section=CASE1:Backlog:2100",
        "large-section=CASE1:Board:2100",
        "section-page-fail=CASE1:Backlog:12",
        "section-page-fail=CASE1:Board:12",
    ]);
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");
    await_has_all(&mut ui, &["board-end"]);

    assert_eq!(
        ui.label("board-more"),
        "Load more on the board: 1,000 shown, Jira has more"
    );
    ui.click("board-more");
    await_label(&mut ui, "board-end", &copy::page_failed_line(1100));
    assert_eq!(
        ui.label("board-more"),
        "Try again on the board: 1,100 shown, a page did not load"
    );
    ui.click("board-tab-backlog");
    await_has_all(&mut ui, &["backlog-list-end"]);
    assert_eq!(
        ui.label("backlog-list-more"),
        "Load more in the Backlog: 1,000 shown, Jira has more"
    );
    ui.click("backlog-list-more");
    await_label(&mut ui, "backlog-list-end", &copy::page_failed_line(1100));

    assert_eq!(
        ui.label("backlog-list-more"),
        "Try again in the Backlog: 1,100 shown, a page did not load"
    );
}

#[gpui::test]
fn focus_stays_on_the_button_while_jira_has_more(cx: &mut TestAppContext) {
    let (_, mut ui) = open_board(cx, &["large-section=CASE1:Board:2300"]);
    focus_board_more(&mut ui);

    ui.activate("enter");
    await_label(&mut ui, "board-end", &cut_off_line(2000));

    focus_is(&mut ui, "board-more");
    assert_eq!(
        ui.label("board-more"),
        copy::load_more_in(ListPlace::Board, 2000)
    );
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn the_press_that_ends_the_board_lands_focus_on_the_first_card_it_added_in_sight(
    cx: &mut TestAppContext,
) {
    let (_, mut ui) = open_board(cx, &["large-section=CASE1:Board:1300"]);
    let before: Vec<String> = columns(&ui).concat();
    focus_board_more(&mut ui);

    ui.activate("enter");
    await_gone(&mut ui, "board-end");

    let added = board_added(&ui).unwrap();
    assert!(!before.contains(&added));
    let column = columns(&ui)
        .iter()
        .position(|keys| keys.contains(&added))
        .unwrap();
    lands_on(&mut ui, &card(&added), &format!("board-column-{column}"));
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn the_press_that_ends_a_section_lands_focus_on_the_first_row_it_added_in_sight(
    cx: &mut TestAppContext,
) {
    let fake = site(&["large-section=CASE:Sprint 14:1300"]);
    let mut ui = open_scrum_backlog(cx, &fake, &["backlog-sprint-14-more"]);
    let before = keys_of(&ui, SPRINT_14);
    ui.focus_node(SPRINT_15);
    ui.press("shift-tab");
    focus_is(&mut ui, "backlog-sprint-14-more");

    ui.activate("enter");
    await_gone(&mut ui, "backlog-sprint-14-end");

    let after = keys_of(&ui, SPRINT_14);
    assert_eq!(after.len(), 1300);
    assert_eq!(after[..1000], before[..]);
    lands_on(&mut ui, &row_of(&after[1000]), "backlog-sections");
}

fn press_end_of_a_filtered_board(ui: &mut Ui<'_>, text: &str) {
    ui.focus_node(FILTER);
    ui.type_text(text);
    ui.advance(PAUSE);
    focus_board_more(ui);
    ui.activate("enter");
    await_gone(ui, "board-end");
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_card_the_filter_hides_never_takes_focus_and_the_first_added_card_in_sight_does(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = open_board(cx, &["large-section=CASE1:Board:1300"]);
    let wanted = fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.summary == "Board issue 1200")
            .map(|issue| issue.key.clone())
            .unwrap()
    });

    press_end_of_a_filtered_board(&mut ui, "issue 12");

    assert_eq!(board_added(&ui), Some(wanted.clone()));
    let column = columns(&ui)
        .iter()
        .position(|keys| keys.contains(&wanted))
        .unwrap();
    lands_on(&mut ui, &card(&wanted), &format!("board-column-{column}"));
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn when_the_filter_hides_every_added_card_focus_lands_on_the_last_card_in_sight(
    cx: &mut TestAppContext,
) {
    let (_, mut ui) = open_board(cx, &["large-section=CASE1:Board:1300"]);

    press_end_of_a_filtered_board(&mut ui, "issue 9");

    let shown = columns(&ui);
    let column = shown.iter().rposition(|keys| !keys.is_empty()).unwrap();
    let last = shown[column].last().unwrap();
    lands_on(&mut ui, &card(last), &format!("board-column-{column}"));
}

#[gpui::test]
fn a_press_leaves_focus_where_the_manager_moved_it(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_board(cx, &["large-section=CASE1:Board:1300"]);
    let held = fake.hold_section_page(FakeSection::Cards(CASE1_BOARD), 11);
    let first = columns(&ui)[0][0].clone();
    focus_board_more(&mut ui);
    ui.activate("enter");
    ui.focus_node(&card(&first));

    held.release();
    await_gone(&mut ui, "board-end");

    focus_is(&mut ui, &card(&first));
}

#[gpui::test]
fn a_heads_count_reads_as_a_label_during_a_press_and_settles_to_a_status_once(
    cx: &mut TestAppContext,
) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:2300",
        "large-section=CASE:Backlog:100",
    ]);
    let mut ui = open_scrum_backlog(cx, &fake, &["backlog-sprint-14-more"]);
    let ids = ["backlog-sprint-14-count"];
    assert_eq!(roles_of(&mut ui, &ids), [Role::Status]);
    let held = fake.hold_section_page(FakeSection::Sprint(14), PRESS_SECOND_PAGE);

    ui.click("backlog-sprint-14-more");

    assert_eq!(roles_of(&mut ui, &ids), [Role::Label]);
    assert_eq!(ui.label("backlog-sprint-14-count"), "1,100+ issues");
    assert_busy(&mut ui, "backlog-sprint-14-more");
    let frames = roles_while_landing(&mut ui, held, &ids);

    assert_label_then_status_once(&frames, &ids);
    assert_eq!(roles_of(&mut ui, &ids), [Role::Status]);
    assert_eq!(ui.label("backlog-sprint-14-count"), "2,000+ issues");
    for part in ["todo", "progress", "done"] {
        assert_eq!(
            ui.node(&format!("backlog-sprint-14-count-{part}")).role,
            Role::Label
        );
    }
}

#[gpui::test]
fn the_backlog_sections_count_and_the_tab_count_read_as_labels_during_its_press(
    cx: &mut TestAppContext,
) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:100",
        "large-section=CASE:Backlog:2300",
    ]);
    let mut ui = open_scrum_backlog(cx, &fake, &["backlog-section-more"]);
    let ids = ["backlog-section-count", "board-tab-backlog-count"];
    assert_eq!(roles_of(&mut ui, &ids), [Role::Status; 2]);
    let held = fake.hold_section_page(FakeSection::Backlog(1), PRESS_SECOND_PAGE);

    ui.click("backlog-section-more");

    assert_eq!(roles_of(&mut ui, &ids), [Role::Label; 2]);
    assert_eq!(heard(&mut ui, "backlog-sprint-14-count"), Role::Status);
    assert_busy(&mut ui, "backlog-section-more");
    let frames = roles_while_landing(&mut ui, held, &ids);

    assert_label_then_status_once(&frames, &ids);
    assert_eq!(roles_of(&mut ui, &ids), [Role::Status; 2]);
}

#[gpui::test]
fn column_counts_and_the_toolbar_read_as_labels_during_a_press_and_settle_to_a_status_once(
    cx: &mut TestAppContext,
) {
    let (fake, mut ui) = open_board(cx, &["large-section=CASE1:Board:2300"]);
    let mut ids: Vec<String> = (0..columns(&ui).len())
        .map(|at| format!("board-column-{at}-count"))
        .collect();
    ids.push("board-count".to_owned());
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    assert_eq!(roles_of(&mut ui, &ids), vec![Role::Status; ids.len()]);
    let held = fake.hold_section_page(FakeSection::Cards(CASE1_BOARD), PRESS_SECOND_PAGE);

    ui.click("board-more");

    assert_eq!(roles_of(&mut ui, &ids), vec![Role::Label; ids.len()]);
    assert_busy(&mut ui, "board-more");
    let frames = roles_while_landing(&mut ui, held, &ids);

    assert_label_then_status_once(&frames, &ids);
    assert_eq!(roles_of(&mut ui, &ids), vec![Role::Status; ids.len()]);
}

#[gpui::test]
fn a_failed_page_is_an_alert_and_the_busy_button_while_it_retries_is_not(cx: &mut TestAppContext) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:2300",
        "section-page-fail=CASE:Sprint 14:12",
    ]);
    let mut ui = open_scrum_backlog(cx, &fake, &["backlog-sprint-14-more"]);
    assert_eq!(ui.node("backlog-sprint-14-end").role, Role::Label);

    ui.click("backlog-sprint-14-more");
    await_label(
        &mut ui,
        "backlog-sprint-14-end",
        &copy::page_failed_line(1100),
    );

    assert_eq!(ui.node("backlog-sprint-14-end").role, Role::Alert);
    assert!(!ui.node("backlog-sprint-14-more").pending);
    let held = fake.hold_section_page(FakeSection::Sprint(14), PRESS_SECOND_PAGE);
    ui.click("backlog-sprint-14-more");
    assert_busy(&mut ui, "backlog-sprint-14-more");
    assert_ne!(ui.node("backlog-sprint-14-end").role, Role::Alert);
    held.release();
    await_label(&mut ui, "backlog-sprint-14-end", &cut_off_line(2000));
}

#[gpui::test]
fn heads_counts_empty_lines_and_ends_out_of_view_stay_in_the_tree_and_an_assistive_press_loads(
    cx: &mut TestAppContext,
) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:2300",
        "large-section=CASE:Sprint 16:0",
        "large-section=CASE:Backlog:1300",
    ]);
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.resize(900., 700.);
    await_has_all(&mut ui, &["backlog-section-more"]);
    ui.resize(900., 700.);

    let drawn_rows = ui
        .nodes()
        .into_iter()
        .filter(|node| node.role == Role::ListItem && node.id.starts_with("backlog-row-"))
        .count();
    assert!(drawn_rows < 200, "{drawn_rows} rows in the tree");
    for head in [SPRINT_15, SPRINT_16, UNPLANNED] {
        let held = section(&ui, head);
        some(ui.find(head));
        assert_eq!(ui.label(&format!("{head}-count")), held.count_text);
        let counts = held.counts.clone().map(|count| count.count);
        assert_eq!(
            section_counts(&mut ui, head)[..3],
            counts,
            "{head} categories"
        );
    }
    assert_eq!(
        section_counts(&mut ui, SPRINT_16),
        ["0", "0", "0", "0 issues"]
    );
    assert_role(
        &mut ui,
        "backlog-sprint-16-empty",
        Role::Status,
        copy::SPRINT_SECTION_EMPTY,
    );
    assert_role(
        &mut ui,
        "backlog-section-end",
        Role::Label,
        &cut_off_line(1000),
    );
    assert_role(
        &mut ui,
        "backlog-section-more",
        Role::Button,
        &copy::load_more_in(ListPlace::Backlog, 1000),
    );
    let before = fake.requests().len();

    ui.click("backlog-section-more");
    await_gone(&mut ui, "backlog-section-end");

    assert_eq!(keys_of(&ui, UNPLANNED).len(), 1300);
    assert!(fake.requests().len() > before);
    none(ui.find("backlog-section-more"));
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_page_joining_an_upper_section_leaves_the_rows_on_screen_where_they_are(
    cx: &mut TestAppContext,
) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:2300",
        "large-section=CASE:Backlog:1300",
    ]);
    let mut ui = open_scrum_backlog(
        cx,
        &fake,
        &["backlog-sprint-14-more", "backlog-section-more"],
    );
    scroll_backlog_to_last(&mut ui);
    let key = keys_of(&ui, UNPLANNED)
        .into_iter()
        .find(|key| ui.shown(&row_of(key)))
        .unwrap();
    let at = ui.bounds(&row_of(&key));

    ui.click("backlog-sprint-14-more");
    await_label(&mut ui, "backlog-sprint-14-end", &cut_off_line(2000));
    ui.redraw();

    assert!(ui.shown(&row_of(&key)), "{key} left the window");
    assert_eq!(ui.bounds(&row_of(&key)), at);
}

#[gpui::test]
fn the_backlog_toolbar_count_is_named_backlog_count_and_settles_to_a_status_after_a_press(
    cx: &mut TestAppContext,
) {
    let fake = site(&[
        "large-section=CASE:Sprint 14:2300",
        "large-section=CASE:Backlog:100",
    ]);
    let mut ui = open_scrum_backlog(cx, &fake, &["backlog-sprint-14-more"]);
    let ids = ["backlog-count"];
    assert_eq!(roles_of(&mut ui, &ids), [Role::Status]);
    let held = fake.hold_section_page(FakeSection::Sprint(14), PRESS_SECOND_PAGE);

    ui.click("backlog-sprint-14-more");

    assert_eq!(roles_of(&mut ui, &ids), [Role::Label]);
    let frames = roles_while_landing(&mut ui, held, &ids);

    assert_label_then_status_once(&frames, &ids);
    assert_eq!(ui.label("backlog-count"), "2,100+ issues");
}
