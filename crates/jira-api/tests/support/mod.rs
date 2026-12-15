#![allow(dead_code)]

use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use jira_api::world::World;
use jira_api::{IssueQuery, IssueRow, JiraApi, JiraError, ListScope};
use serde_json::Value;

pub fn site(specs: &[&str]) -> FakeJira {
    let fake = FakeJira::mockup_world();
    for spec in specs {
        scenario::apply(&fake, spec).unwrap();
    }
    fake
}

pub fn calls_and_targets(fake: &FakeJira) -> Vec<(Call, String)> {
    fake.requests()
        .into_iter()
        .map(|r| (r.call, r.target))
        .collect()
}

pub fn type_names(types: &Value) -> Vec<&str> {
    types["issueTypes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect()
}

pub fn status_names(world: &mut World, project: &str, type_at: usize) -> Vec<(String, String)> {
    let body = world.project_statuses(project).unwrap().body;
    body[type_at]["statuses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap().to_owned(),
                s["statusCategory"]["key"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

pub fn open_query(project: &str, type_ids: &[&str]) -> IssueQuery {
    let ids: Vec<String> = type_ids.iter().map(|id| (*id).to_owned()).collect();
    issues_query(project, &ids, ListScope::Open)
}

pub fn issues_query(project: &str, type_ids: &[String], scope: ListScope) -> IssueQuery {
    let types = if type_ids.is_empty() {
        String::new()
    } else {
        format!(" AND issuetype in ({})", type_ids.join(", "))
    };
    let category = if scope == ListScope::DoneRecent {
        "statusCategory = Done AND updated >= -30d"
    } else {
        "statusCategory != Done AND statusCategory != \"To Do\""
    };
    IssueQuery::rendered(
        project,
        type_ids,
        scope,
        format!("project = {project}{types} AND {category} ORDER BY priority DESC, updated DESC"),
    )
}

pub fn keys(world: &mut World, jql: &str) -> Vec<String> {
    world.matching_keys(jql).unwrap()
}

pub fn count(world: &World, jql: &str) -> u64 {
    let mut world = world.clone();
    let mut total = 0;
    let mut token: Option<String> = None;
    loop {
        let page = world
            .search(jql, Some(5_000), &[], token.as_deref())
            .unwrap();
        total += page.body["issues"].as_array().map_or(0, Vec::len) as u64;
        token = page.body["nextPageToken"].as_str().map(str::to_owned);
        if token.is_none() {
            return total;
        }
    }
}

pub fn account_ids(page: &Value) -> Vec<String> {
    page.as_array()
        .unwrap()
        .iter()
        .map(|person| person["accountId"].as_str().unwrap().to_owned())
        .collect()
}

pub async fn get_as_manager(app: &axum::Router, uri: &str) -> (axum::http::StatusCode, Value) {
    use base64::Engine;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let token =
        base64::engine::general_purpose::STANDARD.encode("ana.ruiz@acme-labs.test:fake-jira-token");
    let request = axum::http::Request::builder()
        .method("GET")
        .uri(uri)
        .header(axum::http::header::AUTHORIZATION, format!("Basic {token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

pub fn epic_type_id(world: &World) -> String {
    let types = world.creatable_types("CASE", None, None).unwrap().body;
    types["issueTypes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|kind| kind["name"] == "Epic")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub fn assert_no_key_twice(world: &World) {
    let mut all: Vec<String> = world.issues.iter().map(|issue| issue.key.clone()).collect();
    let held = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), held, "a key is held twice");
}

pub async fn chain(fake: &FakeJira, query: &IssueQuery) -> Vec<IssueRow> {
    let mut rows = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let answer = fake.search_page(query, token.as_deref()).await.unwrap();
        rows.extend(answer.issues);
        token = answer.next_page_token;
        if token.is_none() {
            return rows;
        }
    }
}

pub fn failed(error: &JiraError) -> Option<u16> {
    error.status_code()
}

pub async fn first_page_twice(fake: &FakeJira, query: &IssueQuery) -> (Option<u16>, usize) {
    let refused = fake.search_page(query, None).await.unwrap_err();
    let answered = fake.search_page(query, None).await.unwrap();
    (failed(&refused), answered.issues.len())
}
