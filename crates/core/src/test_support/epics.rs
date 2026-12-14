use jira_api::local_jira::FakeJira;

use super::CoreHarness;
use crate::Intent;
use crate::snapshot::{EpicsContent, Screen, Snapshot, ViewKind};

#[must_use]
pub fn project_open(jira: &FakeJira, project: &str) -> CoreHarness {
    let harness = CoreHarness::builder().jira(jira.clone()).start();
    harness.sign_in();
    harness.send(Intent::SelectProject {
        key: project.to_string(),
    });
    harness
}

#[must_use]
pub fn epics_open(jira: &FakeJira, project: &str) -> CoreHarness {
    let harness = project_open(jira, project);
    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness
}

#[must_use]
pub fn epics_listed(snapshot: &Snapshot) -> usize {
    let Screen::Main(main) = &snapshot.screen else {
        return 0;
    };
    match main.epics.as_ref().map(|epics| &epics.content) {
        Some(EpicsContent::Groups { groups, .. }) => {
            groups.iter().map(|group| group.rows.len()).sum()
        }
        _ => 0,
    }
}
