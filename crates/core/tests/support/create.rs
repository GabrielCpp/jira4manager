use std::time::Duration;

use j4m_core::snapshot::CreateView;
use j4m_core::test_support::{CoreHarness, TEST_TOKEN};
use j4m_core::{Intent, copy};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::world::IssueRec;
use jira_api::{IssueType, JiraApi, JiraError};

use super::{MILLI, main_view, message_text, requests_to};

pub fn dialog(harness: &CoreHarness) -> CreateView {
    main_view(harness)
        .create
        .unwrap_or_else(|| panic!("expected an open dialog"))
}

pub fn open_dialog_labels(harness: &CoreHarness) {
    harness.send(Intent::OpenCreate);
    harness.settle_until(|_| dialog(harness).can_create());
    harness.send(Intent::OpenCreateList {
        id: "labels".to_owned(),
    });
    harness.settle();
}

pub fn choose_create_type(harness: &CoreHarness, name: &str) {
    let chosen = dialog(harness)
        .types
        .into_iter()
        .find(|kind| kind.name == name)
        .unwrap_or_else(|| panic!("the dialog offers no {name} type"));
    harness.send(Intent::ChooseCreateType { id: chosen.id });
}

pub fn type_summary(harness: &CoreHarness, text: &str) {
    harness.send(Intent::SetCreateSummary {
        text: text.to_owned(),
    });
}

pub fn echoing_token() -> JiraError {
    JiraError::status(500, vec![format!("Rejected {TEST_TOKEN}")])
}

pub fn submit_to_an_echoing_refusal(fake: &FakeJira, harness: &CoreHarness) -> Option<String> {
    fake.fail_next(Call::CreateIssue, echoing_token());
    submit(harness);
    harness.settle_until(|_| dialog(harness).error.is_some());
    dialog(harness).error
}

pub fn echo_with_the_token_hidden() -> String {
    let hidden = copy::TOKEN_HIDDEN;
    format!("Jira answered 500. Rejected {hidden}")
}

pub fn assert_a_late_create_changes_nothing(fake: &FakeJira, harness: &CoreHarness) {
    let held = fake.hold(Call::CreateIssue);
    harness.send(Intent::SubmitCreate);
    harness.advance(Duration::from_secs(30) + MILLI);
    harness.settle_until(|_| dialog(harness).can_create());
    let unknown = dialog(harness);

    held.release();
    harness.settle();

    assert_eq!(dialog(harness), unknown);
    assert_eq!(message_text(harness), None);
    assert_eq!(requests_to(fake, Call::ReadRow).len(), 0);
}

pub fn dialog_open(harness: &CoreHarness) -> bool {
    main_view(harness).create.is_some()
}

pub fn submit(harness: &CoreHarness) {
    harness.send(Intent::SubmitCreate);
}

pub fn made(fake: &FakeJira, project: &str, text: &str) -> Vec<IssueRec> {
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| issue.project == project && issue.summary == text)
            .cloned()
            .collect()
    })
}

pub fn made_once(fake: &FakeJira, project: &str, text: &str) -> IssueRec {
    let mut issues = made(fake, project, text);
    assert_eq!(issues.len(), 1, "{project} {text}");
    issues.remove(0)
}

pub fn type_id(fake: &FakeJira, project: &str, wanted: impl Fn(&IssueType) -> bool) -> String {
    futures::executor::block_on(fake.creatable_types(project))
        .unwrap_or_else(|error| panic!("{error}"))
        .into_iter()
        .find(|kind| wanted(kind))
        .unwrap_or_else(|| panic!("expected such a type in {project}"))
        .id
}
