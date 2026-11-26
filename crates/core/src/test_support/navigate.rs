use jira_api::fake::FakeJira;
use jira_api::fake::scenarios::{NavigationKeys, navigation_records};

use super::{CoreHarness, project_open};

#[must_use]
pub fn navigation_open(project: &str) -> (FakeJira, NavigationKeys, CoreHarness) {
    let jira = FakeJira::mockup_world();
    let keys = navigation_records(&jira);
    let harness = project_open(&jira, project);
    (jira, keys, harness)
}
