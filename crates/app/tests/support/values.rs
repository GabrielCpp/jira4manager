use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;

use super::{Ui, pill_in, value_id, value_nodes};

pub const TIMEOUT: &str = "Jira did not answer in time.";
pub const PROJECT: &str = "Case Platform";
pub const SITE_NAME: &str = "acme-labs";
pub const INTAKE: &str = "CASE-9001 Intake form v3";
pub const ABANDONED: &str = "CASE-9004 Abandoned import Done";
pub const FILTER_BAR: [&str; 8] = [
    "issues-filter-text",
    "issues-type",
    "issues-epic",
    "issues-label",
    "issues-assignee",
    "issues-priority",
    "issues-status",
    "issues-show-done",
];

pub fn site(extra: &[&str]) -> FakeJira {
    let fake = super::people::site();
    for setting in std::iter::once("picker-values=CASE").chain(extra.iter().copied()) {
        scenario::apply(&fake, setting).unwrap();
    }
    fake
}

pub fn part(slug: &str, tail: &str) -> String {
    format!("issues-{slug}-{tail}")
}

pub fn open(ui: &mut Ui<'_>, slug: &str) {
    ui.click(&pill_in("issues", slug));
}

pub fn is_open(ui: &mut Ui<'_>, slug: &str) -> bool {
    ui.has(&part(slug, "options")) || ui.has(&part(slug, "reason"))
}

pub fn names(ui: &mut Ui<'_>, slug: &str) -> Vec<String> {
    value_nodes(ui, slug)
        .into_iter()
        .map(|node| node.label)
        .collect()
}

pub fn tick(ui: &mut Ui<'_>, slug: &str, name: &str) {
    if !ui.has(&part(slug, "options")) {
        open(ui, slug);
    }
    let id = value_id(ui, slug, name);
    ui.click(&id);
}

pub fn highlight(ui: &mut Ui<'_>, slug: &str) -> Option<String> {
    ui.node(&part(slug, "options")).active_descendant
}

pub fn reads(fake: &FakeJira, call: Call) -> usize {
    fake.requests()
        .iter()
        .filter(|request| request.call == call)
        .count()
}

pub fn sentence(what: &str) -> String {
    format!("Jira could not list {what}: {TIMEOUT}")
}

pub fn bulk_epics(fake: &FakeJira, count: usize) {
    fake.with_world(|world| {
        for number in 0..count {
            let summary = format!("Bulk epic {number:03}");
            world.put_issue("CASE", "Epic", &summary, "To Do", "Medium", -60);
        }
    });
}
