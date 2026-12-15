use j4m_core::Intent;
use j4m_core::snapshot::{Pill, PillList, PillRead, PillView};
use j4m_core::test_support::CoreHarness;
use jira_api::local_jira::{Call, FakeJira};

use super::large::answered;
use super::search;
use super::{after_pause, requests_to, toolbar_view};

pub const PEOPLE: &str = "assignable-people=CASE:120:40";
pub const VALUES: &str = "picker-values=CASE";
pub const PHANTOM: &str = "phantom-epic=CASE:Dead end";

pub fn site(extra: &[&str]) -> (FakeJira, CoreHarness) {
    let mut all = vec![PEOPLE, VALUES];
    all.extend_from_slice(extra);
    search::site(&all)
}

pub fn pill_view(harness: &CoreHarness, pill: Pill) -> PillView {
    toolbar_view(harness)
        .filters
        .pills
        .into_iter()
        .find(|view| view.pill == pill)
        .unwrap_or_else(|| panic!("the toolbar has no {pill:?} pill"))
}

pub fn list_of(harness: &CoreHarness, pill: Pill) -> PillList {
    pill_view(harness, pill)
        .list
        .unwrap_or_else(|| panic!("the {pill:?} list is not open"))
}

pub fn read_of(harness: &CoreHarness, pill: Pill) -> PillRead {
    list_of(harness, pill).read
}

pub fn is_open(harness: &CoreHarness, pill: Pill) -> bool {
    pill_view(harness, pill).open
}

pub fn texts(harness: &CoreHarness, pill: Pill) -> Vec<String> {
    list_of(harness, pill)
        .values
        .into_iter()
        .map(|value| value.text)
        .collect()
}

pub fn ticked_texts(harness: &CoreHarness, pill: Pill) -> Vec<String> {
    list_of(harness, pill)
        .values
        .into_iter()
        .filter(|value| value.ticked)
        .map(|value| value.text)
        .collect()
}

pub fn open_pill(harness: &CoreHarness, pill: Pill) {
    if !is_open(harness, pill) {
        harness.send(Intent::TogglePill { pill });
        harness.settle();
    }
}

pub fn close_pill(harness: &CoreHarness) {
    harness.send(Intent::ClosePill);
    harness.settle();
}

pub fn token_of(harness: &CoreHarness, pill: Pill, text: &str) -> String {
    list_of(harness, pill)
        .values
        .into_iter()
        .find(|value| value.text == text)
        .unwrap_or_else(|| panic!("no value {text:?} in the {pill:?} list"))
        .token
}

pub fn tick_value(harness: &CoreHarness, pill: Pill, text: &str) {
    open_pill(harness, pill);
    let token = token_of(harness, pill, text);
    harness.send(Intent::ToggleValue { pill, token });
}

pub fn reads_of(fake: &FakeJira, call: Call) -> Vec<String> {
    requests_to(fake, call)
        .into_iter()
        .map(|request| request.detail)
        .collect()
}

pub const PICKERS: [Pill; 4] = [Pill::Epic, Pill::Label, Pill::Priority, Pill::Status];

pub fn failure_of(harness: &CoreHarness, pill: Pill) -> String {
    match read_of(harness, pill) {
        PillRead::Failed { reason } => reason,
        other => panic!("expected a failed {pill:?} list, found {other:?}"),
    }
}

pub fn filter_by(harness: &CoreHarness, pill: Pill, text: &str) {
    tick_value(harness, pill, text);
    after_pause(harness);
    answered(harness);
}

pub fn epic_count(fake: &FakeJira) -> usize {
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| issue.project == "CASE" && issue.issue_type == "Epic")
            .count()
    })
}

pub fn add_epics(fake: &FakeJira, open: usize, done: usize) {
    fake.with_world(|world| {
        for (count, status) in [(open, "To Do"), (done, "Done")] {
            for number in 0..count {
                let summary = format!("Bulk {status} {number:03}");
                world.put_issue("CASE", "Epic", &summary, status, "Medium", -60);
            }
        }
    });
}

fn first_pages(fake: &FakeJira, call: Call) -> usize {
    requests_to(fake, call)
        .iter()
        .filter(|request| request.token.is_none())
        .count()
}

pub fn open_sent(fake: &FakeJira) -> usize {
    first_pages(fake, Call::SearchOpen)
}

pub fn done_sent(fake: &FakeJira) -> usize {
    first_pages(fake, Call::Search)
}
