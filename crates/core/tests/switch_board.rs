#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use j4m_core::test_support::{CoreHarness, TEST_EMAIL, TEST_SITE, TEST_TOKEN};
use j4m_core::{Config, View};
use jira_api::fake::FakeJira;

fn remembering(boards: &[(&str, u64)]) -> Config {
    Config {
        site: TEST_SITE.to_owned(),
        email: TEST_EMAIL.to_owned(),
        last_project: None,
        last_view: Some(View::Issues),
        boards: boards
            .iter()
            .map(|(project, id)| ((*project).to_owned(), *id))
            .collect(),
    }
}

fn relaunched(fake: &FakeJira, config: Config) -> CoreHarness {
    let harness = CoreHarness::builder()
        .jira(fake.clone())
        .config(config)
        .stored_token(TEST_TOKEN)
        .start();
    harness.settle();
    harness
}

fn stored_boards(harness: &CoreHarness) -> BTreeMap<String, u64> {
    harness.config.current().unwrap().boards
}

#[test]
fn a_write_after_a_relaunch_keeps_every_remembered_board() {
    let fake = FakeJira::mockup_world();
    let entries = [("CASE", 1), ("MULTI", 5)];

    let harness = relaunched(&fake, remembering(&entries));

    assert!(!harness.config.saves().is_empty(), "the project was saved");
    assert_eq!(stored_boards(&harness), remembering(&entries).boards);
}

#[test]
fn a_sign_in_writes_no_remembered_board() {
    let fake = FakeJira::mockup_world();
    let harness = CoreHarness::builder()
        .jira(fake)
        .config(remembering(&[("MULTI", 5)]))
        .start();
    harness.settle();

    harness.sign_in();
    harness.settle();

    assert_eq!(stored_boards(&harness), BTreeMap::new());
    assert!(
        harness
            .config
            .saves()
            .iter()
            .all(|saved| saved.boards.is_empty())
    );
}
