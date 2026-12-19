use j4m_core::Intent;
use j4m_core::snapshot::{CoreEvent, SettingsView};
use j4m_core::test_support::CoreHarness;
use jira_api::local_jira::FakeJira;
use jira_api::scenario::large_epics;

use super::main_view;

pub fn copy_world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    large_epics(&fake, "CASE", 3, 2);
    fake
}

pub fn settings_pane(harness: &CoreHarness) -> Option<SettingsView> {
    main_view(harness).settings
}

pub fn open_settings(harness: &CoreHarness) {
    harness.send(Intent::OpenSettings);
}

pub fn picks(harness: &CoreHarness) -> usize {
    let events = harness.events();
    events
        .iter()
        .filter(|event| matches!(event, CoreEvent::PickFolder { .. }))
        .count()
}
