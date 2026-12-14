use j4m_core::test_support::CoreHarness;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;

use super::{requests_to, signed_in_to};

pub const SITE: &str = "large-project=CASE:2300:4400";

pub fn site(settings: &[&str]) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    scenario::apply(&fake, SITE).unwrap();
    for setting in settings {
        scenario::apply(&fake, setting).unwrap();
    }
    let harness = signed_in_to(&fake);
    harness.settle();
    (fake, harness)
}

pub fn open_jqls(fake: &FakeJira) -> Vec<String> {
    jqls(fake, Call::SearchOpen)
}

pub fn done_jqls(fake: &FakeJira) -> Vec<String> {
    jqls(fake, Call::Search)
}

fn jqls(fake: &FakeJira, call: Call) -> Vec<String> {
    requests_to(fake, call)
        .into_iter()
        .map(|request| request.detail)
        .collect()
}
