#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use j4m_core::test_support::labelled_world;
use jira_api::JiraError;
use jira_api::fake::scenarios::with_epic;
use jira_api::fake::{Call, FakeJira, status_400};
use serde_json::{Value, json};
use support::screen_fields::{ScreenChanges, signed_in_with_screen};
use support::{
    LIST_SEARCH, TOKEN, Ui, edit_stored, list_labels, none, open_property, pick_row, retype_line,
    screen_field, stored_field, ticked_labels, value_button,
};

mod support;

const KEY: &str = "CASE-2";
const OTHER: &str = "CASE-4";

fn requiring<'a>(
    cx: &'a mut TestAppContext,
    fake: &FakeJira,
    required: Vec<(String, bool)>,
) -> Ui<'a> {
    let changes = ScreenChanges {
        required,
        ..ScreenChanges::default()
    };
    signed_in_with_screen(cx, fake, changes)
}

fn world() -> FakeJira {
    labelled_world((KEY, "triaged"), (OTHER, "bug"))
}

fn opened<'a>(cx: &'a mut TestAppContext, fake: &FakeJira, key: &str) -> Ui<'a> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.advance(Duration::from_secs(4));
    ui.open_issue(key);
    ui
}

fn shown(ui: &mut Ui<'_>, field: &str) -> String {
    ui.label(&value_button(field))
}

fn names(ui: &mut Ui<'_>) -> Vec<String> {
    list_labels(ui)
        .into_iter()
        .map(|label| label.split(", ").next().unwrap().to_owned())
        .collect()
}

fn nothing(ui: &mut Ui<'_>) -> Option<String> {
    ui.find("prop-list-nothing").map(|node| node.label)
}

fn reads(ui: &Ui<'_>, call: Call) -> Vec<(String, String)> {
    ui.rig
        .requests_of(call)
        .into_iter()
        .map(|request| (request.target, request.detail))
        .collect()
}

fn details(ui: &Ui<'_>, call: Call) -> Vec<String> {
    reads(ui, call)
        .into_iter()
        .map(|(_, detail)| detail)
        .collect()
}

fn assert_list_closed(ui: &mut Ui<'_>) {
    assert!(!ui.has(LIST_SEARCH));
    none(list_labels(ui));
}

fn click_row(ui: &mut Ui<'_>, label: &str) {
    let id = support::list_rows(ui)
        .into_iter()
        .find(|row| row.label == label)
        .unwrap_or_else(|| panic!("no row {label}"))
        .id;
    ui.pointer_click_id(&id);
}

#[gpui::test]
fn a_one_choice_pick_closes_the_list_and_sends_one_edit_even_for_the_held_value(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = opened(cx, &fake, OTHER);
    assert_eq!(shown(&mut ui, "priority"), "Priority: Low");

    for sent in 1..=2 {
        open_property(&mut ui, "priority");
        click_row(&mut ui, "High");

        assert_list_closed(&mut ui);
        assert_eq!(shown(&mut ui, "priority"), "Priority: High");
        assert_eq!(
            ui.edit_bodies(),
            vec![json!({"fields": {"priority": {"id": "2"}}}); sent]
        );
    }
    assert_eq!(stored_field(&fake, OTHER, "priority")["name"], "High");
}

#[gpui::test]
fn a_several_choice_list_stays_open_sends_the_new_set_and_ignores_a_tick_during_a_save(
    cx: &mut TestAppContext,
) {
    let fake = world();
    edit_stored(
        &fake,
        KEY,
        &json!({"fields": {"components": [{"name": "Intake"}]}}),
    );
    let mut ui = opened(cx, &fake, KEY);
    let held = fake.hold_on(Call::EditIssue, KEY);
    open_property(&mut ui, "components");
    assert_eq!(ticked_labels(&mut ui), ["Intake"]);

    click_row(&mut ui, "Audit");
    assert!(ui.has(LIST_SEARCH));
    assert_eq!(ticked_labels(&mut ui), ["Audit", "Intake"]);
    click_row(&mut ui, "Review queue");
    click_row(&mut ui, "Intake");
    assert_eq!(ticked_labels(&mut ui), ["Audit", "Intake"]);
    held.release();
    ui.settle();
    assert_eq!(ui.edit_bodies().len(), 1);
    assert_eq!(ticked_labels(&mut ui), ["Audit", "Intake"]);

    click_row(&mut ui, "Intake");

    assert!(ui.has(LIST_SEARCH));
    assert_eq!(ticked_labels(&mut ui), ["Audit"]);
    assert_eq!(ui.edit_bodies().len(), 2);
    assert_eq!(
        ui.edit_bodies()[1],
        json!({"fields": {"components": [{"id": "10302"}]}})
    );
}

#[gpui::test]
fn a_label_tick_sends_one_add_and_an_untick_one_remove(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    open_property(&mut ui, "labels");
    assert_eq!(ticked_labels(&mut ui), ["triaged"]);

    click_row(&mut ui, "bug");
    assert_eq!(ticked_labels(&mut ui), ["bug", "triaged"]);
    click_row(&mut ui, "triaged");

    assert!(ui.has(LIST_SEARCH));
    assert_eq!(ticked_labels(&mut ui), ["bug"]);
    assert_eq!(shown(&mut ui, "labels"), "Labels: bug");
    assert_eq!(
        ui.edit_bodies(),
        [
            json!({"update": {"labels": [{"add": "bug"}]}}),
            json!({"update": {"labels": [{"remove": "triaged"}]}}),
        ]
    );
    assert_eq!(stored_field(&fake, KEY, "labels"), json!(["bug"]));
}

struct ListCase {
    key: &'static str,
    field: &'static str,
    rows: &'static [&'static str],
    nothing: Option<&'static str>,
}

const fn listing(
    key: &'static str,
    field: &'static str,
    rows: &'static [&'static str],
) -> ListCase {
    ListCase {
        key,
        field,
        rows,
        nothing: None,
    }
}

const fn hinted(key: &'static str, field: &'static str, rows: &'static [&'static str]) -> ListCase {
    ListCase {
        key,
        field,
        rows,
        nothing: Some(copy::TYPE_TO_SEARCH_PEOPLE),
    }
}

const CASE_BUG: &str = "CASE-5";

fn clearing_world() -> FakeJira {
    let fake = world();
    with_epic(&fake, "CASE");
    fake
}

fn field_of(fake: &FakeJira, key: &str, field: &str) -> String {
    match field {
        "Assignee" => "assignee".to_owned(),
        "Priority" => "priority".to_owned(),
        "Epic" => "parent".to_owned(),
        "Labels" => "labels".to_owned(),
        "Components" => "components".to_owned(),
        "Fix versions" => "fixVersions".to_owned(),
        name => screen_field(fake, key, name),
    }
}

fn assert_lists(ui: &mut Ui<'_>, fake: &FakeJira, cases: &[ListCase]) {
    for case in cases {
        let id = field_of(fake, case.key, case.field);
        if ui.pane_key().as_deref() != Some(case.key) {
            ui.open_issue(case.key);
        }
        open_property(ui, &id);
        let at = format!("{} on {}", case.field, case.key);
        assert!(ui.has(LIST_SEARCH), "{at}");
        assert!(!ui.has("prop-list-loading"), "{at}");
        assert!(!ui.has("prop-list-error"), "{at}");
        assert_eq!(names(ui), case.rows, "{at}");
        assert_eq!(nothing(ui).as_deref(), case.nothing, "{at}");
        ui.press("escape");
        assert_list_closed(ui);
    }
}

#[gpui::test]
fn an_optional_assignee_user_select_and_epic_lead_with_their_clearing_row(cx: &mut TestAppContext) {
    let fake = clearing_world();
    let severity = screen_field(&fake, CASE_BUG, "Severity");
    let mut ui = requiring(cx, &fake, vec![(severity, false)]);

    assert_lists(
        &mut ui,
        &fake,
        &[
            listing(
                KEY,
                "Assignee",
                &[
                    "Unassigned",
                    "Ana Ruiz",
                    "Dana Lee",
                    "Dana Lee",
                    "Omar Haddad",
                ],
            ),
            hinted(KEY, "Reviewer", &["None"]),
            listing(KEY, "Epic", &["No epic", "CASE-9 Case intake overhaul"]),
            listing(
                CASE_BUG,
                "Severity",
                &["None", "S1 Critical", "S2 Major", "S3 Minor", "S4 Trivial"],
            ),
        ],
    );
}

#[gpui::test]
fn a_required_assignee_user_select_and_epic_offer_no_clearing_row(cx: &mut TestAppContext) {
    let fake = clearing_world();
    let reviewer = screen_field(&fake, KEY, "Reviewer");
    let required = vec![
        ("assignee".to_owned(), true),
        ("parent".to_owned(), true),
        (reviewer, true),
    ];
    let mut ui = requiring(cx, &fake, required);

    assert_lists(
        &mut ui,
        &fake,
        &[
            listing(
                KEY,
                "Assignee",
                &["Ana Ruiz", "Dana Lee", "Dana Lee", "Omar Haddad"],
            ),
            hinted(KEY, "Reviewer", &[]),
            listing(KEY, "Epic", &["CASE-9 Case intake overhaul"]),
            listing(
                CASE_BUG,
                "Severity",
                &["S1 Critical", "S2 Major", "S3 Minor", "S4 Trivial"],
            ),
        ],
    );
}

#[gpui::test]
fn priority_labels_and_the_multi_value_fields_offer_no_clearing_row(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = Ui::signed_in_with(cx, &fake);

    assert_lists(
        &mut ui,
        &fake,
        &[
            listing(
                KEY,
                "Priority",
                &["Highest", "High", "Medium", "Low", "Lowest"],
            ),
            listing(KEY, "Labels", &["bug", "triaged"]),
            listing(
                KEY,
                "Components",
                &["Attachments", "Audit", "Intake", "Review queue"],
            ),
            listing(KEY, "Fix versions", &["2026.12", "2027.01"]),
            hinted(KEY, "Approvers", &[]),
            listing(
                "CASE-1",
                "Regions",
                &["EMEA", "APAC", "Americas", "Nordics"],
            ),
        ],
    );
}

#[gpui::test]
fn a_radio_and_a_checkbox_list_offer_no_clearing_row(cx: &mut TestAppContext) {
    let fake = world();
    let (story, bug) = fake.with_world(|world| {
        (
            world.add_issue("OPS", "Story", "Rotate the keys", "To Do", "Low"),
            world.add_issue("CASE1", "Bug", "The portal fails", "Backlog", "Low"),
        )
    });
    let escalation = screen_field(&fake, &story, "Escalation");
    let browsers = screen_field(&fake, &bug, "Browsers");
    let mut ui = Ui::signed_in_with(cx, &fake);

    for (project, key, field, rows) in [
        (
            "OPS",
            story,
            escalation,
            &["Routine", "Urgent", "Critical"][..],
        ),
        (
            "CASE1",
            bug,
            browsers,
            &["Chrome", "Firefox", "Safari", "Edge"][..],
        ),
    ] {
        ui.click(&format!("project-{project}"));
        ui.open_issue(&key);
        open_property(&mut ui, &field);
        assert_eq!(list_labels(&mut ui), rows, "{project}");
        ui.press("escape");
    }
}

#[gpui::test]
fn a_required_multi_value_field_keeps_its_last_value_ticked_and_sends_nothing(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let regions = screen_field(&fake, "CASE-1", "Regions");
    edit_stored(
        &fake,
        "CASE-1",
        &json!({"fields": {regions.as_str(): [{"value": "EMEA"}]}}),
    );
    let mut ui = requiring(
        cx,
        &fake,
        vec![(regions.clone(), true), ("labels".to_owned(), true)],
    );

    for (key, field, last) in [
        ("CASE-1", regions.as_str(), "EMEA"),
        (KEY, "labels", "triaged"),
    ] {
        ui.open_issue(key);
        open_property(&mut ui, field);

        click_row(&mut ui, last);

        assert!(ui.has(LIST_SEARCH), "{field}");
        assert_eq!(ticked_labels(&mut ui), [last]);
        assert!(!shown(&mut ui, field).ends_with(", saving"));
        assert_eq!(ui.edit_bodies().len(), 0, "{field}");
        ui.press("escape");
    }

    ui.open_issue("CASE-1");
    open_property(&mut ui, &regions);
    click_row(&mut ui, "APAC");
    click_row(&mut ui, "EMEA");
    assert_eq!(ticked_labels(&mut ui), ["APAC"]);
    assert_eq!(
        ui.edit_bodies(),
        [
            json!({"fields": {regions.as_str(): [{"value": "EMEA"}, {"value": "APAC"}]}}),
            json!({"fields": {regions.as_str(): [{"value": "APAC"}]}}),
        ]
    );
}

fn assert_empty_person(ui: &mut Ui<'_>, field: &str, text: &str) {
    let avatar = ui.node(&format!("prop-{field}-avatar"));
    assert_eq!(avatar.label, text, "{field}");
    assert_eq!(avatar.tooltip, None, "{field}");
}

#[gpui::test]
fn a_cleared_value_shows_empty_at_once_is_sent_as_null_and_stays_empty_once_confirmed(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let reviewer = screen_field(&fake, KEY, "Reviewer");
    let points = screen_field(&fake, KEY, "Story Points");
    edit_stored(
        &fake,
        KEY,
        &json!({"fields": {
            "assignee": {"accountId": "acc-omar"},
            reviewer.as_str(): {"accountId": "acc-dana-1"},
            points.as_str(): 5,
        }}),
    );
    let mut ui = opened(cx, &fake, KEY);
    assert_eq!(
        ui.node("prop-assignee-avatar").tooltip.as_deref(),
        Some("Omar Haddad")
    );
    let cases = [
        ("assignee", "Assignee", Some("Unassigned"), "Unassigned"),
        (reviewer.as_str(), "Reviewer", Some("None"), "None"),
        (points.as_str(), "Story Points", None, "None"),
    ];

    for (at, (field, name, row, empty)) in cases.into_iter().enumerate() {
        let held = fake.hold_on(Call::EditIssue, KEY);
        open_property(&mut ui, field);
        if let Some(row) = row {
            pick_row(&mut ui, row);
        } else {
            retype_line(&mut ui, "");
            ui.press("enter");
        }

        let label = format!("{name}: {empty}");
        assert_eq!(shown(&mut ui, field), format!("{label}, saving"));
        if row.is_some() {
            assert_empty_person(&mut ui, field, empty);
        }
        assert_eq!(
            ui.edit_bodies().last(),
            Some(&json!({"fields": {field: null}}))
        );
        assert_eq!(ui.edit_bodies().len(), at + 1);
        held.release();
        ui.settle();

        assert_eq!(shown(&mut ui, field), label);
        if row.is_some() {
            assert_empty_person(&mut ui, field, empty);
        }
        assert_eq!(stored_field(&fake, KEY, field), Value::Null, "{name}");
    }
    assert_eq!(ui.label("issue-CASE-2-assignee"), copy::UNASSIGNED);
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn a_refused_clear_brings_the_person_back_in_the_pane_and_the_row(cx: &mut TestAppContext) {
    let fake = world();
    edit_stored(
        &fake,
        KEY,
        &json!({"fields": {"assignee": {"accountId": "acc-omar"}}}),
    );
    let mut ui = opened(cx, &fake, KEY);
    let held = fake.hold_on(Call::EditIssue, KEY);
    fake.refuse_next_on(Call::EditIssue, KEY, 400);
    open_property(&mut ui, "assignee");

    pick_row(&mut ui, copy::UNASSIGNED);
    assert_eq!(ui.label("issue-CASE-2-assignee"), copy::UNASSIGNED);
    held.release();
    ui.settle();

    assert_eq!(shown(&mut ui, "assignee"), "Assignee: Omar Haddad");
    for avatar in ["prop-assignee-avatar", "issue-CASE-2-assignee"] {
        let node = ui.node(avatar);
        assert_eq!(node.tooltip.as_deref(), Some("Omar Haddad"), "{avatar}");
        assert_eq!(node.label, "O", "{avatar}");
    }
    assert_eq!(ui.edit_bodies(), [json!({"fields": {"assignee": null}})]);
}

fn under_an_epic() -> (FakeJira, String) {
    let fake = world();
    let epic = fake.with_world(|world| {
        let epic = world.add_issue("CASE", "Epic", "Audit trail", "To Do", "Medium");
        world.issue_mut(KEY).unwrap().parent = Some(epic.clone());
        epic
    });
    (fake, epic)
}

fn assert_epic_chips(ui: &mut Ui<'_>, epic: &str) {
    assert_eq!(shown(ui, "parent"), format!("Epic: {epic} Audit trail"));
    assert_eq!(
        ui.label("prop-parent-chip-0"),
        format!("{epic} Audit trail")
    );
    let row = ui.node("issue-CASE-2-epic");
    assert_eq!(row.label, "Audit trail");
    assert_eq!(row.tooltip.as_deref(), Some(epic));
}

fn assert_no_epic_chips(ui: &mut Ui<'_>) {
    assert!(!ui.has("prop-parent-chip-0"));
    assert!(!ui.has("issue-CASE-2-epic"));
}

#[gpui::test]
fn no_epic_removes_the_chip_at_once_and_sends_a_null_parent_field(cx: &mut TestAppContext) {
    let (fake, epic) = under_an_epic();
    let mut ui = opened(cx, &fake, KEY);
    assert_epic_chips(&mut ui, &epic);
    let held = fake.hold_on(Call::EditIssue, KEY);
    open_property(&mut ui, "parent");

    pick_row(&mut ui, copy::NO_EPIC);

    assert_list_closed(&mut ui);
    assert_no_epic_chips(&mut ui);
    assert_eq!(shown(&mut ui, "parent"), "Epic: None, saving");
    assert_eq!(ui.edit_bodies(), [json!({"fields": {"parent": null}})]);
    held.release();
    ui.settle();

    assert_eq!(
        reads(&ui, Call::ReadContent),
        [(KEY.to_owned(), "parent".to_owned())]
    );
    assert_eq!(shown(&mut ui, "parent"), "Epic: None");
    assert_no_epic_chips(&mut ui);
    assert!(!ui.has("prop-parent-note"));
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn a_refused_no_epic_brings_both_chips_back_and_quotes_jira(cx: &mut TestAppContext) {
    let (fake, epic) = under_an_epic();
    let mut ui = opened(cx, &fake, KEY);
    let held = fake.hold_on(Call::EditIssue, KEY);
    fake.fail_next(
        Call::EditIssue,
        status_400(&[], &[("parent", "The parent cannot be removed.")]),
    );
    open_property(&mut ui, "parent");

    pick_row(&mut ui, copy::NO_EPIC);
    assert_no_epic_chips(&mut ui);
    held.release();
    ui.settle();

    assert_epic_chips(&mut ui, &epic);
    assert_eq!(
        ui.message().as_deref(),
        Some("CASE-2 Epic not saved: The parent cannot be removed. (HTTP 400)")
    );
}

#[gpui::test]
fn the_assignee_list_reads_this_issues_assignable_people_and_tells_equal_names_apart(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);

    open_property(&mut ui, "assignee");
    assert_eq!(
        reads(&ui, Call::AssignablePeople),
        [(KEY.to_owned(), String::new())]
    );
    ui.type_text("an");

    assert_eq!(
        reads(&ui, Call::AssignablePeople).last(),
        Some(&(KEY.to_owned(), "an".to_owned()))
    );
    assert!(
        reads(&ui, Call::AssignablePeople)
            .iter()
            .all(|(target, _)| target == KEY)
    );
    assert_eq!(names(&mut ui), ["Ana Ruiz", "Dana Lee", "Dana Lee"]);
    let rows = list_labels(&mut ui);
    assert_eq!(rows[1], "Dana Lee, dana.lee@example.com");
    assert_eq!(rows[2], "Dana Lee, acc-dana");

    click_row(&mut ui, "Dana Lee, acc-dana");

    assert_list_closed(&mut ui);
    assert_eq!(shown(&mut ui, "assignee"), "Assignee: Dana Lee");
    assert_eq!(
        ui.edit_bodies(),
        [json!({"fields": {"assignee": {"accountId": "acc-dana-2"}}})]
    );
    none(reads(&ui, Call::People));
}

#[gpui::test]
fn another_user_field_asks_for_text_before_it_searches_the_site(cx: &mut TestAppContext) {
    let fake = world();
    let reviewer = screen_field(&fake, KEY, "Reviewer");
    let mut ui = opened(cx, &fake, KEY);

    open_property(&mut ui, &reviewer);
    assert_eq!(
        nothing(&mut ui).as_deref(),
        Some(copy::TYPE_TO_SEARCH_PEOPLE)
    );
    assert_eq!(list_labels(&mut ui), [copy::NONE]);
    none(reads(&ui, Call::People));

    ui.type_text("ana");

    assert_eq!(details(&ui, Call::People).last().unwrap(), "ana");
    assert_eq!(names(&mut ui), ["Ana Ruiz", "Dana Lee", "Dana Lee"]);
    assert_eq!(nothing(&mut ui), None);
    let sent = details(&ui, Call::People).len();
    retype_line(&mut ui, "");

    assert_eq!(
        nothing(&mut ui).as_deref(),
        Some(copy::TYPE_TO_SEARCH_PEOPLE)
    );
    assert_eq!(list_labels(&mut ui), [copy::NONE]);
    assert_eq!(details(&ui, Call::People).len(), sent);
    none(reads(&ui, Call::AssignablePeople));
}

#[gpui::test]
fn the_epic_list_holds_the_open_epics_and_narrows_without_another_read(cx: &mut TestAppContext) {
    let fake = world();
    let (audit, intake, done) = fake.with_world(|world| {
        let audit = world.add_issue("CASE", "Epic", "Audit trail", "To Do", "Medium");
        let intake = world.add_issue("CASE", "Epic", "Intake", "To Do", "Medium");
        let done = world.add_issue("CASE", "Epic", "Retired audit", "Done", "Low");
        world.add_issue("OPS", "Epic", "Audit of backups", "To Do", "Low");
        world.issue_mut(KEY).unwrap().parent = Some(done.clone());
        (audit, intake, done)
    });
    let mut ui = opened(cx, &fake, KEY);
    let value = format!("Epic: {done} Retired audit");

    open_property(&mut ui, "parent");
    assert_eq!(
        list_labels(&mut ui),
        [
            copy::NO_EPIC.to_owned(),
            format!("{audit} Audit trail"),
            format!("{intake} Intake"),
        ]
    );
    ui.type_text("aud");

    assert_eq!(list_labels(&mut ui), [format!("{audit} Audit trail")]);
    let epics = reads(&ui, Call::SearchOpenEpics);
    assert_eq!(epics.len(), 1);
    assert_eq!(epics[0].0, "CASE");
    assert!(epics[0].1.ends_with("ORDER BY key ASC"), "{}", epics[0].1);
    assert_eq!(shown(&mut ui, "parent"), value);
    none(ui.edit_bodies());
}

#[gpui::test]
fn the_labels_list_narrows_and_creates_the_typed_label_by_one_add(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    open_property(&mut ui, "labels");

    ui.type_text("bu");
    assert_eq!(list_labels(&mut ui), ["bug", "Create bu"]);
    assert_eq!(nothing(&mut ui), None);
    retype_line(&mut ui, "zzz");
    assert_eq!(list_labels(&mut ui), ["Create zzz"]);
    assert_eq!(nothing(&mut ui).as_deref(), Some(copy::NO_MATCHES));
    ui.press("enter");
    none(ui.edit_bodies());

    click_row(&mut ui, "Create zzz");

    assert!(ui.has(LIST_SEARCH));
    assert_eq!(shown(&mut ui, "labels"), "Labels: triaged, zzz");
    assert_eq!(
        ui.edit_bodies(),
        [json!({"update": {"labels": [{"add": "zzz"}]}})]
    );
    assert_eq!(
        stored_field(&fake, KEY, "labels"),
        json!(["triaged", "zzz"])
    );
}

#[gpui::test]
fn the_create_row_shows_only_for_a_text_no_listed_label_equals(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    open_property(&mut ui, "labels");

    for (typed, rows, ticked) in [
        ("", &["bug", "triaged"][..], &["triaged"][..]),
        ("bug", &["bug"][..], &[][..]),
        ("triaged", &["triaged"][..], &["triaged"][..]),
        ("Bug", &["bug", "Create Bug"][..], &[][..]),
    ] {
        retype_line(&mut ui, typed);

        assert_eq!(ui.search_value(), typed);
        assert_eq!(list_labels(&mut ui), rows, "{typed:?}");
        assert_eq!(ticked_labels(&mut ui), ticked, "{typed:?}");
    }
    none(ui.edit_bodies());
}

#[gpui::test]
fn enter_on_a_typed_listed_label_ticks_that_label(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    open_property(&mut ui, "labels");
    ui.type_text("bug");

    ui.press("enter");

    assert_eq!(ticked_labels(&mut ui), ["bug"]);
    assert_eq!(
        ui.edit_bodies(),
        [json!({"update": {"labels": [{"add": "bug"}]}})]
    );
}

#[gpui::test]
fn a_label_with_a_space_shows_only_the_note_and_reads_and_sends_nothing(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    open_property(&mut ui, "labels");
    ui.type_text("two");
    let read = details(&ui, Call::Labels);

    ui.type_text(" words");

    let note = ui.node("prop-list-spaces");
    assert_eq!(note.label, copy::LABEL_NO_SPACES);
    assert_eq!(note.role, Role::Note);
    none(list_labels(&mut ui));
    assert!(!ui.has("prop-list-loading"));
    assert_eq!(nothing(&mut ui), None);
    ui.press("enter");
    assert_eq!(details(&ui, Call::Labels), read);
    none(ui.edit_bodies());
}

#[gpui::test]
fn a_deleted_space_brings_the_create_row_back_beside_loading_until_an_exact_answer(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    open_property(&mut ui, "labels");
    ui.type_text("bug ");
    assert!(ui.has("prop-list-spaces"));
    let held = fake.hold(Call::Labels);

    ui.press("backspace");

    assert!(!ui.has("prop-list-spaces"));
    assert_eq!(ui.label("prop-list-loading"), copy::LOADING);
    assert_eq!(list_labels(&mut ui), ["Create bug"]);
    held.release();
    ui.settle();

    assert!(!ui.has("prop-list-loading"));
    assert_eq!(list_labels(&mut ui), ["bug"]);
}

#[gpui::test]
fn closing_the_labels_list_clears_the_space_note(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    open_property(&mut ui, "labels");
    ui.type_text("two ");
    assert!(ui.has("prop-list-spaces"));

    ui.press("escape");
    assert!(!ui.has("prop-list-spaces"));
    open_property(&mut ui, "labels");

    assert_eq!(ui.search_value(), "");
    assert!(!ui.has("prop-list-spaces"));
    assert_eq!(list_labels(&mut ui), ["bug", "triaged"]);
}

#[gpui::test]
fn a_search_that_is_out_shows_loading_and_no_ticked_rows(cx: &mut TestAppContext) {
    let fake = world();
    edit_stored(
        &fake,
        KEY,
        &json!({"fields": {"assignee": {"accountId": "acc-omar"}}}),
    );
    let mut ui = opened(cx, &fake, KEY);

    for (field, call, waiting, ticked) in [
        (
            "assignee",
            Call::AssignablePeople,
            &[copy::UNASSIGNED][..],
            "Omar Haddad, omar@example.com",
        ),
        ("labels", Call::Labels, &[][..], "triaged"),
    ] {
        let held = fake.hold(call);
        open_property(&mut ui, field);

        let loading = ui.node("prop-list-loading");
        assert_eq!(loading.label, copy::LOADING, "{field}");
        assert_eq!(loading.role, Role::Status, "{field}");
        assert_eq!(list_labels(&mut ui), waiting, "{field}");
        assert_eq!(ticked_labels(&mut ui).len(), 0, "{field}");
        assert_eq!(nothing(&mut ui), None, "{field}");
        assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH));
        held.release();
        ui.settle();

        assert!(!ui.has("prop-list-loading"), "{field}");
        assert_eq!(ticked_labels(&mut ui), [ticked], "{field}");
        ui.press("escape");
    }
}

#[gpui::test]
fn an_answer_for_changed_text_is_dropped_whichever_comes_first(cx: &mut TestAppContext) {
    let fake = world();
    let reviewer = screen_field(&fake, KEY, "Reviewer");
    let mut ui = opened(cx, &fake, KEY);

    for older_first in [true, false] {
        let older = fake.hold_where(Call::People, "a");
        let newer = fake.hold_where(Call::People, "an");
        open_property(&mut ui, &reviewer);
        ui.type_text("a");
        assert_eq!(ui.label("prop-list-loading"), copy::LOADING);
        ui.type_text("n");
        assert_eq!(ui.search_value(), "an");
        assert_eq!(ui.label("prop-list-loading"), copy::LOADING);
        none(list_labels(&mut ui));

        if older_first {
            older.release();
            ui.settle();
            assert_eq!(ui.label("prop-list-loading"), copy::LOADING);
            none(list_labels(&mut ui));
            newer.release();
            ui.settle();
        } else {
            newer.release();
            ui.settle();
            assert_eq!(names(&mut ui), ["Ana Ruiz", "Dana Lee", "Dana Lee"]);
            older.release();
            ui.settle();
        }

        assert!(!ui.has("prop-list-loading"), "{older_first}");
        assert_eq!(
            names(&mut ui),
            ["Ana Ruiz", "Dana Lee", "Dana Lee"],
            "{older_first}"
        );
        ui.press("escape");
    }
}

#[gpui::test]
fn an_answer_that_arrives_after_the_list_closed_is_dropped(cx: &mut TestAppContext) {
    let fake = world();
    let reviewer = screen_field(&fake, KEY, "Reviewer");
    let mut ui = opened(cx, &fake, KEY);
    let held = fake.hold(Call::People);
    open_property(&mut ui, &reviewer);
    ui.type_text("omar");
    assert!(ui.has("prop-list-loading"));

    ui.press("escape");
    held.release();
    ui.settle();

    assert_list_closed(&mut ui);
    assert!(!ui.has("prop-list-loading"));
    assert_eq!(shown(&mut ui, &reviewer), "Reviewer: None");
    open_property(&mut ui, &reviewer);
    assert_eq!(ui.search_value(), "");
    assert_eq!(list_labels(&mut ui), [copy::NONE]);
    assert_eq!(
        nothing(&mut ui).as_deref(),
        Some(copy::TYPE_TO_SEARCH_PEOPLE)
    );
    none(ui.edit_bodies());
}

#[gpui::test]
fn each_empty_list_says_what_it_lacks_and_then_no_matches(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.people.clear());
    let mut ui = Ui::signed_in_with(cx, &fake);

    for (project, key, field, rows, empty) in [
        (
            "CASE",
            KEY,
            "assignee",
            &[copy::UNASSIGNED][..],
            copy::NO_PEOPLE_TO_ASSIGN,
        ),
        ("CASE", KEY, "parent", &[copy::NO_EPIC][..], copy::NO_EPICS),
        ("CASE", KEY, "labels", &[][..], copy::NO_LABELS),
        ("CASE1", "CASE1-1", "components", &[][..], copy::NO_OPTIONS),
    ] {
        ui.click(&format!("project-{project}"));
        ui.open_issue(key);
        open_property(&mut ui, field);
        let note = ui.node("prop-list-nothing");
        assert_eq!(note.label, empty, "{field}");
        assert_eq!(note.role, Role::Status, "{field}");
        assert_eq!(list_labels(&mut ui), rows, "{field}");
        if !rows.is_empty() {
            let clearing = ui.bounds("prop-list-option-none");
            let below = ui.bounds("prop-list-nothing");
            assert!(clearing.bottom() <= below.top(), "{field}");
        }

        ui.type_text("zzz");
        assert_eq!(
            nothing(&mut ui).as_deref(),
            Some(copy::NO_MATCHES),
            "{field}"
        );
        let offered: &[&str] = if field == "labels" {
            &["Create zzz"]
        } else {
            &[]
        };
        assert_eq!(list_labels(&mut ui), offered, "{field}");
        ui.press("enter");

        assert!(ui.has(LIST_SEARCH), "{field}");
        assert_eq!(ui.edit_bodies().len(), 0, "{field}");
        ui.press("escape");
    }
}

#[derive(Clone, Copy, Debug)]
enum Failure {
    Transport,
    Timeout,
    Status,
}

#[derive(Clone, Copy, Debug)]
enum Again {
    TryAgain,
    Typing,
}

#[gpui::test]
fn a_failed_search_shows_try_again_keeps_the_value_and_starts_a_new_search(
    cx: &mut TestAppContext,
) {
    let fake = world();
    edit_stored(
        &fake,
        KEY,
        &json!({"fields": {"assignee": {"accountId": "acc-omar"}}}),
    );
    let mut ui = opened(cx, &fake, KEY);
    let cases = [Failure::Transport, Failure::Timeout, Failure::Status]
        .into_iter()
        .flat_map(|failure| [(failure, Again::TryAgain), (failure, Again::Typing)]);

    for (failure, again) in cases {
        let at = format!("{failure:?} then {again:?}");
        let before = reads(&ui, Call::AssignablePeople).len();
        let held = match failure {
            Failure::Transport => {
                fake.fail_next(Call::AssignablePeople, JiraError::Unreachable);
                None
            }
            Failure::Timeout => Some(fake.hold(Call::AssignablePeople)),
            Failure::Status => {
                fake.refuse_next(Call::AssignablePeople, 500);
                None
            }
        };
        open_property(&mut ui, "assignee");
        if let Some(held) = held {
            assert!(ui.has("prop-list-loading"), "{at}");
            ui.advance(copy::NO_ANSWER_TIME);
            held.release();
            ui.settle();
        }

        let error = ui.node("prop-list-error");
        assert_eq!(error.role, Role::Alert, "{at}");
        assert_ne!(error.label, "", "{at}");
        assert!(!error.label.contains(TOKEN), "{at}");
        let retry = ui.node("prop-list-retry");
        assert_eq!(retry.role, Role::Button, "{at}");
        assert_eq!(retry.label, "Try again", "{at}");
        assert!(!ui.has("prop-list-loading"), "{at}");
        assert_eq!(names(&mut ui), [copy::UNASSIGNED, "Omar Haddad"], "{at}");
        assert_eq!(shown(&mut ui, "assignee"), "Assignee: Omar Haddad");
        assert_eq!(reads(&ui, Call::AssignablePeople).len(), before + 1, "{at}");

        match again {
            Again::TryAgain => ui.click("prop-list-retry"),
            Again::Typing => ui.type_text("o"),
        }

        assert!(!ui.has("prop-list-error"), "{at}");
        assert!(!ui.has("prop-list-retry"), "{at}");
        assert_eq!(reads(&ui, Call::AssignablePeople).len(), before + 2, "{at}");
        assert!(names(&mut ui).contains(&"Omar Haddad".to_owned()), "{at}");
        ui.press("escape");
    }
    none(ui.edit_bodies());
    assert_eq!(ui.message(), None);
}

#[gpui::test]
fn the_window_takes_input_while_a_search_is_held(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    let held = fake.hold(Call::AssignablePeople);
    open_property(&mut ui, "assignee");
    assert!(ui.has("prop-list-loading"));

    ui.type_text("om");
    assert_eq!(ui.search_value(), "om");
    ui.pointer_click_id("issue-CASE-4");

    assert_eq!(ui.pane_key().as_deref(), Some(OTHER));
    assert_list_closed(&mut ui);
    held.release();
    ui.settle();
    assert_list_closed(&mut ui);
}

#[gpui::test]
fn a_press_outside_closes_the_list_and_the_pressed_control_acts_on_that_click(
    cx: &mut TestAppContext,
) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    for (open, pressed, search) in [
        ("priority", "assignee", "Search Assignee"),
        ("labels", "priority", "Search Priority"),
    ] {
        open_property(&mut ui, open);
        ui.pointer_click(LIST_SEARCH);
        assert!(ui.has(LIST_SEARCH), "{open}");

        ui.pointer_click_id(&value_button(pressed));

        assert_eq!(ui.label(LIST_SEARCH), search, "{open}");
        assert_eq!(ui.node(&value_button(open)).expanded, Some(false), "{open}");
        assert_eq!(ui.node(&value_button(pressed)).expanded, Some(true));
        ui.press("escape");
    }

    open_property(&mut ui, "priority");
    ui.pointer_click("pane-main");
    assert_list_closed(&mut ui);
    assert_eq!(ui.pane_key().as_deref(), Some(KEY));

    open_property(&mut ui, "priority");
    ui.pointer_click("issue-CASE-4");
    assert_list_closed(&mut ui);
    assert_eq!(ui.pane_key().as_deref(), Some(OTHER));
    none(ui.edit_bodies());
}

fn assert_search_holds_the_keyboard(ui: &mut Ui<'_>, key: &str, context: &str) {
    assert_eq!(ui.focused_id().as_deref(), Some(LIST_SEARCH), "{context}");
    ui.press("down up");
    assert_eq!(ui.pane_key().as_deref(), Some(key), "{context}");
    assert!(ui.has(LIST_SEARCH), "{context}");
}

#[derive(Clone, Copy, Debug)]
enum Retried {
    Click,
    Enter,
    Space,
}

#[gpui::test]
fn try_again_leaves_the_keyboard_in_the_search_box(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    for retried in [Retried::Click, Retried::Enter, Retried::Space] {
        let at = format!("{retried:?}");
        fake.refuse_next(Call::AssignablePeople, 500);
        ui.press("a");
        assert!(ui.has("prop-list-error"), "{at}");

        match retried {
            Retried::Click => ui.pointer_click_id("prop-list-retry"),
            Retried::Enter | Retried::Space => {
                ui.press("tab");
                assert_eq!(ui.focused_id().as_deref(), Some("prop-list-retry"), "{at}");
                assert!(ui.has(LIST_SEARCH), "{at}");
                ui.activate(if matches!(retried, Retried::Enter) {
                    "enter"
                } else {
                    "space"
                });
            }
        }

        assert!(!ui.has("prop-list-error"), "{at}");
        let first = highlighted_row(&mut ui);
        ui.press("down");
        assert_ne!(highlighted_row(&mut ui), first, "{at}");
        assert_search_holds_the_keyboard(&mut ui, KEY, &at);
        ui.press("escape");
    }
}

fn highlighted_row(ui: &mut Ui<'_>) -> Option<String> {
    ui.node("prop-list-options").active_descendant
}

#[gpui::test]
fn a_press_on_any_part_of_an_open_list_keeps_the_keyboard_in_its_search(cx: &mut TestAppContext) {
    let fake = world();
    let approvers = screen_field(&fake, KEY, "Approvers");
    let mut ui = opened(cx, &fake, KEY);

    ui.press("l");
    for part in ["prop-list-hint", "prop-list"] {
        ui.pointer_click_corner(part);
        assert_search_holds_the_keyboard(&mut ui, KEY, part);
    }
    let edge = ui.bounds("prop-list-options").origin + gpui::point(gpui::px(1.), gpui::px(1.));
    ui.cx.simulate_click(edge, gpui::Modifiers::none());
    ui.settle();
    assert_eq!(ui.writes(), 0);
    assert_search_holds_the_keyboard(&mut ui, KEY, "the rows' edge");
    click_row(&mut ui, "bug");
    assert_search_holds_the_keyboard(&mut ui, KEY, "a ticked row");
    ui.pointer_click_id("prop-labels");
    assert_search_holds_the_keyboard(&mut ui, KEY, "the open value");
    let named = ui.bounds("prop-labels");
    ui.cx.simulate_click(
        gpui::point(named.left() + gpui::px(4.), named.center().y),
        gpui::Modifiers::none(),
    );
    ui.settle();
    assert_search_holds_the_keyboard(&mut ui, KEY, "the property's name");
    ui.type_text("zz");
    ui.type_text(" a");
    ui.pointer_click_id("prop-list-spaces");
    assert_search_holds_the_keyboard(&mut ui, KEY, "prop-list-spaces");
    ui.press("escape");

    open_property(&mut ui, &approvers);
    ui.pointer_click_id("prop-list-nothing");
    assert_search_holds_the_keyboard(&mut ui, KEY, "prop-list-nothing");
    let held = fake.hold(Call::People);
    ui.type_text("omar");
    ui.pointer_click_id("prop-list-loading");
    assert_search_holds_the_keyboard(&mut ui, KEY, "prop-list-loading");
    held.release();
    ui.settle();
    let detail = format!("{}-detail", support::list_rows(&mut ui)[0].id);
    ui.pointer_click_id(&detail);
    assert_eq!(ui.writes(), 2);
    assert_search_holds_the_keyboard(&mut ui, KEY, "a person's detail line");
    ui.press("escape");

    fake.refuse_next(Call::AssignablePeople, 500);
    ui.press("a");
    ui.pointer_click_id("prop-list-error");
    assert_search_holds_the_keyboard(&mut ui, KEY, "prop-list-error");
}

#[gpui::test]
fn tab_out_of_an_open_list_closes_it_and_sends_nothing(cx: &mut TestAppContext) {
    let fake = world();
    let mut ui = opened(cx, &fake, KEY);
    for (keys, next) in [("tab", "assignee"), ("shift-tab", "priority")] {
        ui.press("p");

        ui.press(keys);

        assert_list_closed(&mut ui);
        assert_eq!(ui.focused_id(), Some(value_button(next)), "{keys}");
        assert_eq!(ui.pane_key().as_deref(), Some(KEY), "{keys}");
    }
    fake.refuse_next(Call::AssignablePeople, 500);
    ui.press("a");
    ui.press("tab");
    assert_eq!(ui.focused_id().as_deref(), Some("prop-list-retry"));
    assert!(ui.has(LIST_SEARCH));
    ui.press("shift-tab");
    assert_search_holds_the_keyboard(&mut ui, KEY, "back to the search");
    ui.press("tab tab");
    assert_list_closed(&mut ui);
    none(ui.edit_bodies());
}

fn assert_highlight_in_view(ui: &mut Ui<'_>, context: &str) {
    let row = highlighted_row(ui).unwrap_or_else(|| panic!("{context}: no highlight"));
    let row = ui.bounds(&row);
    let view = ui.bounds("prop-list-options");
    assert!(
        row.top() >= view.top() && row.bottom() <= view.bottom(),
        "{context}: the row at {row:?} is outside {view:?}"
    );
}

#[gpui::test]
fn the_highlighted_row_stays_in_view_as_it_moves_and_as_the_list_changes(cx: &mut TestAppContext) {
    let fake = world();
    let labels: Vec<String> = (10..45).map(|at| format!("area-{at}")).collect();
    edit_stored(&fake, OTHER, &json!({"fields": {"labels": labels}}));
    let mut ui = opened(cx, &fake, KEY);
    ui.press("l");
    assert!(list_labels(&mut ui).len() > 30);
    assert_highlight_in_view(&mut ui, "opened on the held label");

    for (key, steps) in [("down", 30), ("up", 30), ("down", 20)] {
        for step in 1..=steps {
            ui.press(key);
            assert_highlight_in_view(&mut ui, &format!("{key} {step}"));
        }
    }
    ui.type_text("area-1");
    assert_highlight_in_view(&mut ui, "narrowed");
    ui.press("ctrl-a backspace");
    assert_highlight_in_view(&mut ui, "widened");
    for _ in 0..20 {
        ui.press("down");
    }
    ui.press("enter");
    assert_highlight_in_view(&mut ui, "ticked");
    ui.press("escape");
    ui.press("l");
    assert_highlight_in_view(&mut ui, "reopened");
}

#[gpui::test]
fn each_pane_row_tells_whether_it_is_chosen_in_the_state_its_role_has(cx: &mut TestAppContext) {
    let fake = world();
    let story =
        fake.with_world(|world| world.add_issue("OPS", "Story", "Rotate the keys", "To Do", "Low"));
    let escalation = screen_field(&fake, &story, "Escalation");
    let mut ui = opened(cx, &fake, KEY);

    ui.press("p");
    let rows = support::list_rows(&mut ui);
    assert!(rows.iter().any(|row| row.selected));
    for row in rows {
        assert_eq!(row.role, Role::ListBoxOption, "{}", row.label);
        assert_eq!(row.toggled, None, "{}", row.label);
    }
    ui.press("escape");

    ui.press("l");
    click_row(&mut ui, "bug");
    for row in support::list_rows(&mut ui) {
        assert_eq!(row.role, Role::CheckBox, "{}", row.label);
        let held = ["bug", "triaged"].contains(&row.label.as_str());
        assert_eq!(row.toggled, Some(held), "{}", row.label);
    }
    ui.press("escape");

    ui.click("project-OPS");
    ui.open_issue(&story);
    open_property(&mut ui, &escalation);
    pick_row(&mut ui, "Urgent");
    open_property(&mut ui, &escalation);
    for row in support::list_rows(&mut ui) {
        assert_eq!(row.role, Role::RadioButton, "{}", row.label);
        assert_eq!(row.toggled, Some(row.label == "Urgent"), "{}", row.label);
    }
}
