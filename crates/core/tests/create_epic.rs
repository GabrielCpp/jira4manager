#![allow(clippy::unwrap_used)]

use std::time::Duration;

use j4m_core::snapshot::{
    ChildrenView, CreateView, EpicsContent, NewEpic, Opens, ProgressView, Screen, ViewKind,
};
use j4m_core::test_support::{CoreHarness, epic_request, epics_open};
use j4m_core::{Intent, copy};
use jira_api::fake::world::IssueRec;
use jira_api::fake::{Call, FakeJira, scenarios};
use jira_api::{JiraApi, JiraError};
use serde_json::{Value, json};
use support::epics::{
    await_listed, children, choose_epic, content, count_text, epic_keys, epic_pane, epic_row,
    epics_view, refresh, show,
};
use support::{
    MILLI, issues_view, main_view, message_text, requests_to, row_keys, select_project,
    sign_in_view,
};

mod support;

const SUMMARY: &str = "Checkout in one step";

fn dialog(harness: &CoreHarness) -> CreateView {
    main_view(harness)
        .create
        .unwrap_or_else(|| panic!("expected an open dialog"))
}

fn dialog_open(harness: &CoreHarness) -> bool {
    main_view(harness).create.is_some()
}

fn case_epics() -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    harness.advance(Duration::from_secs(5));
    (fake, harness)
}

fn new_epic(harness: &CoreHarness) {
    harness.send(Intent::OpenEpicCreate {
        opener: Some("epics-new-epic".to_owned()),
    });
}

fn open_ready(harness: &CoreHarness) {
    new_epic(harness);
    harness.settle_until(|_| dialog(harness).can_create());
}

fn summary(harness: &CoreHarness, text: &str) {
    harness.send(Intent::SetCreateSummary {
        text: text.to_owned(),
    });
}

fn submit(harness: &CoreHarness) {
    harness.send(Intent::SubmitCreate);
}

fn create(harness: &CoreHarness, text: &str) {
    open_ready(harness);
    summary(harness, text);
    submit(harness);
    harness.settle_until(|_| !dialog_open(harness));
    harness.settle();
}

fn made(fake: &FakeJira, project: &str, text: &str) -> Vec<IssueRec> {
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| issue.project == project && issue.summary == text)
            .cloned()
            .collect()
    })
}

fn made_once(fake: &FakeJira, project: &str, text: &str) -> IssueRec {
    let mut issues = made(fake, project, text);
    assert_eq!(issues.len(), 1, "{project} {text}");
    issues.remove(0)
}

fn read_value(fake: &FakeJira, key: &str, field: &str) -> Value {
    futures::executor::block_on(fake.read_issue(key))
        .unwrap()
        .fields
        .values
        .get(field)
        .cloned()
        .unwrap_or(Value::Null)
}

fn level_one_id(fake: &FakeJira, project: &str) -> String {
    futures::executor::block_on(fake.creatable_types(project))
        .unwrap()
        .into_iter()
        .find(|kind| kind.hierarchy_level == Some(1))
        .unwrap()
        .id
}

#[test]
fn a_cached_revisit_opens_the_dialog_while_it_refreshes_and_after_the_types_read_fails() {
    let (fake, harness) = case_epics();
    show(&harness, ViewKind::Issues);
    harness.settle();
    let held = fake.hold(Call::CreatableTypes);
    show(&harness, ViewKind::Epics);

    assert_eq!(epics_view(&harness).new_epic, NewEpic::Enabled);
    new_epic(&harness);
    assert_eq!(dialog(&harness).line, "CASE · Epic");
    harness.send(Intent::CloseCreate);
    held.release();
    harness.settle();
    fake.fail_next(Call::CreatableTypes, JiraError::status(500, Vec::new()));
    refresh(&harness);
    harness.settle();

    assert_eq!(epics_view(&harness).new_epic, NewEpic::Enabled);
}

#[test]
fn each_project_opens_its_own_level_one_type_and_reads_its_screen_alone() {
    let fake = FakeJira::mockup_world();
    scenarios::saga_named(&fake);
    for (project, type_name) in [("CASE", "Epic"), ("CASE1", "Saga")] {
        let harness = epics_open(&fake, project);
        harness.settle();
        let type_id = level_one_id(&fake, project);
        fake.clear_requests();

        open_ready(&harness);

        let view = dialog(&harness);
        assert!(view.heading.ends_with("› New epic"), "{}", view.heading);
        assert_eq!(view.line, format!("{project} · {type_name}"));
        assert_eq!(view.types, vec![]);
        assert_eq!(view.landing, None);
        let requests = fake.requests();
        assert_eq!(requests.len(), 1, "{requests:?}");
        assert_eq!(requests[0].call, Call::CreateFields);
        assert!(requests[0].detail.contains(&type_id), "{requests:?}");
    }
}

#[test]
fn description_is_drawn_and_sent_only_when_the_screen_holds_it() {
    let fake = FakeJira::mockup_world();
    scenarios::epic_create_records(&fake);
    let harness = epics_open(&fake, "EPD");
    harness.settle();
    let held = fake.hold(Call::CreateFields);
    new_epic(&harness);
    harness.send(Intent::SetCreateDescription {
        text: "Typed while loading".to_owned(),
    });
    assert!(dialog(&harness).description_visible);
    held.release();
    harness.settle();
    assert!(!dialog(&harness).description_visible);
    summary(&harness, SUMMARY);
    submit(&harness);
    harness.settle();
    assert_eq!(made_once(&fake, "EPD", SUMMARY).description, None);

    select_project(&harness, "CASE");
    harness.settle();
    open_ready(&harness);
    summary(&harness, SUMMARY);
    harness.send(Intent::SetCreateDescription {
        text: "  \n ".to_owned(),
    });
    submit(&harness);
    harness.settle();
    assert_eq!(made_once(&fake, "CASE", SUMMARY).description, None);
}

#[test]
fn epic_name_takes_the_summary_where_it_is_required_and_nothing_elsewhere() {
    let fake = FakeJira::mockup_world();
    let records = scenarios::epic_create_records(&fake);
    scenarios::saga_named(&fake);
    let harness = epics_open(&fake, "EPN");
    for project in ["EPN", "EPO", "CASE", "CASE1"] {
        select_project(&harness, project);
        harness.settle();

        create(&harness, SUMMARY);

        let issue = made_once(&fake, project, SUMMARY);
        let epic_name = read_value(&fake, &issue.key, &records.epic_name_field);
        let expected = if project == "EPN" {
            json!(SUMMARY)
        } else {
            Value::Null
        };
        assert_eq!(epic_name, expected, "{project}");
        assert_eq!(issue.extra.len(), usize::from(project == "EPN"));
    }
}

#[test]
fn the_request_names_the_type_by_id_and_holds_only_what_the_screen_shows() {
    let fake = FakeJira::mockup_world();
    let type_id = level_one_id(&fake, "CASE");
    let kind = futures::executor::block_on(fake.creatable_types("CASE"))
        .unwrap()
        .into_iter()
        .find(|kind| kind.id == type_id)
        .unwrap();
    let fields = futures::executor::block_on(fake.create_fields("CASE", &type_id)).unwrap();

    let body = epic_request("CASE", kind, &fields, SUMMARY).unwrap().body();

    assert_eq!(
        body,
        json!({ "fields": {
            "project": { "key": "CASE" },
            "issuetype": { "id": type_id },
            "summary": SUMMARY,
            "assignee": null,
            "priority": { "id": "3" },
        }})
    );
}

#[test]
fn the_new_row_is_read_once_and_shows_first_in_its_group() {
    let (fake, harness) = case_epics();
    let before = epic_keys(&harness).len();

    create(&harness, SUMMARY);

    let key = made_once(&fake, "CASE", SUMMARY).key;
    let reads = requests_to(&fake, Call::ReadRow);
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].target, key);
    assert_eq!(reads[0].detail, "summary,status,assignee,updated");
    let row = epic_row(&harness, &key);
    assert_eq!(row.summary, SUMMARY);
    assert_eq!(row.progress, ProgressView::NoIssues);
    assert_eq!(row.assignee, None);
    assert_eq!(row.age, "just now");
    let group = support::epics::groups(&harness)
        .into_iter()
        .find(|group| group.rows.iter().any(|row| row.key == key))
        .unwrap();
    assert_eq!(group.head.name, row.status);
    assert_eq!(group.rows[0].key, key);
    assert_eq!(epic_keys(&harness).len(), before + 1);
    assert_eq!(
        count_text(&harness).as_deref(),
        Some(copy::epic_count(before + 1, false).as_str())
    );
}

#[test]
fn a_late_create_lists_the_epic_in_its_own_project_and_open_goes_there() {
    let (fake, harness) = case_epics();
    open_ready(&harness);
    summary(&harness, SUMMARY);
    let held = fake.hold(Call::CreateIssue);
    submit(&harness);
    select_project(&harness, "CASE1");
    harness.settle_until(|_| epics_view(&harness).project_key == "CASE1");
    let other = content(&harness);

    held.release();
    harness.settle();

    let key = made_once(&fake, "CASE", SUMMARY).key;
    assert_eq!(content(&harness), other);
    assert_eq!(
        message_text(&harness),
        Some(format!("Created {key} in CASE."))
    );
    let open = harness.snapshot().message.unwrap().open.unwrap();
    assert_eq!(
        open,
        Opens::Epic {
            project: "CASE".to_owned(),
            key: key.clone(),
        }
    );
    harness.send(Intent::OpenCreatedEpic {
        project: "CASE".to_owned(),
        key: key.clone(),
    });
    harness.settle();
    assert_eq!(epics_view(&harness).project_key, "CASE");
    assert_eq!(epic_pane(&harness).key, key);
    assert!(epic_keys(&harness).contains(&key));
}

#[test]
fn coming_back_before_the_answer_lists_the_epic_here() {
    let (fake, harness) = case_epics();
    open_ready(&harness);
    summary(&harness, SUMMARY);
    let held = fake.hold(Call::CreateIssue);
    submit(&harness);
    select_project(&harness, "CASE1");
    harness.settle_until(|_| epics_view(&harness).project_key == "CASE1");
    select_project(&harness, "CASE");
    harness.settle_until(|_| epics_view(&harness).project_key == "CASE");

    held.release();
    harness.settle();

    let key = made_once(&fake, "CASE", SUMMARY).key;
    assert!(epic_keys(&harness).contains(&key));
    assert_eq!(message_text(&harness), Some(format!("Created {key}.")));
}

#[test]
fn issues_leaves_the_epic_out_and_its_parent_list_offers_it() {
    let (fake, harness) = case_epics();
    create(&harness, SUMMARY);
    let key = made_once(&fake, "CASE", SUMMARY).key;

    show(&harness, ViewKind::Issues);
    harness.settle();
    assert_eq!(issues_view(&harness).project_key, "CASE");
    assert!(!row_keys(&harness).contains(&key));
    harness.send(Intent::OpenCreate);
    harness.settle_until(|_| dialog(&harness).can_create());
    harness.send(Intent::OpenCreateList {
        id: "parent".to_owned(),
    });
    harness.settle();
    let list = format!("{:?}", dialog(&harness).list.unwrap());
    assert!(list.contains(&key), "{list}");
    harness.send(Intent::CloseCreateList);
    harness.send(Intent::CloseCreate);
    select_project(&harness, "CASE1");
    harness.settle();
    select_project(&harness, "CASE");
    show(&harness, ViewKind::Epics);
    harness.settle();
    assert!(epic_keys(&harness).contains(&key));
}

#[test]
fn no_answer_leaves_the_outcome_unknown_and_sends_no_second_create() {
    for drops in [true, false] {
        let (fake, harness) = case_epics();
        open_ready(&harness);
        summary(&harness, SUMMARY);
        let held = (!drops).then(|| fake.hold(Call::CreateIssue));
        if drops {
            fake.fail_next(Call::CreateIssue, JiraError::Unreachable);
        }
        submit(&harness);
        if !drops {
            harness.advance(Duration::from_secs(30) + MILLI);
        }
        harness.settle_until(|_| dialog(&harness).can_create());

        let view = dialog(&harness);
        assert_eq!(view.error.as_deref(), Some("Jira could not be reached."));
        assert_eq!(view.outcome.as_deref(), Some(copy::OUTCOME_UNKNOWN));
        assert_eq!(requests_to(&fake, Call::CreateIssue).len(), 1);
        assert_eq!(message_text(&harness), None);
        drop(held);
    }
}

#[test]
fn an_answer_after_thirty_seconds_changes_nothing() {
    let (fake, harness) = case_epics();
    let before = epic_keys(&harness);
    open_ready(&harness);
    summary(&harness, SUMMARY);
    let held = fake.hold(Call::CreateIssue);
    submit(&harness);
    harness.advance(Duration::from_secs(30) + MILLI);
    harness.settle_until(|_| dialog(&harness).can_create());
    let unknown = dialog(&harness);

    held.release();
    harness.settle();

    assert_eq!(dialog(&harness), unknown);
    assert_eq!(epic_keys(&harness), before);
    assert_eq!(message_text(&harness), None);
    assert_eq!(requests_to(&fake, Call::ReadRow).len(), 0);
}

#[test]
fn an_epic_made_behind_a_dropped_answer_shows_once_after_refresh() {
    let (fake, harness) = case_epics();
    open_ready(&harness);
    summary(&harness, SUMMARY);
    fake.lose_next(Call::CreateIssue);
    submit(&harness);
    harness.settle_until(|_| dialog(&harness).can_create());
    assert_eq!(
        dialog(&harness).outcome.as_deref(),
        Some(copy::OUTCOME_UNKNOWN)
    );
    harness.send(Intent::CloseCreate);

    refresh(&harness);
    harness.settle();

    let key = made_once(&fake, "CASE", SUMMARY).key;
    assert_eq!(
        epic_keys(&harness)
            .iter()
            .filter(|shown| **shown == key)
            .count(),
        1
    );
}

#[test]
fn a_corrected_resubmit_clears_the_refusal_and_makes_one_epic() {
    let (fake, harness) = case_epics();
    let long = "x".repeat(256);
    open_ready(&harness);
    summary(&harness, &long);
    submit(&harness);
    harness.settle_until(|_| dialog(&harness).can_create());
    let refused = dialog(&harness);
    assert!(refused.mark.is_some());
    assert_eq!(refused.outcome.as_deref(), Some(copy::NOTHING_CREATED));

    summary(&harness, SUMMARY);
    let held = fake.hold(Call::CreateIssue);
    submit(&harness);
    let sending = dialog(&harness);
    assert_eq!(sending.mark, None);
    assert_eq!(sending.error, None);
    assert_eq!(sending.outcome, None);
    held.release();
    harness.settle_until(|_| !dialog_open(&harness));
    harness.settle();

    let key = made_once(&fake, "CASE", SUMMARY).key;
    assert_eq!(made(&fake, "CASE", &long).len(), 0);
    assert_eq!(
        epic_keys(&harness)
            .iter()
            .filter(|shown| **shown == key)
            .count(),
        1
    );
}

#[test]
fn a_revoked_token_on_any_epic_create_call_returns_to_sign_in() {
    for call in [Call::CreateFields, Call::CreateIssue, Call::ReadRow] {
        let (fake, harness) = case_epics();
        fake.refuse_next(call, 401);
        new_epic(&harness);
        if call != Call::CreateFields {
            harness.settle_until(|_| dialog(&harness).can_create());
            summary(&harness, SUMMARY);
            submit(&harness);
        }
        harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
        harness.settle();

        sign_in_view(&harness);
        assert_eq!(requests_to(&fake, call).len(), 1, "{call:?}");
        assert_eq!(message_text(&harness), None, "{call:?}");
    }
}

#[test]
fn the_manager_creates_an_epic_in_both_project_styles() {
    let fake = FakeJira::mockup_world();
    scenarios::saga_named(&fake);
    let harness = epics_open(&fake, "CASE1");
    harness.settle();
    assert!(matches!(content(&harness), EpicsContent::Empty { .. }));

    harness.send(Intent::OpenEpicCreate {
        opener: Some("epics-empty-new-epic".to_owned()),
    });
    harness.settle_until(|_| dialog(&harness).can_create());
    summary(&harness, "Portal sign-in");
    submit(&harness);
    await_listed(&harness, 1);
    let saga = made_once(&fake, "CASE1", "Portal sign-in");
    assert_eq!(read_value(&fake, &saga.key, "issuetype")["name"], "Saga");
    assert_eq!(epic_keys(&harness), std::slice::from_ref(&saga.key));

    select_project(&harness, "CASE");
    harness.settle();
    create(&harness, SUMMARY);
    let epic = made_once(&fake, "CASE", SUMMARY);
    assert_eq!(read_value(&fake, &epic.key, "issuetype")["name"], "Epic");
    assert_eq!(epic.priority.as_deref(), Some("Medium"));
    assert_eq!(epic.parent, None);
    assert_eq!(
        epic_row(&harness, &epic.key).progress,
        ProgressView::NoIssues
    );
    choose_epic(&harness, &epic.key);
    harness.settle();
    assert_eq!(
        children(&harness),
        ChildrenView::Empty(copy::NO_CHILDREN.to_owned())
    );
}
