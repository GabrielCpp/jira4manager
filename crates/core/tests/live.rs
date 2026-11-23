#![allow(clippy::unwrap_used)]
#![cfg(feature = "live")]

use j4m_core::JiraConnector;
use j4m_core::adapters::HttpConnector;
use jira_api::{Credentials, LoopbackHttp, Site, Token};
use tokio::runtime::Builder;

fn variable(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set to run the live test"))
}

#[test]
#[ignore = "needs JIRA4MANAGER_SITE, JIRA4MANAGER_EMAIL and JIRA4MANAGER_TOKEN for a real Jira site"]
fn the_real_jira_answers_myself_and_lists_projects() {
    let site = Site::parse(&variable("JIRA4MANAGER_SITE"), LoopbackHttp::Refused).unwrap();
    let credentials = Credentials::new(
        site,
        variable("JIRA4MANAGER_EMAIL"),
        Token::new(variable("JIRA4MANAGER_TOKEN")),
    );
    let api = HttpConnector::new().connect(&credentials);
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let me = runtime.block_on(api.myself()).unwrap();
    assert_ne!(me.account_id, "");
    assert_ne!(me.display_name, "");
    let page = runtime.block_on(api.projects_page(0)).unwrap();
    let keys: Vec<&str> = page
        .values
        .iter()
        .map(|project| project.key.as_str())
        .collect();
    assert_ne!(keys, Vec::<&str>::new());
    assert!(!keys.contains(&""));
}
