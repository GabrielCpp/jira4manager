#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext, px};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::fake::scenarios;
use jira_api::fake::{Call, FakeJira, status_400};
use support::{
    Ui, assert_no_token, create_screen_address, created_key, creates, field_id, field_input, none,
    screen_reads, some,
};

use support::epics::{case_world, focus_is, row};

mod support;

const SUMMARY: &str = "Checkout in one step";
const NEW_EPIC: &str = "epics-new-epic";
const EMPTY_NEW_EPIC: &str = "epics-empty-new-epic";

fn empty_world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::open_epics(&fake, "CASE", 0);
    fake
}

fn epics_of<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = Ui::signed_in_to_epics(cx, fake);
    ui.advance(Duration::from_secs(5));
    ui
}

fn go_epics(ui: &mut Ui<'_>, project: &str) {
    ui.click(&format!("project-{project}"));
    ui.show_epics(project);
}

fn open_dialog(ui: &mut Ui<'_>, opener: &str) {
    ui.click(opener);
    ui.await_has("create-fields");
    ui.settle();
}

fn field_names(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::ListItem && node.id.starts_with("create-field-"))
        .map(|node| node.label)
        .collect()
}

fn says(ui: &mut Ui<'_>, text: &str) -> bool {
    ui.nodes().iter().any(|node| node.label.contains(text))
}

fn assert_nothing_marked(ui: &mut Ui<'_>) {
    none(ui.nodes().into_iter().filter(|node| {
        node.id.starts_with("create-") && node.id.ends_with("-mark")
            || node.id == "create-mark"
            || node.id == "create-error"
            || node.id == "create-outcome"
    }));
}

fn assert_refused(ui: &mut Ui<'_>, error: &str) {
    let shown = ui.label("create-error");
    assert!(shown.contains(error), "{shown}");
    assert_eq!(ui.label("create-outcome"), copy::NOTHING_CREATED);
    assert_eq!(ui.node("create-outcome").role, Role::Status);
    assert_eq!(ui.create_summary_value(), SUMMARY);
    assert!(!ui.node("create-submit").disabled);
}

#[gpui::test]
fn the_toolbar_button_keeps_its_name_and_loses_its_text_at_860(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    ui.resize(1200., 800.);
    let wide = ui.bounds(NEW_EPIC).size.width;

    ui.resize(860., 800.);

    let narrow = ui.bounds(NEW_EPIC).size.width;
    let button = ui.node(NEW_EPIC);
    assert_eq!(button.role, Role::Button);
    assert_eq!(button.label, copy::NEW_EPIC);
    assert!(narrow < wide - px(30.), "{narrow:?} against {wide:?}");
    open_dialog(&mut ui, NEW_EPIC);
    ui.press("escape");

    ui.resize(1200., 800.);
    ui.click("project-CASE-issues");
    for width in [1200., 860.] {
        ui.resize(width, 800.);
        assert_eq!(ui.label("issues-new-issue"), copy::NEW_ISSUE);
        none(ui.find(NEW_EPIC));
    }
}

#[gpui::test]
fn the_empty_action_opens_the_same_dialog_as_the_toolbar(cx: &mut TestAppContext) {
    let mut ui = epics_of(cx, &empty_world());
    for width in [860., 1200.] {
        ui.resize(width, 800.);
        assert_eq!(ui.label(EMPTY_NEW_EPIC), copy::NEW_EPIC);
        assert!(ui.bounds(EMPTY_NEW_EPIC).size.width > px(60.), "{width}");
    }

    for opener in [EMPTY_NEW_EPIC, NEW_EPIC] {
        open_dialog(&mut ui, opener);
        let heading = ui.label("create-title");
        assert!(heading.ends_with("› New epic"), "{heading}");
        assert_eq!(ui.label("create-line"), "CASE · Epic");
        ui.press("escape");
        none(ui.find("create-dialog"));
    }
}

#[gpui::test]
fn c_opens_the_dialog_from_the_list_a_row_and_a_child_pane(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = epics_of(cx, &fake);

    for at in 0..3 {
        match at {
            1 => {
                ui.click(&row(&epics.with_children));
                ui.press("escape");
                focus_is(&mut ui, &row(&epics.with_children));
            }
            2 => {
                ui.click(&row(&epics.with_children));
                ui.click(&format!("epic-child-{}", epics.children[0]));
                some(ui.find("issue-pane"));
            }
            _ => {}
        }
        let reads = screen_reads(&ui);

        ui.press("c");

        assert!(ui.has("create-dialog"), "case {at}");
        assert_eq!(ui.label("create-line"), "CASE · Epic");
        assert_eq!(screen_reads(&ui), reads + 1, "case {at}");
        ui.press("escape");
        none(ui.find("create-dialog"));
    }
}

#[gpui::test]
fn c_stays_a_letter_in_an_editor_and_does_nothing_elsewhere(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = epics_of(cx, &fake);
    ui.resize(1280., 800.);
    ui.click(&row(&epics.with_children));
    ui.click(&format!("epic-child-{}", epics.children[0]));

    ui.click("pane-title");
    ui.press("c");

    assert!(ui.title_value().contains('c'), "{}", ui.title_value());
    none(ui.find("create-dialog"));
    ui.press("escape");
    some(ui.find("issue-pane"));

    ui.press("s");
    ui.press("enter");
    some(ui.options());
    ui.press("c");
    none(ui.find("create-dialog"));
    ui.press("escape");
    ui.press("escape");

    ui.click(&row(&epics.with_children));
    ui.click(&format!("epic-child-{}", epics.children[0]));
    for lead in ["p", "a", "e", "l"] {
        ui.press(lead);
        some(ui.find("prop-list-search"));
        ui.press("c");
        none(ui.find("create-dialog"));
        ui.press("escape");
        none(ui.find("prop-list-search"));
    }
    ui.press("escape");

    ui.click(&row(&epics.with_children));
    ui.click(&format!("epic-child-{}", epics.children[0]));
    fake.refuse_next(Call::AssignablePeople, 500);
    ui.press("a");
    ui.press("tab");
    focus_is(&mut ui, "prop-list-retry");
    ui.press("c");
    none(ui.find("create-dialog"));
    ui.press("escape");
    ui.press("escape");

    ui.press("ctrl-c");
    none(ui.find("create-dialog"));
    assert_eq!(screen_reads(&ui), 0);

    open_dialog(&mut ui, NEW_EPIC);
    ui.focus_node("create-cancel");
    ui.press("c");
    assert_eq!(screen_reads(&ui), 1);
    some(ui.find("create-dialog"));
}

#[gpui::test]
fn a_project_with_no_level_one_type_offers_no_new_epic(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    scenarios::no_epic_type(&fake, "CASE");
    let mut ui = epics_of(cx, &fake);

    ui.press("c");

    some(ui.find("epics-no-type"));
    none(ui.find(NEW_EPIC));
    none(ui.find(EMPTY_NEW_EPIC));
    none(ui.find("create-dialog"));
    assert_eq!(screen_reads(&ui), 0);
}

#[gpui::test]
fn new_epic_waits_for_the_types_read_and_survives_a_failed_search(cx: &mut TestAppContext) {
    let fake = empty_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let types = fake.hold(Call::CreatableTypes);
    let search = fake.hold(Call::SearchEpicRows);
    fake.refuse_next(Call::SearchEpicRows, 500);

    ui.show_epics("CASE");
    ui.press("c");

    assert!(ui.node(NEW_EPIC).disabled);
    none(ui.find(EMPTY_NEW_EPIC));
    none(ui.find("create-dialog"));

    types.release();
    ui.settle();
    assert!(!ui.node(NEW_EPIC).disabled);

    search.release();
    ui.settle();
    some(ui.find("epics-error"));
    assert!(!ui.node(NEW_EPIC).disabled);
    ui.press("c");
    some(ui.find("create-dialog"));
}

#[gpui::test]
fn a_failed_types_read_keeps_new_epic_disabled_until_try_again(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.refuse_next(Call::CreatableTypes, 500);

    ui.show_epics("CASE");
    ui.press("c");

    some(ui.find("epics-error"));
    assert!(ui.node(NEW_EPIC).disabled);
    none(ui.find("create-dialog"));

    ui.click("epics-retry");

    assert!(!ui.node(NEW_EPIC).disabled);
    ui.press("c");
    some(ui.find("create-dialog"));
}

#[gpui::test]
fn each_screen_lists_its_fields_in_order_with_required_marks(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::epic_create_records(&fake);
    scenarios::saga_named(&fake);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let expected: [(&str, &[&str]); 3] = [
        (
            "CASE",
            &[
                "Priority",
                "Assignee",
                "Labels",
                "Components",
                "Fix versions",
                "Due date",
            ],
        ),
        ("CASE1", &["Priority", "Assignee", "Labels", "Due date"]),
        ("EPR", &["Due date, required", "Priority", "Labels"]),
    ];

    for (project, names) in expected {
        go_epics(&mut ui, project);
        open_dialog(&mut ui, NEW_EPIC);

        assert_eq!(field_names(&mut ui), names, "{project}");
        none(ui.find("create-landing"));
        assert_eq!(ui.label("create-submit"), strings::CREATE);
        if project == "EPR" {
            assert_eq!(
                ui.label("create-fields-header"),
                "Fields on the EPR create screen for an Epic · * required"
            );
        }
        ui.press("escape");
    }

    ui.click("project-CASE");
    ui.click("project-CASE-issues");
    ui.press("c");
    ui.await_has("create-fields");
    some(ui.find("create-landing"));
}

#[gpui::test]
fn the_screen_read_shows_loading_then_failure_then_the_fields(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    let held = fake.hold(Call::CreateFields);

    ui.click(NEW_EPIC);
    ui.type_summary(SUMMARY);
    ui.press("ctrl-enter");

    some(ui.find("create-loading"));
    assert!(ui.node("create-submit").disabled);
    assert!(!ui.click_without_settling("create-submit"));
    assert_eq!(creates(&ui), 0);

    held.release();
    ui.settle();
    none(ui.find("create-loading"));
    some(ui.find("create-fields"));
    assert_eq!(ui.create_summary_value(), SUMMARY);
    ui.press("escape");

    fake.refuse_next(Call::CreateFields, 500);
    ui.click(NEW_EPIC);
    assert_eq!(ui.node("create-load-error").role, Role::Alert);
    assert_eq!(ui.label("create-retry"), strings::TRY_AGAIN);
    assert!(ui.node("create-submit").disabled);
    none(ui.find("create-fields"));

    ui.click("create-retry");

    none(ui.find("create-load-error"));
    some(ui.find("create-fields"));
}

#[gpui::test]
fn missing_required_fields_are_named_and_nothing_is_sent(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::epic_create_records(&fake);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    open_dialog(&mut ui, NEW_EPIC);
    ui.click("create-submit");
    assert!(says(&mut ui, "CASE requires Summary on an Epic"));
    some(ui.find("create-mark"));
    ui.press("escape");

    go_epics(&mut ui, "EPR");
    open_dialog(&mut ui, NEW_EPIC);
    ui.click("create-submit");
    assert!(says(
        &mut ui,
        "EPR requires Summary and Due date on an Epic"
    ));
    ui.type_summary(SUMMARY);
    ui.click("create-submit");
    assert!(says(&mut ui, "EPR requires Due date on an Epic"));
    let due = field_id(&mut ui, "Due date");
    some(ui.find(&format!("create-field-{due}-mark")));
    assert_eq!(creates(&ui), 0);
}

#[gpui::test]
fn a_required_field_the_app_cannot_fill_goes_to_the_browser(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::epic_create_records(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    go_epics(&mut ui, "OPS");
    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary(SUMMARY);

    assert!(says(
        &mut ui,
        "Affected service is required on an Epic in OPS, and this app cannot fill it"
    ));
    assert_eq!(ui.label("create-submit"), strings::CREATE_IN_BROWSER);
    ui.click("create-submit");
    ui.press("ctrl-enter");

    let opened = ui.opened_urls();
    assert_eq!(opened.len(), 2, "{opened:?}");
    let address = create_screen_address(&fake, "OPS", "Epic");
    for url in &opened {
        assert!(url.ends_with(&address), "{url}");
    }

    ui.rig.opener.refuse(true);
    ui.click("create-submit");
    ui.settle();
    assert!(says(&mut ui, copy::BROWSER_NOT_OPENED));
    assert_eq!(ui.create_summary_value(), SUMMARY);
    ui.rig.opener.refuse(false);
    ui.click("create-submit");

    assert_eq!(ui.opened_urls().len(), 3);
    assert_eq!(creates(&ui), 0);
}

#[gpui::test]
fn a_resubmit_clears_every_mark_and_line_first(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::epic_create_records(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    go_epics(&mut ui, "EPR");
    open_dialog(&mut ui, NEW_EPIC);
    ui.click("create-submit");
    some(ui.find("create-mark"));
    ui.type_summary(SUMMARY);
    let input = field_input(&mut ui, "Due date");
    ui.type_into(&input, "2026-12-01");
    fake.fail_next(
        Call::CreateIssue,
        status_400(&["Check the dates"], &[("duedate", "That day has passed")]),
    );
    ui.click("create-submit");
    some(ui.find("create-error"));
    assert!(says(&mut ui, "That day has passed"));
    let held = fake.hold(Call::CreateIssue);

    ui.click("create-submit");

    assert!(ui.node("create-submit").disabled);
    assert_nothing_marked(&mut ui);
    assert!(!says(&mut ui, "That day has passed"));
    held.release();
    ui.settle();
    none(ui.find("create-dialog"));
    assert_eq!(creates(&ui), 2);
}

#[gpui::test]
fn one_press_sends_one_create_and_locks_the_dialog(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary(SUMMARY);
    let held = fake.hold(Call::CreateIssue);

    ui.click("create-submit");
    assert!(!ui.click_without_settling("create-submit"));
    ui.press("ctrl-enter");
    assert!(!ui.click_without_settling("create-cancel"));
    ui.press("escape");
    ui.press("c");
    ui.redraw();

    assert_eq!(creates(&ui), 1);
    assert!(ui.node("create-submit").disabled);
    assert!(ui.node("create-cancel").disabled);
    assert_eq!(ui.label("create-submit"), strings::CREATING);
    assert_eq!(ui.create_summary_value(), SUMMARY);
    held.release();
    ui.settle();
    assert_eq!(creates(&ui), 1);
    assert_eq!(screen_reads(&ui), 1);
}

#[gpui::test]
fn nothing_is_listed_before_jira_returns_the_key(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    let rows = ui.epic_rows();
    let count = ui.label("epics-count");
    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary(SUMMARY);
    let held = fake.hold(Call::CreateIssue);
    fake.refuse_next(Call::CreateIssue, 500);

    ui.click("create-submit");

    assert_eq!(ui.epic_rows(), rows);
    assert_eq!(ui.label("epics-count"), count);
    held.release();
    ui.settle();
    assert_eq!(ui.epic_rows(), rows);
    fake.fail_next(Call::CreateIssue, JiraError::Unreachable);
    ui.click("create-submit");
    assert_eq!(ui.epic_rows(), rows);
    assert_eq!(ui.label("epics-count"), count);
    assert_eq!(ui.rig.requests_of(Call::ReadRow).len(), 0);
}

#[gpui::test]
fn the_new_epic_shows_first_in_its_status_group_as_just_now(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    fake.with_world(|world| {
        world.issue_mut(&epics.to_do).unwrap().updated = -3 * 86_400;
    });
    let mut ui = epics_of(cx, &fake);
    assert_eq!(ui.label("epics-count"), "5 epics");
    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary(SUMMARY);

    ui.click("create-submit");

    let key = created_key(&mut ui);
    let reads = ui.rig.requests_of(Call::ReadRow);
    assert_eq!(reads.len(), 1);
    assert!(
        reads[0].detail.contains("summary,status,assignee,updated"),
        "{reads:?}"
    );
    let rows = ui.epic_rows();
    let at = |wanted: &str| rows.iter().position(|row| row == wanted).unwrap();
    assert!(at(&key) < at(&epics.to_do), "{rows:?}");
    assert!(at(&key) < at(&epics.childless), "{rows:?}");
    let id = row(&key);
    assert_eq!(ui.label(&id), format!("{key} {SUMMARY} To Do"));
    assert_eq!(ui.label(&format!("{id}-progress-text")), copy::NO_ISSUES);
    assert_eq!(ui.label(&format!("{id}-assignee")), copy::UNASSIGNED);
    assert_eq!(ui.label(&format!("{id}-age")), "just now");
    assert_eq!(ui.label("epics-count"), "6 epics");
    let older = row(&epics.to_do);
    assert_eq!(ui.label(&format!("{older}-age")), "3d");
    for width in [940., 1200.] {
        ui.resize(width, 800.);
        for part in ["age", "progress", "summary"] {
            let new = ui.bounds(&format!("{id}-{part}"));
            let old = ui.bounds(&format!("{older}-{part}"));
            assert_eq!(new.left(), old.left(), "{part} at {width}");
            assert_eq!(new.size.width, old.size.width, "{part} at {width}");
        }
        let summary = ui.bounds(&format!("{id}-summary")).size.width;
        assert!(summary >= px(120.), "{width}: {summary:?}");
    }
}

#[gpui::test]
fn the_first_epic_replaces_the_empty_view(cx: &mut TestAppContext) {
    let mut ui = epics_of(cx, &empty_world());
    assert!(!ui.node("epics-show-done").selected);
    open_dialog(&mut ui, EMPTY_NEW_EPIC);
    ui.type_summary(SUMMARY);

    ui.click("create-submit");

    let key = created_key(&mut ui);
    none(ui.find("epics-empty"));
    none(ui.find(EMPTY_NEW_EPIC));
    assert_eq!(ui.epic_rows(), std::slice::from_ref(&key));
    assert_eq!(ui.label("epics-count"), "1 epic");
    focus_is(&mut ui, &row(&key));
}

fn assert_a_late_row_keeps_focus(cx: &mut TestAppContext, move_focus: impl Fn(&mut Ui<'_>)) {
    let fake = empty_world();
    let mut ui = epics_of(cx, &fake);
    ui.resize(1280., 800.);
    open_dialog(&mut ui, EMPTY_NEW_EPIC);
    ui.type_summary(SUMMARY);
    let held = fake.hold(Call::ReadRow);
    ui.click("create-submit");
    move_focus(&mut ui);
    let moved = ui.focused_id();
    some(moved.iter());

    held.release();
    ui.settle();

    some(ui.epic_rows().iter());
    assert_eq!(ui.focused_id(), moved);
}

#[gpui::test]
fn a_late_row_leaves_focus_on_the_control_the_manager_moved_to(cx: &mut TestAppContext) {
    assert_a_late_row_keeps_focus(cx, |ui| ui.focus_node("refresh"));
}

#[gpui::test]
fn a_late_row_leaves_focus_in_the_pane_the_toast_opened(cx: &mut TestAppContext) {
    assert_a_late_row_keeps_focus(cx, |ui| {
        ui.focus_node("message-open");
        ui.activate("enter");
        some(ui.find("epic-pane"));
    });
}

#[gpui::test]
fn focus_returns_to_whatever_opened_the_dialog(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = epics_of(cx, &fake);

    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary(SUMMARY);
    ui.click("create-submit");
    none(ui.find("create-dialog"));
    focus_is(&mut ui, NEW_EPIC);

    ui.click(&row(&epics.to_do));
    ui.press("escape");
    focus_is(&mut ui, &row(&epics.to_do));
    ui.press("c");
    ui.await_has("create-fields");
    ui.type_summary(SUMMARY);
    ui.press("ctrl-enter");
    none(ui.find("create-dialog"));
    focus_is(&mut ui, &row(&epics.to_do));

    open_dialog(&mut ui, NEW_EPIC);
    ui.press("escape");
    focus_is(&mut ui, NEW_EPIC);
}

#[gpui::test]
fn the_toast_names_the_key_opens_the_epic_and_leaves_after_four_seconds(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    let create = |ui: &mut Ui<'_>| {
        open_dialog(ui, NEW_EPIC);
        ui.type_summary(SUMMARY);
        ui.click("create-submit");
        created_key(ui)
    };

    let first = create(&mut ui);
    assert_eq!(ui.message().unwrap(), format!("Created {first}."));
    assert_eq!(ui.label("message-open"), strings::OPEN);
    assert_eq!(ui.node("message-open").role, Role::Button);
    ui.click("message-open");

    assert_eq!(
        ui.label("epic-pane"),
        format!("{} {first}", strings::EPIC_PANE)
    );
    assert_eq!(ui.label("epic-children-empty"), copy::NO_CHILDREN);
    none(ui.find("epic-children-progress"));
    assert!(!says(&mut ui, "0 of 0"));
    none(ui.message());
    ui.press("escape");

    let second = create(&mut ui);
    ui.focus_node("message-open");
    ui.advance(Duration::from_millis(3900));
    some(ui.find("message-open"));
    ui.advance(Duration::from_millis(100));
    none(ui.find("message-open"));

    let third = create(&mut ui);
    let fourth = create(&mut ui);
    assert_ne!(second, third);
    assert_eq!(ui.message().unwrap(), format!("Created {fourth}."));
}

#[gpui::test]
fn a_field_refusal_stays_with_the_dialog_and_focuses_the_field(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    let rows = ui.epic_rows();
    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary(SUMMARY);
    let input = field_input(&mut ui, "Due date");
    ui.type_into(&input, "2026-12-01");
    fake.fail_next(
        Call::CreateIssue,
        status_400(&["Check the dates"], &[("duedate", "That day has passed")]),
    );

    ui.click("create-submit");

    assert_refused(&mut ui, "Jira answered 400. Check the dates");
    let due = field_id(&mut ui, "Due date");
    let mark = ui.label(&format!("create-field-{due}-mark"));
    assert!(mark.contains("That day has passed"), "{mark}");
    let input = format!("create-field-{due}-input");
    focus_is(&mut ui, &input);
    assert_eq!(ui.field_text(&input), "2026-12-01");
    assert_eq!(ui.epic_rows(), rows);
}

#[gpui::test]
fn a_refusal_for_a_field_not_shown_goes_to_the_error_line(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let records = scenarios::epic_create_records(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    go_epics(&mut ui, "EPN");
    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary(SUMMARY);
    for field in [records.epic_name_field.as_str(), "customfield_99999"] {
        fake.fail_next(Call::CreateIssue, status_400(&[], &[(field, "Not that")]));

        ui.click("create-submit");

        assert_refused(&mut ui, &format!("{field}: Not that"));
    }
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[("summary", "Too vague")]),
    );
    ui.click("create-submit");
    let mark = ui.label("create-mark");
    assert!(mark.contains("Too vague"), "{mark}");
    assert_eq!(ui.label("create-outcome"), copy::NOTHING_CREATED);
    ui.press("escape");

    go_epics(&mut ui, "EPD");
    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary(SUMMARY);
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[("description", "Not here")]),
    );
    ui.click("create-submit");
    assert_refused(&mut ui, "description: Not here");
}

#[gpui::test]
fn a_status_answer_names_the_status_and_nothing_was_created(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    let rows = ui.epic_rows();
    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary(SUMMARY);
    let answers = [
        (
            JiraError::status(500, vec!["The index is offline".to_owned()]),
            "Jira answered 500. The index is offline",
        ),
        (JiraError::status(429, Vec::new()), "Jira answered 429."),
    ];

    for (at, (answer, line)) in answers.into_iter().enumerate() {
        fake.fail_next(Call::CreateIssue, answer);

        ui.click("create-submit");

        assert_refused(&mut ui, line);
        assert_no_token(&mut ui);
        assert_eq!(creates(&ui), at + 1);
        assert_eq!(ui.epic_rows(), rows);
    }
}

#[gpui::test]
fn every_failure_line_is_shown_above_the_footer_without_scrolling(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);

    for (width, height) in [(1280., 800.), (860., 700.)] {
        ui.resize(width, height);
        fake.refuse_next(Call::CreateFields, 500);
        ui.click(NEW_EPIC);
        ui.await_has("create-load-error");
        ui.assert_shown_in_dialog("create-load-error");
        ui.assert_shown_in_dialog("create-retry");
        ui.click("create-retry");
        ui.await_has("create-fields");

        ui.click("create-submit");
        ui.assert_shown_in_dialog("create-error");

        ui.type_summary(SUMMARY);
        for answer in [
            status_400(&["Check the dates"], &[("duedate", "That day has passed")]),
            JiraError::status(500, vec!["The index is offline".to_owned()]),
            JiraError::Unreachable,
        ] {
            fake.fail_next(Call::CreateIssue, answer);

            ui.click("create-submit");

            ui.assert_shown_in_dialog("create-error");
            ui.assert_shown_in_dialog("create-outcome");
        }

        let long = (0..40).map(|at| format!("Rule {at} refused it")).collect();
        fake.fail_next(Call::CreateIssue, JiraError::status(500, long));
        ui.click("create-submit");
        ui.assert_shown_in_dialog("create-outcome");
        let card = ui.bounds("create-dialog");
        assert!(ui.bounds("create-submit").bottom() <= card.bottom());
        assert!(ui.bounds("create-summary").top() < ui.bounds("create-outcome").top());

        ui.press("escape");
    }
}

#[gpui::test]
fn the_browser_failure_line_is_shown_above_the_footer(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::epic_create_records(&fake);
    let mut ui = Ui::signed_in_with(cx, &fake);
    go_epics(&mut ui, "OPS");
    open_dialog(&mut ui, NEW_EPIC);
    ui.rig.opener.refuse(true);

    ui.click("create-submit");
    ui.settle();

    ui.assert_shown_in_dialog("create-error");
}

#[gpui::test]
fn the_window_takes_input_while_the_dialog_waits(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    let screen = fake.hold(Call::CreateFields);
    ui.click(NEW_EPIC);
    ui.type_summary(SUMMARY);
    ui.redraw();
    assert_eq!(ui.create_summary_value(), SUMMARY);
    some(ui.find("create-loading"));
    screen.release();
    ui.settle();
    let create = fake.hold(Call::CreateIssue);

    ui.click("create-submit");
    ui.redraw();

    assert_eq!(ui.label("create-submit"), strings::CREATING);
    ui.press("tab");
    some(ui.focused_id());
    create.release();
    ui.settle();
    none(ui.find("create-dialog"));
}

#[gpui::test]
fn each_new_control_is_named_once_and_the_dialog_keeps_focus(cx: &mut TestAppContext) {
    let fake = empty_world();
    let mut ui = epics_of(cx, &fake);
    ui.assert_unique_ids();
    for id in [NEW_EPIC, EMPTY_NEW_EPIC] {
        let node = ui.node(id);
        assert_eq!(node.role, Role::Button, "{id}");
        assert_eq!(node.label, copy::NEW_EPIC, "{id}");
    }

    fake.refuse_next(Call::CreateFields, 500);
    ui.click(NEW_EPIC);
    assert_eq!(ui.node("create-retry").role, Role::Button);
    assert_eq!(ui.label("create-retry"), strings::TRY_AGAIN);
    ui.click("create-retry");

    ui.assert_unique_ids();
    let named: Vec<_> = ui
        .nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("create-"))
        .collect();
    some(named.iter());
    for node in named {
        assert!(!node.label.is_empty(), "{}", node.id);
    }
    let stops = ui.tab_stops(30);
    for stop in &stops {
        let stop = stop.as_deref().unwrap();
        assert!(stop.starts_with("create-"), "{stops:?}");
    }
    ui.type_summary(SUMMARY);
    ui.click("create-submit");
    ui.assert_unique_ids();
    ui.tab_to("message-open");
}

#[gpui::test]
fn the_issues_dialog_is_unchanged(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.press("c");
    ui.await_has("create-fields");

    let types: Vec<String> = ui
        .nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("create-type-") && node.role == Role::RadioButton)
        .map(|node| node.label)
        .collect();
    some(types.iter());
    for absent in ["Epic", "Sub-task"] {
        none(types.iter().filter(|name| *name == absent));
    }
    for expected in ["Bug", "Story", "Task"] {
        some(types.iter().filter(|name| *name == expected));
    }
    assert!(ui.label("create-title").ends_with("New issue"));
    some(ui.find("create-landing"));
    assert_eq!(ui.label("create-submit"), strings::CREATE);
    ui.type_summary(SUMMARY);
    fake.refuse_next(Call::CreateIssue, 500);
    ui.click("create-submit");
    ui.assert_shown_in_dialog("create-error");
    none(ui.find("create-outcome"));
}
