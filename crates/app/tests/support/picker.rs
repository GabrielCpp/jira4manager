use gpui::{Role, TestAppContext};
use jira_api::local_jira::{FakeGroup, FakeJira, Held};
use jira_api::scenario;

use super::Ui;
use super::epics::{await_gone, open_epic};

pub const ADD: &str = "epic-add-existing";
pub const PICKER: &str = "epic-add-existing-picker";
pub const OPTIONS: &str = "epic-add-existing-options";
pub const SEARCH: &str = "epic-add-existing-search";
pub const COUNT: &str = "epic-add-existing-count";
pub const NONE: &str = "epic-add-existing-none";
pub const LOADING: &str = "epic-add-existing-loading";
pub const END: &str = "epic-add-existing-end";
pub const MORE: &str = "epic-add-existing-more";
pub const OPTION: &str = "epic-add-existing-option-";
pub const EPIC: &str = "Claimant portal refresh";
pub const CASE: &str = "CASE";

pub fn option(key: &str) -> String {
    format!("{OPTION}{key}")
}

pub fn large(count: usize) -> (FakeJira, String) {
    let fake = FakeJira::mockup_world();
    scenario::large_candidates(&fake, CASE, EPIC, count);
    let epic = scenario::key_of(&fake, EPIC);
    (fake, epic)
}

pub fn candidate(fake: &FakeJira, at: usize) -> String {
    scenario::key_of(fake, &format!("Candidate {at}"))
}

pub fn open_large(cx: &mut TestAppContext, count: usize) -> (FakeJira, Ui<'_>) {
    let (fake, epic) = large(count);
    let ui = open_epic(cx, &fake, &epic);
    (fake, ui)
}

pub fn hold_page(fake: &FakeJira, page: u32) -> Held {
    fake.hold_group_page(FakeGroup::Candidates, CASE, page)
}

pub fn open_unanswered(ui: &mut Ui<'_>) {
    ui.click(ADD);
    ui.await_has(PICKER);
    ui.settle();
}

pub fn open_read(ui: &mut Ui<'_>) {
    open_unanswered(ui);
    await_gone(ui, LOADING);
}

pub fn listed(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::ListBoxOption)
        .filter_map(|node| node.id.strip_prefix(OPTION).map(str::to_owned))
        .collect()
}

pub fn highlighted(ui: &mut Ui<'_>) -> Option<String> {
    ui.node(OPTIONS)
        .active_descendant
        .and_then(|id| id.strip_prefix(OPTION).map(str::to_owned))
}

pub fn count(ui: &mut Ui<'_>) -> String {
    ui.label(COUNT)
}

pub fn end(ui: &mut Ui<'_>) -> Option<String> {
    ui.find(END).map(|node| node.label)
}

pub fn more(ui: &mut Ui<'_>) -> Option<(String, bool)> {
    ui.find(MORE).map(|node| (node.label, node.pending))
}

pub fn press_more(ui: &mut Ui<'_>) {
    ui.click(MORE);
    ui.settle();
}

pub fn is_closed(ui: &mut Ui<'_>) -> bool {
    ui.find(PICKER).is_none() && listed(ui).is_empty()
}
