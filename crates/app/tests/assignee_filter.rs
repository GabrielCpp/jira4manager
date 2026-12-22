#![allow(clippy::unwrap_used)]

use accesskit::Live;
use gpui::{Role, TestAppContext};
use j4m_core::{PAUSE, copy};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::people::{
    BUTTON, FIND, OPTIONS, TEXT, failing_site, names, open, option, options, people_reads,
    searches, site, tick,
};
use support::{Ui, none};

mod support;

fn open_ui<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.settle();
    ui
}

#[gpui::test]
fn every_person_is_an_option_named_by_the_name_alone_with_unassigned_first(
    cx: &mut TestAppContext,
) {
    let fake = site();
    let mut ui = open_ui(cx, &fake);

    open(&mut ui);

    let list = ui.node(OPTIONS);
    assert_eq!(list.role, Role::ListBox);
    assert_eq!(list.label, copy::ASSIGNEE_BUTTON);
    assert!(list.multiselectable);
    assert!(!list.pending);
    let shown = names(&mut ui);
    assert!(shown.len() > 120, "{}", shown.len());
    assert_eq!(shown[0], copy::UNASSIGNED);
    assert!(shown.contains(&scenario::CAROL_NAME.to_owned()));
    for node in options(&mut ui) {
        assert_eq!(node.role, Role::ListBoxOption, "{}", node.id);
    }
    assert_eq!(ui.node(BUTTON).expanded, Some(true));
    assert_eq!(ui.node(BUTTON).toggled, Some(true));
}

#[gpui::test]
fn a_press_ticks_an_option_the_picker_stays_open_and_the_button_names_the_people(
    cx: &mut TestAppContext,
) {
    let fake = site();
    let mut ui = open_ui(cx, &fake);

    tick(&mut ui, scenario::CAROL_NAME);
    tick(&mut ui, "Ana Ruiz");

    assert!(ui.has(OPTIONS));
    let selected: Vec<String> = options(&mut ui)
        .into_iter()
        .filter(|node| node.selected)
        .map(|node| node.label)
        .collect();
    assert_eq!(selected.len(), 2);
    assert_eq!(ui.label(BUTTON), "Assignee: Ana Ruiz, Carol Diaz");
    assert!(ui.has("issues-assignee-clear"));
    assert_eq!(ui.label("issues-assignee-clear"), "Remove Assignee filter");
}

#[gpui::test]
fn find_a_person_narrows_locally_reads_no_match_and_empties_on_close(cx: &mut TestAppContext) {
    let fake = site();
    let mut ui = open_ui(cx, &fake);
    open(&mut ui);
    let reads = people_reads(&fake);
    let sent = searches(&fake).len();

    ui.type_into(FIND, "caro");
    assert_eq!(names(&mut ui), [scenario::CAROL_NAME]);
    ui.type_into(FIND, "zzz");
    assert_eq!(names(&mut ui).len(), 0);
    assert_eq!(
        ui.node("issues-assignee-none").label,
        copy::NO_PERSON_MATCHES
    );
    assert_eq!(ui.node("issues-assignee-none").role, Role::Status);

    ui.press("escape");
    open(&mut ui);
    assert_eq!(ui.people_search_value(), "");
    assert!(names(&mut ui).len() > 120);
    assert_eq!(people_reads(&fake), reads);
    assert_eq!(searches(&fake).len(), sent);
}

#[gpui::test]
fn escape_from_an_option_and_from_the_find_box_close_the_picker_onto_the_button(
    cx: &mut TestAppContext,
) {
    let fake = site();
    let mut ui = open_ui(cx, &fake);
    open(&mut ui);
    let carol = option(&mut ui, scenario::CAROL_NAME);
    ui.focus_node(&carol);
    ui.press("escape");
    assert!(!ui.has(OPTIONS));
    assert_eq!(ui.focused_id().as_deref(), Some(BUTTON));
    assert_eq!(ui.node(BUTTON).expanded, Some(false));

    open(&mut ui);
    ui.focus_node(FIND);
    ui.press("escape");
    assert!(!ui.has(OPTIONS));
    assert_eq!(ui.focused_id().as_deref(), Some(BUTTON));
}

#[gpui::test]
fn a_click_outside_closes_it_a_click_in_the_text_box_leaves_focus_there_and_type_closes_it(
    cx: &mut TestAppContext,
) {
    let fake = site();
    let mut ui = open_ui(cx, &fake);
    open(&mut ui);
    ui.pointer_click("issues-indicator");
    assert!(!ui.has(OPTIONS));

    open(&mut ui);
    ui.pointer_click_id(TEXT);
    assert!(!ui.has(OPTIONS));
    assert_eq!(ui.focused_id().as_deref(), Some(TEXT));

    open(&mut ui);
    ui.click("issues-type");
    assert!(!ui.has(OPTIONS));
    assert!(ui.has("issues-type-options"));
    ui.click(BUTTON);
    assert!(!ui.has("issues-type-options"));
    assert!(ui.has(OPTIONS));
}

#[gpui::test]
fn the_first_open_reads_busy_with_one_status_line_and_no_option_until_the_end(
    cx: &mut TestAppContext,
) {
    let fake = site();
    let mut ui = open_ui(cx, &fake);
    let held = fake.hold(Call::AssignablePeople);

    open(&mut ui);

    let list = ui.node(OPTIONS);
    assert!(list.pending);
    let status = ui.node("issues-assignee-loading");
    assert_eq!(status.role, Role::Status);
    assert_eq!(status.label, copy::LOADING_PEOPLE);
    none(ui.find(FIND));
    assert!(options(&mut ui).is_empty());
    let row = ui.rows().remove(0);
    ui.click(&format!("issue-{row}"));
    assert!(ui.has("issue-pane"));

    held.release();
    ui.settle();
    ui.settle();
    assert!(!ui.node(OPTIONS).pending);
    assert!(ui.has(FIND));
    assert!(names(&mut ui).len() > 120);
}

#[gpui::test]
fn a_failed_page_closes_the_list_raises_the_line_and_focuses_the_button(cx: &mut TestAppContext) {
    let fake = failing_site();
    let mut ui = open_ui(cx, &fake);

    ui.focus_node(BUTTON);
    ui.activate("enter");

    assert!(!ui.has(OPTIONS));
    assert_eq!(ui.focused_id().as_deref(), Some(BUTTON));
    let line = ui.node("issues-refused");
    assert_eq!(line.role, Role::Status);
    assert_eq!(line.label, "Jira did not answer in time.");
    assert!(!ui.node("issues-refused-retry").disabled);
    let told = ui.node("issues-refused-text-1");
    assert_eq!(told.live, Some(Live::Polite));
    assert_eq!(line.live, None);
}

#[gpui::test]
fn try_again_by_enter_reopens_on_the_button_keeps_the_line_and_a_second_failure_announces(
    cx: &mut TestAppContext,
) {
    let fake = failing_site();
    let mut ui = open_ui(cx, &fake);
    open(&mut ui);
    assert!(ui.has("issues-refused-text-1"));
    ui.tab_to("issues-refused-retry");
    let held = fake.hold(Call::AssignablePeople);

    ui.activate("enter");

    assert!(ui.has(OPTIONS));
    assert!(ui.node(OPTIONS).pending);
    assert!(ui.has("issues-refused"));
    assert!(ui.node("issues-refused-retry").disabled);
    assert_eq!(ui.focused_id().as_deref(), Some(BUTTON));

    held.release();
    ui.settle();
    ui.settle();
    assert!(!ui.has("issues-refused"));
    assert!(ui.has(FIND));
}

#[gpui::test]
fn a_failed_read_leaves_focus_in_the_text_box_when_the_person_tabbed_there(
    cx: &mut TestAppContext,
) {
    let fake = failing_site();
    let mut ui = open_ui(cx, &fake);
    let held = fake.hold(Call::AssignablePeople);
    open(&mut ui);
    ui.focus_node(TEXT);

    held.release();
    ui.settle();
    ui.settle();

    assert!(!ui.has(OPTIONS));
    assert!(ui.has("issues-refused"));
    assert_eq!(ui.focused_id().as_deref(), Some(TEXT));
}

#[gpui::test]
fn the_cross_unticks_focuses_the_button_and_searches_without_a_pause(cx: &mut TestAppContext) {
    let fake = site();
    let mut ui = open_ui(cx, &fake);
    assert_eq!(ui.label(BUTTON), copy::ASSIGNEE_BUTTON);
    none(ui.find("issues-assignee-clear"));
    tick(&mut ui, scenario::CAROL_NAME);
    ui.press("escape");
    ui.advance(PAUSE);
    ui.settle();
    assert_eq!(ui.label(BUTTON), "Assignee: Carol Diaz");
    let before = searches(&fake).len();

    ui.click("issues-assignee-clear");

    assert_eq!(ui.label(BUTTON), copy::ASSIGNEE_BUTTON);
    none(ui.find("issues-assignee-clear"));
    assert_eq!(ui.focused_id().as_deref(), Some(BUTTON));
    assert!(searches(&fake).len() > before);
}

#[gpui::test]
fn arrows_move_and_hold_at_the_ends_space_ticks_and_typing_lands_in_the_find_box(
    cx: &mut TestAppContext,
) {
    let fake = site();
    let mut ui = open_ui(cx, &fake);
    ui.focus_node(BUTTON);
    ui.activate("enter");
    ui.settle();
    let first = options(&mut ui)[0].id.clone();
    let second = options(&mut ui)[1].id.clone();

    ui.press("down");
    assert_eq!(ui.focused_id().as_deref(), Some(first.as_str()));
    ui.press("down");
    assert_eq!(ui.focused_id().as_deref(), Some(second.as_str()));
    ui.press("up");
    ui.press("up");
    assert_eq!(ui.focused_id().as_deref(), Some(first.as_str()));
    ui.activate("space");
    assert_eq!(ui.label(BUTTON), "Assignee: Unassigned");

    ui.focus_node(FIND);
    ui.press("down");
    assert_eq!(ui.focused_id().as_deref(), Some(first.as_str()));
    ui.focus_node(FIND);
    ui.type_text("j k/ x");
    assert_eq!(ui.people_search_value(), "j k/ x");
}
