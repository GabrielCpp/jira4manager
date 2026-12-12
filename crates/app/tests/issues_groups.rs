#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_core::snapshot::{GroupFoot, GroupKind, IssuesState, ListId};
use j4m_core::{Intent, PAUSE, copy};
use jira_api::local_jira::{Call, FakeGroup, FakeJira, ListFault};
use jira_api::scenario;
use support::Ui;
use support::large::{FILTER, LARGE, OPEN, assert_region, far, filtered, large, opened};

mod support;

const TODO_HEADER: &str = "group-to-do-to-do";

fn total() -> Option<u64> {
    u64::try_from(scenario::large_todo(OPEN)).ok()
}

fn far_to_do_rows(ui: &mut Ui<'_>) -> Vec<String> {
    let last = scenario::large_todo(scenario::LARGE_OPEN);
    ui.loaded_rows()
        .into_iter()
        .filter(|key| {
            key.strip_prefix("LARGE-")
                .and_then(|at| at.parse::<usize>().ok())
                .is_some_and(|at| at <= last)
        })
        .collect()
}

fn to_do_busy(ui: &mut Ui<'_>) -> bool {
    ui.node(TODO_HEADER).pending
}

fn faulted(fault: ListFault) -> FakeJira {
    let fake = large();
    fake.list_fault(fault);
    fake
}

fn to_do_rows(ui: &mut Ui<'_>) -> usize {
    let last = scenario::large_todo(OPEN);
    ui.loaded_rows()
        .iter()
        .filter_map(|key| key.strip_prefix("LARGE-")?.parse::<usize>().ok())
        .filter(|at| *at <= last)
        .count()
}

#[gpui::test]
fn load_more_carries_its_counts_in_its_name_and_enter_loads_the_next_run(cx: &mut TestAppContext) {
    let fake = large();
    let mut ui = opened(cx, &fake);
    ui.scroll_to_end();

    assert_region(
        &mut ui,
        "todo-end",
        Role::Label,
        &copy::shown_of(1_000, total()),
    );
    assert_region(
        &mut ui,
        "todo-load-more",
        Role::Button,
        &copy::load_more_name(copy::TODO_GROUP, 1_000, total()),
    );
    ui.tab_to("todo-load-more");
    ui.activate("enter");

    assert_eq!(ui.loaded_rows().len(), OPEN);
    assert!(!ui.has("todo-load-more"));
}

#[gpui::test]
fn a_failed_page_keeps_the_rows_and_space_on_try_again_finishes_the_run(cx: &mut TestAppContext) {
    let fake = faulted(ListFault::PageFails {
        group: FakeGroup::ToDo,
        project: LARGE.to_owned(),
        page: 2,
    });
    let mut ui = opened(cx, &fake);
    ui.scroll_to_end();

    assert_region(
        &mut ui,
        "todo-end",
        Role::Alert,
        &copy::page_not_loaded(100, total()),
    );
    assert!(!ui.has("issues-banner"));
    fake.clear_list_faults();
    ui.tab_to("todo-page-retry");
    ui.activate("space");
    ui.scroll_to_end();

    assert_region(
        &mut ui,
        "todo-end",
        Role::Label,
        &copy::shown_of(1_000, total()),
    );
}

#[gpui::test]
fn a_failed_first_page_shows_the_failure_in_the_group_and_enter_tries_again(
    cx: &mut TestAppContext,
) {
    let fake = faulted(ListFault::PageFails {
        group: FakeGroup::ToDo,
        project: LARGE.to_owned(),
        page: 1,
    });
    let mut ui = opened(cx, &fake);
    let open = ui.loaded_rows().len();
    ui.scroll_to_end();

    let alert = ui.node("todo-error");
    assert_eq!(alert.role, Role::Alert);
    assert!(
        alert.label.starts_with(copy::ISSUES_FAILED),
        "{}",
        alert.label
    );
    assert!(open > 0);
    assert!(!ui.has("issues-error"));
    fake.clear_list_faults();
    ui.tab_to("todo-retry");
    ui.activate("enter");

    assert!(!ui.has("todo-error"));
    assert_eq!(ui.loaded_rows().len(), open + 1_000);
}

#[gpui::test]
fn the_throttle_line_is_announced_once_takes_no_focus_and_stop_clears_it(cx: &mut TestAppContext) {
    let fake = faulted(ListFault::Limited {
        group: FakeGroup::ToDo,
        project: LARGE.to_owned(),
        seconds: 20,
        text_only: true,
        times: None,
    });
    let mut ui = opened(cx, &fake);
    filtered(&mut ui, "export");

    let first = copy::throttle_line(20);
    assert_region(&mut ui, "issues-throttle", Role::Status, &first);
    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
    ui.advance(Duration::from_secs(1));
    assert_region(&mut ui, "issues-throttle", Role::Status, &first);
    ui.tab_to("issues-throttle-stop");
    ui.activate("enter");

    assert!(!ui.has("issues-throttle"));
    assert_eq!(to_do_rows(&mut ui), 1_000);
}

fn assert_countdown_beside_status(ui: &mut Ui<'_>, label: &str) -> String {
    assert_region(ui, "issues-throttle", Role::Status, label);
    let text = ui.issues_view().throttle.unwrap().text;
    assert_region(ui, "issues-throttle-countdown", Role::Label, &text);
    let status = ui.bounds("issues-throttle");
    assert!(
        status.size.width > gpui::px(0.) && status.size.height > gpui::px(0.),
        "the status region has no area: {status:?}"
    );
    assert_eq!(status, ui.bounds("issues-throttle-countdown"));
    text
}

#[gpui::test]
fn the_throttle_countdown_is_read_beside_its_steady_status_region(cx: &mut TestAppContext) {
    let fake = faulted(ListFault::Limited {
        group: FakeGroup::ToDo,
        project: LARGE.to_owned(),
        seconds: 20,
        text_only: true,
        times: None,
    });
    let mut ui = opened(cx, &fake);
    filtered(&mut ui, "export");
    let label = copy::throttle_line(20);

    let before = assert_countdown_beside_status(&mut ui, &label);
    ui.advance(Duration::from_secs(1));
    let after = assert_countdown_beside_status(&mut ui, &label);

    assert_ne!(before, after);
}

#[gpui::test]
fn counting_is_read_on_the_count_but_no_live_region_carries_it(cx: &mut TestAppContext) {
    let fake = large();
    let held = fake.hold(Call::CountIssues);
    let mut ui = opened(cx, &fake);

    assert_region(&mut ui, "issues-count", Role::Status, "");
    assert_region(&mut ui, "issues-count-text", Role::Label, copy::COUNTING);
    ui.tab_to("issues-count");
    let focused = ui.node("issues-count");
    assert_eq!(focused.description.as_deref(), Some(copy::COUNTING));
    let live: Vec<String> = ui
        .nodes()
        .into_iter()
        .filter(|node| matches!(node.role, Role::Status | Role::Alert))
        .filter(|node| node.label.contains(copy::COUNTING))
        .map(|node| node.id)
        .collect();
    assert_eq!(live, Vec::<String>::new());
    held.release();
    ui.settle();
    let count = ui.node("issues-count");
    assert_eq!(count.role, Role::Status);
    assert!(count.label.starts_with("about "), "{}", count.label);
    assert!(!ui.has("issues-count-text"));
    assert_eq!(count.description, None);
}

#[gpui::test]
fn filtering_is_read_once_from_the_first_letter_through_both_pauses_to_the_answer(
    cx: &mut TestAppContext,
) {
    let fake = large();
    let mut ui = opened(cx, &fake);
    let held = fake.hold(Call::SearchToDo);
    let mut labels = Vec::new();

    ui.type_into(FILTER, "exp");
    labels.push(ui.label("issues-count"));
    ui.advance(PAUSE);
    labels.push(ui.label("issues-count"));
    ui.type_text("o");
    labels.push(ui.label("issues-count"));
    ui.advance(PAUSE);
    labels.push(ui.label("issues-count"));

    assert_eq!(labels, [copy::FILTERING; 4]);
    assert_eq!(ui.node("issues-count").role, Role::Status);
    held.release();
    ui.settle();
    assert_ne!(ui.label("issues-count"), copy::FILTERING);
}

#[gpui::test]
fn the_to_do_header_is_marked_busy_while_dimmed_and_clears_with_the_dimming(
    cx: &mut TestAppContext,
) {
    let fake = far();
    let mut ui = opened(cx, &fake);
    assert!(!to_do_busy(&mut ui));

    ui.type_into(FILTER, "issue");
    assert!(to_do_busy(&mut ui));
    ui.advance(PAUSE);
    assert!(!to_do_busy(&mut ui));

    ui.type_text("x");
    assert!(to_do_busy(&mut ui));
    ui.press("backspace");
    assert!(to_do_busy(&mut ui));
    ui.advance(PAUSE);
    assert!(!to_do_busy(&mut ui));
    assert_eq!(ui.filter_text_in_snapshot(), "issue");
}

#[gpui::test]
fn the_journey_on_screen_shows_each_letter_lists_the_far_match_and_keeps_focus_in_the_box(
    cx: &mut TestAppContext,
) {
    let fake = far();
    let mut ui = opened(cx, &fake);
    let far_match = format!("LARGE-{}", scenario::LARGE_MATCH_AT);
    let before = far_to_do_rows(&mut ui);
    ui.press("/");
    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));

    let mut typed = String::new();
    for letter in "export timeout".chars() {
        ui.type_text(&letter.to_string());
        typed.push(letter);
        assert_eq!(ui.filter_text_in_snapshot(), typed);
    }
    assert_eq!(far_to_do_rows(&mut ui), before);
    assert!(to_do_busy(&mut ui));
    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
    ui.advance(PAUSE);

    assert!(
        ui.loaded_rows().contains(&far_match),
        "{:?}",
        ui.loaded_rows()
    );
    assert!(!to_do_busy(&mut ui));
    assert_eq!(ui.focused_id().as_deref(), Some(FILTER));
}

#[gpui::test]
fn a_failed_count_reads_count_unavailable(cx: &mut TestAppContext) {
    let fake = faulted(ListFault::CountFails {
        group: FakeGroup::ToDo,
        project: LARGE.to_owned(),
    });
    let mut ui = opened(cx, &fake);

    assert_region(
        &mut ui,
        "issues-count",
        Role::Status,
        copy::COUNT_UNAVAILABLE,
    );
}

#[gpui::test]
fn the_count_tooltip_says_the_count_is_approximate_for_the_to_do_search(cx: &mut TestAppContext) {
    let fake = large();
    let mut ui = opened(cx, &fake);

    ui.tab_to("issues-count");

    assert_eq!(
        ui.label("issues-count-jql-note"),
        copy::JIRA_COUNT_APPROXIMATE
    );
    assert!(
        ui.label("issues-count-jql")
            .contains("statusCategory = \"To Do\"")
    );
}

#[gpui::test]
fn a_text_no_to_do_issue_holds_shows_no_match_in_the_group_and_clear_restores_it(
    cx: &mut TestAppContext,
) {
    let fake = large();
    let mut ui = opened(cx, &fake);

    filtered(&mut ui, "gateway");

    assert_region(&mut ui, "todo-no-match-line", Role::Heading, copy::NO_MATCH);
    assert!(!ui.has(TODO_HEADER));
    assert_eq!(to_do_rows(&mut ui), 0);
    assert_eq!(ui.loaded_rows().len(), 2);
    ui.tab_to("todo-no-match-clear");
    ui.activate("enter");
    ui.advance(PAUSE);

    assert!(!ui.has("todo-no-match"));
    ui.click("group-in-progress-in-progress");
    assert!(ui.has(TODO_HEADER));
    assert_eq!(ui.filter_text_in_snapshot(), "");
}

#[gpui::test]
fn a_dimmed_no_match_to_do_group_is_marked_busy_until_jira_answers(cx: &mut TestAppContext) {
    let fake = large();
    let mut ui = opened(cx, &fake);
    filtered(&mut ui, "gateway");
    assert!(!ui.node("todo-no-match").pending);
    let held = fake.hold(Call::SearchToDo);

    ui.rig.handle.send(Intent::SetFilterText {
        text: "gatewa".to_owned(),
    });
    ui.settle();
    ui.advance(PAUSE);

    assert!(ui.node("todo-no-match").pending);
    held.release();
    ui.settle();
    assert!(!ui.node("todo-no-match").pending);
}

#[gpui::test]
fn focus_on_the_to_do_header_moves_to_clear_filters_when_the_header_leaves(
    cx: &mut TestAppContext,
) {
    let fake = large();
    let mut ui = opened(cx, &fake);
    ui.click("group-in-progress-in-progress");
    ui.focus_node(TODO_HEADER);

    ui.rig.handle.send(Intent::SetFilterText {
        text: "gateway".to_owned(),
    });
    ui.settle();
    ui.advance(PAUSE);

    assert!(!ui.has(TODO_HEADER));
    assert_eq!(ui.focused_id().as_deref(), Some("todo-no-match-clear"));
}

#[gpui::test]
fn clear_filters_taking_the_to_do_headers_focus_is_scrolled_into_view(cx: &mut TestAppContext) {
    let fake = large();
    let progress_at = scenario::large_todo(OPEN);
    fake.with_world(|world| {
        for issue in world
            .issues
            .iter_mut()
            .filter(|issue| issue.project == LARGE)
        {
            let at = issue
                .key
                .rsplit('-')
                .next()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            if at > progress_at {
                issue.summary = format!("Zebra {at}");
            }
        }
    });
    let mut ui = opened(cx, &fake);
    let header_at = OPEN - progress_at + 1;
    let mut back = 0;
    loop {
        ui.scroll_rows_to(header_at - back - 1);
        if !ui.has(TODO_HEADER) || ui.bounds(TODO_HEADER).bottom() > ui.rows_viewport().bottom() {
            break;
        }
        back += 1;
    }
    ui.scroll_rows_to(header_at - back);
    ui.focus_node(TODO_HEADER);

    ui.rig.handle.send(Intent::SetFilterText {
        text: "zebra".to_owned(),
    });
    ui.settle();
    ui.advance(PAUSE);

    assert_eq!(ui.focused_id().as_deref(), Some("todo-no-match-clear"));
    let viewport = ui.rows_viewport();
    let clear = ui.bounds("todo-no-match-clear");
    assert!(
        clear.top() >= viewport.top() && clear.bottom() <= viewport.bottom(),
        "{clear:?} outside {viewport:?}"
    );
}

const WIDE: &str = "WIDE";
const WIDE_PROGRESS: usize = 1_100;
const WIDE_TODO: usize = 200;
const PROGRESS_HEADER: &str = "group-in-progress-in-progress";

fn wide() -> FakeJira {
    let fake = FakeJira::mockup_world();
    let open = WIDE_PROGRESS + WIDE_TODO;
    scenario::large_project(
        &fake,
        WIDE,
        scenario::LargeShape {
            progress: WIDE_PROGRESS,
            ..scenario::LargeShape::new(open, open)
        },
    );
    fake
}

const PROGRESS_FOOT_AT: usize = 1_001;

fn opened_wide<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.click(&format!("project-{WIDE}"));
    ui.settle();
    ui
}

fn at_progress_foot(ui: &mut Ui<'_>) {
    ui.scroll_rows_to(PROGRESS_FOOT_AT - 10);
}

fn progress_total() -> Option<u64> {
    u64::try_from(WIDE_PROGRESS).ok()
}

#[gpui::test]
fn each_load_more_and_try_again_names_its_group(cx: &mut TestAppContext) {
    let fake = wide();
    fake.list_fault(ListFault::PageFails {
        group: FakeGroup::ToDo,
        project: WIDE.to_owned(),
        page: 2,
    });
    let mut ui = opened_wide(cx, &fake);
    at_progress_foot(&mut ui);

    assert_region(
        &mut ui,
        "progress-load-more",
        Role::Button,
        &copy::load_more_name(copy::IN_PROGRESS_GROUP, 1_000, progress_total()),
    );
    ui.scroll_to_end();
    assert_region(
        &mut ui,
        "todo-page-retry",
        Role::Button,
        &copy::try_again_name(copy::TODO_GROUP),
    );
    assert!(!ui.has("issues-cap"));
}

#[gpui::test]
fn focus_stays_on_loading_and_moves_to_the_header_after_the_last_press(cx: &mut TestAppContext) {
    let fake = wide();
    let mut ui = opened_wide(cx, &fake);
    let held = fake.hold_group_page(FakeGroup::InProgress, WIDE, 11);
    at_progress_foot(&mut ui);
    ui.tab_to("progress-load-more");

    ui.activate("enter");

    assert_eq!(ui.focused_id().as_deref(), Some("progress-load-more"));
    assert_eq!(
        ui.node("progress-load-more").label,
        copy::load_more_name(copy::IN_PROGRESS_GROUP, 1_000, progress_total(),)
    );
    held.release();
    ui.settle();
    ui.settle();

    assert!(!ui.has("progress-load-more"));
    assert_eq!(ui.focused_id().as_deref(), Some(PROGRESS_HEADER));
}

#[gpui::test]
fn tab_reaches_each_groups_try_again_in_group_order_and_space_presses_it(cx: &mut TestAppContext) {
    let fake = wide();
    for group in [FakeGroup::InProgress, FakeGroup::ToDo] {
        fake.list_fault(ListFault::PageFails {
            group,
            project: WIDE.to_owned(),
            page: 1,
        });
    }
    let mut ui = opened_wide(cx, &fake);
    assert_region(
        &mut ui,
        "progress-retry",
        Role::Button,
        &copy::try_again_name(copy::IN_PROGRESS_GROUP),
    );
    ui.tab_to(FILTER);
    let mut reached = Vec::new();
    for _ in 0..200 {
        ui.press("tab");
        let Some(id) = ui.focused_id() else {
            continue;
        };
        if (id == "progress-retry" || id == "todo-retry") && !reached.contains(&id) {
            reached.push(id);
        }
        if reached.len() == 2 {
            break;
        }
    }
    assert_eq!(reached, ["progress-retry", "todo-retry"]);

    fake.clear_list_faults();
    ui.activate("space");

    assert!(!ui.has("todo-error"));
    assert!(ui.has("progress-error"));
    assert_eq!(ui.loaded_rows().len(), WIDE_TODO);
}

fn progress_foot(ui: &Ui<'_>) -> Option<GroupFoot> {
    let IssuesState::Groups { groups, .. } = ui.issues_view().state else {
        return None;
    };
    groups
        .into_iter()
        .find(|group| group.list == ListId::Issues(GroupKind::InProgress))
        .and_then(|group| group.foot)
}

fn progress_page_fails(fake: &FakeJira, page: u32) {
    fake.list_fault(ListFault::PageFails {
        group: FakeGroup::InProgress,
        project: WIDE.to_owned(),
        page,
    });
}

#[gpui::test]
fn try_again_on_a_failed_load_more_page_keeps_focus_on_the_loading_button(cx: &mut TestAppContext) {
    let fake = wide();
    progress_page_fails(&fake, 11);
    let mut ui = opened_wide(cx, &fake);
    at_progress_foot(&mut ui);
    ui.tab_to("progress-load-more");
    ui.activate("enter");
    ui.settle();
    assert_eq!(ui.focused_id().as_deref(), Some("progress-page-retry"));
    fake.clear_list_faults();
    let held = fake.hold_group_page(FakeGroup::InProgress, WIDE, 11);

    ui.activate("enter");

    assert_eq!(ui.focused_id().as_deref(), Some("progress-load-more"));
    let Some(GroupFoot::More { button, .. }) = progress_foot(&ui) else {
        panic!("the In progress foot is not Load more");
    };
    assert_eq!(button.label, copy::LOADING);
    assert!(ui.node("progress-load-more").disabled);
    held.release();
    ui.settle();
    ui.settle();

    assert!(!ui.has("progress-load-more"));
    assert_eq!(ui.focused_id().as_deref(), Some(PROGRESS_HEADER));
}

#[gpui::test]
fn try_again_on_a_failed_first_run_page_moves_focus_to_the_group_header(cx: &mut TestAppContext) {
    let fake = wide();
    progress_page_fails(&fake, 2);
    let mut ui = opened_wide(cx, &fake);
    ui.scroll_rows_to(95);
    assert!(ui.has("progress-page-retry"));
    ui.focus_node("progress-page-retry");
    fake.clear_list_faults();
    let held = fake.hold_group_page(FakeGroup::InProgress, WIDE, 2);

    ui.activate("enter");

    assert_eq!(ui.focused_id().as_deref(), Some(PROGRESS_HEADER));
    assert_eq!(progress_foot(&ui), Some(GroupFoot::Loading));
    ui.scroll_rows_to(95);
    assert!(ui.has("progress-loading"));
    held.release();
    ui.settle();
}
