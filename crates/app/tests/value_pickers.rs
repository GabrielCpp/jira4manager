#![allow(clippy::unwrap_used)]

use accesskit::Live;
use gpui::{Fill, Role, Styled as _, TestAppContext};
use gpui_component::ActiveTheme as _;
use j4m_app::a11y::Node;
use j4m_app::views::issue_groups::category_dot;
use j4m_core::snapshot::{Category, Pill};
use j4m_core::{PAUSE, copy};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario::{self, filter_world};
use support::board::signed_in_to_board;
use support::board_filters::{pill_label, tick as tick_on_board, value_id as board_value_id};
use support::people::{opened, searches};
use support::values::{
    ABANDONED, FILTER_BAR, INTAKE, PROJECT, SITE_NAME, bulk_epics, highlight, names, open, part,
    reads, sentence, site, tick,
};
use support::{THEMES, Ui, none, pill_in, theme, value_id, value_nodes};

mod support;

const EPICS: [&str; 6] = [
    "No epic",
    "CASE-9005 Archive cleanup",
    "CASE-9003 Billing export",
    "CASE-9002 Claims ledger cleanup",
    INTAKE,
    ABANDONED,
];
const LABELS: [&str; 4] = ["No label", "customer-facing", "legacy", "urgent"];
const STATUSES: [&str; 6] = [
    "To Do",
    "Blocked",
    "In Progress",
    "In Review",
    "Done",
    "Won't do",
];
const HINT: &str = "↑↓ move · Enter tick · Esc close";
const OUT_OF_VIEW: &str = "Bulk epic 119";

fn option_ids(ui: &mut Ui<'_>, slug: &str) -> Vec<String> {
    value_nodes(ui, slug)
        .into_iter()
        .map(|node| node.id)
        .collect()
}

fn settle_twice(ui: &mut Ui<'_>) {
    ui.settle();
    ui.settle();
}

#[gpui::test]
fn the_bar_holds_the_text_box_and_the_pickers_in_reading_order_and_no_issues_pill_id(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);

    let ids: Vec<String> = ui
        .within("issues-filters")
        .into_iter()
        .map(|node| node.id)
        .filter(|id| id != "issues-filters")
        .collect();

    assert_eq!(ids, FILTER_BAR);
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("issues-pill-")),
    );
}

#[gpui::test]
fn every_control_of_the_bar_is_disabled_until_the_first_page_arrives(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let held = fake.hold(Call::SearchOpen);
    let mut ui = support::Ui::signed_in_with(cx, &fake);

    for id in FILTER_BAR {
        assert!(
            ui.node(id).disabled,
            "{id} takes a press under the skeleton"
        );
    }
    held.release();
    settle_twice(&mut ui);

    for id in FILTER_BAR {
        assert!(!ui.node(id).disabled, "{id} stays disabled after the page");
    }
}

#[gpui::test]
fn the_cross_unticks_the_epic_focuses_its_button_and_searches_without_the_pause(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    none(ui.find("issues-epic-clear"));
    tick(&mut ui, "epic", INTAKE);
    ui.press("escape");
    ui.advance(PAUSE);
    assert_eq!(ui.label("issues-epic"), "Epic: Intake form v3");
    assert_eq!(ui.node("issues-epic-clear").role, Role::Button);
    assert_eq!(ui.label("issues-epic-clear"), "Remove Epic filter");
    let before = searches(&fake).len();

    ui.click("issues-epic-clear");

    assert_eq!(ui.label("issues-epic"), "Epic");
    none(ui.find("issues-epic-clear"));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-epic"));
    assert!(searches(&fake).len() > before);
    assert!(!searches(&fake).last().unwrap().contains("parent"));
}

#[gpui::test]
fn an_epic_list_opened_while_loading_is_pressed_busy_with_one_line_and_the_box_focused(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    let held = fake.hold(Call::SearchOpenEpics);

    open(&mut ui, "epic");

    assert_eq!(ui.node("issues-epic").toggled, Some(true));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-epic-find"));
    let list = ui.node("issues-epic-options");
    assert_eq!(list.role, Role::ListBox);
    assert_eq!(list.label, "Epic");
    assert!(list.pending);
    let line = ui.node("issues-epic-loading");
    assert_eq!(line.role, Role::Status);
    assert_eq!(line.label, copy::values_loading(Pill::Epic));
    let mut statuses = ui.ids_of("issues-filters", Role::Status);
    statuses.retain(|id| id.starts_with("issues-epic-"));
    assert_eq!(statuses, ["issues-epic-loading", "issues-epic-footer"]);
    none(value_nodes(&mut ui, "epic"));
    let row = ui.rows().remove(0);
    ui.click(&format!("issue-{row}"));
    assert!(ui.has("issue-pane"));
    drop(held);
}

#[gpui::test]
fn text_typed_while_the_epics_load_narrows_them_when_they_arrive(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    let held = fake.hold(Call::SearchOpenEpics);
    open(&mut ui, "epic");
    ui.type_text("intake");

    held.release();
    settle_twice(&mut ui);

    assert_eq!(ui.pill_search_value(), "intake");
    assert!(!ui.node("issues-epic-options").pending);
    assert_eq!(names(&mut ui, "epic"), [INTAKE]);
}

#[gpui::test]
fn escape_while_the_epics_load_closes_the_list_focuses_the_button_and_ends_pressed(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    let held = fake.hold(Call::SearchOpenEpics);
    open(&mut ui, "epic");

    ui.press("escape");

    none(ui.find("issues-epic-options"));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-epic"));
    assert_eq!(ui.node("issues-epic").toggled, Some(false));
    held.release();
    settle_twice(&mut ui);
    none(ui.find("issues-epic-options"));
}

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_press_on_another_picker_or_outside_closes_the_one_that_was_open(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "epic");
    let mut shown = "issues-epic-options";

    for (button, list) in [
        ("issues-label", "issues-label-options"),
        ("issues-type", "issues-type-options"),
        ("issues-assignee", "issues-assignee-options"),
    ] {
        ui.pointer_click_id(button);

        none(ui.find(shown));
        assert!(ui.has(list), "{button} did not open");
        shown = list;
    }
    ui.pointer_click("issues-indicator");

    none(ui.find(shown));
}

#[gpui::test]
fn the_epic_list_names_each_option_by_key_and_summary_with_done_tagged_and_no_count(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);

    open(&mut ui, "epic");

    assert_eq!(names(&mut ui, "epic"), EPICS);
    let heading = ui.node("issues-epic-heading");
    assert_eq!(heading.role, Role::Heading);
    assert_eq!(heading.label, format!("Epics of {PROJECT}"));
    none(
        ui.nodes().into_iter().filter(|node| {
            node.id.starts_with("issues-epic-option-") && node.id.ends_with("-count")
        }),
    );
    let footer = ui.node("issues-epic-footer");
    assert_eq!(footer.role, Role::Status);
    assert_eq!(footer.live, Some(Live::Polite));
    assert_eq!(footer.label, "Pick one or more");
    none(ui.find("issues-epic-footer-clear"));
    assert_eq!(ui.label("issues-epic-hint"), HINT);
}

#[gpui::test]
fn two_ticks_read_two_selected_with_clear_which_unticks_both_and_keeps_the_box(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    tick(&mut ui, "epic", "CASE-9005 Archive cleanup");
    tick(&mut ui, "epic", INTAKE);

    assert_eq!(ui.label("issues-epic-footer"), "2 selected");
    assert_eq!(ui.label("issues-epic-footer-clear"), "Clear");
    let ticked: Vec<Node> = value_nodes(&mut ui, "epic")
        .into_iter()
        .filter(|node| node.selected)
        .collect();
    assert_eq!(ticked.len(), 2);

    ui.click("issues-epic-footer-clear");

    assert_eq!(ui.label("issues-epic-footer"), "Pick one or more");
    none(ui.find("issues-epic-footer-clear"));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-epic-find"));
}

#[gpui::test]
fn the_label_list_shows_its_heading_the_any_radio_checked_and_no_label_first(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);

    open(&mut ui, "label");

    let heading = ui.node("issues-label-heading");
    assert_eq!(heading.role, Role::Heading);
    assert_eq!(heading.label, format!("Labels of {SITE_NAME}"));
    let group = ui.node("issues-label-match");
    assert_eq!(group.role, Role::RadioGroup);
    assert_eq!(group.label, "Label match");
    let any = ui.node("issues-label-match-any");
    assert_eq!(any.role, Role::RadioButton);
    assert_eq!(any.label, "Has any of");
    assert!(any.selected);
    assert_eq!(any.toggled, Some(true));
    assert!(!ui.node("issues-label-match-all").selected);
    assert_eq!(names(&mut ui, "label"), LABELS);
}

#[gpui::test]
fn has_all_of_keeps_no_label_offered_and_tickable_and_the_pill_drops_any(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "label");

    ui.click("issues-label-match-all");

    assert!(ui.node("issues-label-match-all").selected);
    assert!(!ui.node("issues-label-match-any").selected);
    assert_eq!(names(&mut ui, "label"), LABELS);
    tick(&mut ui, "label", "No label");
    let no_label = value_id(&mut ui, "label", "No label");
    assert!(ui.node(&no_label).selected);
    assert_eq!(ui.label("issues-label"), "Label: No label");
    tick(&mut ui, "label", "urgent");
    assert_eq!(ui.label("issues-label"), "Label: 2 labels, all");
    ui.click("issues-label-match-any");
    assert_eq!(ui.label("issues-label"), "Label: 2 labels");
}

#[gpui::test]
fn the_status_names_are_the_status_alone_in_category_order(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);

    open(&mut ui, "status");

    assert_eq!(names(&mut ui, "status"), STATUSES);
}

#[gpui::test]
fn the_dot_of_a_status_takes_the_muted_warning_and_primary_colour_of_each_theme(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    for mode in THEMES {
        theme(&mut ui, mode);
        let (muted, warning, primary) = ui.cx.update(|_, app| {
            let colors = app.theme();
            (colors.muted_foreground, colors.warning, colors.primary)
        });
        let drawn = |category: Category, ui: &mut Ui<'_>| -> Option<Fill> {
            ui.cx
                .update(|_, app| category_dot(category, app).style().background.clone())
        };

        assert_eq!(
            drawn(Category::ToDo, &mut ui),
            Some(muted.into()),
            "{mode:?}"
        );
        assert_eq!(
            drawn(Category::InProgress, &mut ui),
            Some(warning.into()),
            "{mode:?}"
        );
        assert_eq!(
            drawn(Category::Done, &mut ui),
            Some(primary.into()),
            "{mode:?}"
        );
        assert_ne!(muted, warning);
        assert_ne!(warning, primary);
    }
}

#[gpui::test]
fn typing_in_the_epic_box_key_by_key_keeps_the_space_ticks_nothing_and_sends_nothing(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "epic");
    let sent = fake.requests().len();

    for typed in "intake form".chars() {
        ui.type_text(&typed.to_string());
    }

    assert_eq!(ui.pill_search_value(), "intake form");
    assert_eq!(names(&mut ui, "epic"), [INTAKE]);
    none(
        value_nodes(&mut ui, "epic")
            .into_iter()
            .filter(|node| node.selected),
    );
    ui.advance(PAUSE);
    assert_eq!(fake.requests().len(), sent);
}

#[gpui::test]
fn text_nothing_matches_reads_the_no_match_line_inside_a_list_that_is_still_there(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "epic");

    ui.type_text("zzq");

    let line = ui.node("issues-epic-none");
    assert_eq!(line.role, Role::Status);
    assert_eq!(line.label, "No epic matches \"zzq\".");
    assert!(ui.has("issues-epic-options"));
    none(value_nodes(&mut ui, "epic"));
}

#[gpui::test]
fn a_tick_the_typed_text_hides_still_counts_and_still_names_the_pill(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    tick(&mut ui, "epic", INTAKE);

    ui.focus_node("issues-epic-find");
    ui.type_text("plat");

    assert_eq!(ui.label("issues-epic-footer"), "1 selected");
    assert_eq!(ui.label("issues-epic"), "Epic: Intake form v3");
    none(
        names(&mut ui, "epic")
            .into_iter()
            .filter(|name| name == INTAKE),
    );
}

#[gpui::test]
fn a_status_tick_filters_after_the_pause_and_keeps_the_list_open(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    let sent = searches(&fake).len();

    tick(&mut ui, "status", "Blocked");

    assert_eq!(searches(&fake).len(), sent);
    let held = fake.hold(Call::SearchOpen);
    ui.advance(PAUSE);
    assert_eq!(ui.label("issues-count"), copy::FILTERING);
    assert!(ui.node("issues-lists").pending);
    assert!(ui.has("issues-status-options"));
    held.release();
    ui.settle();

    assert_eq!(ui.rows(), ["CASE-9012"]);
    assert!(!ui.node("issues-lists").pending);
    assert!(ui.has("issues-status-options"));
    assert!(
        searches(&fake)
            .last()
            .unwrap()
            .contains("status in (\"Blocked\")")
    );
}

#[gpui::test]
fn an_option_out_of_view_ticks_by_its_assistive_press(cx: &mut TestAppContext) {
    let fake = site(&[]);
    bulk_epics(&fake, 120);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "epic");
    ui.settle();
    let sent = searches(&fake).len();

    let id = value_nodes(&mut ui, "epic")
        .into_iter()
        .find(|node| node.label.ends_with(OUT_OF_VIEW))
        .unwrap()
        .id;
    ui.click(&id);

    assert!(ui.node(&id).selected);
    assert!(ui.has("issues-epic-options"));
    assert_eq!(ui.label("issues-epic"), format!("Epic: {OUT_OF_VIEW}"));
    ui.advance(PAUSE);
    assert_eq!(searches(&fake).len(), sent + 1);
}

#[gpui::test]
fn a_failed_labels_read_ends_busy_shows_the_sentence_alone_and_focuses_try_again(
    cx: &mut TestAppContext,
) {
    let fake = site(&["labels-read-fail=CASE:1"]);
    let mut ui = opened(cx, &fake);
    let held = fake.hold(Call::Labels);
    open(&mut ui, "label");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-label-find"));

    held.release();
    settle_twice(&mut ui);

    let reason = ui.node("issues-label-reason");
    assert_eq!(reason.role, Role::Status);
    assert_eq!(
        reason.label,
        sentence(&format!("the labels of {SITE_NAME}"))
    );
    for gone in ["options", "find", "footer", "loading", "match"] {
        none(ui.find(&part("label", gone)));
    }
    none(value_nodes(&mut ui, "label"));
    assert_eq!(ui.node("issues-label").toggled, Some(true));
    assert_eq!(ui.focused_id().as_deref(), Some("issues-label-retry"));
    assert_eq!(ui.label("issues-label-retry"), "Try again");
}

#[gpui::test]
fn enter_on_try_again_shows_the_loading_line_and_focuses_the_box(cx: &mut TestAppContext) {
    let fake = site(&["labels-read-fail=CASE:1"]);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "label");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-label-retry"));
    let held = fake.hold(Call::Labels);

    ui.activate("enter");

    assert_eq!(
        ui.label("issues-label-loading"),
        copy::values_loading(Pill::Label)
    );
    assert!(ui.node("issues-label-options").pending);
    assert_eq!(ui.focused_id().as_deref(), Some("issues-label-find"));
    none(ui.find("issues-label-reason"));
    held.release();
    settle_twice(&mut ui);
    assert_eq!(names(&mut ui, "label"), LABELS);
}

#[gpui::test]
fn a_failure_leaves_focus_where_the_person_tabbed_away_to(cx: &mut TestAppContext) {
    let fake = site(&["labels-read-fail=CASE:1"]);
    let mut ui = opened(cx, &fake);
    let held = fake.hold(Call::Labels);
    open(&mut ui, "label");
    ui.press("tab");
    let away = ui.focused_id().unwrap();
    assert!(!away.starts_with("issues-label"), "{away}");

    held.release();
    settle_twice(&mut ui);

    assert!(ui.has("issues-label-reason"));
    assert_eq!(ui.focused_id().as_deref(), Some(away.as_str()));
}

#[gpui::test]
fn tab_walks_the_bar_with_each_ticked_pill_followed_by_its_cross(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    tick(&mut ui, "epic", INTAKE);
    ui.press("escape");
    tick(&mut ui, "label", "urgent");
    ui.press("escape");
    support::people::tick(&mut ui, "Carol Diaz");
    ui.press("escape");
    tick(&mut ui, "priority", "High");
    ui.press("escape");
    tick(&mut ui, "status", "Blocked");
    ui.press("escape");
    ui.advance(PAUSE);
    ui.focus_node("issues-filter-text");

    let stops = ui.tab_stops(12);

    let expected: Vec<Option<String>> = [
        "issues-type",
        "issues-epic",
        "issues-epic-clear",
        "issues-label",
        "issues-label-clear",
        "issues-assignee",
        "issues-assignee-clear",
        "issues-priority",
        "issues-priority-clear",
        "issues-status",
        "issues-status-clear",
        "issues-show-done",
    ]
    .map(|id| Some(id.to_owned()))
    .to_vec();
    assert_eq!(stops, expected);
}

#[gpui::test]
fn down_in_the_box_moves_the_highlight_and_enter_ticks_the_marked_value(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "epic");
    let ids = option_ids(&mut ui, "epic");
    assert_eq!(highlight(&mut ui, "epic"), Some(ids[0].clone()));

    ui.press("down");
    assert_eq!(highlight(&mut ui, "epic"), Some(ids[1].clone()));
    ui.press("enter");

    assert!(ui.node(&ids[1]).selected);
    assert_eq!(ui.label("issues-epic"), "Epic: Archive cleanup");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-epic-find"));
    assert!(ui.has("issues-epic-options"));
}

#[gpui::test]
fn up_and_down_on_a_value_move_focus_hold_at_the_ends_and_space_ticks(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "epic");
    let ids = option_ids(&mut ui, "epic");
    let last = ids.last().unwrap().clone();

    ui.focus_node(&ids[0]);
    ui.press("up");
    assert_eq!(ui.focused_id().as_deref(), Some(ids[0].as_str()));
    ui.press("down");
    ui.press("down");
    assert_eq!(ui.focused_id().as_deref(), Some(ids[2].as_str()));
    ui.activate("space");
    assert!(ui.node(&ids[2]).selected);
    assert_eq!(ui.label("issues-epic"), "Epic: Billing export");

    ui.focus_node(&last);
    ui.press("down");
    assert_eq!(ui.focused_id().as_deref(), Some(last.as_str()));
}

#[gpui::test]
fn the_move_keys_and_slash_typed_in_the_box_land_in_its_text(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "epic");

    ui.type_text("j k/ x");

    assert_eq!(ui.pill_search_value(), "j k/ x");
    assert_eq!(ui.focused_id().as_deref(), Some("issues-epic-find"));
    assert_eq!(
        ui.label("issues-epic-none"),
        copy::no_value_matches(Pill::Epic, "j k/ x")
    );
}

#[gpui::test]
fn each_arrow_on_a_radio_checks_and_focuses_the_other_and_leaves_the_highlight(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    open(&mut ui, "label");
    let marked = highlight(&mut ui, "label");
    let sent = searches(&fake).len();
    ui.focus_node("issues-label-match-any");

    for (at, key) in ["right", "down", "left", "up"].into_iter().enumerate() {
        ui.press(key);

        let (now, then) = if at % 2 == 0 {
            ("all", "any")
        } else {
            ("any", "all")
        };
        let now_id = format!("issues-label-match-{now}");
        assert_eq!(ui.focused_id().as_deref(), Some(now_id.as_str()), "{key}");
        assert!(ui.node(&now_id).selected, "{key}");
        assert!(
            !ui.node(&format!("issues-label-match-{then}")).selected,
            "{key}"
        );
        assert_eq!(highlight(&mut ui, "label"), marked, "{key}");
    }
    ui.advance(PAUSE);
    assert_eq!(searches(&fake).len(), sent);
}

#[gpui::test]
fn an_arrow_on_a_radio_with_a_label_ticked_starts_the_pause(cx: &mut TestAppContext) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    tick(&mut ui, "label", "urgent");
    ui.advance(PAUSE);
    let sent = searches(&fake).len();
    ui.focus_node("issues-label-match-any");

    ui.press("right");
    assert_eq!(searches(&fake).len(), sent);
    ui.advance(PAUSE);

    assert_eq!(searches(&fake).len(), sent + 1);
    assert!(ui.node("issues-label-match-all").selected);
}

fn announced(cx: &mut TestAppContext, slug: &str, call: Call, fault: &str, what: &str, pill: Pill) {
    let fake = site(&[fault]);
    let mut ui = opened(cx, &fake);
    let button = pill_in("issues", slug);
    assert_eq!(ui.node(&button).toggled, Some(false));
    let held = fake.hold(call);

    open(&mut ui, slug);

    assert_eq!(ui.node(&button).toggled, Some(true));
    let list = ui.node(&part(slug, "options"));
    assert!(list.pending);
    assert_eq!(ui.label(&part(slug, "loading")), copy::values_loading(pill));
    held.release();
    settle_twice(&mut ui);
    let wanted = sentence(what);
    let said: Vec<String> = ui
        .nodes()
        .into_iter()
        .filter(|node| node.label == wanted)
        .map(|node| node.id)
        .collect();
    assert_eq!(said, [part(slug, "reason")]);
    assert_eq!(ui.node(&part(slug, "reason")).role, Role::Status);

    ui.click(&part(slug, "retry"));
    settle_twice(&mut ui);

    assert!(!ui.node(&part(slug, "options")).pending);
    let first = option_ids(&mut ui, slug).remove(0);
    assert!(!ui.node(&first).selected);
    ui.click(&first);
    assert!(ui.node(&first).selected);
    assert!(reads(&fake, call) >= 2);
}

#[gpui::test]
fn the_epic_picker_exposes_pressed_busy_the_reason_once_and_selected(cx: &mut TestAppContext) {
    announced(
        cx,
        "epic",
        Call::SearchOpenEpics,
        "epics-read-fail=CASE:1",
        &format!("the epics of {PROJECT}"),
        Pill::Epic,
    );
}

#[gpui::test]
fn the_label_picker_exposes_pressed_busy_the_reason_once_and_selected(cx: &mut TestAppContext) {
    announced(
        cx,
        "label",
        Call::Labels,
        "labels-read-fail=CASE:1",
        &format!("the labels of {SITE_NAME}"),
        Pill::Label,
    );
}

#[gpui::test]
fn the_priority_picker_exposes_pressed_busy_the_reason_once_and_selected(cx: &mut TestAppContext) {
    announced(
        cx,
        "priority",
        Call::Priorities,
        "priorities-read-fail=CASE:1",
        "the priorities",
        Pill::Priority,
    );
}

#[gpui::test]
fn the_status_picker_exposes_pressed_busy_the_reason_once_and_selected(cx: &mut TestAppContext) {
    announced(
        cx,
        "status",
        Call::ProjectStatuses,
        "statuses-read-fail=CASE:1",
        &format!("the statuses of {PROJECT}"),
        Pill::Status,
    );
}

#[gpui::test]
fn the_board_keeps_its_ids_and_offers_no_label_under_has_all_of(cx: &mut TestAppContext) {
    let (fake, _mix) = filter_world();
    let mut ui = signed_in_to_board(cx, &fake, "CASE");
    support::board_filters::open_pill(&mut ui, "label");
    assert!(ui.has("issues-label-options"));
    assert!(ui.has("issues-label-footer"));
    assert!(ui.has("issues-label-match-any"));
    ui.click("issues-label-match-all");

    let no_label = board_value_id(&mut ui, "label", "No label");
    assert_eq!(ui.node(&no_label).role, Role::ListBoxOption);
    ui.press("escape");
    tick_on_board(&mut ui, "label", "No label");
    tick_on_board(&mut ui, "label", "intake");

    assert_eq!(pill_label(&mut ui, "label"), "Label: 2 labels, all");
    ui.click("project-CASE-issues");
    assert_eq!(ui.label("issues-label"), "Label");
}

#[gpui::test]
fn the_palette_offers_clear_filters_for_a_ticked_status_alone_and_stays_shut_over_a_picker(
    cx: &mut TestAppContext,
) {
    let fake = site(&[]);
    let mut ui = opened(cx, &fake);
    let palette = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    tick(&mut ui, "status", "Blocked");
    ui.press(palette);
    none(ui.find("command-palette"));
    ui.press("escape");
    ui.advance(PAUSE);

    ui.press(palette);

    assert!(ui.has("palette-option-clear-filters"));
    ui.type_text("clear");
    ui.press("enter");
    none(ui.find("command-palette"));
    assert_eq!(ui.label("issues-status"), "Status");
}

#[gpui::test]
fn clearing_the_priorities_brings_the_whole_list_back_at_its_first_heading(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    for setting in [
        "large-project=CASE:2300:4400",
        "assignable-people=CASE:120:40",
        "picker-values=CASE",
    ] {
        scenario::apply(&fake, setting).unwrap();
    }
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.advance(PAUSE);
    let first = ui.top_entry();
    assert!(first.is_some());
    tick(&mut ui, "priority", "Trivial");
    ui.advance(PAUSE);
    tick(&mut ui, "priority", "Lowest");
    ui.advance(PAUSE);
    assert_eq!(ui.label("issues-priority-footer"), "2 selected");

    ui.click("issues-priority-footer-clear");
    ui.advance(PAUSE);

    assert_eq!(ui.top_entry(), first);
}
