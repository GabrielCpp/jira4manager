use jira_api::fake::FakeJira;

use super::CoreHarness;
use crate::Intent;
use crate::snapshot::ViewKind;

#[must_use]
pub fn epics_open(jira: &FakeJira, project: &str) -> CoreHarness {
    let harness = CoreHarness::builder().jira(jira.clone()).start();
    harness.sign_in();
    harness.send(Intent::SelectProject {
        key: project.to_string(),
    });
    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness
}
