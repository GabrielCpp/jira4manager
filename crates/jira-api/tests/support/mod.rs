#![allow(dead_code)]

use jira_api::local_jira::{Call, FakeJira};
use jira_api::world::World;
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
