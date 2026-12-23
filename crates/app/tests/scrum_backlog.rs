#![allow(clippy::unwrap_used)]

use accesskit::Live;
use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira, Held};
use jira_api::scenario::{
    BacklogMix, BacklogShape, backlog_cap, backlog_shape, cap_issues, close_first_sprint,
    empty_backlog, goal_sprint, label_issue, sprint_state, swap_sprints, two_active,
};
use support::board::{
    CASE_URL, LINE, PLAIN_LINE, SERVER_ERROR, SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED,
    assert_button_opens, assert_epic_pane, assert_issue_pane, assert_no_pane, await_backlog,
    await_loaded, await_that, backlog_rows_in, calls_sent, column_headers, frames_after, heads_in,
    hold_section_reads, mix_world, refresh, row_of, rows_and, section_counts, section_heads,
    section_rows, signed_in_to_backlog, signed_in_to_board, tab_label,
};
use support::board_filters::bar_stops;
use support::epics::{assert_role, focus_is};
use support::{Ui, assert_named, none, some};

mod support;

const ALL_HEADS: [&str; 4] = [SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED];
const BACKLOG_HEADS: [Call; 2] = [Call::Boards, Call::Sprints];
const BACKLOG_PAGES: [Call; 4] = [
    Call::SprintIssues,
    Call::SprintIssues,
    Call::SprintIssues,
    Call::BoardBacklog,
];

fn assert_backlog_reads(sent: &[Call]) {
    assert_eq!(sent[..BACKLOG_HEADS.len()], BACKLOG_HEADS);
    let mut pages: Vec<String> = sent[BACKLOG_HEADS.len()..]
        .iter()
        .map(|call| format!("{call:?}"))
        .collect();
    let mut wanted: Vec<String> = BACKLOG_PAGES
        .iter()
        .map(|call| format!("{call:?}"))
        .collect();
    pages.sort();
    wanted.sort();
    assert_eq!(pages, wanted);
}

fn section(head: &str, keys: &[&String]) -> (String, Vec<String>) {
    let keys = keys.iter().map(|key| (*key).clone()).collect();
    (head.to_owned(), keys)
}

fn mix_rows(mix: &BacklogMix) -> Vec<(String, Vec<String>)> {
    let first: Vec<&String> = mix.keys[..5].iter().collect();
    vec![
        section(SPRINT_14, &first),
        section(SPRINT_15, &[&mix.keys[5], &mix.working]),
        section(SPRINT_16, &[]),
        section(UNPLANNED, &[&mix.keys[6]]),
    ]
}

fn texts(ui: &mut Ui<'_>, ids: &[String]) -> Vec<String> {
    ids.iter().map(|id| ui.label(id)).collect()
}

fn assert_tabs_stand_under_the_header(ui: &mut Ui<'_>, widths: [gpui::Pixels; 2], area: &str) {
    let strip = ui.bounds("board-tabs");
    assert!(strip.top() >= ui.bounds("header").bottom(), "{strip:?}");
    assert!(ui.bounds(area).top() >= strip.bottom(), "{area} {strip:?}");
    let drawn = ["board-tab-board", "board-tab-backlog"].map(|id| ui.bounds(id).size.width);
    assert_eq!(drawn, widths);
}

fn below_the_bar(ui: &mut Ui<'_>, id: &str) -> gpui::Pixels {
    ui.bounds(id).top() - ui.bounds("issues-filters").bottom()
}

fn assert_backlog_loading(ui: &mut Ui<'_>) {
    let skeleton = ui.node("backlog-skeleton");
    assert_eq!(
        (skeleton.role, skeleton.label.as_str()),
        (Role::Status, "Loading the backlog")
    );
    assert_eq!(skeleton.live, Some(Live::Polite));
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    none(section_heads(ui));
    none(ui.find("backlog-note"));
}

fn assert_backlog_failed(ui: &mut Ui<'_>) {
    assert_eq!(
        ui.label("backlog-error"),
        format!("{}. {SERVER_ERROR}", copy::BACKLOG_FAILED)
    );
    assert_role(ui, "backlog-retry", Role::Button, strings::TRY_AGAIN);
    assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
}

fn collapsed_state(ui: &mut Ui<'_>, head: &str) -> Option<bool> {
    ui.node(head).expanded
}

fn requests_for(ui: &Ui<'_>, sprint: &str) -> usize {
    ui.rig
        .requests_of(Call::SprintIssues)
        .into_iter()
        .filter(|request| request.target == sprint)
        .count()
}

#[gpui::test]
fn the_sidebars_board_entry_returns_to_the_board_tab(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    none(ui.find("board-column-0"));

    ui.show_board("CASE");
    await_loaded(&mut ui);

    assert!(ui.node("board-tab-board").selected);
    assert!(!ui.node("board-tab-backlog").selected);
    assert_eq!(column_headers(&mut ui).len(), 4);
    none(ui.find("backlog"));
}

#[gpui::test]
fn the_tab_count_waits_for_a_drawn_backlog(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();

    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_eq!(tab_label(&mut ui), "Backlog");
    none(ui.find("board-tab-backlog-count"));
    assert_eq!(ui.rig.requests_of(Call::BoardBacklog).len(), 0);
    assert_eq!((requests_for(&ui, "15"), requests_for(&ui, "16")), (0, 0));

    ui.show_backlog();
    await_backlog(&mut ui);

    assert_eq!(tab_label(&mut ui), "Backlog, 1");
    assert_eq!(ui.label("board-tab-backlog-count"), "1");
    let tab = ui.bounds("board-tab-backlog");
    let count = ui.bounds("board-tab-backlog-count");
    assert!(count.right() <= tab.right() && count.left() > tab.left());

    ui.click("board-tab-board");
    await_loaded(&mut ui);

    assert_eq!(tab_label(&mut ui), "Backlog, 1");
    assert_eq!(ui.label("board-tab-backlog-count"), "1");
}

#[gpui::test]
fn the_tab_count_follows_each_drawn_backlog(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    empty_backlog(&fake, &mix);

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    assert_eq!(tab_label(&mut ui), "Backlog, 0");
    let _ = cap_issues(&fake, 1_001, None);
    refresh(&mut ui);
    assert_eq!(tab_label(&mut ui), "Backlog, 1,001");
    none(ui.find("backlog-section-more"));
    fake.refuse_next(Call::Sprints, 500);
    refresh(&mut ui);
    assert_eq!(tab_label(&mut ui), "Backlog, 1,001");
    assert_eq!(ui.label("board-tab-backlog-count"), "1,001");
}

#[gpui::test]
fn a_first_load_and_its_failure_show_no_tab_count(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    fake.refuse_next(Call::Sprints, 500);
    let held = fake.hold(Call::Sprints);

    ui.show_backlog();

    assert_eq!(tab_label(&mut ui), "Backlog");
    none(ui.find("board-tab-backlog-count"));
    held.release();
    await_backlog(&mut ui);
    assert_backlog_failed(&mut ui);
    assert_eq!(tab_label(&mut ui), "Backlog");
    none(ui.find("board-tab-backlog-count"));
}

#[gpui::test]
fn a_failed_first_page_of_the_backlog_section_reads_a_dash_on_the_tab(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    fake.refuse_next(Call::BoardBacklog, 500);
    let held = fake.hold(Call::Sprints);

    ui.show_backlog();

    assert_eq!(tab_label(&mut ui), "Backlog");
    none(ui.find("board-tab-backlog-count"));
    held.release();
    await_backlog(&mut ui);

    assert_eq!(tab_label(&mut ui), "Backlog, \u{2014}");
    assert_eq!(ui.label("board-tab-backlog-count"), "\u{2014}");
    assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
    let mut expected = mix_rows(&mix);
    expected[3].1.clear();
    assert_eq!(section_rows(&mut ui), expected);
    none(ui.find("backlog-failure"));
}

#[gpui::test]
fn a_refresh_that_swaps_the_sprints_changes_the_count_and_the_line(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    assert_eq!(ui.label("board-line"), LINE);
    swap_sprints(&fake, &mix);

    refresh(&mut ui);

    assert_eq!(tab_label(&mut ui), "Backlog, 5");
    assert_eq!(
        ui.label("board-line"),
        format!("{PLAIN_LINE} \u{b7} Sprint 15, ends Dec 12")
    );

    for sprint in [14, 15, 16] {
        sprint_state(&fake, sprint, "closed");
    }
    refresh(&mut ui);

    assert_eq!(ui.label("board-line"), PLAIN_LINE);
}

#[gpui::test]
fn the_tabs_and_the_board_line_stay_while_the_backlog_loads_and_fails(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    fake.refuse_next(Call::Sprints, 500);
    let held = fake.hold(Call::Sprints);

    let stays = |frame: &[j4m_app::a11y::Node]| {
        assert!(frame.iter().any(|node| node.id == "board-tabs"));
        assert!(
            frame
                .iter()
                .any(|node| node.id == "board-line" && node.label == LINE)
        );
    };
    for frame in frames_after(&mut ui, "board-tab-backlog") {
        stays(&frame);
    }
    held.release();
    await_backlog(&mut ui);

    assert_backlog_failed(&mut ui);
    stays(&ui.nodes());
    none(section_heads(&mut ui));

    ui.click("board-tab-board");
    await_loaded(&mut ui);

    assert_eq!(column_headers(&mut ui).len(), 4);
}

#[gpui::test]
fn the_backlog_draws_each_sprint_then_the_backlog_in_jiras_rank(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    assert!(ui.node("board-tab-backlog").selected);
    assert_eq!(section_heads(&mut ui), ALL_HEADS);
    assert_eq!(section_rows(&mut ui), mix_rows(&mix));
    for key in [&mix.epic, &mix.subtask, &mix.retired] {
        none(ui.find(&row_of(key)));
    }
    assert_eq!(
        ui.row_in(SPRINT_14).first(),
        Some(&mix.keys[0]),
        "the low priority row stays first"
    );
    none(ui.find("board-column-0"));
}

#[gpui::test]
fn active_sprints_draw_before_future_ones(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    two_active(&fake);

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    assert_eq!(
        section_heads(&mut ui),
        [SPRINT_14, SPRINT_16, SPRINT_15, UNPLANNED]
    );
    for (head, state) in [
        (SPRINT_14, "Active"),
        (SPRINT_16, "Active"),
        (SPRINT_15, "Future"),
    ] {
        assert_eq!(ui.label(&format!("{head}-state")), state);
    }
    assert_eq!(
        ui.label(&format!("{SPRINT_16}-empty")),
        "No issues in the sprint yet"
    );
}

#[gpui::test]
fn a_header_shows_its_name_state_dates_goal_and_counts(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    let parts = ["name", "state", "dates", "goal"].map(|part| format!("{SPRINT_14}-{part}"));
    assert_eq!(
        texts(&mut ui, &parts),
        [
            "Sprint 14",
            "Active",
            "Nov 14 to Nov 28",
            "Intake v2 on staging"
        ]
    );
    for (head, counts) in [
        (SPRINT_14, ["3", "1", "1", "5 issues"]),
        (SPRINT_15, ["1", "1", "0", "2 issues"]),
        (SPRINT_16, ["0", "0", "0", "0 issues"]),
        (UNPLANNED, ["1", "0", "0", "1 issue"]),
    ] {
        assert_eq!(section_counts(&mut ui, head), counts, "{head}");
    }
    assert_eq!(ui.label(&format!("{SPRINT_16}-state")), "Future");
    none(ui.find(&format!("{SPRINT_16}-dates")));
    none(ui.find(&format!("{SPRINT_16}-goal")));
    assert_eq!(ui.label(&format!("{UNPLANNED}-name")), "Backlog");
    assert_eq!(
        ui.label(&format!("{UNPLANNED}-subtitle")),
        "Open issues in no sprint"
    );
    none(ui.find(&format!("{UNPLANNED}-state")));
    let header = ui.node(SPRINT_14);
    assert_eq!(header.role, Role::Button);
    assert_eq!(
        header.label,
        "Sprint 14, Active, Nov 14 to Nov 28, Intake v2 on staging, \
         To do 3, In progress 1, Done 1, 5 issues"
    );
    let name = ui.bounds(&format!("{SPRINT_14}-name"));
    let count = ui.bounds(&format!("{SPRINT_14}-count"));
    assert!(name.right() < count.left(), "{name:?} {count:?}");
}

#[gpui::test]
fn a_goal_that_is_absent_empty_or_blank_draws_no_line(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    goal_sprint(&fake, 14, Some(""));
    goal_sprint(&fake, 15, Some("   "));

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    for head in [SPRINT_14, SPRINT_15, SPRINT_16] {
        none(ui.find(&format!("{head}-goal")));
    }
}

#[gpui::test]
fn an_open_row_leaves_the_sprint_and_its_date_whole_under_both_tabs(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.resize(1600., 800.);
    let whole = ui.bounds("board-line-sprint").size.width;
    let tabs = ["board-tab-board", "board-tab-backlog"].map(|id| ui.bounds(id).size.width);
    ui.resize(1400., 800.);
    let row = row_of(&mix.keys[1]);
    let bar = ui.bounds("issues-filters").top();
    let before = below_the_bar(&mut ui, &row);

    ui.pointer_click_id(&row);

    assert_issue_pane(&mut ui, &mix.keys[1]);
    assert_eq!(ui.bounds("board-line-sprint").size.width, whole);
    assert_eq!(ui.bounds("issues-filters").top(), bar);
    assert_eq!(below_the_bar(&mut ui, &row), before);
    assert_tabs_stand_under_the_header(&mut ui, tabs, "backlog");

    ui.press("escape");
    ui.click("board-tab-board");
    await_loaded(&mut ui);
    let card = format!("card-{}", mix.keys[1]);
    let bar = ui.bounds("issues-filters").top();
    let before = below_the_bar(&mut ui, &card);

    ui.pointer_click_id(&card);

    assert_issue_pane(&mut ui, &mix.keys[1]);
    assert_eq!(ui.bounds("board-line-sprint").size.width, whole);
    assert_eq!(ui.bounds("issues-filters").top(), bar);
    assert_eq!(below_the_bar(&mut ui, &card), before);
    assert_tabs_stand_under_the_header(&mut ui, tabs, "board");
}

fn assert_head_holds_its_parts(ui: &mut Ui<'_>, head: &str, dates: gpui::Pixels) {
    let area = ui.bounds("backlog-sections");
    let drawn = ui.bounds(head);
    assert!(drawn.right() <= area.right(), "{drawn:?} {area:?}");
    let shown = ui.bounds(&format!("{head}-dates")).size.width;
    let name = ui.bounds(&format!("{head}-name")).size.width;
    if shown < dates {
        assert_eq!(name, gpui::px(60.), "the name gives way before the dates");
    }
    let categories = area.size.width >= gpui::px(560.);
    for part in ["count-todo", "count-progress", "count-done"] {
        let id = format!("{head}-{part}");
        assert_eq!(ui.node(&id).role, Role::Label, "{part}");
        assert_eq!(
            ui.bounds(&id).size.width > gpui::px(1.),
            categories,
            "{part}"
        );
    }
    let kept: &[&str] = if categories {
        &[
            "name",
            "state",
            "dates",
            "count-todo",
            "count-progress",
            "count-done",
            "count",
        ]
    } else {
        &["name", "state", "dates", "count"]
    };
    for part in kept {
        let part = ui.bounds(&format!("{head}-{part}"));
        assert!(
            part.size.width > gpui::px(0.)
                && part.left() >= drawn.left()
                && part.right() <= drawn.right()
                && part.bottom() <= drawn.bottom(),
            "{part:?} {drawn:?}"
        );
    }
}

#[gpui::test]
fn a_narrow_section_header_stays_one_line_and_cuts_its_name_then_its_dates(
    cx: &mut TestAppContext,
) {
    let (fake, mix) = mix_world();
    let goal = "Move every intake form, its audit trail and the reassignment queue to staging";
    goal_sprint(&fake, 14, Some(goal));
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.resize(1600., 800.);
    let dates = ui.bounds("backlog-sprint-14-dates").size.width;
    let spoken = ui.label("backlog-sprint-14-dates");

    ui.resize(1100., 720.);
    assert_head_holds_its_parts(&mut ui, SPRINT_14, dates);
    assert_eq!(ui.bounds("backlog-sprint-14-dates").size.width, dates);
    let height = ui.bounds(SPRINT_14).size.height;
    ui.pointer_click_id(&row_of(&mix.keys[1]));
    assert_issue_pane(&mut ui, &mix.keys[1]);

    assert_head_holds_its_parts(&mut ui, SPRINT_14, dates);
    assert_eq!(ui.bounds(SPRINT_14).size.height, height);
    assert!(!ui.shown("backlog-sprint-14-goal"));
    let label = ui.label(SPRINT_14);
    assert!(label.contains(goal), "{label}");
    assert!(label.contains(&spoken), "{label}");
}

#[gpui::test]
fn a_long_sprint_name_is_cut_inside_its_header(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    fake.with_world(|world| {
        world.sprint_mut(14).unwrap().name = "Intake and audit hardening ".repeat(6);
    });
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.resize(1600., 800.);
    let dates = ui.bounds("backlog-sprint-14-dates").size.width;

    ui.resize(1100., 800.);
    ui.pointer_click_id(&row_of(&mix.keys[1]));
    assert_issue_pane(&mut ui, &mix.keys[1]);

    assert_head_holds_its_parts(&mut ui, SPRINT_14, dates);
}

#[gpui::test]
fn a_row_shows_its_fields_and_draws_nothing_for_an_absent_part(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    label_issue(&fake, &mix.keys[2], &["a", "b", "c"]);

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    let first = row_of(&mix.keys[0]);
    assert_eq!(
        ui.label(&first),
        format!(
            "{} Reassign a case from the review queue To Do",
            mix.keys[0]
        )
    );
    let parts =
        ["priority", "type", "label-0", "label-1", "age"].map(|part| format!("{first}-{part}"));
    assert_eq!(
        texts(&mut ui, &parts),
        [
            "Low",
            "Story",
            "Filter by label intake",
            "Filter by label audit",
            "3d"
        ]
    );
    assert_role(
        &mut ui,
        &format!("{first}-epic"),
        Role::Button,
        &copy::open_epic_label(&mix.epic),
    );
    some(ui.find(&format!("{first}-assignee")));
    none(ui.find(&format!("{first}-more-labels")));

    let second = row_of(&mix.keys[1]);
    assert_eq!(ui.label(&format!("{second}-assignee")), copy::UNASSIGNED);
    assert_eq!(ui.label(&format!("{second}-age")), "now");
    none(ui.find(&format!("{second}-epic")));
    none(ui.find(&format!("{second}-label-0")));

    let third = row_of(&mix.keys[2]);
    let parts = ["label-0", "label-1", "more-labels"].map(|part| format!("{third}-{part}"));
    assert_eq!(
        texts(&mut ui, &parts),
        ["Filter by label a", "Filter by label b", "+1"]
    );
    none(ui.find(&format!("{third}-label-2")));
}

#[gpui::test]
fn a_row_drops_its_type_when_the_pane_leaves_it_little_room(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.resize(1100., 800.);
    let kind = format!("{}-type", row_of(&mix.keys[0]));
    some(ui.find(&kind));

    ui.pointer_click_id(&row_of(&mix.keys[1]));

    assert_issue_pane(&mut ui, &mix.keys[1]);
    none(ui.find(&kind));
}

#[gpui::test]
fn a_row_label_is_a_button_that_ticks_its_label_and_opens_nothing(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    let label = format!("{}-label-0", row_of(&mix.keys[0]));
    assert_role(&mut ui, &label, Role::Button, "Filter by label intake");

    ui.pointer_click_id(&label);
    ui.advance(j4m_core::PAUSE);
    ui.settle();

    assert_eq!(ui.label("issues-label"), "Label: intake");
    assert_eq!(
        section_rows(&mut ui),
        [
            section(SPRINT_14, &[&mix.keys[0]]),
            section(SPRINT_15, &[]),
            section(SPRINT_16, &[]),
            section(UNPLANNED, &[]),
        ]
    );
    assert_no_pane(&mut ui);
}

#[gpui::test]
fn a_header_collapses_and_expands_by_click_enter_and_space(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    let open = ui.row_in(SPRINT_15);
    assert_eq!(collapsed_state(&mut ui, SPRINT_15), Some(true));

    ui.pointer_click_id(SPRINT_15);

    assert_eq!(collapsed_state(&mut ui, SPRINT_15), Some(false));
    none(ui.row_in(SPRINT_15));
    none(ui.find(&row_of(&mix.working)));
    assert_eq!(section_heads(&mut ui), ALL_HEADS);
    assert_eq!(
        section_counts(&mut ui, SPRINT_15),
        ["1", "1", "0", "2 issues"]
    );

    ui.tab_to(SPRINT_15);
    ui.activate("enter");
    assert_eq!(collapsed_state(&mut ui, SPRINT_15), Some(true));
    assert_eq!(ui.row_in(SPRINT_15), open);

    ui.activate("space");
    assert_eq!(collapsed_state(&mut ui, SPRINT_15), Some(false));
    none(ui.row_in(SPRINT_15));
    focus_is(&mut ui, SPRINT_15);
}

#[gpui::test]
fn an_empty_sprint_and_an_empty_backlog_explain_themselves(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    empty_backlog(&fake, &mix);

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    assert_role(
        &mut ui,
        &format!("{SPRINT_16}-empty"),
        Role::Status,
        "No issues in the sprint yet",
    );
    assert_role(
        &mut ui,
        &format!("{UNPLANNED}-empty"),
        Role::Status,
        "Every open issue is in a sprint",
    );
    for head in [SPRINT_14, SPRINT_15] {
        none(ui.find(&format!("{head}-empty")));
    }
    ui.pointer_click_id(SPRINT_16);
    none(ui.find(&format!("{SPRINT_16}-empty")));
}

#[gpui::test]
fn a_cut_off_section_ends_under_its_thousandth_row_with_load_more(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let keys = backlog_cap(&fake, 1_001);

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    assert_eq!(ui.label(&format!("{SPRINT_15}-count")), "1,000+ issues");
    let through = ui.scrolled_through("backlog-sections", |ui| rows_and(ui, ""));
    let expected: Vec<String> = keys[..1000].iter().map(|key| row_of(key)).collect();
    assert_eq!(through, expected);
    let end = format!("{SPRINT_15}-end");
    let more = format!("{SPRINT_15}-more");
    assert_role(&mut ui, &end, Role::Label, "1,000 shown. Jira has more.");
    assert_role(
        &mut ui,
        &more,
        Role::Button,
        "Load more in Sprint 15: 1,000 shown, Jira has more",
    );
    assert!(!ui.node(&more).pending);
    assert!(ui.bounds(&end).top() >= ui.bounds(&row_of(&keys[999])).bottom());
    for head in [SPRINT_14, SPRINT_16, UNPLANNED] {
        none(ui.find(&format!("{head}-end")));
        none(ui.find(&format!("{head}-more")));
    }
    none(ui.find(&format!("{SPRINT_15}-cap")));
}

#[gpui::test]
fn a_board_without_an_active_or_future_sprint_draws_the_sections_it_has(cx: &mut TestAppContext) {
    for (shape, heads) in [
        (
            BacklogShape::NoActive,
            vec![SPRINT_15, SPRINT_16, UNPLANNED],
        ),
        (BacklogShape::NoFuture, vec![SPRINT_14, UNPLANNED]),
        (BacklogShape::Neither, vec![UNPLANNED]),
    ] {
        let (fake, mix) = mix_world();
        backlog_shape(&fake, &mix, shape);

        let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

        assert_eq!(section_heads(&mut ui), heads, "{shape:?}");
        some(ui.find("backlog-note"));
    }
}

#[gpui::test]
fn the_jira_note_shows_under_drawn_sections_only_and_opens_the_project(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    fake.refuse_next(Call::Sprints, 500);
    let held = fake.hold(Call::Sprints);
    ui.show_backlog();
    assert_backlog_loading(&mut ui);
    none(ui.find("backlog-open-in-browser"));
    held.release();
    await_backlog(&mut ui);
    assert_backlog_failed(&mut ui);
    assert_eq!(ui.label("backlog-error-heading"), copy::BACKLOG_FAILED);
    assert_eq!(ui.label("backlog-error-line"), SERVER_ERROR);
    none(ui.find("backlog-note"));
    none(ui.find("backlog-open-in-browser"));
    some(ui.find("board-tabs"));

    ui.click("backlog-retry");
    await_backlog(&mut ui);

    assert_role(
        &mut ui,
        "backlog-note",
        Role::Label,
        "Sprints are created, started and completed in Jira.",
    );
    assert_button_opens(&mut ui, "backlog-open-in-browser", CASE_URL);

    fake.refuse_next(Call::Sprints, 500);
    refresh(&mut ui);
    some(ui.find("backlog-error"));
    some(ui.find("backlog-note"));
    some(ui.find("backlog-open-in-browser"));
}

#[gpui::test]
fn a_row_opens_the_issue_and_its_chip_the_epic_and_closing_returns_focus(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    let (second, third) = (row_of(&mix.keys[1]), row_of(&mix.keys[2]));
    let chip = format!("{}-epic", row_of(&mix.keys[0]));

    ui.pointer_click_id(&second);

    assert_issue_pane(&mut ui, &mix.keys[1]);
    ui.press("escape");
    assert_no_pane(&mut ui);
    focus_is(&mut ui, &second);

    ui.tab_to(&third);
    ui.activate("enter");
    assert_issue_pane(&mut ui, &mix.keys[2]);
    ui.press("escape");
    focus_is(&mut ui, &third);

    ui.pointer_click_id(&chip);
    assert_epic_pane(&mut ui, &mix.epic);
    ui.press("escape");
    assert_no_pane(&mut ui);
    focus_is(&mut ui, &chip);

    ui.activate("enter");
    assert_epic_pane(&mut ui, &mix.epic);
    assert!(ui.node("board-tab-backlog").selected);
}

#[gpui::test]
fn tab_walks_headers_and_rows_in_order_with_each_chip_after_its_row(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    let first = row_of(&mix.keys[0]);
    let mut walk = bar_stops();
    walk.extend([SPRINT_14.to_owned(), first.clone()]);
    let parts = ["select", "epic", "label-0", "label-1", "move"];
    walk.extend(parts.map(|part| format!("{first}-{part}")));
    let movable = |key: &String| {
        let row = row_of(key);
        [row.clone(), format!("{row}-select"), format!("{row}-move")]
    };
    walk.extend(mix.keys[1..4].iter().flat_map(movable));
    walk.push(row_of(&mix.keys[4]));
    walk.push(SPRINT_15.to_owned());
    walk.extend([&mix.keys[5], &mix.working].into_iter().flat_map(movable));
    walk.extend([SPRINT_16, UNPLANNED].map(str::to_owned));
    walk.extend(movable(&mix.keys[6]));
    walk.push("backlog-open-in-browser".to_owned());
    ui.tab_to("board-tab-backlog");

    let expected: Vec<Option<String>> = walk.iter().cloned().map(Some).collect();
    assert_eq!(ui.tab_stops(expected.len()), expected);

    ui.pointer_click_id(SPRINT_14);
    ui.tab_to(SPRINT_14);
    assert_eq!(ui.tab_stops(1), [Some(SPRINT_15.to_owned())]);
}

#[gpui::test]
fn tabbing_to_a_row_below_the_fold_scrolls_it_into_view(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let keys = backlog_cap(&fake, 40);
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.resize(1200., 500.);
    let row = row_of(&keys[29]);
    assert!(!ui.shown(&row), "the row is already drawn");

    ui.tab_to(&row);
    ui.settle();

    let (view, row) = (ui.bounds("backlog-sections"), ui.bounds(&row));
    assert!(
        row.top() >= view.top() && row.bottom() <= view.bottom(),
        "{row:?} {view:?}"
    );

    ui.tab_to(&row_of(&keys[39]));
    for part in ["select", "move"] {
        ui.press("tab");
        focus_is(&mut ui, &format!("{}-{part}", row_of(&keys[39])));
    }
    let below = [SPRINT_16, UNPLANNED, "backlog-open-in-browser"];
    for stop in below {
        ui.press("tab");
        focus_is(&mut ui, stop);
    }
    for stop in below.iter().rev().skip(1) {
        ui.press("shift-tab");
        focus_is(&mut ui, stop);
    }
}

#[gpui::test]
fn the_skeleton_lasts_until_the_heads_answer_and_each_section_pages_on_its_own(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let keys = backlog_cap(&fake, 150);
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    let first = fake.hold_on(Call::SprintIssues, "15");

    let frames = frames_after(&mut ui, "board-tab-backlog");
    let skeleton = frames
        .iter()
        .take_while(|frame| frame.iter().any(|node| node.id == "backlog-skeleton"));
    for frame in skeleton {
        assert!(
            frame
                .iter()
                .any(|node| node.id == "refresh-status" && node.label == copy::SYNC_REFRESHING)
        );
        none(heads_in(frame));
    }
    let last = frames.last().unwrap();
    assert!(last.iter().all(|node| node.id != "backlog-skeleton"));
    assert_eq!(heads_in(last), ALL_HEADS);
    await_that(&mut ui, "the first page request", |ui| {
        requests_for(ui, "15") == 1
    });
    none(ui.find("backlog-skeleton"));
    assert_eq!(section_heads(&mut ui), ALL_HEADS);
    let busy = ui.node(&format!("{SPRINT_15}-more"));
    assert_eq!(
        (busy.role, busy.label.as_str()),
        (Role::Button, copy::LOADING)
    );
    assert!(busy.pending);
    none(ui.find(&format!("{SPRINT_15}-end")));
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    assert_eq!(ui.row_in(SPRINT_15), Vec::<String>::new());
    let second = fake.hold_on(Call::SprintIssues, "15");
    first.release();
    await_that(&mut ui, "the second page request", |ui| {
        requests_for(ui, "15") == 2
    });
    assert!(ui.node(&format!("{SPRINT_15}-more")).pending);
    none(ui.find(&format!("{SPRINT_15}-end")));

    second.release();
    await_backlog(&mut ui);

    none(ui.find("backlog-skeleton"));
    none(ui.find(&format!("{SPRINT_15}-more")));
    assert_eq!(ui.label("refresh-status"), "Updated just now");
    let through = ui.scrolled_through("backlog-sections", |ui| rows_and(ui, ""));
    let expected: Vec<String> = keys.iter().map(|key| row_of(key)).collect();
    assert_eq!(through, expected);
}

#[gpui::test]
fn try_again_with_nothing_kept_loads_the_backlog_anew(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    fake.refuse_next(Call::Sprints, 500);
    ui.show_backlog();
    await_backlog(&mut ui);
    assert_backlog_failed(&mut ui);

    fake.refuse_next(Call::Sprints, 500);
    ui.click("backlog-retry");
    await_backlog(&mut ui);
    assert_backlog_failed(&mut ui);

    ui.rig.jira.clear_requests();
    let list = fake.hold(Call::Boards);
    ui.tab_to("backlog-retry");
    ui.activate("enter");

    assert_backlog_loading(&mut ui);
    none(ui.find("backlog-error"));
    none(ui.find("backlog-retry"));

    list.release();
    await_backlog(&mut ui);

    assert_backlog_reads(&calls_sent(&ui));
    assert_eq!(section_rows(&mut ui), mix_rows(&mix));
    assert_eq!(ui.label("refresh-status"), "Updated just now");
}

#[gpui::test]
fn a_revisit_shows_the_kept_sections_then_replaces_them(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.click("board-tab-board");
    await_loaded(&mut ui);
    swap_sprints(&fake, &mix);
    let held = hold_section_reads(&fake);

    let frames = frames_after(&mut ui, "board-tab-backlog");
    let kept = mix_rows(&mix);
    let listed = kept[1..].to_vec();
    for frame in &frames {
        let rows = backlog_rows_in(frame);
        assert!(rows == kept || rows == listed, "{rows:?}");
        none(frame.iter().filter(|node| node.id == "backlog-skeleton"));
    }
    assert_eq!(backlog_rows_in(frames.last().unwrap()), listed);
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    for head in [SPRINT_15, SPRINT_16] {
        none(ui.find(&format!("{head}-more")));
    }

    held.into_iter().for_each(Held::release);
    await_backlog(&mut ui);

    assert_eq!(section_heads(&mut ui), [SPRINT_15, SPRINT_16, UNPLANNED]);
    assert_eq!(ui.label(&format!("{SPRINT_15}-state")), "Active");
    let mut unplanned = mix.keys[..4].to_vec();
    unplanned.push(mix.keys[6].clone());
    assert_eq!(ui.row_in(UNPLANNED), unplanned);
    assert_eq!(ui.label("refresh-status"), "Updated just now");
    for head in ALL_HEADS {
        none(ui.find(&format!("{head}-more")));
    }
}

#[gpui::test]
fn a_failed_refresh_keeps_the_sections_under_the_failed_end(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    fake.refuse_next(Call::BoardBacklog, 500);

    refresh(&mut ui);

    let failed = |ui: &mut Ui<'_>| {
        assert_role(
            ui,
            "backlog-section-end",
            Role::Alert,
            "1 shown. A page did not load.",
        );
        assert_role(
            ui,
            "backlog-section-more",
            Role::Button,
            "Try again in the Backlog: 1 shown, a page did not load",
        );
        assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
        assert_eq!(ui.label("board-tab-backlog-count"), "1");
        none(ui.find("backlog-error"));
    };
    failed(&mut ui);
    assert_eq!(section_rows(&mut ui), mix_rows(&mix));
    for head in [SPRINT_14, SPRINT_15, SPRINT_16] {
        none(ui.find(&format!("{head}-more")));
    }
    assert_named(&mut ui);

    fake.refuse_next(Call::BoardBacklog, 500);
    ui.click("backlog-section-more");
    await_backlog(&mut ui);
    failed(&mut ui);
    assert_eq!(section_rows(&mut ui), mix_rows(&mix));

    empty_backlog(&fake, &mix);
    let held = fake.hold(Call::BoardBacklog);
    ui.tab_to("backlog-section-more");
    ui.activate("enter");

    none(ui.find("backlog-error"));
    none(ui.find("backlog-skeleton"));
    assert_eq!(section_rows(&mut ui), mix_rows(&mix));
    let busy = ui.node("backlog-section-more");
    assert_eq!(
        (busy.role, busy.label.as_str()),
        (Role::Button, copy::LOADING)
    );
    assert!(busy.pending);
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);

    held.release();
    await_backlog(&mut ui);

    none(ui.row_in(UNPLANNED));
    none(ui.find("backlog-section-more"));
    assert_eq!(ui.label("refresh-status"), "Updated just now");
}

#[gpui::test]
fn a_collapsed_section_stays_collapsed_across_the_pane_and_the_board_tab(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    ui.pointer_click_id(SPRINT_15);

    ui.pointer_click_id(&row_of(&mix.keys[1]));
    assert_issue_pane(&mut ui, &mix.keys[1]);
    ui.press("escape");
    ui.click("board-tab-board");
    await_loaded(&mut ui);
    some(ui.find("board-column-0"));
    ui.show_backlog();
    await_backlog(&mut ui);

    assert_eq!(collapsed_state(&mut ui, SPRINT_15), Some(false));
    assert_eq!(collapsed_state(&mut ui, SPRINT_14), Some(true));
    none(ui.row_in(SPRINT_15));
}

#[gpui::test]
fn collapsing_and_switching_tabs_answer_while_the_backlog_loads(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");
    let held = hold_section_reads(&fake);
    ui.click("refresh");
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);

    ui.pointer_click_id(SPRINT_14);

    assert_eq!(collapsed_state(&mut ui, SPRINT_14), Some(false));
    none(ui.row_in(SPRINT_14));

    ui.click("board-tab-board");

    assert!(ui.node("board-tab-board").selected);
    assert_eq!(column_headers(&mut ui).len(), 4);
    held.into_iter().for_each(Held::release);
}

#[gpui::test]
fn every_backlog_control_has_a_role_a_label_and_a_unique_id(cx: &mut TestAppContext) {
    let (fake, mix) = mix_world();
    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    assert_named(&mut ui);
    assert_role(&mut ui, "board-tabs", Role::TabList, "Board views");
    assert_role(&mut ui, "board-tab-board", Role::Tab, "Board");
    assert_role(&mut ui, "board-tab-backlog", Role::Tab, "Backlog, 1");
    assert_role(&mut ui, "backlog", Role::Group, "Backlog");
    for head in ALL_HEADS {
        let node = ui.node(head);
        assert_eq!((node.role, node.expanded), (Role::Button, Some(true)));
        ui.tab_to(head);
    }
    assert_eq!(ui.node(&row_of(&mix.keys[0])).role, Role::ListItem);
    assert_role(
        &mut ui,
        "backlog-open-in-browser",
        Role::Button,
        strings::OPEN_IN_BROWSER,
    );
    ui.tab_to("board-tab-board");
    ui.activate("enter");
    await_loaded(&mut ui);
    assert!(ui.node("board-tab-board").selected);
    ui.tab_to("board-tab-backlog");
    ui.activate("space");
    await_backlog(&mut ui);
    assert!(ui.node("board-tab-backlog").selected);

    fake.refuse_next(Call::Sprints, 500);
    refresh(&mut ui);
    assert_named(&mut ui);
    ui.tab_to("backlog-retry");
}

#[gpui::test]
fn closing_the_first_sprint_draws_the_board_line_without_a_sprint(cx: &mut TestAppContext) {
    let (fake, _) = mix_world();
    close_first_sprint(&fake);

    let mut ui = signed_in_to_backlog(cx, &fake, "CASE");

    assert_eq!(ui.label("board-line"), PLAIN_LINE);
    assert_eq!(section_heads(&mut ui), [SPRINT_15, SPRINT_16, UNPLANNED]);
}
