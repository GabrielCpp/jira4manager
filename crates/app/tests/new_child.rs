#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use j4m_core::snapshot::{ChildRowView, ChildrenView, Screen};
use jira_api::JiraError;
use jira_api::fake::scenarios::{self, CaseEpics};
use jira_api::fake::{Call, FakeJira, status_400};
use support::{
    Ui, assert_create_nodes_named, assert_nothing_marked, choose, click_option,
    create_screen_address, created_key, creates, field_id, field_input, field_names, none,
    open_list, picker, retry_by_keyboard, screen_reads, some, stored_issue, stored_type_id,
    tick_epic, type_id,
};

use support::epics::{case_world, epics_of, focus_is, go_epics, open_dialog, row};

mod support;

const NEW_CHILD: &str = "epic-new-child";
const EPIC_VALUE: &str = "create-field-parent-value";
const SUMMARY: &str = "Checkout in one step";
const CASE_EPIC: &str = "Intake form v3";
const CAP_NOTICE: &str = "Showing the first 1,000 children. Open Jira to see the rest.";
const NO_CHILDREN: &str = "No issues in this epic yet.";
const READ_ROW_FIELDS: &str = "summary,status,issuetype,priority,assignee,parent,labels,updated";

fn no_child_type(project: &str) -> String {
    format!("{project} offers no issue type that can be created inside an epic.")
}

fn locked_label(key: &str, summary: &str) -> String {
    format!("Epic, read-only: {key} {summary}")
}

fn open_epic<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, epic: &str) -> Ui<'c> {
    let mut ui = epics_of(cx, fake);
    ui.click(&row(epic));
    ui
}

fn open_case_epic(cx: &mut TestAppContext) -> (FakeJira, CaseEpics, Ui<'_>) {
    let (fake, epics) = case_world();
    let ui = open_epic(cx, &fake, &epics.with_children);
    (fake, epics, ui)
}

fn open_project_epic<'c>(
    cx: &'c mut TestAppContext,
    fake: &FakeJira,
    project: &str,
    epic: &str,
) -> Ui<'c> {
    let mut ui = epics_of(cx, fake);
    go_epics(&mut ui, project);
    ui.click(&row(epic));
    ui
}

fn open_chip_pane<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, child: &str) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.advance(Duration::from_secs(5));
    ui.pointer_click_id(&format!("issue-{child}-epic"));
    some(ui.find(NEW_CHILD));
    ui
}

fn open_on(ui: &mut Ui<'_>, kind: &str) {
    open_dialog(ui, NEW_CHILD);
    choose(ui, kind);
    ui.await_has("create-fields");
}

fn create_task(ui: &mut Ui<'_>) -> String {
    open_on(ui, "Task");
    ui.type_summary(SUMMARY);
    ui.click("create-submit");
    none(ui.find("create-dialog"));
    created_key(ui)
}

fn child_keys(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::Button)
        .filter_map(|node| node.id.strip_prefix("epic-child-").map(str::to_owned))
        .collect()
}

fn child_view(ui: &Ui<'_>, key: &str) -> ChildRowView {
    let Screen::Main(main) = ui.rig.handle.latest().screen else {
        panic!("the main screen is not shown");
    };
    let parts = main.pane.and_then(|pane| pane.epic_parts).unwrap();
    let Some(ChildrenView::Listed { rows, .. }) = parts.children else {
        panic!("the section lists no child");
    };
    rows.into_iter().find(|child| child.key == key).unwrap()
}

fn progress(ui: &mut Ui<'_>, prefix: &str) -> (String, String) {
    (
        ui.label(&format!("{prefix}-progress")),
        ui.label(&format!("{prefix}-progress-text")),
    )
}

fn counted(done: usize, in_progress: usize, total: usize) -> (String, String) {
    (
        copy::progress_label(done, in_progress, total),
        format!("{done} of {total}"),
    )
}

fn done_share(ui: &mut Ui<'_>, prefix: &str) -> f32 {
    let done = ui.bounds(&format!("{prefix}-progress-done")).size.width;
    let track = ui.bounds(&format!("{prefix}-progress-track")).size.width;
    done / track
}

fn offered(ui: &mut Ui<'_>) -> Vec<(String, bool)> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("create-type-") && node.role == Role::RadioButton)
        .map(|node| (node.label, node.selected))
        .collect()
}

fn choice(names: &[&str], chosen: &str) -> Vec<(String, bool)> {
    names
        .iter()
        .map(|name| ((*name).to_owned(), *name == chosen))
        .collect()
}

fn neighbours_of_epic(ui: &mut Ui<'_>) -> (String, String) {
    let names = field_names(ui);
    let at = names.iter().position(|name| name == "Epic").unwrap();
    (names[at - 1].clone(), names[at + 1].clone())
}

fn last_screen_read(ui: &Ui<'_>) -> String {
    ui.rig.requests_of(Call::CreateFields).pop().unwrap().detail
}

fn assert_role(ui: &mut Ui<'_>, id: &str, role: Role, label: &str) {
    ui.assert_unique_ids();
    let node = ui.node(id);
    assert_eq!(node.role, role, "{id}");
    assert_eq!(node.label, label, "{id}");
}

#[gpui::test]
fn new_child_issue_is_offered_beside_rows_the_empty_text_and_the_cap_line_only(
    cx: &mut TestAppContext,
) {
    let (fake, epics) = case_world();
    let capped = scenarios::epic_with_children(&fake, "CASE", 1001);
    let mut ui = epics_of(cx, &fake);
    let held = fake.hold(Call::SearchChildren);

    ui.click(&row(&epics.with_children));

    some(ui.find("epic-children-loading"));
    none(ui.find(NEW_CHILD));
    held.release();
    ui.settle();
    some(child_keys(&mut ui));
    assert_role(&mut ui, NEW_CHILD, Role::Button, "New child issue");

    ui.click(&row(&epics.childless));
    assert_eq!(ui.label("epic-children-empty"), NO_CHILDREN);
    assert_role(&mut ui, NEW_CHILD, Role::Button, "New child issue");

    ui.click(&row(&capped));
    ui.await_has("epic-children-list");
    assert_eq!(ui.label("epic-children-notice"), CAP_NOTICE);
    assert_role(&mut ui, NEW_CHILD, Role::Button, "New child issue");
}

#[gpui::test]
fn a_failed_children_read_hides_new_child_issue_until_try_again_answers(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = epics_of(cx, &fake);
    fake.refuse_next(Call::SearchChildren, 500);

    ui.click(&row(&epics.with_children));

    some(ui.find("epic-children-error"));
    some(ui.find("epic-children-retry"));
    none(ui.find(NEW_CHILD));
    let held = fake.hold(Call::SearchChildren);
    ui.click("epic-children-retry");
    none(ui.find(NEW_CHILD));
    held.release();
    ui.settle();
    none(ui.find("epic-children-error"));
    some(child_keys(&mut ui));
    some(ui.find(NEW_CHILD));
}

#[gpui::test]
fn the_epic_field_is_locked_where_the_screen_places_parent(cx: &mut TestAppContext) {
    let (_, epics, mut ui) = open_case_epic(cx);
    open_on(&mut ui, "Story");
    assert_eq!(
        field_names(&mut ui),
        [
            "Priority",
            "Assignee",
            "Reviewer",
            "QA engineer",
            "Approvers",
            "Story Points",
            "Epic",
            "Sprint",
            "Labels",
            "Components",
            "Fix versions",
            "Due date",
            "Acceptance criteria",
        ]
    );
    let label = locked_label(&epics.with_children, CASE_EPIC);
    assert_role(&mut ui, EPIC_VALUE, Role::Label, &label);
    assert!(ui.node(EPIC_VALUE).handler.is_none());
    let points = field_input(&mut ui, "Story Points");
    let sprint = picker(&mut ui, "Sprint");

    ui.focus_node(&points);
    ui.press("tab");
    focus_is(&mut ui, EPIC_VALUE);
    ui.press("tab");
    focus_is(&mut ui, &sprint);
    ui.press("shift-tab");
    focus_is(&mut ui, EPIC_VALUE);

    ui.pointer_click_id(EPIC_VALUE);
    ui.focus_node(EPIC_VALUE);
    for key in ["enter", "space"] {
        ui.activate(key);
    }
    for key in ["x", "down", "delete", "backspace"] {
        ui.press(key);
    }

    none(ui.find("create-list-search"));
    none(ui.option_nodes());
    none(ui.ids_labelled(copy::NO_EPIC));
    assert_eq!(ui.label(EPIC_VALUE), label);
    assert_eq!(ui.create_summary_value(), "");
    assert_nothing_marked(&mut ui);
    some(ui.find("create-dialog"));
    assert_eq!(creates(&ui), 0);
}

#[gpui::test]
fn a_type_switch_keeps_the_epic_and_values_and_clears_marks(cx: &mut TestAppContext) {
    let (fake, epics, mut ui) = open_case_epic(cx);
    open_dialog(&mut ui, NEW_CHILD);
    let label = locked_label(&epics.with_children, CASE_EPIC);
    ui.type_summary(SUMMARY);
    open_list(&mut ui, "Priority");
    click_option(&mut ui, "High");
    let priority = picker(&mut ui, "Priority");
    let chosen = ui.label(&priority);
    assert!(chosen.ends_with("High"), "{chosen}");
    ui.click("create-submit");
    some(ui.find("create-error"));
    let severity = field_id(&mut ui, "Severity");
    some(ui.find(&format!("create-field-{severity}-mark")));
    let kinds = [
        ("Bug", "QA engineer", "Sprint"),
        ("Story", "Story Points", "Sprint"),
        ("Task", "Reviewer", "Sprint"),
    ];
    let check = |ui: &mut Ui<'_>, at: usize, reads: usize| {
        let (kind, before, after) = kinds[at];
        assert_eq!(offered(ui), choice(&["Bug", "Story", "Task"], kind));
        assert_eq!(screen_reads(ui), reads, "{kind}");
        let id = type_id(ui, kind);
        assert_eq!(last_screen_read(ui), id.trim_start_matches("create-type-"));
        assert_eq!(
            neighbours_of_epic(ui),
            (before.to_owned(), after.to_owned()),
            "{kind}"
        );
        assert_eq!(ui.label(EPIC_VALUE), label, "{kind}");
        assert_eq!(ui.create_summary_value(), SUMMARY, "{kind}");
        assert_eq!(ui.label(&priority), chosen, "{kind}");
        assert_nothing_marked(ui);
    };
    let mut reads = screen_reads(&ui);

    for at in [1, 2, 0] {
        choose(&mut ui, kinds[at].0);
        reads += 1;
        check(&mut ui, at, reads);
    }
    choose(&mut ui, "Task");
    reads += 1;
    fake.fail_next(Call::CreateIssue, JiraError::status(500, Vec::new()));
    ui.click("create-submit");
    some(ui.find("create-error"));
    choose(&mut ui, "Bug");
    reads += 1;
    check(&mut ui, 0, reads);

    let bug = type_id(&mut ui, "Bug");
    ui.focus_node(&bug);
    for (key, at) in [("right", 1), ("right", 2), ("left", 1), ("left", 0)] {
        ui.press(key);
        reads += 1;
        check(&mut ui, at, reads);
        let focused = type_id(&mut ui, kinds[at].0);
        focus_is(&mut ui, &focused);
    }
    assert_eq!(creates(&ui), 1);
}

#[gpui::test]
fn the_section_and_the_row_do_not_move_while_the_create_is_in_flight(cx: &mut TestAppContext) {
    let (fake, epics, mut ui) = open_case_epic(cx);
    let prefix = row(&epics.with_children);
    let rows = child_keys(&mut ui);
    let section = progress(&mut ui, "epic-children");
    let listed = progress(&mut ui, &prefix);
    assert_eq!(section, counted(1, 1, 3));
    assert_eq!(listed, counted(1, 1, 3));
    open_on(&mut ui, "Task");
    ui.type_summary(SUMMARY);
    let held = fake.hold(Call::CreateIssue);

    ui.click("create-submit");

    for _ in 0..2 {
        assert_eq!(ui.label("create-submit"), strings::CREATING);
        assert_eq!(child_keys(&mut ui), rows);
        assert_eq!(progress(&mut ui, "epic-children"), section);
        assert_eq!(progress(&mut ui, &prefix), listed);
        ui.advance(Duration::from_secs(5));
    }
    held.release();
    ui.settle();
    assert_eq!(child_keys(&mut ui).len(), rows.len() + 1);
}

#[gpui::test]
fn a_type_whose_screen_lacks_parent_is_never_offered(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let records = scenarios::child_create_records(&fake);
    let mut ui = open_project_epic(cx, &fake, "CHP", &records.partly_epic);
    let held = fake.hold(Call::CreateFields);

    ui.click(NEW_CHILD);

    none(offered(&mut ui));
    held.release();
    ui.settle();
    assert_eq!(offered(&mut ui), choice(&["Story", "Task"], "Story"));
    assert_eq!(ui.label("create-line"), "CHP · Story");
    some(ui.find(EPIC_VALUE));
    choose(&mut ui, "Task");
    assert_eq!(offered(&mut ui), choice(&["Story", "Task"], "Task"));
    some(ui.find(EPIC_VALUE));
}

#[gpui::test]
fn a_switch_that_finds_parent_gone_drops_the_type_until_none_is_left(cx: &mut TestAppContext) {
    let (fake, _, mut ui) = open_case_epic(cx);
    open_dialog(&mut ui, NEW_CHILD);
    ui.type_summary(SUMMARY);
    assert_eq!(offered(&mut ui), choice(&["Bug", "Story", "Task"], "Bug"));
    fake.with_world(|world| world.set_screen("CASE", "Story", &["summary", "description"]));
    let reads = screen_reads(&ui);
    let bug = type_id(&mut ui, "Bug")
        .trim_start_matches("create-type-")
        .to_owned();

    choose(&mut ui, "Story");

    assert_eq!(offered(&mut ui), choice(&["Bug", "Task"], "Bug"));
    assert_eq!(ui.label("create-line"), "CASE · Bug");
    assert_eq!(screen_reads(&ui), reads + 2);
    assert_eq!(last_screen_read(&ui), bug);
    some(ui.find(EPIC_VALUE));

    fake.with_world(|world| {
        for name in ["Bug", "Task"] {
            world.set_screen("CASE", name, &["summary", "description"]);
        }
    });
    choose(&mut ui, "Task");

    assert_eq!(ui.label("create-none"), no_child_type("CASE"));
    none(offered(&mut ui));
    none(ui.find("create-submit"));
    assert_eq!(screen_reads(&ui), reads + 4);
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 0);
}

fn drop_a_type_by_keyboard(ui: &mut Ui<'_>, fake: &FakeJira) {
    ui.click(NEW_CHILD);
    ui.await_has("create-fields");
    fake.with_world(|world| world.set_screen("CASE", "Story", &["summary", "description"]));
    let bug = type_id(ui, "Bug");
    ui.tab_to(&bug);

    ui.press("right");

    assert_eq!(offered(ui), choice(&["Bug", "Task"], "Bug"));
    focus_is(ui, &bug);
    ui.press("right");
    assert_eq!(offered(ui), choice(&["Bug", "Task"], "Task"));
    let task = type_id(ui, "Task");
    focus_is(ui, &task);
}

#[gpui::test]
fn a_keyboard_switch_that_drops_the_type_keeps_focus_on_the_chosen_type(cx: &mut TestAppContext) {
    let (fake, _, mut ui) = open_case_epic(cx);

    drop_a_type_by_keyboard(&mut ui, &fake);
}

#[gpui::test]
fn a_keyboard_switch_that_drops_the_type_keeps_focus_in_an_issues_epic_pane(
    cx: &mut TestAppContext,
) {
    let (fake, epics) = case_world();
    let mut ui = open_chip_pane(cx, &fake, &epics.children[0]);

    drop_a_type_by_keyboard(&mut ui, &fake);
}

#[gpui::test]
fn try_again_by_keyboard_keeps_focus_in_the_dialog(cx: &mut TestAppContext) {
    let (fake, _, mut ui) = open_case_epic(cx);
    fake.fail_next(Call::CreateFields, JiraError::status(500, Vec::new()));
    ui.click(NEW_CHILD);

    retry_by_keyboard(&mut ui);
    focus_is(&mut ui, "create-summary");

    fake.fail_next(Call::CreateFields, JiraError::status(500, Vec::new()));
    let bug = type_id(&mut ui, "Bug");
    ui.tab_to(&bug);
    ui.press("right");
    retry_by_keyboard(&mut ui);
    focus_is(&mut ui, "create-summary");
    ui.press("tab");
    assert!(ui.focused_id().is_some_and(|id| id.starts_with("create-")));
}

fn assert_no_type_to_create(ui: &mut Ui<'_>, project: &str) {
    let line = no_child_type(project);
    assert_role(ui, "create-none", Role::Status, &line);
    for id in [
        "create-types",
        "create-summary",
        "create-description",
        "create-line",
        EPIC_VALUE,
        "create-submit",
    ] {
        assert!(!ui.has(id), "{id} should be hidden");
    }
    ui.press("ctrl-enter");
    some(ui.find("create-dialog"));
    assert_eq!(creates(ui), 0);
}

fn assert_both_ways_out_return_to_the_action(ui: &mut Ui<'_>, project: &str) {
    ui.click(NEW_CHILD);
    assert_no_type_to_create(ui, project);
    ui.tab_to("create-cancel");
    ui.activate("enter");
    none(ui.find("create-dialog"));
    focus_is(ui, NEW_CHILD);

    ui.activate("enter");
    assert_no_type_to_create(ui, project);
    ui.press("escape");
    none(ui.find("create-dialog"));
    focus_is(ui, NEW_CHILD);
    assert_role(ui, NEW_CHILD, Role::Button, copy::NEW_CHILD_ISSUE);
}

#[gpui::test]
fn a_project_where_no_screen_holds_parent_says_so_and_closes_both_ways(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let records = scenarios::child_create_records(&fake);
    let mut ui = open_project_epic(cx, &fake, "CHN", &records.nowhere_epic);

    assert_both_ways_out_return_to_the_action(&mut ui, "CHN");
}

#[gpui::test]
fn a_project_with_no_level_zero_type_says_so_and_reads_no_screen(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    fake.offer_only("CASE", &["Epic"]);
    let mut ui = open_epic(cx, &fake, &epics.with_children);

    assert_both_ways_out_return_to_the_action(&mut ui, "CASE");

    assert_eq!(screen_reads(&ui), 0);
}

#[gpui::test]
fn the_open_reads_show_loading_then_failure_and_try_again_repeats_what_failed(
    cx: &mut TestAppContext,
) {
    let (fake, _, mut ui) = open_case_epic(cx);
    let type_reads = |ui: &Ui<'_>| ui.rig.requests_of(Call::CreatableTypes).len();
    let before = type_reads(&ui);
    let story = stored_type_id(&fake, "CASE", "Story");
    let held = fake.hold(Call::CreatableTypes);
    fake.refuse_next(Call::CreatableTypes, 500);

    ui.click(NEW_CHILD);
    ui.type_summary(SUMMARY);

    some(ui.find("create-loading"));
    some(ui.find("create-summary"));
    some(ui.find("create-description"));
    none(offered(&mut ui));
    none(ui.find(EPIC_VALUE));
    assert!(ui.node("create-submit").disabled);
    assert!(!ui.click_without_settling("create-submit"));
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 0);

    held.release();
    ui.settle();
    assert_eq!(ui.node("create-load-error").role, Role::Alert);
    assert_eq!(ui.label("create-retry"), strings::TRY_AGAIN);
    none(ui.find("create-loading"));
    none(offered(&mut ui));
    assert!(ui.node("create-submit").disabled);
    assert_eq!(type_reads(&ui), before + 1);
    assert_eq!(screen_reads(&ui), 0);

    fake.fail_where(
        Call::CreateFields,
        &story,
        JiraError::status(500, Vec::new()),
    );
    ui.click("create-retry");

    assert_eq!(type_reads(&ui), before + 2);
    assert!(
        ui.rig
            .requests_of(Call::CreateFields)
            .iter()
            .any(|read| read.detail == story)
    );
    let failed = screen_reads(&ui);
    let error = ui.label("create-load-error");
    assert!(error.contains("500"), "{error}");
    none(offered(&mut ui));
    none(ui.find(EPIC_VALUE));
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 0);

    ui.click("create-retry");

    assert_eq!(type_reads(&ui), before + 2);
    let mut again: Vec<String> = ui
        .rig
        .requests_of(Call::CreateFields)
        .split_off(failed)
        .into_iter()
        .map(|read| read.detail)
        .collect();
    again.sort();
    again.dedup();
    assert_eq!(again.len(), 3, "{again:?}");
    assert_eq!(screen_reads(&ui), failed + 3);
    none(ui.find("create-load-error"));
    assert_eq!(offered(&mut ui), choice(&["Bug", "Story", "Task"], "Bug"));
    some(ui.find(EPIC_VALUE));
    assert_eq!(ui.create_summary_value(), SUMMARY);
    assert!(!ui.node("create-submit").disabled);
}

#[gpui::test]
fn cancel_escape_and_close_are_locked_while_the_create_is_sent(cx: &mut TestAppContext) {
    let (fake, _, mut ui) = open_case_epic(cx);
    open_on(&mut ui, "Task");
    ui.type_summary(SUMMARY);
    fake.fail_next(Call::CreateIssue, status_400(&[], &[]));
    let held = fake.hold(Call::CreateIssue);
    ui.click("create-submit");

    for id in ["create-cancel", "create-close", "create-submit"] {
        assert!(ui.node(id).disabled, "{id}");
        ui.pointer_click_id(id);
        assert!(!ui.click_without_settling(id), "{id}");
    }
    ui.press("escape");
    ui.press("ctrl-enter");

    some(ui.find("create-dialog"));
    assert_eq!(ui.label("create-submit"), strings::CREATING);
    assert_eq!(creates(&ui), 1);
    held.release();
    ui.settle();
    assert_eq!(ui.label("create-error"), "Jira answered 400.");
    assert!(!ui.node("create-cancel").disabled);
    assert!(!ui.node("create-close").disabled);
    assert_eq!(creates(&ui), 1);
    ui.press("escape");
    none(ui.find("create-dialog"));
}

#[gpui::test]
fn the_new_child_takes_its_place_in_the_section(cx: &mut TestAppContext) {
    let (_, epics, mut ui) = open_case_epic(cx);
    let [to_do, in_progress, done] = epics.children.clone();
    assert_eq!(
        child_keys(&mut ui),
        [in_progress.clone(), to_do.clone(), done.clone()]
    );
    open_on(&mut ui, "Story");
    ui.type_summary(SUMMARY);
    open_list(&mut ui, "Assignee");
    let manager = ui
        .option_nodes()
        .into_iter()
        .find(|option| option.label.starts_with("Ana Ruiz"))
        .unwrap();
    ui.click(&manager.id);
    assert_eq!(ui.rig.requests_of(Call::ReadRow).len(), 0);

    ui.click("create-submit");

    none(ui.find("create-dialog"));
    let key = created_key(&mut ui);
    let reads = ui.rig.requests_of(Call::ReadRow);
    assert_eq!(reads.len(), 1, "{reads:?}");
    assert_eq!(reads[0].target, key);
    assert_eq!(reads[0].detail, READ_ROW_FIELDS);
    assert_eq!(child_keys(&mut ui), [in_progress, to_do, key.clone(), done]);
    let id = format!("epic-child-{key}");
    assert_eq!(ui.label(&id), copy::open_child_label(&key));
    assert_eq!(ui.label(&format!("{id}-type")), "Story");
    assert_eq!(ui.label(&format!("{id}-status")), "To Do");
    assert_eq!(
        ui.node(&format!("{id}-assignee")).tooltip.as_deref(),
        Some("Ana Ruiz")
    );
    assert_eq!(child_view(&ui, &key).summary, SUMMARY);
    assert!(ui.bounds(&format!("{id}-summary")).size.width > gpui::px(0.));
}

#[gpui::test]
fn the_section_and_the_row_count_the_new_child_with_no_refresh(cx: &mut TestAppContext) {
    let (_, epics, mut ui) = open_case_epic(cx);
    let prefix = row(&epics.with_children);
    assert_eq!(progress(&mut ui, "epic-children"), counted(1, 1, 3));
    assert_eq!(progress(&mut ui, &prefix), counted(1, 1, 3));
    let listed = ui.rig.requests_of(Call::SearchEpicRows).len();

    create_task(&mut ui);

    assert_eq!(progress(&mut ui, "epic-children"), counted(1, 1, 4));
    assert_eq!(progress(&mut ui, &prefix), counted(1, 1, 4));
    for bar in ["epic-children", prefix.as_str()] {
        let share = done_share(&mut ui, bar);
        assert!((share - 0.25).abs() < 0.02, "{bar}: {share}");
    }
    assert_eq!(ui.rig.requests_of(Call::SearchEpicRows).len(), listed);
}

#[gpui::test]
fn a_row_not_yet_counted_gains_no_count_from_the_create(cx: &mut TestAppContext) {
    for refused in [false, true] {
        let (fake, epics) = case_world();
        let prefix = row(&epics.with_children);
        let held = (!refused).then(|| fake.hold(Call::SearchProgress));
        if refused {
            fake.refuse_next(Call::SearchProgress, 500);
        }
        let mut ui = Ui::signed_in_to_epics(cx, &fake);
        let before = if refused {
            copy::PROGRESS_UNAVAILABLE
        } else {
            copy::PROGRESS_LOADING
        };
        assert_eq!(ui.label(&format!("{prefix}-progress")), before);
        ui.advance(Duration::from_secs(5));
        ui.click("project-CASE-issues");
        let held = held.unwrap_or_else(|| fake.hold(Call::SearchProgress));
        ui.pointer_click_id(&format!("issue-{}-epic", epics.children[0]));
        create_task(&mut ui);
        assert_eq!(child_keys(&mut ui).len(), 4);

        ui.show_epics("CASE");

        assert_eq!(
            ui.label(&format!("{prefix}-progress")),
            copy::PROGRESS_LOADING,
            "refused {refused}"
        );
        none(ui.find(&format!("{prefix}-progress-text")));
        held.release();
        ui.settle();
        assert_eq!(progress(&mut ui, &prefix), counted(1, 1, 4));
        ui.cx.update(|window, _| window.remove_window());
    }
}

#[gpui::test]
fn the_first_child_replaces_the_empty_text(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = open_epic(cx, &fake, &epics.childless);
    let prefix = row(&epics.childless);
    assert_eq!(ui.label("epic-children-empty"), NO_CHILDREN);
    none(ui.find("epic-children-progress"));
    assert_eq!(
        progress(&mut ui, &prefix),
        (copy::NO_ISSUES.to_owned(), copy::NO_ISSUES.to_owned())
    );

    let key = create_task(&mut ui);

    none(ui.find("epic-children-empty"));
    assert_eq!(child_keys(&mut ui), [key]);
    assert_eq!(progress(&mut ui, "epic-children"), counted(0, 0, 1));
    assert_eq!(progress(&mut ui, &prefix), counted(0, 0, 1));
}

#[gpui::test]
fn a_capped_section_adds_no_row_and_keeps_no_count(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let capped = scenarios::epic_with_children(&fake, "CASE", 1001);
    let mut ui = open_epic(cx, &fake, &capped);
    ui.await_has("epic-children-list");
    let prefix = row(&capped);
    let unavailable = format!("{prefix}-progress");
    ui.await_has(&format!("{unavailable}-text"));
    assert_eq!(ui.label(&unavailable), copy::COUNT_UNAVAILABLE);
    let rows = child_keys(&mut ui);
    assert_eq!(rows.len(), 1000);
    let searches = ui.rig.requests_of(Call::SearchChildren).len();

    let key = create_task(&mut ui);

    assert_eq!(ui.message(), Some(format!("Created {key}.")));
    assert_eq!(ui.rig.requests_of(Call::ReadRow).len(), 1);
    assert_eq!(ui.label("epic-children-notice"), CAP_NOTICE);
    none(ui.find("epic-children-progress"));
    none(ui.find("epic-children-progress-text"));
    assert_eq!(child_keys(&mut ui), rows);
    assert_eq!(ui.label(&unavailable), copy::COUNT_UNAVAILABLE);
    assert_eq!(ui.rig.requests_of(Call::SearchChildren).len(), searches);
}

#[gpui::test]
fn the_toast_names_the_key_and_open_shows_the_child_in_the_pane(cx: &mut TestAppContext) {
    let (_, epics, mut ui) = open_case_epic(cx);
    let key = create_task(&mut ui);
    assert_eq!(ui.message(), Some(format!("Created {key}.")));
    assert_role(&mut ui, "message-open", Role::Button, strings::OPEN);
    let reads = ui.read_count();
    let transitions = ui.rig.requests_of(Call::Transitions).len();

    ui.click("message-open");

    none(ui.message());
    none(ui.find("message-open"));
    none(ui.find("epic-pane"));
    assert_eq!(ui.pane_key(), Some(key.clone()));
    assert_eq!(ui.read_keys()[reads..], std::slice::from_ref(&key)[..]);
    let moves = ui.rig.requests_of(Call::Transitions);
    assert_eq!(moves.len(), transitions + 1);
    assert_eq!(moves[transitions].target, key);
    assert_eq!(
        ui.label("pane-epic"),
        copy::open_epic_label(&epics.with_children)
    );
}

#[gpui::test]
fn a_child_created_in_a_sprint_is_named_with_it(cx: &mut TestAppContext) {
    let (fake, _, mut ui) = open_case_epic(cx);
    open_on(&mut ui, "Task");
    ui.type_summary(SUMMARY);
    open_list(&mut ui, "Sprint");
    click_option(&mut ui, "Sprint 15");

    ui.click("create-submit");

    let key = created_key(&mut ui);
    assert_eq!(ui.message(), Some(format!("Created {key} in Sprint 15.")));
    assert_eq!(ui.label("message-open"), strings::OPEN);
    assert!(stored_issue(&fake, &key).to_string().contains("Sprint 15"));
}

#[gpui::test]
fn the_child_toast_leaves_at_four_seconds_and_a_second_create_replaces_it(cx: &mut TestAppContext) {
    let (_, _, mut ui) = open_case_epic(cx);
    create_task(&mut ui);
    ui.advance(Duration::from_millis(3900));
    some(ui.find("message-open"));
    ui.advance(Duration::from_millis(100));
    none(ui.find("message-open"));
    none(ui.message());

    let first = create_task(&mut ui);
    let second = create_task(&mut ui);

    assert_ne!(first, second);
    assert_eq!(ui.message(), Some(format!("Created {second}.")));
    assert_eq!(ui.ids_labelled(strings::OPEN), ["message-open"]);
}

#[gpui::test]
fn a_refused_child_create_keeps_the_dialog_and_changes_no_count(cx: &mut TestAppContext) {
    let (fake, epics, mut ui) = open_case_epic(cx);
    let prefix = row(&epics.with_children);
    let rows = child_keys(&mut ui);
    open_on(&mut ui, "Task");
    ui.type_summary(SUMMARY);
    open_list(&mut ui, "Priority");
    click_option(&mut ui, "High");
    let priority = picker(&mut ui, "Priority");
    let chosen = ui.label(&priority);
    let epic = locked_label(&epics.with_children, CASE_EPIC);
    let answers = [
        (Some(("summary", "Too vague")), None, "Jira answered 400."),
        (
            Some(("parent", "Not that epic")),
            None,
            "Jira answered 400.",
        ),
        (
            None,
            Some(JiraError::status(429, Vec::new())),
            "Jira answered 429.",
        ),
        (
            None,
            Some(JiraError::status(500, Vec::new())),
            "Jira answered 500.",
        ),
        (None, None, "Jira could not be reached."),
    ];

    for (at, (field, failure, line)) in answers.into_iter().enumerate() {
        match (field, failure) {
            (Some(field), _) => fake.fail_next(Call::CreateIssue, status_400(&[], &[field])),
            (None, Some(failure)) => fake.fail_next(Call::CreateIssue, failure),
            (None, None) => fake.lose_next(Call::CreateIssue),
        }

        ui.click("create-submit");

        assert_eq!(ui.label("create-error"), line, "case {at}");
        assert_eq!(creates(&ui), at + 1);
        assert_eq!(ui.create_summary_value(), SUMMARY);
        assert_eq!(ui.label(&priority), chosen);
        assert_eq!(ui.label(EPIC_VALUE), epic);
        assert!(!ui.node("create-submit").disabled);
        match field {
            Some(("parent", text)) => {
                let mark = ui.label("create-field-parent-mark");
                assert!(mark.contains(text), "{mark}");
                focus_is(&mut ui, EPIC_VALUE);
            }
            Some((_, text)) => {
                let mark = ui.label("create-mark");
                assert!(mark.contains(text), "{mark}");
            }
            None => {
                none(ui.find("create-mark"));
                none(ui.find("create-field-parent-mark"));
            }
        }
        assert_eq!(child_keys(&mut ui), rows, "case {at}");
        assert_eq!(progress(&mut ui, "epic-children"), counted(1, 1, 3));
        assert_eq!(progress(&mut ui, &prefix), counted(1, 1, 3));
        none(ui.message());
        assert_eq!(ui.rig.requests_of(Call::ReadRow).len(), 0);
    }
}

fn leave_typed_dialog(ui: &mut Ui<'_>, way: &str) {
    open_on(ui, "Task");
    ui.type_summary(SUMMARY);
    open_list(ui, "Priority");
    click_option(ui, "High");
    ui.focus_node("create-summary");
    if way == "escape" {
        ui.press("escape");
    } else {
        ui.click(way);
    }
    none(ui.find("create-dialog"));
    focus_is(ui, NEW_CHILD);
    assert_eq!(creates(ui), 0);
    assert_eq!(ui.rig.requests_of(Call::ReadRow).len(), 0);
    assert_eq!(ui.message(), None);
}

const WAYS_OUT: [&str; 3] = ["create-cancel", "escape", "create-close"];

#[gpui::test]
fn leaving_the_dialog_in_epics_changes_nothing(cx: &mut TestAppContext) {
    let (_, epics, mut ui) = open_case_epic(cx);
    let prefix = row(&epics.with_children);
    let rows = child_keys(&mut ui);

    for way in WAYS_OUT {
        leave_typed_dialog(&mut ui, way);

        assert_eq!(child_keys(&mut ui), rows, "{way}");
        assert_eq!(progress(&mut ui, "epic-children"), counted(1, 1, 3));
        assert_eq!(progress(&mut ui, &prefix), counted(1, 1, 3));
    }
}

#[gpui::test]
fn leaving_the_dialog_in_an_issues_epic_pane_changes_nothing(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = open_chip_pane(cx, &fake, &epics.children[0]);
    let rows = child_keys(&mut ui);
    let issues = ui.rows();

    for way in WAYS_OUT {
        leave_typed_dialog(&mut ui, way);

        assert_eq!(child_keys(&mut ui), rows, "{way}");
        assert_eq!(progress(&mut ui, "epic-children"), counted(1, 1, 3));
        assert_eq!(ui.rows(), issues, "{way}");
    }
}

#[gpui::test]
fn create_in_the_browser_keeps_the_epic_and_says_where_the_issue_lands(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let epic = epics.other_project_epic.clone();
    let mut ui = open_project_epic(cx, &fake, "OPS", &epic);
    assert_eq!(ui.label("epic-children-empty"), NO_CHILDREN);
    open_on(&mut ui, "Bug");
    ui.type_summary(SUMMARY);
    let note =
        format!("An issue created in the browser is not in {epic} yet. Add it with Add existing.");
    let value = locked_label(&epic, "Database failover");

    assert_role(&mut ui, "create-browser-note", Role::Status, &note);
    assert_role(&mut ui, EPIC_VALUE, Role::Label, &value);
    assert!(ui.node(EPIC_VALUE).handler.is_none());
    assert_eq!(ui.label("create-submit"), strings::CREATE_IN_BROWSER);
    ui.click("create-submit");
    assert_eq!(ui.opened_urls().len(), 1);
    ui.press("ctrl-enter");

    let opened = ui.opened_urls();
    assert_eq!(opened.len(), 2, "{opened:?}");
    let address = create_screen_address(&fake, "OPS", "Bug");
    for url in &opened {
        assert!(url.ends_with(&address), "{url}");
        assert!(!url.contains("parent") && !url.contains(&epic), "{url}");
    }
    assert_eq!(creates(&ui), 0);
    assert_eq!(ui.label("epic-children-empty"), NO_CHILDREN);
    none(child_keys(&mut ui));

    choose(&mut ui, "Story");

    none(ui.find("create-browser-note"));
    assert_eq!(ui.label("create-submit"), strings::CREATE);
    assert_eq!(ui.label(EPIC_VALUE), value);
}

#[gpui::test]
fn the_window_draws_and_takes_input_while_the_child_dialog_waits(cx: &mut TestAppContext) {
    let (fake, _, mut ui) = open_case_epic(cx);
    let screens = fake.hold(Call::CreateFields);
    ui.click(NEW_CHILD);
    some(ui.find("create-loading"));

    ui.type_summary(SUMMARY);
    ui.redraw();

    assert_eq!(ui.create_summary_value(), SUMMARY);
    focus_is(&mut ui, "create-summary");
    ui.press("tab");
    let moved = ui.focused_id().unwrap();
    assert!(
        moved.starts_with("create-") && moved != "create-summary",
        "{moved}"
    );
    screens.release();
    ui.settle();
    choose(&mut ui, "Task");
    let reference = field_input(&mut ui, "Ticket ref");
    ui.type_into(&reference, "T-1");
    fake.fail_next(Call::CreateIssue, JiraError::status(500, Vec::new()));
    let held = fake.hold(Call::CreateIssue);

    ui.click("create-submit");
    ui.redraw();

    assert_eq!(ui.label("create-submit"), strings::CREATING);
    ui.type_into("create-summary", " again");
    ui.type_into(&reference, "2");
    assert_eq!(ui.create_summary_value(), SUMMARY);
    assert_eq!(ui.field_text(&reference), "T-1");
    let priority = picker(&mut ui, "Priority");
    ui.click_without_settling(&priority);
    none(ui.find("create-list-search"));
    let stops = ui.tab_stops(4);
    for stop in &stops {
        assert!(stop.as_deref().unwrap().starts_with("create-"), "{stops:?}");
    }
    assert_ne!(stops[0], stops[1], "{stops:?}");

    held.release();
    ui.settle();

    assert_eq!(ui.label("create-submit"), strings::CREATE);
    ui.type_into("create-summary", " again");
    ui.type_into(&reference, "2");
    assert_eq!(ui.create_summary_value(), format!("{SUMMARY} again"));
    assert_eq!(ui.field_text(&reference), "T-12");
}

#[gpui::test]
fn marks_refusals_and_a_hidden_epic_name_work_as_in_the_delivered_dialog(cx: &mut TestAppContext) {
    let (fake, _, mut ui) = open_case_epic(cx);
    fake.with_world(|world| {
        world.set_screen(
            "CASE",
            "Story",
            &[
                "summary!",
                "issuetype!",
                "project!",
                "description",
                "priority",
                "assignee",
                "parent",
                "cf[Epic Name]!",
            ],
        );
    });
    open_dialog(&mut ui, NEW_CHILD);
    ui.type_summary(SUMMARY);
    let severity = field_id(&mut ui, "Severity");
    assert_eq!(severity, "customfield_10005");
    let mark = format!("create-field-{severity}-mark");

    ui.click("create-submit");

    assert_eq!(creates(&ui), 0);
    assert_eq!(ui.node(&mark).role, Role::Alert);
    assert_eq!(ui.label(&mark), "CASE requires Severity on a Bug");
    assert_eq!(ui.label("create-error"), "CASE requires Severity on a Bug");

    open_list(&mut ui, "Severity");
    click_option(&mut ui, "S2 Major");
    none(ui.find(&mark));
    let field = picker(&mut ui, "Severity");
    let chosen = ui.label(&field);
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[(&severity, "Option id '10' is not valid.")]),
    );
    ui.click("create-submit");

    assert_eq!(ui.label(&mark), "Option id '10' is not valid.");
    assert!(ui.node(&field).invalid);
    assert_eq!(ui.label(&field), chosen);
    assert_eq!(ui.create_summary_value(), SUMMARY);
    assert_eq!(creates(&ui), 1);

    choose(&mut ui, "Story");
    assert_eq!(field_names(&mut ui), ["Priority", "Assignee", "Epic"]);
    ui.click("create-submit");

    assert_eq!(creates(&ui), 2);
    let error = ui.label("create-error");
    assert!(error.contains("Epic Name is required."), "{error}");
    some(ui.find("create-dialog"));
}

#[gpui::test]
fn the_issues_dialog_keeps_its_types_and_its_editable_parent(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let _ = scenarios::child_create_records(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.click("project-CHP");
    ui.press("c");
    ui.await_has("create-fields");

    for kind in ["Bug", "Story", "Task"] {
        choose(&mut ui, kind);
        assert_eq!(offered(&mut ui), choice(&["Bug", "Story", "Task"], kind));
        none(ui.find(EPIC_VALUE));
        none(ui.find("create-browser-note"));
        none(ui.find("create-none"));
    }
    assert!(ui.label("create-title").ends_with("New issue"));
    let parent = picker(&mut ui, "Parent");
    assert_eq!(ui.node(&parent).role, Role::ComboBox);
    assert!(!ui.node(&parent).disabled);
    open_list(&mut ui, "Parent");
    some(ui.option_nodes());
    ui.press("escape");
    ui.press("escape");
    none(ui.find("create-dialog"));

    ui.click("project-CASE");
    tick_epic(&mut ui, CASE_EPIC);
    ui.press("c");
    ui.await_has("create-fields");
    choose(&mut ui, "Task");

    let parent = picker(&mut ui, "Parent");
    let shown = ui.label(&parent);
    assert!(shown.starts_with("Parent: CASE-"), "{shown}");
    assert!(shown.ends_with(CASE_EPIC), "{shown}");
    assert_eq!(ui.node(&parent).role, Role::ComboBox);
    none(ui.find(EPIC_VALUE));
    none(ui.find("create-browser-note"));
    none(ui.find("create-none"));
}

#[gpui::test]
fn a_child_is_created_by_keyboard_alone_with_every_control_named(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let records = scenarios::child_create_records(&fake);
    let mut ui = epics_of(cx, &fake);
    go_epics(&mut ui, "CHP");
    ui.press("j");
    ui.press("enter");
    assert_role(&mut ui, NEW_CHILD, Role::Button, "New child issue");
    fake.refuse_next(Call::CreateFields, 500);

    ui.tab_to(NEW_CHILD);
    ui.activate("enter");

    assert_role(&mut ui, "create-retry", Role::Button, strings::TRY_AGAIN);
    assert_role(&mut ui, "create-cancel", Role::Button, strings::CANCEL);
    ui.tab_to("create-retry");
    ui.activate("enter");
    none(ui.find("create-load-error"));
    ui.press("escape");
    focus_is(&mut ui, NEW_CHILD);

    ui.activate("enter");

    focus_is(&mut ui, "create-summary");
    let value = locked_label(&records.partly_epic, "Bulk migration");
    assert_role(&mut ui, EPIC_VALUE, Role::Label, &value);
    assert_role(&mut ui, "create-cancel", Role::Button, strings::CANCEL);
    assert_role(&mut ui, "create-submit", Role::Button, strings::CREATE);
    assert_create_nodes_named(&mut ui);
    ui.tab_to(EPIC_VALUE);
    ui.tab_to("create-summary");
    ui.type_text(SUMMARY);
    ui.press("ctrl-enter");

    none(ui.find("create-dialog"));
    let key = created_key(&mut ui);
    assert_role(&mut ui, "message-open", Role::Button, strings::OPEN);
    ui.tab_to("message-open");
    ui.activate("enter");
    assert_eq!(ui.pane_key(), Some(key.clone()));
    assert_eq!(creates(&ui), 1);
    assert_eq!(
        stored_issue(&fake, &key)["fields"]["parent"]["key"],
        records.partly_epic.as_str()
    );
}
