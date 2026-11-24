#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::{Call, FakeJira};
use jira_api::{FieldError, JiraError};
use support::{
    THEMES, Ui, assert_no_token, choose, click_option, created_key, creates, field_id, open_as,
    open_list, theme,
};

mod support;

const SEVERITY_LINE: &str = "CASE requires Severity on a Bug";

fn mark_id(field: &str) -> String {
    format!("create-field-{field}-mark")
}

fn status_400(messages: &[&str], fields: &[(&str, &str)]) -> JiraError {
    JiraError::Status {
        code: 400,
        messages: messages.iter().map(|text| (*text).to_owned()).collect(),
        fields: fields
            .iter()
            .map(|(id, text)| FieldError {
                id: (*id).to_owned(),
                text: (*text).to_owned(),
            })
            .collect(),
    }
}

fn bug_with_summary(ui: &mut Ui<'_>) {
    open_as(ui, "Bug");
    ui.type_text("Login fails on Safari");
}

fn choose_severity(ui: &mut Ui<'_>) {
    open_list(ui, "Severity");
    click_option(ui, "S2 Major");
}

fn browser_dialog(ui: &mut Ui<'_>) {
    open_as(ui, "Bug");
    ui.type_text("Backups stop at night");
}

fn open_ops(ui: &mut Ui<'_>) {
    ui.click("project-OPS");
    ui.settle();
}

#[gpui::test]
fn create_with_severity_empty_sends_nothing_names_it_and_focuses_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    bug_with_summary(&mut ui);
    let severity = field_id(&mut ui, "Severity");

    ui.click("create-submit");

    assert_eq!(creates(&ui), 0);
    let mark = ui.node(&mark_id(&severity));
    assert_eq!(mark.role, Role::Alert);
    assert_eq!(mark.label, SEVERITY_LINE);
    assert_eq!(ui.node("create-error").label, SEVERITY_LINE);
    assert_eq!(
        ui.focused_id(),
        Some(format!("create-field-{severity}-picker"))
    );
}

#[gpui::test]
fn ctrl_enter_runs_the_same_check(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    bug_with_summary(&mut ui);

    ui.press("ctrl-enter");

    assert_eq!(creates(&ui), 0);
    assert_eq!(ui.node("create-error").label, SEVERITY_LINE);
}

#[gpui::test]
fn several_empty_fields_are_named_in_screen_order_with_summary_first(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Bug");
    let severity = field_id(&mut ui, "Severity");

    ui.focus_node("create-cancel");
    ui.click("create-submit");

    assert_eq!(creates(&ui), 0);
    assert_eq!(
        ui.node("create-error").label,
        "CASE requires Summary and Severity on a Bug"
    );
    assert_eq!(
        ui.node("create-mark").label,
        "CASE requires Summary on a Bug"
    );
    assert_eq!(ui.node(&mark_id(&severity)).label, SEVERITY_LINE);
    assert_eq!(ui.focused_id().as_deref(), Some("create-summary"));
}

#[gpui::test]
fn filling_clears_the_mark_and_name_at_once_and_one_create_makes_the_bug(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Bug");
    let severity = field_id(&mut ui, "Severity");
    ui.click("create-submit");

    choose_severity(&mut ui);
    assert!(!ui.has(&mark_id(&severity)));
    assert_eq!(
        ui.node("create-error").label,
        "CASE requires Summary on a Bug"
    );
    ui.focus_node("create-summary");
    ui.type_text("Login fails on Safari");
    assert!(!ui.has("create-mark"));
    assert!(!ui.has("create-error"));

    ui.click("create-submit");

    assert_eq!(creates(&ui), 1);
    assert!(!ui.has("create-dialog"));
    let key = created_key(&mut ui);
    assert_eq!(
        ui.rows().iter().filter(|row| row.ends_with(&key)).count(),
        1
    );
}

#[gpui::test]
fn the_bug_journey_completes_from_the_keyboard_alone(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Bug");
    ui.focus_node("create-summary");
    ui.type_text("Login fails on Safari");
    ui.press("ctrl-enter");
    let severity = field_id(&mut ui, "Severity");
    let picker_id = format!("create-field-{severity}-picker");
    assert_eq!(ui.focused_id().as_deref(), Some(picker_id.as_str()));
    assert_eq!(ui.node("create-error").label, SEVERITY_LINE);

    ui.press("down");
    ui.press("enter");
    ui.press("ctrl-enter");

    assert_eq!(creates(&ui), 1);
    assert!(created_key(&mut ui).starts_with("CASE-"));
}

#[gpui::test]
fn whitespace_in_summary_is_empty(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Task");
    ui.type_text("   ");

    ui.focus_node("create-cancel");
    ui.click("create-submit");

    assert_eq!(creates(&ui), 0);
    assert_eq!(
        ui.node("create-mark").label,
        "CASE requires Summary on a Task"
    );
    assert_eq!(
        ui.node("create-error").label,
        "CASE requires Summary on a Task"
    );
    assert_eq!(ui.focused_id().as_deref(), Some("create-summary"));
    ui.type_text("a");
    assert!(!ui.has("create-mark"));
    assert!(!ui.has("create-error"));
}

#[gpui::test]
fn a_required_mark_and_a_number_mark_come_from_one_press(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    let points = field_id(&mut ui, "Story Points");
    let input = format!("create-field-{points}-input");
    ui.focus_node(&input);
    ui.type_text("1e5");

    ui.focus_node("create-cancel");
    ui.click("create-submit");

    assert_eq!(creates(&ui), 0);
    assert_eq!(
        ui.node("create-mark").label,
        "CASE requires Summary on a Story"
    );
    assert_eq!(
        ui.node(&mark_id(&points)).label,
        copy::must_be_number("Story Points")
    );
    assert_eq!(
        ui.node("create-error").label,
        "CASE requires Summary on a Story"
    );
    assert_eq!(ui.focused_id().as_deref(), Some("create-summary"));
}

#[gpui::test]
fn the_ops_bug_offers_create_in_the_browser_and_hands_over_one_address_per_press(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_ops(&mut ui);
    browser_dialog(&mut ui);
    let service = field_id(&mut ui, "Affected service");

    let submit = ui.node("create-submit");
    assert_eq!(submit.label, strings::CREATE_IN_BROWSER);
    assert_eq!(submit.shortcut, None);
    assert!(!submit.disabled);
    assert_eq!(
        ui.node(&format!("create-field-{service}-stop")).label,
        "Affected service is required on a Bug in OPS, and this app cannot fill it"
    );
    assert!(ui.has(&format!("create-field-{service}-lock")));

    ui.click("create-submit");
    ui.press("ctrl-enter");

    assert_eq!(creates(&ui), 0);
    let urls = ui.opened_urls();
    assert_eq!(urls.len(), 2);
    let (pid, kind) = fake.with_world(|world| {
        let pid = world.project("OPS").unwrap().id();
        let body = world.creatable_types("OPS", None, None).unwrap().body;
        let kind = body["issueTypes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|kind| kind["name"] == "Bug")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        (pid, kind)
    });
    let address = format!("/secure/CreateIssueDetails!init.jspa?pid={pid}&issuetype={kind}");
    for url in &urls {
        assert!(url.ends_with(&address), "{url}");
    }
    assert!(ui.has("create-dialog"));
    assert_eq!(ui.create_summary_value(), "Backups stop at night");
    assert!(!ui.has("create-error"));
}

#[gpui::test]
fn create_in_the_browser_ignores_an_empty_summary_and_marks_nothing(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_ops(&mut ui);
    open_as(&mut ui, "Bug");

    ui.press("ctrl-enter");

    assert_eq!(ui.opened_urls().len(), 1);
    assert_eq!(creates(&ui), 0);
    assert!(!ui.has("create-mark"));
    assert!(!ui.has("create-error"));
}

#[gpui::test]
fn a_failed_open_keeps_the_dialog_and_the_line_leaves_with_the_next_attempt_and_the_switch(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_ops(&mut ui);
    browser_dialog(&mut ui);
    ui.rig.opener.refuse(true);

    ui.click("create-submit");
    ui.settle();

    let error = ui.node("create-error");
    assert_eq!(error.label, copy::BROWSER_NOT_OPENED);
    assert_eq!(error.role, Role::Alert);
    assert_eq!(ui.opened_urls().len(), 0);
    assert_eq!(ui.rig.opener.attempts().len(), 1);
    assert_eq!(ui.create_summary_value(), "Backups stop at night");
    assert!(!ui.node("create-submit").disabled);
    assert!(!ui.message().unwrap_or_default().contains("No browser"));

    ui.rig.opener.refuse(false);
    ui.press("ctrl-enter");
    assert!(!ui.has("create-error"));
    assert_eq!(ui.opened_urls().len(), 1);

    ui.rig.opener.refuse(true);
    ui.click("create-submit");
    ui.settle();
    assert!(ui.has("create-error"));
    choose(&mut ui, "Task");
    ui.settle();
    assert!(!ui.has("create-error"));
    let submit = ui.node("create-submit");
    assert_eq!(submit.label, strings::CREATE);
    assert_eq!(submit.shortcut.as_deref(), Some(strings::CTRL_ENTER));

    choose(&mut ui, "Bug");
    ui.settle();
    ui.click("create-submit");
    ui.settle();
    assert!(ui.has("create-error"));
    ui.press("escape");
    ui.press("c");
    ui.await_has("create-submit");
    assert!(!ui.has("create-error"));
}

#[gpui::test]
fn the_task_turns_the_action_back_into_create_and_the_bug_restores_the_browser(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_ops(&mut ui);
    open_as(&mut ui, "Bug");
    let service = field_id(&mut ui, "Affected service");
    let stop = format!("create-field-{service}-stop");
    assert!(ui.has(&stop));

    choose(&mut ui, "Task");
    ui.settle();
    assert!(!ui.has(&stop));
    let submit = ui.node("create-submit");
    assert_eq!(submit.label, strings::CREATE);
    assert_eq!(submit.shortcut.as_deref(), Some(strings::CTRL_ENTER));
    ui.type_text("Rotate the backup keys");
    ui.press("ctrl-enter");
    assert_eq!(creates(&ui), 1);
    assert_eq!(ui.opened_urls().len(), 0);

    ui.press("c");
    ui.await_has("create-submit");
    choose(&mut ui, "Bug");
    ui.settle();
    assert_eq!(ui.node("create-submit").label, strings::CREATE_IN_BROWSER);
    assert!(ui.has(&stop));
}

#[gpui::test]
fn every_case_type_keeps_create_with_its_hint_and_an_optional_lock_changes_nothing(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.press("c");
    ui.await_has("create-submit");
    for name in ["Bug", "Story", "Task"] {
        choose(&mut ui, name);
        ui.await_has("create-fields");
        ui.settle();
        let submit = ui.node("create-submit");
        assert_eq!(submit.label, strings::CREATE, "{name}");
        assert_eq!(
            submit.shortcut.as_deref(),
            Some(strings::CTRL_ENTER),
            "{name}"
        );
        assert!(
            !ui.nodes().iter().any(|node| node.id.ends_with("-stop")),
            "{name}"
        );
    }
    choose(&mut ui, "Bug");
    ui.settle();
    let root = field_id(&mut ui, "Root cause");
    assert!(ui.has(&format!("create-field-{root}-lock")));
}

#[gpui::test]
fn a_held_screen_leaves_create_unavailable_and_hands_nothing_over(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_ops(&mut ui);
    open_as(&mut ui, "Task");
    let held = ui.rig.hold(Call::CreateFields);
    choose(&mut ui, "Bug");
    ui.settle();

    let submit = ui.node("create-submit");
    assert_eq!(submit.label, strings::CREATE);
    assert!(submit.disabled);
    ui.press("ctrl-enter");
    assert_eq!(ui.opened_urls().len(), 0);
    assert_eq!(creates(&ui), 0);
    assert!(!ui.nodes().iter().any(|node| node.id.ends_with("-stop")));

    held.release();
    ui.settle();
    assert_eq!(ui.node("create-submit").label, strings::CREATE_IN_BROWSER);
}

#[gpui::test]
fn a_failed_screen_read_leaves_create_unavailable(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_ops(&mut ui);
    open_as(&mut ui, "Task");
    fake.fail_next(Call::CreateFields, JiraError::Unreachable);
    choose(&mut ui, "Bug");
    ui.settle();

    let submit = ui.node("create-submit");
    assert_eq!(submit.label, strings::CREATE);
    assert!(submit.disabled);
    ui.press("ctrl-enter");
    assert_eq!(ui.opened_urls().len(), 0);
}

#[gpui::test]
fn a_400_keyed_to_a_row_marks_it_with_jiras_text_keeps_values_and_focuses_it(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    bug_with_summary(&mut ui);
    choose_severity(&mut ui);
    let severity = field_id(&mut ui, "Severity");
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[(&severity, "Option id '10' is not valid.")]),
    );

    ui.focus_node("create-cancel");
    ui.click("create-submit");

    assert_eq!(creates(&ui), 1);
    assert!(ui.has("create-dialog"));
    assert_eq!(
        ui.node(&mark_id(&severity)).label,
        "Option id '10' is not valid."
    );
    assert_eq!(ui.node("create-error").label, "Jira answered 400.");
    assert_eq!(ui.create_summary_value(), "Login fails on Safari");
    assert!(!ui.node("create-submit").pending);
    assert_eq!(
        ui.focused_id(),
        Some(format!("create-field-{severity}-picker"))
    );

    choose_severity(&mut ui);
    assert!(!ui.has(&mark_id(&severity)));
    assert_eq!(ui.node("create-error").label, "Jira answered 400.");

    ui.click("create-submit");
    assert_eq!(creates(&ui), 2);
    assert!(!ui.has("create-dialog"));
    assert!(!ui.has("create-error"));
}

fn input_node(field: &str) -> String {
    format!("create-field-{field}-input")
}

fn option_nodes_of(ui: &mut Ui<'_>, field: &str) -> Vec<String> {
    let prefix = format!("create-field-{field}-option-");
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with(&prefix))
        .map(|node| node.id)
        .collect()
}

fn refuse_and_press(ui: &mut Ui<'_>, fake: &FakeJira, field: &str) {
    ui.focus_node("create-cancel");
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[(field, "Jira refused this value.")]),
    );
    ui.click("create-submit");
    assert_eq!(ui.node(&mark_id(field)).label, "Jira refused this value.");
}

#[gpui::test]
fn a_refusal_on_each_control_kind_marks_its_node_and_focuses_the_control(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Story");
    ui.type_text("Plan the audit");

    let points = field_id(&mut ui, "Story Points");
    refuse_and_press(&mut ui, &fake, &points);
    assert!(ui.node(&input_node(&points)).invalid);
    assert_eq!(ui.focused_id(), Some(input_node(&points)));

    let criteria = field_id(&mut ui, "Acceptance criteria");
    refuse_and_press(&mut ui, &fake, &criteria);
    assert!(ui.node(&input_node(&criteria)).invalid);
    assert_eq!(ui.focused_id(), Some(input_node(&criteria)));

    ui.focus_node("create-cancel");
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[("description", "Jira refused this value.")]),
    );
    ui.click("create-submit");
    assert!(ui.node("create-description").invalid);
    assert_eq!(ui.focused_id().as_deref(), Some("create-description"));

    let priority = field_id(&mut ui, "Priority");
    refuse_and_press(&mut ui, &fake, &priority);
    let picker_node = format!("create-field-{priority}-picker");
    assert!(ui.node(&picker_node).invalid);
    assert_eq!(ui.focused_id(), Some(picker_node));

    ui.press("escape");

    ui.click("project-OPS");
    open_as(&mut ui, "Story");
    ui.type_text("Plan the audit");
    let escalation = field_id(&mut ui, "Escalation");
    refuse_and_press(&mut ui, &fake, &escalation);
    let radios = option_nodes_of(&mut ui, &escalation);
    assert!(radios.len() > 1);
    for id in &radios {
        assert!(ui.node(id).invalid, "{id}");
    }
    assert_eq!(ui.focused_id(), Some(radios[0].clone()));
    ui.press("escape");

    ui.click("project-CASE1");
    open_as(&mut ui, "Bug");
    ui.type_text("Login fails on Safari");
    let browsers = field_id(&mut ui, "Browsers");
    refuse_and_press(&mut ui, &fake, &browsers);
    let boxes = option_nodes_of(&mut ui, &browsers);
    assert!(boxes.len() > 1);
    for id in &boxes {
        assert!(ui.node(id).invalid, "{id}");
    }
    assert_eq!(ui.focused_id(), Some(boxes[0].clone()));
}

#[gpui::test]
fn the_fakes_summary_limit_lands_under_summary_with_the_typed_text_kept(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Task");
    ui.type_text(&"s".repeat(300));

    ui.focus_node("create-cancel");
    ui.click("create-submit");

    assert_eq!(creates(&ui), 1);
    assert_eq!(
        ui.node("create-mark").label,
        "Summary must be less than 255 characters."
    );
    assert_eq!(ui.node("create-error").label, "Jira answered 400.");
    assert_eq!(ui.create_summary_value().len(), 300);
    assert_eq!(ui.focused_id().as_deref(), Some("create-summary"));
}

#[gpui::test]
fn a_description_refusal_lands_under_description(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Task");
    ui.type_text("Announce");
    ui.focus_create_description();
    ui.type_text("Steps");
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[("description", "Description is not valid.")]),
    );

    ui.focus_node("create-cancel");
    ui.click("create-submit");

    assert_eq!(
        ui.node("create-description-mark").label,
        "Description is not valid."
    );
    assert_eq!(ui.create_description_value(), "Steps");
    assert_eq!(ui.focused_id().as_deref(), Some("create-description"));
    assert!(ui.node("create-description").invalid);
}

#[gpui::test]
fn a_refusal_that_marks_nothing_keeps_its_lines_and_returns_focus_to_the_action(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Task");
    ui.type_text("Announce");
    let text = "Field 'xyz' cannot be set. It is not on the appropriate screen, or unknown.";
    fake.fail_next(
        Call::CreateIssue,
        status_400(&["Issue creation is not permitted."], &[("xyz", text)]),
    );

    ui.focus_node("create-cancel");
    ui.click("create-submit");

    let error = ui.node("create-error");
    assert_eq!(error.role, Role::Alert);
    assert_eq!(
        error.label,
        format!("Jira answered 400. Issue creation is not permitted. xyz: {text}")
    );
    assert!(!ui.has("create-mark"));
    assert_eq!(ui.focused_id().as_deref(), Some("create-submit"));
}

#[gpui::test]
fn a_429_a_500_and_no_answer_mark_nothing_keep_values_and_are_never_retried(
    cx: &mut TestAppContext,
) {
    for error in [
        JiraError::RateLimited { retry_after: None },
        JiraError::status(500, Vec::new()),
        JiraError::Unreachable,
    ] {
        let fake = FakeJira::mockup_world();
        let mut ui = Ui::signed_in_with(cx, &fake);
        open_as(&mut ui, "Task");
        ui.type_text("Announce");
        fake.fail_next(Call::CreateIssue, error.clone());

        ui.click("create-submit");

        assert_eq!(ui.node("create-error").label, copy::answer_text(&error));
        assert!(!ui.has("create-mark"));
        assert_eq!(ui.create_summary_value(), "Announce");
        assert_eq!(creates(&ui), 1);
        assert_no_token(&mut ui);
        ui.settle();
        assert_eq!(creates(&ui), 1);
    }
}

#[gpui::test]
fn a_switch_after_a_mark_or_a_refusal_clears_everything_and_a_reopen_starts_clean(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Bug");
    ui.click("create-submit");
    assert!(ui.has("create-error"));
    choose(&mut ui, "Task");
    ui.settle();
    assert!(!ui.has("create-error"));
    assert!(!ui.has("create-mark"));

    choose(&mut ui, "Bug");
    ui.settle();
    ui.focus_node("create-summary");
    ui.type_text("Login fails");
    choose_severity(&mut ui);
    fake.fail_next(Call::CreateIssue, JiraError::Unreachable);
    ui.click("create-submit");
    assert!(ui.has("create-error"));
    choose(&mut ui, "Task");
    ui.settle();
    assert!(!ui.has("create-error"));

    ui.click("create-submit");
    ui.press("escape");
    ui.press("c");
    ui.await_has("create-submit");
    assert!(!ui.has("create-error"));
    assert!(!ui.has("create-mark"));
}

#[gpui::test]
fn a_task_with_only_a_summary_creates_with_no_mark_and_no_line(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Task");
    ui.type_text("Write the rollout checklist");

    ui.press("ctrl-enter");

    assert_eq!(creates(&ui), 1);
    assert!(!ui.has("create-dialog"));
    assert!(!ui.has("create-error"));
    assert!(created_key(&mut ui).starts_with("CASE-"));
}

#[gpui::test]
fn marks_and_the_browser_action_are_accessible_in_both_themes(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    for mode in THEMES {
        theme(&mut ui, mode);
        open_as(&mut ui, "Bug");
        let severity = field_id(&mut ui, "Severity");
        ui.click("create-submit");
        let mark = ui.node(&mark_id(&severity));
        assert_eq!(mark.role, Role::Alert);
        assert_eq!(mark.label, SEVERITY_LINE);
        assert!(mark.scope.contains(&format!("create-field-{severity}")));
        let summary = ui.node("create-mark");
        assert_eq!(summary.role, Role::Alert);
        assert!(summary.scope.contains(&"create-summary-field".to_owned()));
        assert!(ui.node("create-summary").invalid);
        assert!(ui.node(&format!("create-field-{severity}-picker")).invalid);
        assert_eq!(ui.node("create-error").role, Role::Alert);
        ui.assert_unique_ids();

        ui.focus_node("create-summary");
        ui.type_text("Login fails on Safari");
        choose_severity(&mut ui);
        fake.fail_next(
            Call::CreateIssue,
            status_400(
                &[],
                &[
                    (&severity, "Option id '10' is not valid."),
                    ("description", "Description is not valid."),
                ],
            ),
        );
        ui.click("create-submit");
        let refused = ui.node(&mark_id(&severity));
        assert_eq!(refused.role, Role::Alert);
        assert_eq!(refused.label, "Option id '10' is not valid.");
        assert!(refused.scope.contains(&format!("create-field-{severity}")));
        assert!(ui.node(&format!("create-field-{severity}-picker")).invalid);
        let description = ui.node("create-description-mark");
        assert_eq!(description.role, Role::Alert);
        assert_eq!(description.label, "Description is not valid.");
        assert!(
            description
                .scope
                .contains(&"create-description-field".to_owned())
        );
        assert!(ui.node("create-description").invalid);
        ui.assert_unique_ids();
        ui.press("escape");
    }
    open_ops(&mut ui);
    for mode in THEMES {
        theme(&mut ui, mode);
        open_as(&mut ui, "Bug");
        let service = field_id(&mut ui, "Affected service");
        let submit = ui.node("create-submit");
        assert_eq!(submit.role, Role::Button);
        assert_eq!(submit.label, strings::CREATE_IN_BROWSER);
        let stop = ui.node(&format!("create-field-{service}-stop"));
        assert_eq!(stop.role, Role::Status);
        assert_eq!(
            stop.label,
            "Affected service is required on a Bug in OPS, and this app cannot fill it"
        );
        assert!(stop.scope.contains(&format!("create-field-{service}")));

        ui.type_text("Backups stop at night");
        ui.rig.opener.refuse(true);
        ui.click("create-submit");
        ui.settle();
        let error = ui.node("create-error");
        assert_eq!(error.role, Role::Alert);
        assert_eq!(error.label, copy::BROWSER_NOT_OPENED);
        ui.rig.opener.refuse(false);
        ui.assert_unique_ids();
        ui.press("escape");
    }
}

#[gpui::test]
fn a_refusal_is_recovered_from_the_keyboard_alone(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Bug");
    let severity = field_id(&mut ui, "Severity");
    let picker_id = format!("create-field-{severity}-picker");
    ui.focus_node("create-summary");
    ui.type_text("Login fails on Safari");
    ui.press("ctrl-enter");
    assert_eq!(ui.focused_id().as_deref(), Some(picker_id.as_str()));
    ui.press("down");
    ui.press("enter");
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[(&severity, "Option id '10' is not valid.")]),
    );

    ui.press("ctrl-enter");

    assert_eq!(creates(&ui), 1);
    assert_eq!(
        ui.node(&mark_id(&severity)).label,
        "Option id '10' is not valid."
    );
    assert!(ui.node(&picker_id).invalid);
    assert_eq!(ui.focused_id().as_deref(), Some(picker_id.as_str()));

    ui.press("ctrl-enter");

    assert_eq!(creates(&ui), 2);
    assert!(!ui.has("create-dialog"));
    assert!(created_key(&mut ui).starts_with("CASE-"));
}

#[gpui::test]
fn the_token_is_in_no_label_after_a_refusal_or_a_required_mark(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    open_as(&mut ui, "Bug");
    ui.click("create-submit");
    assert_no_token(&mut ui);
    ui.type_text("Login fails");
    choose_severity(&mut ui);
    let severity = field_id(&mut ui, "Severity");
    fake.fail_next(
        Call::CreateIssue,
        status_400(&["Nope."], &[(&severity, "Bad.")]),
    );
    ui.click("create-submit");
    assert_no_token(&mut ui);
}
