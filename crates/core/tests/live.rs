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

fn connect() -> std::sync::Arc<dyn jira_api::JiraApi> {
    let site = Site::parse(&variable("JIRA4MANAGER_SITE"), LoopbackHttp::Refused).unwrap();
    let credentials = Credentials::new(
        site,
        variable("JIRA4MANAGER_EMAIL"),
        Token::new(variable("JIRA4MANAGER_TOKEN")),
    );
    HttpConnector::new().connect(&credentials)
}

#[test]
#[ignore = "creates one issue on the sandbox site named by JIRA4MANAGER_SITE"]
fn the_sandbox_answers_the_create_questions() {
    use std::io::Write as _;

    let project = std::env::var("JIRA4MANAGER_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();

    let types = runtime.block_on(api.creatable_types(&project)).unwrap();
    for kind in &types {
        writeln!(
            report,
            "{project} type {} id={} hierarchyLevel={:?} subtask={}",
            kind.name, kind.id, kind.hierarchy_level, kind.subtask
        )
        .unwrap();
    }
    let task = types
        .iter()
        .find(|kind| kind.hierarchy_level == Some(0) && !kind.subtask)
        .unwrap();
    let boards = runtime.block_on(api.project_boards(&project)).unwrap();
    writeln!(report, "{project} boards {boards:?}").unwrap();
    let statuses = runtime.block_on(api.project_statuses(&project)).unwrap();
    let first = statuses
        .iter()
        .find(|entry| entry.id == task.id)
        .and_then(|entry| entry.statuses.first())
        .unwrap();
    writeln!(
        report,
        "{project} {} first status {}",
        task.name, first.name
    )
    .unwrap();

    let created = runtime
        .block_on(api.create_issue(&jira_api::NewIssue {
            project_key: project.clone(),
            type_id: task.id.clone(),
            summary: "j4m live create check".to_owned(),
            description: adf::from_markdown("Created by the live check"),
            values: Vec::new(),
        }))
        .unwrap();
    let landed = runtime.block_on(api.read_status(&created.key)).unwrap();
    writeln!(
        report,
        "created {} landed in {}",
        created.key, landed.fields.status.name
    )
    .unwrap();
    if boards.first().is_some_and(|board| board.kind == "kanban") {
        assert_eq!(landed.fields.status.name, first.name);
    }
}

#[test]
#[ignore = "reads the create screens of the project named by JIRA4MANAGER_PROJECT and writes nothing"]
fn the_sandbox_create_screens_show_the_rank_key() {
    use std::io::Write as _;

    let project = std::env::var("JIRA4MANAGER_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();
    let types = runtime.block_on(api.creatable_types(&project)).unwrap();
    let mut seen = 0;
    for kind in &types {
        let fields = runtime
            .block_on(api.create_fields(&project, &kind.id))
            .unwrap();
        writeln!(
            report,
            "{project} {} holds {} fields",
            kind.name,
            fields.len()
        )
        .unwrap();
        for field in &fields {
            let custom = field.schema.custom.as_deref().unwrap_or_default();
            if field.name.eq_ignore_ascii_case("rank") || custom.to_lowercase().contains("rank") {
                seen += 1;
                writeln!(
                    report,
                    "{project} {} rank field id={} name={} schema.custom={custom}",
                    kind.name, field.field_id, field.name
                )
                .unwrap();
            }
        }
    }
    writeln!(report, "{project} rank fields seen: {seen}").unwrap();
}
