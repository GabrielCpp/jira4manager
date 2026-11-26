use jira_api::fake::FakeJira;
use jira_api::fake::scenarios::{self, CaseEpics};

use super::Ui;

pub fn case_world() -> (FakeJira, CaseEpics) {
    let fake = FakeJira::mockup_world();
    let epics = scenarios::epics_in_case(&fake);
    (fake, epics)
}

pub fn row(key: &str) -> String {
    format!("epic-{key}")
}

pub fn focus_is(ui: &mut Ui<'_>, id: &str) {
    assert_eq!(ui.focused_id().as_deref(), Some(id));
}
