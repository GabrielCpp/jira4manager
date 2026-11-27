#![allow(clippy::unwrap_used)]

use std::fs::File;
use std::sync::Mutex;

use j4m_core::snapshot::{CreateView, Opens, Screen, Submit, ViewKind};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN, epics_open, project_open};
use j4m_core::{Intent, copy};
use jira_api::fake::{Call, FakeJira, scenarios};
use jira_api::{IssueType, JiraError};
use support::create::{
    assert_a_late_create_changes_nothing, dialog, dialog_open, made_once, submit, type_id,
    type_summary,
};
use support::epics::{child_rows, choose_epic, epic_keys, show};
use support::property::assert_no_token;
use support::{group_views, message_text, requests_to, row_keys, sign_in_view, signed_in_to};

mod support;

const SUMMARY: &str = "Checkout in one step";
const LEVEL_ZERO: [&str; 3] = ["Bug", "Story", "Task"];

fn open_epic(fake: &FakeJira, project: &str, epic: &str) -> CoreHarness {
    let harness = epics_open(fake, project);
    harness.settle();
    choose_epic(&harness, epic);
    harness.settle();
    harness
}

fn case_epic() -> (FakeJira, CoreHarness, String) {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::epics_in_case(&fake);
    let harness = epics_open(&fake, "CASE");
    harness.settle();
    let epic = epic_keys(&harness).remove(0);
    choose_epic(&harness, &epic);
    harness.settle();
    (fake, harness, epic)
}

fn new_child(harness: &CoreHarness) {
    harness.send(Intent::OpenChildCreate {
        opener: Some("epic-new-child".to_owned()),
    });
}

fn open_ready(harness: &CoreHarness) {
    new_child(harness);
    harness.settle_until(|_| dialog(harness).can_create());
}

fn open_on_task(fake: &FakeJira, harness: &CoreHarness) {
    open_ready(harness);
    harness.send(Intent::ChooseCreateType {
        id: type_id(fake, "CASE", named("Task")),
    });
    harness.settle_until(|_| dialog(harness).can_create());
}

fn create_task(fake: &FakeJira, harness: &CoreHarness, text: &str) {
    open_on_task(fake, harness);
    type_summary(harness, text);
    submit(harness);
    harness.settle_until(|_| !dialog_open(harness));
    harness.settle();
}

fn type_names(view: &CreateView) -> Vec<&str> {
    view.types.iter().map(|kind| kind.name.as_str()).collect()
}

fn chosen(view: &CreateView) -> Option<&str> {
    view.types
        .iter()
        .find(|kind| kind.selected)
        .map(|kind| kind.name.as_str())
}

fn case1_epic(fake: &FakeJira) -> String {
    fake.with_world(|world| world.add_issue("CASE1", "Epic", "Portal", "To Do", "Medium"))
}

fn named(name: &str) -> impl Fn(&IssueType) -> bool {
    move |kind| kind.name == name
}

#[test]
fn the_dialog_offers_the_level_zero_types_and_reads_each_of_their_screens() {
    let (fake, case, _) = case_epic();
    let portal = case1_epic(&fake);
    let case1 = open_epic(&fake, "CASE1", &portal);
    for (project, harness) in [("CASE", &case), ("CASE1", &case1)] {
        fake.clear_requests();

        open_ready(harness);

        let view = dialog(harness);
        assert!(
            view.heading.ends_with("› New child issue"),
            "{}",
            view.heading
        );
        assert_eq!(type_names(&view), LEVEL_ZERO, "{project}");
        assert_eq!(chosen(&view), Some("Bug"), "{project}");
        assert_eq!(requests_to(&fake, Call::CreatableTypes).len(), 1);
        let screens = requests_to(&fake, Call::CreateFields);
        assert_eq!(screens.len(), LEVEL_ZERO.len(), "{screens:?}");
        for name in LEVEL_ZERO {
            let id = type_id(&fake, project, named(name));
            assert!(
                screens.iter().any(|read| read.detail.contains(&id)),
                "{project} {name} {screens:?}"
            );
        }
    }
}

#[test]
fn one_create_names_the_epic_as_parent_in_both_project_styles() {
    let (fake, case, epic) = case_epic();
    let portal = case1_epic(&fake);
    let case1 = open_epic(&fake, "CASE1", &portal);
    for (harness, project, epic, text) in [
        (&case, "CASE", &epic, SUMMARY),
        (&case1, "CASE1", &portal, "Portal step"),
    ] {
        open_ready(harness);
        harness.send(Intent::ChooseCreateType {
            id: type_id(&fake, project, named("Task")),
        });
        harness.settle_until(|_| dialog(harness).can_create());
        type_summary(harness, text);
        fake.clear_requests();

        submit(harness);
        harness.settle_until(|_| !dialog_open(harness));
        harness.settle();

        assert_eq!(requests_to(&fake, Call::CreateIssue).len(), 1, "{project}");
        let issue = made_once(&fake, project, text);
        assert_eq!(issue.project, project);
        assert_eq!(issue.issue_type, "Task");
        assert_eq!(issue.parent.as_ref(), Some(epic));
        assert_eq!(issue.priority.as_deref(), Some("Medium"));
        assert_eq!(issue.assignee, None);
        assert_eq!(issue.extra.len(), 0, "{:?}", issue.extra);
        assert!(child_rows(harness).iter().any(|row| row.key == issue.key));
    }
}

#[test]
fn a_type_that_loses_parent_leaves_the_choice_and_no_create_goes_without_one() {
    let (fake, harness, _) = case_epic();
    open_ready(&harness);
    let story = type_id(&fake, "CASE", named("Story"));
    let task = type_id(&fake, "CASE", named("Task"));
    fake.with_world(|world| world.set_screen("CASE", "Story", &["summary", "description"]));

    harness.send(Intent::ChooseCreateType { id: story });
    harness.settle_until(|_| dialog(&harness).can_create());

    assert_eq!(type_names(&dialog(&harness)), ["Bug", "Task"]);
    assert_eq!(chosen(&dialog(&harness)), Some("Bug"));
    fake.with_world(|world| {
        for name in ["Bug", "Task"] {
            world.set_screen("CASE", name, &["summary", "description"]);
        }
    });
    fake.clear_requests();
    harness.send(Intent::ChooseCreateType { id: task });
    harness.settle_until(|_| dialog(&harness).none.is_some());
    harness.settle();
    submit(&harness);
    harness.settle();

    let view = dialog(&harness);
    assert_eq!(view.none, Some(copy::offers_no_child_type("CASE")));
    assert_eq!(view.types, vec![]);
    assert_eq!(view.submit, Submit::Unavailable);
    assert_eq!(requests_to(&fake, Call::CreateFields).len(), 2);
    assert_eq!(requests_to(&fake, Call::CreateIssue).len(), 0);
}

fn listed_in_issues(harness: &CoreHarness, key: &str) -> Vec<Option<String>> {
    group_views(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .filter(|row| row.key == key)
        .map(|row| row.epic.map(|chip| chip.key))
        .collect()
}

#[test]
fn issues_lists_the_new_child_once_with_the_epics_chip() {
    for from_a_chip in [true, false] {
        let fake = FakeJira::mockup_world();
        let _ = scenarios::epics_in_case(&fake);
        let (harness, epic) = if from_a_chip {
            let harness = project_open(&fake, "CASE");
            harness.settle();
            let (row, epic) = group_views(&harness)
                .into_iter()
                .flat_map(|group| group.rows)
                .find_map(|row| {
                    let chip = row.epic.filter(|chip| chip.opens)?;
                    Some((row.key, chip.key))
                })
                .unwrap();
            harness.send(Intent::OpenRowEpic {
                row,
                epic: epic.clone(),
            });
            harness.settle();
            (harness, epic)
        } else {
            let harness = epics_open(&fake, "CASE");
            harness.settle();
            let epic = epic_keys(&harness).remove(0);
            choose_epic(&harness, &epic);
            harness.settle();
            (harness, epic)
        };

        create_task(&fake, &harness, SUMMARY);
        if !from_a_chip {
            show(&harness, ViewKind::Issues);
            harness.settle();
        }

        let key = made_once(&fake, "CASE", SUMMARY).key;
        assert!(row_keys(&harness).contains(&key), "{from_a_chip}");
        assert_eq!(
            listed_in_issues(&harness, &key),
            [Some(epic)],
            "{from_a_chip}"
        );
        assert_eq!(requests_to(&fake, Call::CreateIssue).len(), 1);
    }
}

#[test]
fn an_answer_after_thirty_seconds_changes_nothing() {
    let (fake, harness, _) = case_epic();
    let before = child_rows(&harness);
    open_on_task(&fake, &harness);
    type_summary(&harness, SUMMARY);

    assert_a_late_create_changes_nothing(&fake, &harness);

    assert_eq!(child_rows(&harness), before);
}

#[test]
fn a_parent_the_screen_requires_is_filled_by_the_epic() {
    let fake = FakeJira::mockup_world();
    let records = scenarios::child_create_records(&fake);
    let harness = open_epic(&fake, "CHR", &records.required_epic);
    open_ready(&harness);
    harness.send(Intent::ChooseCreateType {
        id: type_id(&fake, "CHR", named("Story")),
    });
    harness.settle_until(|_| dialog(&harness).can_create());
    type_summary(&harness, SUMMARY);
    assert_eq!(dialog(&harness).submit, Submit::Available);

    submit(&harness);
    harness.settle_until(|_| !dialog_open(&harness));

    let issue = made_once(&fake, "CHR", SUMMARY);
    assert_eq!(issue.parent, Some(records.required_epic));
    assert_eq!(issue.issue_type, "Story");
}

fn echoing_token() -> JiraError {
    JiraError::status(500, vec![format!("Rejected {TEST_TOKEN}")])
}

#[test]
fn no_line_toast_or_log_holds_the_token() {
    let log = tempfile::NamedTempFile::new().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(Mutex::new(File::create(log.path()).unwrap()))
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    let (fake, harness, _) = case_epic();
    fake.fail_next(Call::CreateFields, echoing_token());
    new_child(&harness);
    harness.settle_until(|_| dialog(&harness).load_error.is_some());
    harness.send(Intent::RetryCreateRead);
    harness.settle_until(|_| dialog(&harness).can_create());
    harness.send(Intent::ChooseCreateType {
        id: type_id(&fake, "CASE", named("Task")),
    });
    harness.settle_until(|_| dialog(&harness).can_create());
    type_summary(&harness, SUMMARY);
    fake.fail_next(Call::CreateIssue, echoing_token());
    submit(&harness);
    harness.settle_until(|_| dialog(&harness).error.is_some());
    assert_eq!(
        dialog(&harness).error,
        Some(format!(
            "Jira answered 500. Rejected {}",
            copy::TOKEN_HIDDEN
        ))
    );
    fake.fail_next(Call::ReadRow, echoing_token());

    submit(&harness);
    harness.settle_until(|_| !dialog_open(&harness));
    harness.settle();

    let toast = harness.snapshot().message.unwrap();
    assert!(matches!(toast.open, Some(Opens::Child { .. })));
    assert_no_token(&harness);
    let logged = std::fs::read_to_string(log.path()).unwrap();
    assert!(logged.contains("the new child was not read"), "{logged}");
    assert!(!logged.contains(TEST_TOKEN), "{logged}");
}

#[test]
fn a_revoked_token_on_any_child_create_call_returns_to_sign_in() {
    for (call, sent) in [
        (Call::CreateFields, LEVEL_ZERO.len()),
        (Call::CreateIssue, 1),
        (Call::ReadRow, 1),
    ] {
        let fake = FakeJira::mockup_world();
        let _ = scenarios::epics_in_case(&fake);
        let harness = signed_in_to(&fake);
        harness.settle();
        show(&harness, ViewKind::Epics);
        harness.settle();
        let epic = epic_keys(&harness).remove(0);
        choose_epic(&harness, &epic);
        harness.settle();
        if call != Call::CreateFields {
            open_on_task(&fake, &harness);
            type_summary(&harness, SUMMARY);
        }
        fake.clear_requests();
        fake.refuse_next(call, 401);
        if call == Call::CreateFields {
            new_child(&harness);
        } else {
            submit(&harness);
        }
        harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
        harness.settle();

        sign_in_view(&harness);
        let requests = requests_to(&fake, call).len();
        assert!((1..=sent).contains(&requests), "{call:?} {requests}");
        assert_eq!(message_text(&harness), None, "{call:?}");
    }
}
