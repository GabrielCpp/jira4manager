#![allow(dead_code)]

use jira_api::fake::world::World;
use jira_api::fake::{Call, FakeJira};
use jira_api::{IssueQuery, ListScope};
use serde_json::Value;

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

pub fn status_names(world: &World, project: &str, type_at: usize) -> Vec<(String, String)> {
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
    world.count(jql).unwrap().body["count"].as_u64().unwrap()
}
