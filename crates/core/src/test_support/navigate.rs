use jira_api::local_jira::FakeJira;
use jira_api::scenario::{NavigationKeys, navigation_records};

use super::{CoreHarness, project_open};

#[must_use]
pub fn navigation_open(project: &str) -> (FakeJira, NavigationKeys, CoreHarness) {
    let jira = FakeJira::mockup_world();
    let keys = navigation_records(&jira);
    let harness = project_open(&jira, project);
    (jira, keys, harness)
}
