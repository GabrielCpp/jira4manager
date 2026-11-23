use serde_json::Value;

use super::FakeJira;
use super::world::{Offer, generated_project};

const PRIORITY_CYCLE: [&str; 5] = ["Highest", "High", "Medium", "Low", "Lowest"];

pub fn with_open_issues(fake: &FakeJira, project: &str, count: usize) {
    fake.with_world(|world| {
        world.remove_project_issues(project);
        let initial = world.initial_status(project);
        for at in 1..=count {
            let kind = if at % 2 == 1 { "Task" } else { "Story" };
            let priority = PRIORITY_CYCLE[(at - 1) % PRIORITY_CYCLE.len()];
            world.add_issue(
                project,
                kind,
                &format!("Open issue {at}"),
                initial,
                priority,
            );
        }
    });
}

pub fn with_projects(fake: &FakeJira, count: usize) {
    fake.with_world(|world| {
        world.issues.clear();
        world.projects = (1..=count).map(generated_project).collect();
    });
}

pub fn browses_nothing(fake: &FakeJira) {
    fake.with_world(|world| {
        world.projects.clear();
        world.issues.clear();
    });
}

pub fn with_project_without_open_issues(fake: &FakeJira) {
    fake.with_world(|world| {
        world
            .issues
            .retain(|i| i.project != "CASE" || i.status == "Done");
        if world.issues.iter().all(|i| i.project != "CASE") {
            world.add_issue("CASE", "Task", "Remove the legacy exporter", "Done", "Low");
        }
    });
}

pub fn with_duplicate_transitions(fake: &FakeJira, key: &str) {
    fake.with_world(|world| {
        let offers = [("21", "In Progress"), ("31", "In Progress"), ("41", "Done")]
            .iter()
            .map(|(id, target)| Offer {
                id: (*id).to_owned(),
                target: (*target).to_owned(),
            })
            .collect();
        world.offers.insert(key.to_owned(), offers);
    });
}

pub fn with_no_transitions(fake: &FakeJira, key: &str) {
    fake.with_world(|world| {
        world.offers.insert(key.to_owned(), Vec::new());
    });
}

pub fn with_rich_description(fake: &FakeJira, key: &str, document: Value) {
    fake.with_world(|world| {
        if let Some(issue) = world.issue_mut(key) {
            issue.description = Some(document);
        }
    });
}

pub fn with_no_description(fake: &FakeJira, key: &str) {
    fake.with_world(|world| {
        if let Some(issue) = world.issue_mut(key) {
            issue.description = None;
        }
    });
}

pub fn with_transition_screen(fake: &FakeJira) {
    fake.transition_screen("Done");
}
