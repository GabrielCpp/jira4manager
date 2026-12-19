#![allow(clippy::unwrap_used)]

use std::io;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jira_api::{
    AllowedValue, AssignableIn, BacklogSearch, BoardColumn, BoardIssueQuery, CardList, Credentials,
    EPIC_ROW_FIELDS, FieldError, HttpJira, IssueEdit, IssueQuery, JiraApi, JiraError, LabelPage,
    LoopbackHttp, MEMBERSHIP_FIELDS, NoSuchHost, PortScope, PriorityPage, ROW_FIELDS, SectionList,
    SectionQuery, Site, SprintStates, Token, client_resolving_with, default_client,
};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use serde_json::{Value, json};
use wiremock::matchers::{body_json, header, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use support::open_query;

mod support;

const TOKEN: &str = "tok-SECRET-9f3a";
const EMAIL: &str = "ana.ruiz@acme-labs.test";

fn fixture(name: &str) -> Value {
    let file = format!("{}/fixtures/jira/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

fn raw_answer(status: u16, name: &str) -> ResponseTemplate {
    let file = format!("{}/fixtures/jira/{name}", env!("CARGO_MANIFEST_DIR"));
    ResponseTemplate::new(status)
        .insert_header("content-type", "application/json")
        .set_body_string(std::fs::read_to_string(file).unwrap())
}

fn basic() -> String {
    format!("Basic {}", STANDARD.encode(format!("{EMAIL}:{TOKEN}")))
}

fn client_for(server: &MockServer) -> HttpJira {
    let site = Site::parse(&server.uri(), LoopbackHttp::Allowed).unwrap();
    HttpJira::new(
        Credentials::new(site, EMAIL, Token::new(TOKEN)),
        default_client(),
    )
}

fn json_answer(name: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(fixture(name))
}

async fn count(server: &MockServer) -> usize {
    server.received_requests().await.unwrap().len()
}

#[tokio::test]
async fn myself_sends_basic_auth_and_accept_json() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/myself"))
        .and(header("authorization", basic().as_str()))
        .and(header("accept", "application/json"))
        .respond_with(json_answer("session/myself.json"))
        .expect(1)
        .mount(&server)
        .await;

    let me = client_for(&server).myself().await.unwrap();

    assert_eq!(me.account_id, "5b10ac8d82e05b22cc7d4ef5");
    assert_eq!(me.display_name, "Ana Ruiz");
}

#[tokio::test]
async fn projects_page_asks_by_name_with_the_offset() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/project/search"))
        .and(query_param("startAt", "0"))
        .and(query_param("maxResults", "100"))
        .and(query_param("orderBy", "name"))
        .respond_with(json_answer("session/projects-page-1.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/project/search"))
        .and(query_param("startAt", "2"))
        .respond_with(json_answer("session/projects-page-2.json"))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);

    let first = jira.projects_page(0).await.unwrap();
    let second = jira.projects_page(2).await.unwrap();

    assert_eq!(first.is_last, Some(false));
    assert_eq!(first.values[0].key, "CASE");
    assert_eq!(first.values[1].name, "Case Portal");
    assert_eq!(second.is_last, Some(true));
    assert_eq!(second.values[0].key, "OPS");
}

#[tokio::test]
async fn projects_page_sends_only_the_offset_the_page_size_and_the_order() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/project/search"))
        .respond_with(json_answer("session/projects-page-2.json"))
        .mount(&server)
        .await;

    client_for(&server).projects_page(200).await.unwrap();

    let requests = server.received_requests().await.unwrap();
    let mut query: Vec<(String, String)> = requests[0]
        .url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    query.sort();
    assert_eq!(
        query,
        [
            ("maxResults".to_string(), "100".to_string()),
            ("orderBy".to_string(), "name".to_string()),
            ("startAt".to_string(), "200".to_string()),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn projects_page_a_429_that_stays_is_returned_as_a_429() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/project/search"))
        .respond_with(rate_limited())
        .mount(&server)
        .await;

    let error = client_for(&server).projects_page(0).await.unwrap_err();

    assert_eq!(error.status_code(), Some(429));
}

#[tokio::test]
async fn creatable_types_reads_createmeta_and_the_hierarchy_level() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes"))
        .respond_with(json_answer("configuration/createmeta-issuetypes.json"))
        .expect(1)
        .mount(&server)
        .await;

    let types = client_for(&server).creatable_types("CASE").await.unwrap();

    let levels: Vec<_> = types
        .iter()
        .map(|t| (t.name.as_str(), t.hierarchy_level))
        .collect();
    assert_eq!(
        levels,
        [
            ("Bug", Some(0)),
            ("Story", Some(0)),
            ("Task", Some(0)),
            ("Epic", Some(1))
        ]
    );
}

#[tokio::test]
async fn creatable_types_follows_every_page_until_the_total() {
    let server = MockServer::start().await;
    let kind = |id: &str, name: &str| json!({"id": id, "name": name, "hierarchyLevel": 0});
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes"))
        .and(query_param("startAt", "0"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "issueTypes": [kind("1", "Bug"), kind("2", "Story")],
            "startAt": 0,
            "maxResults": 2,
            "total": 3,
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes"))
        .and(query_param("startAt", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "issueTypes": [kind("3", "Task")],
            "startAt": 2,
            "maxResults": 2,
            "total": 3,
        })))
        .expect(1)
        .mount(&server)
        .await;

    let types = client_for(&server).creatable_types("CASE").await.unwrap();

    let names: Vec<_> = types.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Bug", "Story", "Task"]);
    assert_eq!(count(&server).await, 2);
}

#[tokio::test]
async fn creatable_types_without_a_total_stops_at_a_short_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "issueTypes": [{"id": "1", "name": "Bug"}],
            "startAt": 0,
            "maxResults": 50,
        })))
        .expect(1)
        .mount(&server)
        .await;

    let types = client_for(&server).creatable_types("CASE").await.unwrap();

    assert_eq!(types.len(), 1);
    assert_eq!(count(&server).await, 1);
}

#[tokio::test]
async fn search_page_posts_the_open_issues_jql() {
    let server = MockServer::start().await;
    let expected = json!({
        "jql": "project = CASE AND issuetype in (10004, 10005, 10006) AND statusCategory != Done AND statusCategory != \"To Do\" ORDER BY priority DESC, updated DESC",
        "maxResults": 100,
        "fields": ["summary", "status", "issuetype", "priority", "assignee", "parent", "labels", "updated"],
    });
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .and(header("authorization", basic().as_str()))
        .and(header("accept", "application/json"))
        .and(body_json(expected))
        .respond_with(json_answer("issues/search-first-page.json"))
        .expect(1)
        .mount(&server)
        .await;
    let query = open_query("CASE", &["10004", "10005", "10006"]);

    let page = client_for(&server).search_page(&query, None).await.unwrap();

    assert!(page.continues());
    assert_eq!(page.issues[0].key, "CASE-3");
    assert_eq!(
        page.issues[0].fields.priority.as_ref().unwrap().name,
        "High"
    );
    assert_eq!(page.issues[1].fields.parent.as_ref().unwrap().key, "CASE-1");
    assert_eq!(
        page.issues[1]
            .fields
            .assignee
            .as_ref()
            .unwrap()
            .display_name,
        "Ana Ruiz"
    );
}

#[tokio::test]
async fn search_page_reads_the_parents_summary_and_status_category_when_jira_sends_them() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .respond_with(json_answer("issues/search-epic-parent.json"))
        .mount(&server)
        .await;
    let query = open_query("CASE", &[]);

    let page = client_for(&server).search_page(&query, None).await.unwrap();

    let parent = page.issues[0].fields.parent.as_ref().unwrap();
    assert_eq!(parent.key, "CASE-1");
    assert_eq!(parent.fields.as_ref().unwrap().summary, "Case intake");
    assert_eq!(category_of(parent), Some("indeterminate"));
    let retired = page.issues[1].fields.parent.as_ref().unwrap();
    assert_eq!(retired.key, "CASE-2");
    assert_eq!(category_of(retired), Some("done"));
}

fn category_of(parent: &jira_api::ParentRef) -> Option<&str> {
    parent
        .fields
        .as_ref()?
        .status
        .as_ref()?
        .status_category
        .as_ref()
        .map(|category| category.key.as_str())
}

#[tokio::test]
async fn search_page_keeps_a_parent_without_fields_as_its_key_alone() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .respond_with(json_answer("issues/search-first-page.json"))
        .mount(&server)
        .await;
    let query = open_query("CASE", &[]);

    let page = client_for(&server).search_page(&query, None).await.unwrap();

    let parent = page.issues[1].fields.parent.as_ref().unwrap();
    assert_eq!(parent.key, "CASE-1");
    assert_eq!(parent.fields, None);
}

#[tokio::test]
async fn search_page_an_empty_last_page_does_not_continue() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .respond_with(json_answer("issues/search-empty.json"))
        .mount(&server)
        .await;
    let query = open_query("OPS", &["1"]);

    let page = client_for(&server).search_page(&query, None).await.unwrap();

    assert_eq!(page.issues.len(), 0);
    assert!(!page.continues());
}

#[tokio::test]
async fn read_issue_asks_for_every_field_with_the_expansions() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .and(query_param("fields", "*all"))
        .and(query_param("expand", "names,schema,editmeta"))
        .respond_with(json_answer("issues/read-issue.json"))
        .expect(1)
        .mount(&server)
        .await;

    let issue = client_for(&server).read_issue("CASE-3").await.unwrap();

    assert_eq!(issue.fields.status.name, "To Do");
    assert_eq!(issue.fields.description.unwrap()["type"], "doc");
}

#[tokio::test]
async fn read_issue_decodes_the_edit_screen_in_the_order_jira_keyed_it() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/SCRUM-2"))
        .respond_with(json_answer("issues/read-issue-editmeta-sandbox.json"))
        .mount(&server)
        .await;

    let issue = client_for(&server).read_issue("SCRUM-2").await.unwrap();

    let ids: Vec<&str> = issue
        .editmeta
        .fields
        .iter()
        .map(|field| field.id.as_str())
        .collect();
    assert_eq!(
        ids[..6],
        [
            "summary",
            "issuerestriction",
            "issuetype",
            "parent",
            "description",
            "customfield_10020"
        ]
    );
    let sprint = issue
        .editmeta
        .fields
        .iter()
        .find(|field| field.id == "customfield_10020")
        .unwrap();
    assert_eq!(sprint.name, "Sprint");
    assert_eq!(
        sprint.schema.custom.as_deref(),
        Some("com.pyxis.greenhopper.jira:gh-sprint")
    );
    assert_eq!(
        issue.names.get("priority"),
        Some(&Some("Priorité".to_owned()))
    );
    assert_eq!(issue.names.get("parent"), None);
    assert_eq!(issue.fields.values["duedate"], json!("2026-12-03"));
    assert_eq!(issue.fields.values["labels"], json!([]));
    assert!(issue.fields.values.contains_key("customfield_10020"));
}

#[tokio::test]
async fn read_issue_keeps_the_choices_and_the_operations_of_each_edit_field() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/SCRUM-2"))
        .respond_with(json_answer("issues/read-issue-editmeta-sandbox.json"))
        .mount(&server)
        .await;

    let issue = client_for(&server).read_issue("SCRUM-2").await.unwrap();

    let field = |id: &str| {
        issue
            .editmeta
            .fields
            .iter()
            .find(|field| field.id == id)
            .unwrap()
    };
    let labels: Vec<&str> = field("priority")
        .allowed_values
        .iter()
        .map(AllowedValue::label)
        .collect();
    assert_eq!(labels.len(), 5);
    assert_eq!(
        field("customfield_10021").operations,
        ["add", "set", "remove"]
    );
    assert_eq!(field("assignee").allowed_values, vec![]);
    assert_eq!(field("assignee").operations, ["set"]);
    assert_eq!(field("issuetype").operations, Vec::<String>::new());
}

#[tokio::test]
async fn each_property_edit_is_one_field_or_one_operation() {
    let cases = [
        (
            IssueEdit::field("priority", json!({"id": "2"})),
            json!({"fields": {"priority": {"id": "2"}}}),
        ),
        (
            IssueEdit::field("assignee", Value::Null),
            json!({"fields": {"assignee": null}}),
        ),
        (
            IssueEdit::add_label("bug"),
            json!({"update": {"labels": [{"add": "bug"}]}}),
        ),
        (
            IssueEdit::remove_label("triaged"),
            json!({"update": {"labels": [{"remove": "triaged"}]}}),
        ),
        (
            IssueEdit::field("parent", Value::Null),
            json!({"fields": {"parent": null}}),
        ),
    ];
    for (edit, body) in cases {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/rest/api/3/issue/CASE-3"))
            .and(body_json(body.clone()))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;

        let edited = client_for(&server).edit_issue("CASE-3", &edit).await;

        assert_eq!(edited, Ok(()), "{body}");
        let seen = server.received_requests().await.unwrap();
        assert_eq!(seen[0].url.query(), None);
    }
}

#[tokio::test]
async fn read_issue_decodes_another_key_order_in_that_order() {
    let server = MockServer::start().await;
    let mut body = fixture("issues/read-issue-editmeta-sandbox.json");
    let fields = body["editmeta"]["fields"].as_object().unwrap().clone();
    let reversed: serde_json::Map<String, Value> = fields.into_iter().rev().collect();
    body["editmeta"]["fields"] = Value::Object(reversed);
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/SCRUM-2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(&server)
        .await;

    let issue = client_for(&server).read_issue("SCRUM-2").await.unwrap();

    assert_eq!(issue.editmeta.fields[0].id, "assignee");
    assert_eq!(issue.editmeta.fields.last().unwrap().id, "summary");
}

#[tokio::test(start_paused = true)]
async fn read_issue_a_429_is_sent_once_and_returned_with_its_wait() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2"))
        .mount(&server)
        .await;

    let error = client_for(&server).read_issue("CASE-3").await.unwrap_err();

    assert_eq!(error, JiraError::rate_limited(Some(2)));
    assert_eq!(count(&server).await, 1);
}

#[tokio::test]
async fn move_offer_is_sent_once_on_a_429_while_the_picker_read_asks_again() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-1/transitions"))
        .and(query_param("expand", "transitions.fields"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .mount(&server)
        .await;
    let client = client_for(&server);

    let error = client.move_offer("CASE-1").await.unwrap_err();

    assert_eq!(error, JiraError::rate_limited(Some(0)));
    assert_eq!(count(&server).await, 1);
    client.transitions("CASE-1").await.unwrap_err();
    assert_eq!(count(&server).await, 5);
}

#[tokio::test]
async fn read_issue_a_null_description_decodes_as_none() {
    let server = MockServer::start().await;
    let mut body = fixture("issues/read-issue.json");
    body["fields"]["description"] = Value::Null;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-4"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(&server)
        .await;

    let issue = client_for(&server).read_issue("CASE-4").await.unwrap();

    assert!(issue.fields.description.is_none());
}

#[tokio::test]
async fn read_status_asks_only_for_status_and_updated() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .and(query_param("fields", "status,updated"))
        .respond_with(json_answer("issues/read-status.json"))
        .expect(1)
        .mount(&server)
        .await;

    let status = client_for(&server).read_status("CASE-3").await.unwrap();

    assert_eq!(status.fields.status.name, "In Progress");
    assert_eq!(status.fields.updated, "2026-11-22T10:05:00.000+0000");
}

#[tokio::test]
async fn edit_issue_sends_the_summary_alone_with_no_query() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .and(header("authorization", basic().as_str()))
        .and(header("accept", "application/json"))
        .and(header("content-type", "application/json"))
        .and(body_json(json!({"fields": {"summary": "Fix login page"}})))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let edited = client_for(&server)
        .edit_issue("CASE-3", &IssueEdit::summary("Fix login page"))
        .await;

    assert_eq!(edited, Ok(()));
    let seen = server.received_requests().await.unwrap();
    assert_eq!(seen[0].url.query(), None);
}

async fn edit_answered(answer: ResponseTemplate) -> (JiraError, usize) {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .respond_with(answer)
        .mount(&server)
        .await;

    let error = client_for(&server)
        .edit_issue("CASE-3", &IssueEdit::summary("Fix login page"))
        .await
        .unwrap_err();

    (error, count(&server).await)
}

#[tokio::test]
async fn edit_issue_confirms_only_a_204_and_sends_each_answer_once() {
    let too_long = "Summary must be less than 255 characters.";
    let gone = "Issue does not exist or you do not have permission to see it.";
    let cases = [
        (
            ResponseTemplate::new(200).set_body_json(json!({})),
            JiraError::status(200, Vec::new()),
        ),
        (
            ResponseTemplate::new(302).insert_header("location", "/elsewhere"),
            JiraError::status(302, Vec::new()),
        ),
        (
            ResponseTemplate::new(400)
                .set_body_json(json!({"errorMessages": [], "errors": {"summary": too_long}})),
            JiraError::Status {
                code: 400,
                messages: Vec::new(),
                fields: vec![FieldError {
                    id: "summary".to_owned(),
                    text: too_long.to_owned(),
                }],
            },
        ),
        (
            ResponseTemplate::new(404)
                .set_body_json(json!({"errorMessages": [gone], "errors": {}})),
            JiraError::status(404, vec![gone.to_owned()]),
        ),
        (
            ResponseTemplate::new(500).set_body_string("<html>broken</html>"),
            JiraError::Plain {
                code: 500,
                line: "<html>broken</html>".to_owned(),
            },
        ),
        (
            ResponseTemplate::new(400).set_body_json(json!({})),
            JiraError::status(400, Vec::new()),
        ),
        (
            ResponseTemplate::new(429).insert_header("Retry-After", "3"),
            JiraError::rate_limited(Some(3)),
        ),
    ];

    for (answer, expected) in cases {
        assert_eq!(edit_answered(answer).await, (expected, 1));
    }
}

#[tokio::test]
async fn read_summary_asks_for_summary_and_updated_and_reads_a_missing_summary_as_none() {
    let server = MockServer::start().await;
    let updated = "2026-11-24T10:00:00.000+0000";
    for body in [
        json!({"key": "CASE-3", "fields": {"summary": "Fix login page", "updated": updated}}),
        json!({"key": "CASE-3", "fields": {"updated": updated}}),
    ] {
        Mock::given(method("GET"))
            .and(path("/rest/api/3/issue/CASE-3"))
            .and(query_param("fields", "summary,updated"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    let jira = client_for(&server);

    let full = jira.read_summary("CASE-3").await.unwrap();
    let bare = jira.read_summary("CASE-3").await.unwrap();

    assert_eq!(full.fields.summary.as_deref(), Some("Fix login page"));
    assert_eq!(full.fields.updated, updated);
    assert_eq!(bare.fields.summary, None);
    let seen = server.received_requests().await.unwrap();
    assert_eq!(seen[0].url.query(), Some("fields=summary%2Cupdated"));
}

#[tokio::test(start_paused = true)]
async fn read_summary_a_429_is_sent_once_and_returned_with_its_wait() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2"))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .read_summary("CASE-3")
        .await
        .unwrap_err();

    assert_eq!(error, JiraError::rate_limited(Some(2)));
    assert_eq!(count(&server).await, 1);
}

#[tokio::test]
async fn read_row_asks_for_the_epic_row_fields_and_decodes_the_row() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/SCRUM-18"))
        .and(query_param("fields", "summary,status,assignee,updated"))
        .respond_with(json_answer("issues/read-epic-row.json"))
        .expect(1)
        .mount(&server)
        .await;

    let row = client_for(&server)
        .read_row("SCRUM-18", &EPIC_ROW_FIELDS)
        .await
        .unwrap();

    assert_eq!(row.key, "SCRUM-18");
    assert_eq!(row.fields.summary, "j4m live parent");
    assert_eq!(row.fields.status.name, "À faire");
    assert_eq!(row.fields.assignee, None);
    assert!(row.fields.updated_at().is_some());
}

#[tokio::test]
async fn read_row_asks_for_the_issue_row_fields_and_decodes_the_parent_and_the_type() {
    let server = MockServer::start().await;
    let captured = fixture("issues/search-first-page.json")["issues"][1].clone();
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-2"))
        .and(query_param(
            "fields",
            "summary,status,issuetype,priority,assignee,parent,labels,updated",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(captured))
        .expect(1)
        .mount(&server)
        .await;

    let row = client_for(&server)
        .read_row("CASE-2", &ROW_FIELDS)
        .await
        .unwrap();

    assert_eq!(row.key, "CASE-2");
    assert!(row.fields.parent.is_some(), "{row:?}");
    assert!(row.fields.issuetype.is_some(), "{row:?}");
    assert!(row.fields.assignee.is_some(), "{row:?}");
}

#[tokio::test]
async fn the_palette_search_posts_its_size_and_the_row_fields_with_the_project() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .and(body_json(json!({
            "jql": "project = CASE AND text ~ \"export\" AND text ~ \"tim*\" ORDER BY updated DESC",
            "maxResults": 20,
            "fields": [
                "summary", "status", "issuetype", "priority", "assignee", "parent", "labels",
                "updated", "project"
            ],
        })))
        .respond_with(json_answer("issues/search-first-page.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client_for(&server)
        .search_jql(
            "project = CASE AND text ~ \"export\" AND text ~ \"tim*\" ORDER BY updated DESC",
            &jira_api::LOOKUP_FIELDS,
            jira_api::GO_TO_ISSUE_LIMIT,
            None,
        )
        .await
        .unwrap();

    assert_eq!(page.issues.len(), 2);
}

#[tokio::test]
async fn the_candidate_search_posts_its_jql_fields_size_and_page_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .and(body_json(json!({
            "jql": "project = CASE AND issuetype in (10004, 10005, 10006) AND statusCategory != Done ORDER BY key ASC",
            "maxResults": 100,
            "fields": ["summary", "status", "issuetype", "assignee", "parent", "labels", "updated"],
            "nextPageToken": "Ci0xMDAwMw==",
        })))
        .respond_with(json_answer("issues/search-first-page.json"))
        .expect(1)
        .mount(&server)
        .await;
    let ids = ["10004", "10005", "10006"].map(str::to_owned);
    let query = IssueQuery::new("CASE", &ids, PortScope::Candidates);

    let page = client_for(&server)
        .search_page(&query, Some("Ci0xMDAwMw=="))
        .await
        .unwrap();

    assert_eq!(page.issues.len(), 2);
    assert_eq!(page.issues[0].fields.parent, None);
    assert_eq!(page.issues[0].fields.labels, ["j4m-first"]);
    assert_eq!(page.issues[1].fields.parent.as_ref().unwrap().key, "CASE-1");
}

#[tokio::test]
async fn a_parent_clear_sends_a_null_parent_alone_in_both_project_styles() {
    for child in ["CASE-12", "CASE1-7"] {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path(format!("/rest/api/3/issue/{child}")))
            .and(body_json(json!({"fields": {"parent": null}})))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;

        let sent = client_for(&server)
            .edit_issue(child, &IssueEdit::clear_parent())
            .await;

        assert_eq!(sent, Ok(()), "{child}");
        let seen = server.received_requests().await.unwrap();
        assert_eq!(seen.len(), 1, "{child}");
        assert_eq!(seen[0].url.query(), None);
        assert_eq!(
            std::str::from_utf8(&seen[0].body).unwrap(),
            r#"{"fields":{"parent":null}}"#
        );
    }
}

#[tokio::test]
async fn a_refused_parent_clear_keeps_the_messages_and_the_field_errors() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/rest/api/3/issue/CASE-12"))
        .respond_with(ResponseTemplate::new(400).set_body_raw(
            include_str!("../fixtures/jira/errors/create-refused.json"),
            "application/json",
        ))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .edit_issue("CASE-12", &IssueEdit::clear_parent())
        .await
        .unwrap_err();

    let JiraError::Status {
        code,
        messages,
        fields,
    } = error
    else {
        panic!("expected a status error, got {error:?}");
    };
    assert_eq!(code, 400);
    assert_eq!(messages, ["The request could not be completed."]);
    assert_eq!(
        fields
            .iter()
            .map(|field| field.id.as_str())
            .collect::<Vec<_>>(),
        ["customfield_10050", "summary"]
    );
}

#[tokio::test]
async fn the_read_after_a_clear_asks_parent_and_updated() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .and(query_param("fields", "parent,updated"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            include_str!("../fixtures/jira/issues/read-issue.json"),
            "application/json",
        ))
        .expect(1)
        .mount(&server)
        .await;

    let read = client_for(&server)
        .read_content("CASE-3", &["parent"])
        .await
        .unwrap();

    assert_eq!(read.key, "CASE-3");
    assert_eq!(read.fields.get("parent"), None);
}

#[tokio::test]
async fn a_parent_set_sends_the_parent_key_alone_in_both_project_styles() {
    for (child, epic) in [("CASE-12", "CASE-100"), ("CASE1-7", "CASE1-3")] {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path(format!("/rest/api/3/issue/{child}")))
            .and(body_json(json!({"fields": {"parent": {"key": epic}}})))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;

        let sent = client_for(&server)
            .edit_issue(child, &IssueEdit::set_parent(epic))
            .await;

        assert_eq!(sent, Ok(()), "{child}");
        let seen = server.received_requests().await.unwrap();
        assert_eq!(seen.len(), 1, "{child}");
        assert_eq!(seen[0].url.query(), None);
    }
}

#[tokio::test]
async fn the_membership_read_asks_for_the_parent_status_and_updated() {
    let server = MockServer::start().await;
    let captured = fixture("issues/search-first-page.json")["issues"][1].clone();
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-2"))
        .and(query_param("fields", "parent,status,updated"))
        .respond_with(ResponseTemplate::new(200).set_body_json(captured))
        .expect(1)
        .mount(&server)
        .await;

    let row = client_for(&server)
        .read_row("CASE-2", &MEMBERSHIP_FIELDS)
        .await
        .unwrap();

    assert_eq!(row.fields.parent.unwrap().key, "CASE-1");
    assert_eq!(row.fields.status.name, "In Progress");
    assert_ne!(row.fields.updated, "");
}

#[tokio::test]
async fn create_issue_a_201_with_no_key_is_a_plain_answer_under_its_code() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue"))
        .respond_with(ResponseTemplate::new(201).set_body_string("{}"))
        .expect(1)
        .mount(&server)
        .await;

    let error = client_for(&server)
        .create_issue(&new_issue())
        .await
        .unwrap_err();

    assert_eq!(
        error,
        JiraError::Plain {
            code: 201,
            line: "{}".to_owned()
        }
    );
}

#[tokio::test]
async fn transitions_lists_each_with_its_target_and_screen_flag() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-3/transitions"))
        .and(query_param("expand", "transitions.fields"))
        .respond_with(json_answer("issues/transitions.json"))
        .expect(1)
        .mount(&server)
        .await;

    let all = client_for(&server).transitions("CASE-3").await.unwrap();

    let seen: Vec<_> = all
        .iter()
        .map(|t| {
            (
                t.id.as_str(),
                t.to.name.as_str(),
                t.has_screen,
                t.is_available,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("21", "In Progress", false, true),
            ("31", "Done", false, true),
            ("41", "Blocked", true, false)
        ]
    );
}

#[tokio::test]
async fn transitions_decode_the_screen_fields_in_screen_order() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-3/transitions"))
        .and(query_param("expand", "transitions.fields"))
        .respond_with(raw_answer(200, "issues/transitions-fields.json"))
        .expect(1)
        .mount(&server)
        .await;

    let all = client_for(&server).transitions("CASE-3").await.unwrap();

    let to_fill: Vec<Vec<(&str, &str)>> = all
        .iter()
        .map(|t| {
            t.fields
                .iter()
                .filter(|f| f.blocks())
                .map(|f| (f.id.as_str(), f.name.as_str()))
                .collect()
        })
        .collect();
    assert_eq!(
        to_fill,
        [
            vec![],
            vec![("resolution", "Resolution")],
            vec![
                ("customfield_10020", "Sprint"),
                ("components", "Components")
            ]
        ]
    );
    let optional = &all[2].fields[1];
    assert_eq!(
        (optional.id.as_str(), optional.required),
        ("assignee", false)
    );
    assert!(all[2].fields[2].has_default_value);
    assert_eq!(all[0].fields.len(), 0);
}

#[tokio::test]
async fn run_transition_a_400_carries_each_field_error_in_body_order() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue/CASE-3/transitions"))
        .respond_with(raw_answer(400, "errors/transition-field-error.json"))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .run_transition("CASE-3", "31")
        .await
        .unwrap_err();

    let JiraError::Status {
        code: 400, fields, ..
    } = error
    else {
        panic!("expected a 400 status");
    };
    let seen: Vec<_> = fields
        .iter()
        .map(|f| (f.id.as_str(), f.text.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("resolution", "Resolution is required."),
            ("customfield_10020", "Sprint is required.")
        ]
    );
}

#[tokio::test]
async fn run_transition_posts_the_id_and_accepts_204() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue/CASE-3/transitions"))
        .and(header("authorization", basic().as_str()))
        .and(body_json(json!({"transition": {"id": "21"}})))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    client_for(&server)
        .run_transition("CASE-3", "21")
        .await
        .unwrap();
}

#[tokio::test]
async fn run_transition_takes_only_a_204_as_accepted_and_sends_once() {
    for code in [200, 202] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/rest/api/3/issue/CASE-3/transitions"))
            .respond_with(ResponseTemplate::new(code).set_body_json(json!({})))
            .mount(&server)
            .await;

        let error = client_for(&server)
            .run_transition("CASE-3", "21")
            .await
            .unwrap_err();

        assert_eq!(
            (error, count(&server).await),
            (JiraError::status(code, Vec::new()), 1)
        );
    }
}

#[tokio::test]
async fn run_transition_a_refusal_carries_jiras_message() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue/CASE-3/transitions"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(fixture("errors/transition-refused.json")),
        )
        .mount(&server)
        .await;

    let error = client_for(&server)
        .run_transition("CASE-3", "99")
        .await
        .unwrap_err();

    assert_eq!(
        error,
        JiraError::status(
            400,
            vec!["Transition id '99' is not valid for this issue.".into()]
        )
    );
}

#[tokio::test]
async fn myself_a_401_with_an_empty_body_is_a_status_without_messages() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/myself"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let error = client_for(&server).myself().await.unwrap_err();

    assert_eq!(error, JiraError::status(401, vec![]));
    assert_eq!(error.status_code(), Some(401));
}

#[tokio::test]
async fn myself_a_closed_port_is_unreachable() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let site = Site::parse(&format!("http://127.0.0.1:{port}"), LoopbackHttp::Allowed).unwrap();
    let jira = HttpJira::new(
        Credentials::new(site, EMAIL, Token::new(TOKEN)),
        default_client(),
    );

    let error = jira.myself().await.unwrap_err();

    assert_eq!(error, JiraError::Unreachable);
}

async fn myself_answered_with(answer: ResponseTemplate) -> Result<jira_api::Myself, JiraError> {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/myself"))
        .respond_with(answer)
        .mount(&server)
        .await;
    let outcome = client_for(&server).myself().await;
    assert_eq!(count(&server).await, 1);
    outcome
}

#[tokio::test]
async fn myself_a_body_that_is_not_a_jira_account_is_a_decode_error() {
    let answers = [
        ResponseTemplate::new(200).set_body_string("<html>not json</html>"),
        ResponseTemplate::new(200),
        ResponseTemplate::new(200).set_body_json(json!([])),
        ResponseTemplate::new(200).set_body_json(json!({"accountId": "x"})),
        ResponseTemplate::new(200).set_body_json(json!({"displayName": "Ana"})),
        ResponseTemplate::new(200).set_body_json(json!({"accountId": 5, "displayName": "Ana"})),
        ResponseTemplate::new(200).set_body_json(json!({"accountId": "x", "displayName": null})),
    ];
    for answer in answers {
        let error = myself_answered_with(answer).await.unwrap_err();

        assert!(matches!(error, JiraError::Decode(_)), "{error:?}");
    }
}

#[tokio::test]
async fn myself_a_404_is_a_status_without_messages() {
    let error = myself_answered_with(ResponseTemplate::new(404))
        .await
        .unwrap_err();

    assert_eq!(error, JiraError::status(404, vec![]));
}

#[tokio::test]
async fn myself_any_status_but_200_is_returned_with_its_code() {
    for code in [
        201, 202, 204, 206, 301, 302, 303, 307, 308, 400, 401, 402, 403, 404, 408, 418, 429, 500,
        502, 503, 504,
    ] {
        let answer = ResponseTemplate::new(code).set_body_json(fixture("session/myself.json"));

        let error = myself_answered_with(answer).await.unwrap_err();

        assert_eq!(error.status_code(), Some(code), "{code}");
    }
}

#[tokio::test]
async fn myself_a_429_is_returned_at_once_even_with_a_retry_after() {
    let error = myself_answered_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .await
        .unwrap_err();

    assert_eq!(error.status_code(), Some(429));
}

#[tokio::test]
async fn myself_a_redirect_is_not_followed() {
    let elsewhere = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(json_answer("session/myself.json"))
        .mount(&elsewhere)
        .await;
    let target = format!("{}/rest/api/3/myself", elsewhere.uri());
    for code in [301, 302, 303, 307, 308] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/rest/api/3/myself"))
            .respond_with(ResponseTemplate::new(code).insert_header("Location", target.as_str()))
            .mount(&server)
            .await;

        let error = client_for(&server).myself().await.unwrap_err();

        assert_eq!(error.status_code(), Some(code), "{code}");
        assert_eq!(count(&server).await, 1);
    }
    assert_eq!(count(&elsewhere).await, 0);
}

#[tokio::test]
async fn a_redirect_on_any_other_call_is_not_followed() {
    let elsewhere = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(json_answer("session/projects-page-1.json"))
        .mount(&elsewhere)
        .await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("Location", format!("{}/x", elsewhere.uri()).as_str()),
        )
        .mount(&server)
        .await;

    let error = client_for(&server).projects_page(0).await.unwrap_err();

    assert_eq!(error.status_code(), Some(302));
    assert_eq!(count(&elsewhere).await, 0);
}

#[tokio::test]
async fn myself_a_tls_failure_is_unreachable() {
    let server = MockServer::start().await;
    let port = server.address().port();
    let site = Site::parse(&format!("https://localhost:{port}"), LoopbackHttp::Refused).unwrap();
    let jira = HttpJira::new(
        Credentials::new(site, EMAIL, Token::new(TOKEN)),
        default_client(),
    );

    let error = jira.myself().await.unwrap_err();

    assert_eq!(error, JiraError::Unreachable);
}

struct Stub(fn() -> Box<dyn std::error::Error + Send + Sync>);

impl Resolve for Stub {
    fn resolve(&self, _name: Name) -> Resolving {
        let error = (self.0)();
        Box::pin(async move { Err::<Addrs, _>(error) })
    }
}

async fn myself_through(stub: Stub) -> JiraError {
    let site = Site::parse("acme-labs", LoopbackHttp::Refused).unwrap();
    let jira = HttpJira::new(
        Credentials::new(site, EMAIL, Token::new(TOKEN)),
        client_resolving_with(Arc::new(stub)),
    );
    jira.myself().await.unwrap_err()
}

#[tokio::test]
async fn myself_a_resolver_that_says_no_such_host_is_no_such_host() {
    let error = myself_through(Stub(|| Box::new(NoSuchHost))).await;

    assert_eq!(error, JiraError::NoSuchHost);
    assert_eq!(error.status_code(), None);
}

#[tokio::test]
async fn myself_a_resolver_that_fails_otherwise_is_unreachable() {
    let error = myself_through(Stub(|| {
        Box::new(io::Error::other("Temporary failure in name resolution"))
    }))
    .await;

    assert_eq!(error, JiraError::Unreachable);
}

#[tokio::test]
async fn the_system_resolver_fails_a_missing_name_without_a_status() {
    let site = Site::parse("https://no-such-host.invalid", LoopbackHttp::Refused).unwrap();
    let jira = HttpJira::new(
        Credentials::new(site, EMAIL, Token::new(TOKEN)),
        default_client(),
    );

    let error = jira.myself().await.unwrap_err();

    assert!(
        matches!(error, JiraError::NoSuchHost | JiraError::Unreachable),
        "{error:?}"
    );
}

fn rate_limited() -> ResponseTemplate {
    ResponseTemplate::new(429).insert_header("Retry-After", "1")
}

#[tokio::test(start_paused = true)]
async fn search_page_a_429_is_sent_once_and_returned_with_its_wait() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .respond_with(rate_limited())
        .mount(&server)
        .await;
    let query = open_query("CASE", &["1"]);

    let error = client_for(&server)
        .search_page(&query, Some("fake-page-1"))
        .await
        .unwrap_err();

    assert_eq!(error, JiraError::rate_limited(Some(1)));
    assert_eq!(count(&server).await, 1);
}

#[tokio::test]
async fn search_page_sends_the_token_with_the_same_jql_size_and_fields() {
    let server = MockServer::start().await;
    let expected = json!({
        "jql": "project = CASE AND issuetype in (1) AND statusCategory != Done AND statusCategory != \"To Do\" ORDER BY priority DESC, updated DESC",
        "maxResults": 100,
        "fields": ["summary", "status", "issuetype", "priority", "assignee", "parent", "labels", "updated"],
        "nextPageToken": "fake-page-7",
    });
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .and(body_json(expected))
        .respond_with(json_answer("issues/search-empty.json"))
        .expect(1)
        .mount(&server)
        .await;
    let query = open_query("CASE", &["1"]);

    client_for(&server)
        .search_page(&query, Some("fake-page-7"))
        .await
        .unwrap();
}

#[tokio::test]
async fn search_page_continues_only_with_a_token_and_no_last_flag() {
    let page = |is_last: Option<bool>, token: Option<&str>| {
        serde_json::from_value::<jira_api::SearchPage>(json!({
            "issues": [],
            "isLast": is_last,
            "nextPageToken": token,
        }))
        .unwrap()
    };

    assert!(page(Some(false), Some("t")).continues());
    assert!(page(None, Some("t")).continues());
    assert!(!page(Some(true), Some("t")).continues());
    assert!(!page(Some(false), None).continues());
    assert!(!page(None, None).continues());
}

#[tokio::test]
async fn a_429_carries_its_wait_only_for_a_whole_number_of_seconds_up_to_30() {
    let cases: [(Option<&str>, Option<u64>); 11] = [
        (Some("0"), Some(0)),
        (Some("05"), Some(5)),
        (Some("30"), Some(30)),
        (Some("31"), None),
        (Some("+5"), None),
        (Some("-1"), None),
        (Some("1.5"), None),
        (Some("Wed, 21 Oct 2026 07:28:00 GMT"), None),
        (Some("99999999999999999999"), None),
        (Some(""), None),
        (None, None),
    ];
    for (header_value, expected) in cases {
        let server = MockServer::start().await;
        let mut answer = ResponseTemplate::new(429);
        if let Some(value) = header_value {
            answer = answer.insert_header("Retry-After", value);
        }
        Mock::given(method("POST"))
            .and(path("/rest/api/3/search/jql"))
            .respond_with(answer)
            .mount(&server)
            .await;
        let query = open_query("CASE", &["1"]);

        let error = client_for(&server)
            .search_page(&query, None)
            .await
            .unwrap_err();

        assert_eq!(error, JiraError::rate_limited(expected), "{header_value:?}");
        assert_eq!(count(&server).await, 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_read_with_a_429_wait_over_30_seconds_fails_at_once() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/project/search"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "45"))
        .mount(&server)
        .await;

    let error = client_for(&server).projects_page(0).await.unwrap_err();

    assert_eq!(error, JiraError::rate_limited(None));
    assert_eq!(count(&server).await, 1);
}

#[tokio::test(start_paused = true)]
async fn run_transition_a_429_is_sent_once_and_returned() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue/CASE-3/transitions"))
        .respond_with(rate_limited())
        .mount(&server)
        .await;

    let error = client_for(&server)
        .run_transition("CASE-3", "21")
        .await
        .unwrap_err();

    assert_eq!(error.status_code(), Some(429));
    assert_eq!(count(&server).await, 1);
}

#[tokio::test(start_paused = true)]
async fn myself_a_429_without_retry_after_is_returned_at_once() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/myself"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&server)
        .await;

    let error = client_for(&server).myself().await.unwrap_err();

    assert_eq!(error.status_code(), Some(429));
    assert_eq!(count(&server).await, 1);
}

#[tokio::test]
async fn project_statuses_reads_each_type_and_keeps_a_missing_category_as_none() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/project/CASE/statuses"))
        .and(header("authorization", basic().as_str()))
        .respond_with(json_answer("configuration/project-statuses.json"))
        .expect(1)
        .mount(&server)
        .await;

    let types = client_for(&server).project_statuses("CASE").await.unwrap();

    let shape: Vec<_> = types
        .iter()
        .map(|t| {
            (
                t.id.as_str(),
                t.name.as_str(),
                t.subtask,
                t.statuses
                    .iter()
                    .map(|s| (s.name.as_str(), s.status_category.is_some()))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (
                "3",
                "Task",
                false,
                vec![("In Progress", false), ("Closed", false)]
            ),
            ("1", "Bug", false, vec![("In Progress", false)]),
        ]
    );
}

#[tokio::test]
async fn project_statuses_decodes_the_category_key_the_fake_world_answers() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/project/CASE/statuses"))
        .respond_with(json_answer(
            "configuration/project-statuses-categories.json",
        ))
        .mount(&server)
        .await;

    let types = client_for(&server).project_statuses("CASE").await.unwrap();

    let bug = &types[0];
    assert_eq!(bug.name, "Bug");
    let categories: Vec<_> = bug
        .statuses
        .iter()
        .map(|s| {
            (
                s.name.as_str(),
                s.status_category.as_ref().unwrap().key.as_str(),
            )
        })
        .collect();
    assert_eq!(
        categories,
        [
            ("To Do", "new"),
            ("In Progress", "indeterminate"),
            ("In Review", "indeterminate"),
            ("Done", "done"),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn project_statuses_retries_a_429_up_to_the_fourth_attempt() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/project/CASE/statuses"))
        .respond_with(rate_limited())
        .up_to_n_times(3)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/project/CASE/statuses"))
        .respond_with(json_answer("configuration/project-statuses.json"))
        .with_priority(2)
        .mount(&server)
        .await;

    let types = client_for(&server).project_statuses("CASE").await.unwrap();

    assert_eq!(types.len(), 2);
    assert_eq!(count(&server).await, 4);
}

#[tokio::test]
async fn search_page_asks_an_epic_scope_for_the_summary_and_status_only() {
    let server = MockServer::start().await;
    let expected = json!({
        "jql": "project = CASE AND issuetype in (7) ORDER BY updated DESC",
        "maxResults": 100,
        "fields": ["summary", "status"],
    });
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .and(body_json(expected))
        .respond_with(json_answer("issues/search-empty.json"))
        .expect(1)
        .mount(&server)
        .await;
    let query = IssueQuery::new("CASE", &["7".to_owned()], PortScope::Epics);

    client_for(&server).search_page(&query, None).await.unwrap();
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl io::Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Capture {
    type Writer = Capture;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test]
async fn every_call_never_shows_the_token_or_the_basic_value() {
    let capture = Capture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(capture.clone())
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/myself"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue/CASE-3/transitions"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let jira = client_for(&server);
    let nowhere = HttpJira::new(
        Credentials::new(
            Site::parse("http://127.0.0.1:1", LoopbackHttp::Allowed).unwrap(),
            EMAIL,
            Token::new(TOKEN),
        ),
        default_client(),
    );

    let unauthorised = jira.myself().await.unwrap_err();
    let failed = jira.run_transition("CASE-3", "21").await.unwrap_err();
    let edit = IssueEdit::summary("Fix login page");
    let refused = jira.edit_issue("CASE-3", &edit).await.unwrap_err();
    let unreached = nowhere.edit_issue("CASE-3", &edit).await.unwrap_err();
    let content = IssueEdit::content("description", None);
    let field_refused = jira.edit_issue("CASE-3", &content).await.unwrap_err();
    let field_unreached = nowhere.edit_issue("CASE-3", &content).await.unwrap_err();
    let unread = jira
        .read_content("CASE-3", &["description"])
        .await
        .unwrap_err();
    let keys = ["CASE-3".to_owned()];
    let boards = jira.project_boards("CASE", 0).await.unwrap_err();
    let sprints = jira
        .board_sprints(1, SprintStates::ActiveAndFuture, 0)
        .await
        .unwrap_err();
    let moved = jira.move_to_sprint(15, &keys).await.unwrap_err();
    let unmoved = nowhere.move_to_backlog(&keys).await.unwrap_err();

    let shown = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
    for sprint_call in [
        "/rest/agile/1.0/board",
        "/rest/agile/1.0/board/1/sprint",
        "/rest/agile/1.0/sprint/15/issue",
        "/rest/agile/1.0/backlog/issue",
    ] {
        assert!(shown.contains(sprint_call), "{sprint_call}");
    }
    let credentials = Credentials::new(
        Site::parse(&server.uri(), LoopbackHttp::Allowed).unwrap(),
        EMAIL,
        Token::new(TOKEN),
    );
    let everything = [
        shown,
        format!("{unauthorised} {unauthorised:?} {failed} {failed:?}"),
        format!("{refused} {refused:?} {unreached} {unreached:?}"),
        format!("{field_refused:?} {field_unreached:?} {unread:?}"),
        format!("{boards:?} {sprints:?} {moved:?} {unmoved:?}"),
        format!("{credentials:?} {jira:?}"),
    ]
    .join("\n");
    assert!(!everything.contains(TOKEN));
    assert!(!everything.contains(&STANDARD.encode(format!("{EMAIL}:{TOKEN}"))));
    assert!(everything.contains("Token(***)"));
}

#[tokio::test]
async fn every_call_sends_the_site_in_the_authority_only() {
    let server = MockServer::start().await;
    Mock::given(move |request: &Request| request.url.path().starts_with("/rest/api/3/"))
        .respond_with(json_answer("session/myself.json"))
        .mount(&server)
        .await;

    client_for(&server).myself().await.unwrap();

    let seen = server.received_requests().await.unwrap();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].url.query().is_none());
}

#[tokio::test]
async fn create_fields_pages_the_type_screen_and_keeps_the_screen_order() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes/10004"))
        .and(query_param("startAt", "0"))
        .and(query_param("maxResults", "200"))
        .respond_with(json_answer("configuration/createmeta-type-fields.json"))
        .expect(1)
        .mount(&server)
        .await;

    let fields = client_for(&server)
        .create_fields("CASE", "10004")
        .await
        .unwrap();

    let ids: Vec<_> = fields.iter().map(|f| f.field_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "summary",
            "issuetype",
            "project",
            "description",
            "customfield_10050"
        ]
    );
    assert!(fields[0].required);
    assert!(!fields[3].required);
    assert_eq!(
        fields[4].schema.custom.as_deref(),
        Some("com.atlassian.jira.plugin.system.customfieldtypes:select")
    );
    assert_eq!(fields[0].schema.custom, None);
}

#[tokio::test]
async fn create_fields_decodes_the_values_the_default_and_the_schema_parts_of_a_choice_screen() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes/10004"))
        .respond_with(json_answer("configuration/createmeta-choice-fields.json"))
        .expect(1)
        .mount(&server)
        .await;

    let fields = client_for(&server)
        .create_fields("CASE", "10004")
        .await
        .unwrap();

    let ids: Vec<_> = fields.iter().map(|f| f.field_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "priority",
            "customfield_10001",
            "duedate",
            "customfield_10006"
        ]
    );
    let labels: Vec<_> = fields[0]
        .allowed_values
        .iter()
        .map(jira_api::AllowedValue::label)
        .collect();
    assert_eq!(labels, ["Highest", "High", "Medium", "Low", "Lowest"]);
    assert!(fields[0].has_default_value);
    assert_eq!(
        fields[0].default_value.as_ref().unwrap()["id"],
        json!(fields[0].allowed_values[2].id)
    );
    assert_eq!(fields[1].schema.kind.as_deref(), Some("number"));
    assert_eq!(
        fields[1].schema.custom.as_deref(),
        Some("com.atlassian.jira.plugin.system.customfieldtypes:float")
    );
    assert_eq!(fields[2].schema.system.as_deref(), Some("duedate"));
    assert!(
        fields[3]
            .schema
            .custom
            .as_deref()
            .is_some_and(|key| key.ends_with("textarea"))
    );
    assert_eq!(fields[1].allowed_values, vec![]);
    assert_eq!(fields[1].default_value, None);
}

#[tokio::test]
async fn create_fields_decodes_the_default_and_the_keys_of_the_captured_sandbox_story_screen() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/SCRUM/issuetypes/10005"))
        .respond_with(json_answer("configuration/createmeta-sandbox-story.json"))
        .expect(1)
        .mount(&server)
        .await;

    let fields = client_for(&server)
        .create_fields("SCRUM", "10005")
        .await
        .unwrap();

    let field = |id: &str| fields.iter().find(|field| field.field_id == id).unwrap();
    let priority = field("priority");
    assert_eq!(priority.allowed_values.len(), 5);
    assert_eq!(priority.default_value.as_ref().unwrap()["id"], json!("3"));
    assert_eq!(field("duedate").schema.system.as_deref(), Some("duedate"));
    assert_eq!(
        field("customfield_10015").schema.kind.as_deref(),
        Some("date")
    );
    assert!(
        field("customfield_10021")
            .schema
            .custom
            .as_deref()
            .is_some_and(|key| key.ends_with(":multicheckboxes"))
    );
    assert_eq!(field("customfield_10021").allowed_values.len(), 1);
}

#[tokio::test]
async fn create_fields_lists_201_fields_once_in_order_across_two_pages() {
    let server = MockServer::start().await;
    let page = |start: u32, count: u32| {
        json!({
            "fields": (start..start + count)
                .map(|n| json!({"fieldId": format!("f{n}"), "name": format!("F{n}"), "required": false}))
                .collect::<Vec<_>>(),
            "startAt": start, "maxResults": 200, "total": 201
        })
    };
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes/10004"))
        .and(query_param("startAt", "0"))
        .and(query_param("maxResults", "200"))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(0, 200)))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes/10004"))
        .and(query_param("startAt", "200"))
        .and(query_param("maxResults", "200"))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(200, 1)))
        .expect(1)
        .mount(&server)
        .await;

    let fields = client_for(&server)
        .create_fields("CASE", "10004")
        .await
        .unwrap();

    let ids: Vec<String> = fields.into_iter().map(|f| f.field_id).collect();
    let expected: Vec<String> = (0..201).map(|n| format!("f{n}")).collect();
    assert_eq!(ids, expected);
}

#[tokio::test]
async fn create_fields_reads_a_second_page_until_the_total() {
    let server = MockServer::start().await;
    let page = |start: u32, ids: &[&str], total: u32| {
        json!({
            "fields": ids.iter().map(|id| json!({"fieldId": id, "name": id, "required": false})).collect::<Vec<_>>(),
            "startAt": start, "maxResults": 2, "total": total
        })
    };
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes/10004"))
        .and(query_param("startAt", "0"))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(0, &["summary", "project"], 3)))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/createmeta/CASE/issuetypes/10004"))
        .and(query_param("startAt", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(2, &["description"], 3)))
        .expect(1)
        .mount(&server)
        .await;

    let fields = client_for(&server)
        .create_fields("CASE", "10004")
        .await
        .unwrap();

    assert_eq!(fields.len(), 3);
}

#[tokio::test]
async fn create_fields_a_failing_later_page_fails_the_read() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(query_param("startAt", "0"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "fields": [{"fieldId": "summary"}, {"fieldId": "project"}],
            "startAt": 0, "maxResults": 2, "total": 3
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(query_param("startAt", "2"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .create_fields("CASE", "10004")
        .await
        .unwrap_err();

    assert_eq!(error.status_code(), Some(500));
}

#[tokio::test]
async fn project_boards_asks_for_the_project_and_keeps_jiras_order() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/agile/1.0/board"))
        .and(query_param("projectKeyOrId", "CASE"))
        .and(query_param_is_missing("startAt"))
        .respond_with(json_answer("configuration/boards.json"))
        .expect(1)
        .mount(&server)
        .await;

    let boards = client_for(&server)
        .project_boards("CASE", 0)
        .await
        .unwrap()
        .values;

    let kinds: Vec<_> = boards.iter().map(|b| (b.id, b.kind.as_str())).collect();
    assert_eq!(kinds, [(1, "scrum"), (7, "kanban")]);
}

#[tokio::test]
async fn project_boards_asks_for_a_later_page_by_start_at_and_reads_is_last() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/agile/1.0/board"))
        .and(query_param("projectKeyOrId", "CASE"))
        .and(query_param("startAt", "2"))
        .respond_with(json_answer("configuration/boards-last-page.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client_for(&server).project_boards("CASE", 2).await.unwrap();

    assert_eq!(page.is_last, Some(true));
    assert_eq!(page.values.iter().map(|b| b.id).collect::<Vec<_>>(), [9]);
}

#[tokio::test]
async fn assignable_people_ask_for_the_project_and_leave_out_text_when_none_is_typed() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/user/assignable/search"))
        .and(query_param("project", "CASE"))
        .and(query_param("maxResults", "50"))
        .respond_with(json_answer("session/assignable-people.json"))
        .expect(1)
        .mount(&server)
        .await;

    let people = client_for(&server)
        .assignable_people(AssignableIn::Project("CASE"), None, 0)
        .await
        .unwrap();

    assert_eq!(people.len(), 2);
    assert_eq!(people[0].second_line(), "ana.ruiz@acme-labs.test");
    assert_eq!(people[1].second_line(), "712020:8");
    let sent = server.received_requests().await.unwrap();
    assert!(!sent[0].url.query().unwrap().contains("query="));
}

#[tokio::test]
async fn assignable_people_send_a_start_only_past_the_first_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/user/assignable/search"))
        .respond_with(json_answer("session/assignable-people.json"))
        .expect(2)
        .mount(&server)
        .await;
    let jira = client_for(&server);

    jira.assignable_people(AssignableIn::Project("CASE"), None, 0)
        .await
        .unwrap();
    jira.assignable_people(AssignableIn::Project("CASE"), None, 40)
        .await
        .unwrap();

    let sent = server.received_requests().await.unwrap();
    let queries: Vec<Vec<(String, String)>> = sent
        .iter()
        .map(|request| {
            request
                .url
                .query_pairs()
                .map(|(name, value)| (name.into_owned(), value.into_owned()))
                .collect()
        })
        .collect();
    let first = [("project", "CASE"), ("maxResults", "50")];
    let second = [("project", "CASE"), ("maxResults", "50"), ("startAt", "40")];
    let expected = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    };
    assert_eq!(queries, [expected(&first), expected(&second)]);
}

#[tokio::test]
async fn assignable_people_and_the_site_search_carry_the_typed_text() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/user/assignable/search"))
        .and(query_param("project", "CASE"))
        .and(query_param("query", "da na"))
        .respond_with(json_answer("session/assignable-people.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/user/search"))
        .and(query_param("query", "Dana"))
        .and(query_param("maxResults", "50"))
        .respond_with(json_answer("session/user-search.json"))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);

    assert_eq!(
        jira.assignable_people(AssignableIn::Project("CASE"), Some("da na"), 0)
            .await
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        jira.find_people("Dana").await.unwrap()[1].display_name,
        "Dana Lee"
    );
}

#[tokio::test]
async fn assignable_people_of_an_issue_name_the_issue_and_no_project() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/user/assignable/search"))
        .and(query_param("issueKey", "CASE-3"))
        .and(query_param("query", "an"))
        .respond_with(json_answer("session/assignable-people.json"))
        .expect(1)
        .mount(&server)
        .await;

    let people = client_for(&server)
        .assignable_people(AssignableIn::Issue("CASE-3"), Some("an"), 0)
        .await
        .unwrap();

    assert_eq!(people.len(), 2);
    let sent = server.received_requests().await.unwrap();
    assert!(!sent[0].url.query().unwrap().contains("project="));
}

#[tokio::test]
async fn a_label_page_asks_for_a_thousand_from_its_start_and_never_sends_a_query() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/label"))
        .and(query_param("startAt", "0"))
        .and(query_param("maxResults", "1000"))
        .respond_with(json_answer("session/labels-page.json"))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);

    let page = jira.labels_page(0).await.unwrap();

    assert_eq!(page.values, ["backend", "bug", "j4m-smoke"]);
    assert!(page.is_final(1000));
    let sent = server.received_requests().await.unwrap();
    assert!(!sent[0].url.query().unwrap().contains("query"));
}

#[tokio::test]
async fn a_priority_page_asks_for_fifty_from_its_start_and_reads_each_id_and_name() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/priority/search"))
        .and(query_param("startAt", "0"))
        .and(query_param("maxResults", "50"))
        .respond_with(json_answer("configuration/priorities.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/priority/search"))
        .and(query_param("startAt", "50"))
        .and(query_param("maxResults", "50"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "values": [{"id": "9", "name": "Later"}]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);

    let first = jira.priorities_page(0).await.unwrap();
    let second = jira.priorities_page(50).await.unwrap();

    let listed: Vec<(&str, &str)> = first
        .values
        .iter()
        .map(|priority| (priority.id.as_str(), priority.name.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("1", "Highest"),
            ("2", "High"),
            ("3", "Medium"),
            ("4", "Low"),
            ("5", "Lowest")
        ]
    );
    assert_eq!(first.is_last, Some(true));
    assert!(first.is_final());
    assert_eq!(second.values.len(), 1);
    assert_eq!(second.is_last, None);
    assert!(!second.is_final());
}

#[test]
fn a_priority_page_is_final_on_is_last_or_when_empty_and_never_on_a_short_page() {
    let page = |count: usize, is_last| PriorityPage {
        values: (0..count)
            .map(|at| serde_json::from_value(json!({"id": at.to_string(), "name": "x"})).unwrap())
            .collect(),
        is_last,
    };
    assert!(page(2, Some(true)).is_final());
    assert!(page(0, Some(false)).is_final());
    assert!(page(0, None).is_final());
    assert!(!page(1, Some(false)).is_final());
    assert!(!page(1, None).is_final());
}

#[test]
fn a_label_page_is_final_on_is_last_or_on_a_short_page() {
    let page = |values: &[&str], is_last| LabelPage {
        values: values.iter().map(|v| (*v).to_owned()).collect(),
        is_last,
    };
    assert!(page(&["a", "b"], Some(true)).is_final(2));
    assert!(page(&["a"], None).is_final(2));
    assert!(page(&[], Some(false)).is_final(2));
    assert!(!page(&["a", "b"], Some(false)).is_final(2));
    assert!(!page(&["a", "b"], None).is_final(2));
}

#[tokio::test]
async fn board_sprints_ask_for_active_and_future_and_keep_jiras_order() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/agile/1.0/board/1/sprint"))
        .and(query_param("state", "active,future"))
        .and(query_param("startAt", "50"))
        .respond_with(json_answer("configuration/board-sprints.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client_for(&server)
        .board_sprints(1, SprintStates::ActiveAndFuture, 50)
        .await
        .unwrap();

    let named: Vec<_> = page
        .values
        .iter()
        .map(|s| (s.id, s.name.as_str(), s.state.as_str()))
        .collect();
    assert_eq!(
        named,
        [(14, "Sprint 14", "active"), (15, "Sprint 15", "future")]
    );
    assert_eq!(
        page.values[0].start_date.as_deref(),
        Some("2026-11-09T13:00:00.000Z")
    );
    assert_eq!(
        page.values[0].end_date.as_deref(),
        Some("2026-11-23T13:00:00.000Z")
    );
    assert_eq!(page.values[1].start_date, None);
    assert_eq!(page.values[0].goal.as_deref(), Some("Intake v2 on staging"));
    assert_eq!(
        page.values[1].goal.as_deref(),
        Some("Audit trail, first slice")
    );
    assert!(page.is_last);
    assert_eq!((page.start_at, page.max_results), (0, 50));
}

#[tokio::test]
async fn a_sprint_page_with_no_last_flag_reads_as_the_last_one() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"values": []})))
        .mount(&server)
        .await;

    let page = client_for(&server)
        .board_sprints(1, SprintStates::ActiveAndFuture, 0)
        .await
        .unwrap();

    assert!(page.is_last);
}

async fn moved(
    answer: ResponseTemplate,
    sprint: Option<u64>,
) -> (Result<(), JiraError>, Vec<(String, Value)>) {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(answer)
        .mount(&server)
        .await;
    let jira = client_for(&server);
    let keys = ["CASE-3".to_owned()];

    let result = match sprint {
        Some(id) => jira.move_to_sprint(id, &keys).await,
        None => jira.move_to_backlog(&keys).await,
    };

    let seen = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|request| {
            (
                request.url.path().to_owned(),
                serde_json::from_slice(&request.body).unwrap(),
            )
        })
        .collect();
    (result, seen)
}

#[tokio::test]
async fn a_move_posts_one_key_to_the_sprint_or_the_backlog_path_and_204_confirms_it() {
    for (sprint, path) in [
        (Some(15), "/rest/agile/1.0/sprint/15/issue"),
        (None, "/rest/agile/1.0/backlog/issue"),
    ] {
        let (result, seen) = moved(ResponseTemplate::new(204), sprint).await;

        assert_eq!(result, Ok(()));
        assert_eq!(seen, [(path.to_owned(), json!({"issues": ["CASE-3"]}))]);
    }
}

#[tokio::test]
async fn a_move_confirms_only_a_204_and_is_sent_once_whatever_the_answer() {
    let gone = "Sprint with id 999999 does not exist.";
    let cases = [
        (
            ResponseTemplate::new(200),
            JiraError::status(200, Vec::new()),
        ),
        (
            ResponseTemplate::new(404)
                .set_body_json(json!({"errorMessages": [gone], "errors": {}})),
            JiraError::status(404, vec![gone.to_owned()]),
        ),
        (
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "1")
                .set_body_json(json!({"errorMessages": ["Slow down."], "errors": {"a": "b"}})),
            JiraError::RateLimited {
                retry_after: Some(1),
                messages: vec!["Slow down.".to_owned()],
                fields: vec![FieldError {
                    id: "a".to_owned(),
                    text: "b".to_owned(),
                }],
            },
        ),
        (
            ResponseTemplate::new(429).set_body_string("busy"),
            JiraError::rate_limited(None),
        ),
    ];

    for (answer, expected) in cases {
        for sprint in [Some(15), None] {
            let (result, seen) = moved(answer.clone(), sprint).await;

            assert_eq!(result, Err(expected.clone()), "{sprint:?}");
            assert_eq!(seen.len(), 1, "{sprint:?}");
        }
    }
}

#[tokio::test]
async fn a_refused_list_read_keeps_its_code() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/label"))
        .respond_with(ResponseTemplate::new(403))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/agile/1.0/board/2/sprint"))
        .respond_with(ResponseTemplate::new(400).set_body_json(
            json!({"errorMessages": ["The board does not support sprints"], "errors": {}}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);

    assert_eq!(
        jira.labels_page(0).await.unwrap_err().status_code(),
        Some(403)
    );
    assert_eq!(
        jira.board_sprints(2, SprintStates::ActiveAndFuture, 0)
            .await
            .unwrap_err()
            .status_code(),
        Some(400)
    );
}

#[tokio::test]
async fn the_open_epics_search_posts_the_key_ordered_query_once() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .and(body_json(json!({
            "jql": "project = CASE AND issuetype in (10100) AND statusCategory != Done ORDER BY key ASC",
            "maxResults": 100,
            "fields": ["summary", "status"],
        })))
        .respond_with(json_answer("issues/search-epic-parent.json"))
        .expect(1)
        .mount(&server)
        .await;
    let query = IssueQuery::new("CASE", &["10100".to_owned()], PortScope::OpenEpics);

    client_for(&server).search_page(&query, None).await.unwrap();
}

fn new_issue() -> jira_api::NewIssue {
    jira_api::NewIssue {
        project_key: "CASE".to_owned(),
        type_id: "10004".to_owned(),
        summary: "Fix login".to_owned(),
        description: None,
        values: Vec::new(),
    }
}

#[tokio::test]
async fn create_issue_posts_the_project_type_and_summary_and_no_description() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue"))
        .and(body_json(json!({"fields": {
            "project": {"key": "CASE"},
            "issuetype": {"id": "10004"},
            "summary": "Fix login"
        }})))
        .respond_with(
            ResponseTemplate::new(201).set_body_json(fixture("issues/create-created.json")),
        )
        .expect(1)
        .mount(&server)
        .await;

    let created = client_for(&server)
        .create_issue(&new_issue())
        .await
        .unwrap();

    assert_eq!(created.key, "CASE-12");
}

fn valued_issue() -> jira_api::NewIssue {
    let mut issue = new_issue();
    issue.description = Some(json!({"type": "doc", "version": 1, "content": []}));
    issue.values = vec![
        ("priority".to_owned(), json!({"id": "2"})),
        ("customfield_10005".to_owned(), json!({"value": "S3 Minor"})),
        (
            "customfield_10011".to_owned(),
            json!([{"value": "EMEA"}, {"value": "Nordics"}]),
        ),
        ("customfield_10001".to_owned(), json!(-7)),
        ("duedate".to_owned(), json!("2026-12-01")),
    ];
    issue
}

#[test]
fn a_new_issue_body_carries_each_value_in_the_shape_it_was_given() {
    let body = valued_issue().body();

    assert_eq!(
        body,
        json!({"fields": {
            "project": {"key": "CASE"},
            "issuetype": {"id": "10004"},
            "summary": "Fix login",
            "description": {"type": "doc", "version": 1, "content": []},
            "priority": {"id": "2"},
            "customfield_10005": {"value": "S3 Minor"},
            "customfield_10011": [{"value": "EMEA"}, {"value": "Nordics"}],
            "customfield_10001": -7,
            "duedate": "2026-12-01"
        }})
    );
}

#[tokio::test]
async fn create_issue_posts_the_values_beside_the_summary() {
    let server = MockServer::start().await;
    let issue = valued_issue();
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue"))
        .and(body_json(issue.body()))
        .respond_with(
            ResponseTemplate::new(201).set_body_json(fixture("issues/create-created.json")),
        )
        .expect(1)
        .mount(&server)
        .await;

    client_for(&server).create_issue(&issue).await.unwrap();
}

#[tokio::test]
async fn create_issue_sends_the_description_document_when_there_is_one() {
    let server = MockServer::start().await;
    let doc = json!({"type": "doc", "version": 1, "content": []});
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue"))
        .and(body_json(json!({"fields": {
            "project": {"key": "CASE"},
            "issuetype": {"id": "10004"},
            "summary": "Fix login",
            "description": doc
        }})))
        .respond_with(
            ResponseTemplate::new(201).set_body_json(fixture("issues/create-created.json")),
        )
        .expect(1)
        .mount(&server)
        .await;
    let mut issue = new_issue();
    issue.description = Some(doc);

    client_for(&server).create_issue(&issue).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn create_issue_is_never_retried_after_a_429() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "1"))
        .expect(1)
        .mount(&server)
        .await;

    let error = client_for(&server)
        .create_issue(&new_issue())
        .await
        .unwrap_err();

    assert_eq!(error, JiraError::rate_limited(Some(1)));
}

#[tokio::test]
async fn create_issue_a_400_keeps_the_messages_and_field_ids_in_body_order() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue"))
        .respond_with(raw_answer(400, "errors/create-refused.json"))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .create_issue(&new_issue())
        .await
        .unwrap_err();

    let JiraError::Status {
        code: 400,
        messages,
        fields,
    } = error
    else {
        panic!("expected a 400 status");
    };
    assert_eq!(messages, ["The request could not be completed."]);
    let ids: Vec<_> = fields.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["customfield_10050", "summary"]);
}

#[tokio::test]
async fn create_issue_a_plain_line_body_is_kept_as_the_line() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue"))
        .respond_with(
            ResponseTemplate::new(502).set_body_string("Bad gateway\nsecond line is dropped"),
        )
        .mount(&server)
        .await;

    let error = client_for(&server)
        .create_issue(&new_issue())
        .await
        .unwrap_err();

    assert_eq!(
        error,
        JiraError::Plain {
            code: 502,
            line: "Bad gateway".to_owned()
        }
    );
    assert!(!format!("{error:?}").contains(TOKEN));
}

#[tokio::test]
async fn create_issue_a_201_with_no_key_is_a_plain_answer_and_no_issue() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue"))
        .respond_with(ResponseTemplate::new(201).set_body_string("ok"))
        .expect(1)
        .mount(&server)
        .await;

    let error = client_for(&server)
        .create_issue(&new_issue())
        .await
        .unwrap_err();

    assert_eq!(
        error,
        JiraError::Plain {
            code: 201,
            line: "ok".to_owned()
        }
    );
}

#[tokio::test]
async fn create_issue_with_no_answer_is_unreachable() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let site = Site::parse(&format!("http://127.0.0.1:{port}"), LoopbackHttp::Allowed).unwrap();
    let jira = HttpJira::new(
        Credentials::new(site, EMAIL, Token::new(TOKEN)),
        default_client(),
    );

    let error = jira.create_issue(&new_issue()).await.unwrap_err();

    assert_eq!(error, JiraError::Unreachable);
}

#[tokio::test]
async fn a_content_edit_puts_the_one_field_as_a_document_or_null() {
    let doc = json!({"type": "doc", "version": 1, "content": []});
    for (sent, body) in [
        (
            Some(doc.clone()),
            json!({"fields": {"customfield_10001": doc}}),
        ),
        (None, json!({"fields": {"customfield_10001": null}})),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/rest/api/3/issue/CASE-3"))
            .and(body_json(body))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;

        client_for(&server)
            .edit_issue("CASE-3", &IssueEdit::content("customfield_10001", sent))
            .await
            .unwrap();

        let seen = server.received_requests().await.unwrap();
        assert_eq!(seen[0].url.query(), None);
    }
}

#[tokio::test]
async fn read_content_asks_for_every_field_named_and_updated() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .and(query_param("fields", "parent,description,updated"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "key": "CASE-3",
            "fields": {"parent": null, "description": null, "updated": "t"}
        })))
        .expect(1)
        .mount(&server)
        .await;

    let read = client_for(&server)
        .read_content("CASE-3", &["parent", "description"])
        .await
        .unwrap();

    assert_eq!(read.fields["updated"], "t");
}

#[tokio::test]
async fn read_content_asks_for_the_field_and_updated_and_needs_a_fields_object() {
    let server = MockServer::start().await;
    for body in [
        json!({"key": "CASE-3", "fields": {"description": null, "updated": "t"}}),
        json!({"key": "CASE-3"}),
    ] {
        Mock::given(method("GET"))
            .and(path("/rest/api/3/issue/CASE-3"))
            .and(query_param("fields", "description,updated"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    let jira = client_for(&server);

    let full = jira.read_content("CASE-3", &["description"]).await.unwrap();
    let bare = jira.read_content("CASE-3", &["description"]).await;

    assert_eq!(full.fields["description"], Value::Null);
    assert_eq!(full.fields["updated"], "t");
    assert!(matches!(bare, Err(JiraError::Decode(_))), "{bare:?}");
}

#[tokio::test(start_paused = true)]
async fn read_content_a_429_is_sent_once_and_returned_with_its_wait() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-3"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2"))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .read_content("CASE-3", &["description"])
        .await
        .unwrap_err();

    assert_eq!(error, JiraError::rate_limited(Some(2)));
    assert_eq!(count(&server).await, 1);
}

#[tokio::test(start_paused = true)]
async fn the_picker_reads_send_a_429_once_and_return_its_wait() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2"))
        .mount(&server)
        .await;
    let jira = client_for(&server);

    let answers = [
        jira.project_boards("CASE", 0).await.map(|_| ()),
        jira.assignable_people(AssignableIn::Issue("CASE-3"), None, 0)
            .await
            .map(|_| ()),
        jira.find_people("an").await.map(|_| ()),
        jira.labels_page(0).await.map(|_| ()),
        jira.board_sprints(1, SprintStates::ActiveAndFuture, 0)
            .await
            .map(|_| ()),
    ];

    for answer in answers {
        assert_eq!(answer.unwrap_err(), JiraError::rate_limited(Some(2)));
    }
    assert_eq!(count(&server).await, 5);
}

#[tokio::test]
async fn project_issue_types_sends_the_numeric_project_id_and_reads_the_levels() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issuetype/project"))
        .and(query_param("projectId", "10000"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                fixture("configuration/project-issue-types.json")["company"].clone(),
            ),
        )
        .expect(1)
        .mount(&server)
        .await;

    let types = client_for(&server)
        .project_issue_types("10000")
        .await
        .unwrap();

    let levels: Vec<_> = types
        .iter()
        .map(|t| (t.id.as_str(), t.name.as_str(), t.hierarchy_level))
        .collect();
    assert_eq!(levels, [("3", "Task", Some(0)), ("10000", "Epic", Some(1))]);
}

#[tokio::test]
async fn project_issue_types_reads_a_team_managed_answer_with_its_scope() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issuetype/project"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(fixture("configuration/project-issue-types.json")["team"].clone()),
        )
        .mount(&server)
        .await;

    let types = client_for(&server)
        .project_issue_types("10001")
        .await
        .unwrap();

    assert_eq!(types[0].name, "Saga");
    assert_eq!(types[0].hierarchy_level, Some(1));
}

#[tokio::test]
async fn project_issue_types_maps_a_refusal_to_jiras_message() {
    for (status, text) in [
        (400, "The projectId parameter is required."),
        (404, "No project could be found with id '1'."),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/rest/api/3/issuetype/project"))
            .respond_with(
                ResponseTemplate::new(status)
                    .set_body_json(json!({"errorMessages": [text], "errors": {}})),
            )
            .mount(&server)
            .await;

        let error = client_for(&server)
            .project_issue_types("1")
            .await
            .unwrap_err();

        assert_eq!(error.status_code(), Some(status));
        assert!(matches!(
            error,
            JiraError::Status { ref messages, .. } if messages == &[text.to_owned()]
        ));
    }
}

#[tokio::test]
async fn each_epics_view_search_posts_its_query_and_fields_and_passes_the_token() {
    let epics = IssueQuery::new("CASE", &["10103".to_owned()], PortScope::OpenEpicRows);
    let done = IssueQuery::new("CASE", &["10103".to_owned()], PortScope::DoneEpicRows);
    let parents = ["CASE-1".to_owned(), "CASE-2".to_owned()];
    let progress = IssueQuery::under("CASE", &parents, PortScope::Progress);
    let children = IssueQuery::under("CASE", &parents[..1], PortScope::Children);
    let cases = [
        (
            epics,
            "project = CASE AND issuetype in (10103) AND statusCategory != Done ORDER BY updated DESC",
            json!(["summary", "status", "assignee", "updated"]),
        ),
        (
            done,
            "project = CASE AND issuetype in (10103) AND statusCategory = Done ORDER BY updated DESC",
            json!(["summary", "status", "assignee", "updated"]),
        ),
        (
            progress,
            "project = CASE AND parent in (CASE-1, CASE-2) ORDER BY updated DESC",
            json!(["status", "parent"]),
        ),
        (
            children,
            "project = CASE AND parent = CASE-1 ORDER BY status ASC",
            json!(["summary", "status", "issuetype", "assignee", "updated"]),
        ),
    ];
    for (query, jql, fields) in cases {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/rest/api/3/search/jql"))
            .and(body_json(
                json!({"jql": jql, "maxResults": 100, "fields": fields}),
            ))
            .respond_with(json_answer("issues/search-empty.json"))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/rest/api/3/search/jql"))
            .and(body_json(json!({
                "jql": jql,
                "maxResults": 100,
                "fields": fields,
                "nextPageToken": "next-1",
            })))
            .respond_with(json_answer("issues/search-empty.json"))
            .expect(1)
            .mount(&server)
            .await;
        let jira = client_for(&server);

        jira.search_page(&query, None).await.unwrap();
        jira.search_page(&query, Some("next-1")).await.unwrap();
    }
}

#[tokio::test]
async fn board_configuration_reads_the_captured_columns_and_sub_query() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/agile/1.0/board/3/configuration"))
        .and(header("authorization", basic().as_str()))
        .respond_with(json_answer("configuration/board-configuration.json"))
        .expect(1)
        .mount(&server)
        .await;

    let configuration = client_for(&server).board_configuration(3).await.unwrap();

    assert_eq!(
        configuration.columns,
        vec![
            BoardColumn::new("Backlog", &[]),
            BoardColumn::new("Backlog", &["10008"]),
            BoardColumn::new("Selected for Development", &["10006"]),
            BoardColumn::new("In Progress", &["3"]),
            BoardColumn::new("Done", &["10007"]),
        ]
    );
    assert_eq!(
        configuration.sub_query.as_deref(),
        Some("fixVersion in unreleasedVersions() OR fixVersion is EMPTY")
    );
    assert_eq!(configuration.filter_id.as_deref(), Some("10002"));
}

#[tokio::test]
async fn board_configuration_reads_a_numeric_filter_id_and_none_when_it_names_no_filter() {
    let server = MockServer::start().await;
    for (board, body) in [
        (11, json!({"id": 11, "filter": {"id": 10005}})),
        (12, json!({"id": 12, "filter": {}})),
        (13, json!({"id": 13})),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("/rest/agile/1.0/board/{board}/configuration")))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    let jira = client_for(&server);

    let numbered = jira.board_configuration(11).await.unwrap();
    let nameless = jira.board_configuration(12).await.unwrap();
    let bare = jira.board_configuration(13).await.unwrap();

    assert_eq!(numbered.filter_id.as_deref(), Some("10005"));
    assert_eq!(nameless.filter_id, None);
    assert_eq!(bare.filter_id, None);
}

#[tokio::test]
async fn the_kanban_backlog_list_is_asked_by_token_with_no_jql_or_start() {
    let fields = ROW_FIELDS.join(",");
    let first_page = fixture("issues/board-issues-page.json");
    let token = first_page["nextPageToken"].as_str().unwrap().to_owned();
    let route = "/rest/software/1.0/board/2/backlog";
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(route))
        .and(query_param("fields", fields.as_str()))
        .and(query_param("maxResults", "100"))
        .and(query_param("nextPageToken", token.as_str()))
        .and(query_param_is_missing("jql"))
        .and(query_param_is_missing("startAt"))
        .respond_with(json_answer("issues/search-empty.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(route))
        .and(query_param("fields", fields.as_str()))
        .and(query_param("maxResults", "100"))
        .and(query_param_is_missing("nextPageToken"))
        .and(query_param_is_missing("jql"))
        .and(query_param_is_missing("startAt"))
        .respond_with(json_answer("issues/board-issues-page.json"))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);
    let query = SectionQuery {
        clauses: Vec::new(),
        list: SectionList::Kanban(2),
        project_key: "CASE1".to_owned(),
    };

    let first = jira.section_page(&query, None).await.unwrap();
    jira.section_page(&query, first.next_page_token.as_deref())
        .await
        .unwrap();

    assert_eq!(first.issues.len(), 2);
}

#[tokio::test]
async fn a_refused_kanban_backlog_list_carries_the_400_and_its_message() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/software/1.0/board/2/backlog"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(fixture("issues/kanban-backlog-case1.json")),
        )
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);
    let query = SectionQuery {
        clauses: Vec::new(),
        list: SectionList::Kanban(2),
        project_key: "CASE1".to_owned(),
    };

    let refused = jira.section_page(&query, None).await.unwrap_err();

    assert_eq!(
        refused,
        JiraError::Status {
            code: 400,
            messages: vec!["Les backlogs ne sont pas pris en charge par ce tableau.".to_owned()],
            fields: Vec::new(),
        }
    );
}

#[tokio::test]
async fn the_filter_read_gives_its_jql_and_a_filter_without_one_is_unreadable() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/filter/10001"))
        .and(header("authorization", basic().as_str()))
        .respond_with(json_answer("configuration/filter-case1.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/filter/10003"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "10003"})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/filter/10004"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2"))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);

    let jql = jira.filter_jql("10001").await.unwrap();
    let nameless = jira.filter_jql("10003").await.unwrap_err();
    let limited = jira.filter_jql("10004").await.unwrap_err();

    assert_eq!(jql, "project = \"CASE1\" ORDER BY Rank ASC");
    assert_eq!(
        BacklogSearch::new(&jql, &["10003".to_owned()]).jql,
        "(project = \"CASE1\") AND status in (10003) ORDER BY Rank ASC"
    );
    assert!(matches!(nameless, JiraError::Decode(_)), "{nameless:?}");
    assert_eq!(limited, JiraError::rate_limited(Some(2)));
}

#[tokio::test]
async fn the_backlog_search_posts_its_jql_with_the_row_fields_by_token() {
    let search = BacklogSearch::new("project = CASE1 ORDER BY Rank ASC", &["10008".to_owned()]);
    let jql = "(project = CASE1) AND status in (10008) ORDER BY Rank ASC";
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .and(body_json(json!({
            "jql": jql,
            "fields": ROW_FIELDS,
            "maxResults": 100,
        })))
        .respond_with(json_answer("issues/search-empty.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/search/jql"))
        .and(body_json(json!({
            "jql": jql,
            "fields": ROW_FIELDS,
            "maxResults": 100,
            "nextPageToken": "next-1",
        })))
        .respond_with(json_answer("issues/search-empty.json"))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);

    jira.backlog_search_page(&search, None).await.unwrap();
    jira.backlog_search_page(&search, Some("next-1"))
        .await
        .unwrap();
}

#[tokio::test]
async fn board_configuration_without_columns_or_sub_query_reads_as_none() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/agile/1.0/board/9/configuration"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": 9,
            "columnConfig": {"columns": [{"name": "To Do"}]},
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/agile/1.0/board/10/configuration"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": 10})))
        .mount(&server)
        .await;
    let jira = client_for(&server);

    let bare = jira.board_configuration(9).await.unwrap();
    let empty = jira.board_configuration(10).await.unwrap();

    assert_eq!(bare.columns, vec![BoardColumn::new("To Do", &[])]);
    assert_eq!(bare.sub_query, None);
    assert_eq!(empty.columns, vec![]);
}

#[tokio::test]
async fn an_unknown_board_configuration_is_a_404_status() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/agile/1.0/board/404/configuration"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "errorMessages": ["Board does not exist or you do not have permission to see it."],
            "errors": {},
        })))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .board_configuration(404)
        .await
        .unwrap_err();

    assert_eq!(error.status_code(), Some(404));
}

fn board_query(sub_query: Option<&str>) -> BoardIssueQuery {
    BoardIssueQuery {
        clauses: Vec::new(),
        list: CardList::Board {
            board_id: 3,
            sub_query: sub_query.map(str::to_owned),
        },
        status_ids: vec!["10008".to_owned(), "10006".to_owned()],
    }
}

fn sprint_query() -> BoardIssueQuery {
    BoardIssueQuery {
        clauses: Vec::new(),
        list: CardList::Sprint {
            sprint_id: 14,
            project_key: "CASE".to_owned(),
        },
        status_ids: vec!["10001".to_owned(), "3".to_owned()],
    }
}

#[tokio::test]
async fn an_active_sprint_read_asks_that_state_alone_from_the_first_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/agile/1.0/board/1/sprint"))
        .and(query_param("state", "active"))
        .and(query_param("startAt", "0"))
        .respond_with(json_answer("configuration/board-sprints.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client_for(&server)
        .board_sprints(1, SprintStates::Active, 0)
        .await
        .unwrap();

    assert_eq!(page.values[0].id, 14);
}

#[tokio::test]
async fn the_sprint_list_asks_its_own_path_with_the_project_jql_and_sends_the_token_back() {
    let server = MockServer::start().await;
    let jql = "project = CASE AND status in (10001, 3)";
    let fields = "summary,status,issuetype,priority,assignee,parent,labels,updated";
    let first_page = fixture("issues/board-issues-page.json");
    let token = first_page["nextPageToken"].as_str().unwrap().to_owned();
    Mock::given(method("GET"))
        .and(path("/rest/software/1.0/sprint/14/issue"))
        .and(query_param("jql", jql))
        .and(query_param("fields", fields))
        .and(query_param("maxResults", "100"))
        .and(query_param("nextPageToken", token.as_str()))
        .respond_with(json_answer("issues/search-empty.json"))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/software/1.0/sprint/14/issue"))
        .and(query_param("jql", jql))
        .and(query_param("fields", fields))
        .and(query_param("maxResults", "100"))
        .respond_with(json_answer("issues/board-issues-page.json"))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);
    let query = sprint_query();

    let first = jira.board_issues_page(&query, None).await.unwrap();
    jira.board_issues_page(&query, first.next_page_token.as_deref())
        .await
        .unwrap();

    assert!(first.continues());
    let keys: Vec<&str> = first.issues.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(keys, ["OPS-1", "OPS-2"]);
}

#[tokio::test]
async fn a_missing_sprint_answers_its_status() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .board_issues_page(&sprint_query(), None)
        .await
        .unwrap_err();

    assert_eq!(error.status_code(), Some(404));
}

#[tokio::test]
async fn the_board_list_asks_the_jql_card_fields_and_page_size_and_sends_the_token_back() {
    let server = MockServer::start().await;
    let jql = "status in (10008, 10006) AND (fixVersion is EMPTY)";
    let fields = "summary,status,issuetype,priority,assignee,parent,labels,updated";
    let first_page = fixture("issues/board-issues-page.json");
    let token = first_page["nextPageToken"].as_str().unwrap().to_owned();
    Mock::given(method("GET"))
        .and(path("/rest/software/1.0/board/3/issue"))
        .and(query_param("jql", jql))
        .and(query_param("fields", fields))
        .and(query_param("maxResults", "100"))
        .and(query_param("nextPageToken", token.as_str()))
        .respond_with(json_answer("issues/search-empty.json"))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/software/1.0/board/3/issue"))
        .and(query_param("jql", jql))
        .and(query_param("fields", fields))
        .and(query_param("maxResults", "100"))
        .respond_with(json_answer("issues/board-issues-page.json"))
        .expect(1)
        .mount(&server)
        .await;
    let jira = client_for(&server);
    let query = board_query(Some("fixVersion is EMPTY"));

    let first = jira.board_issues_page(&query, None).await.unwrap();
    jira.board_issues_page(&query, first.next_page_token.as_deref())
        .await
        .unwrap();

    assert!(first.continues());
    let keys: Vec<&str> = first.issues.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(keys, ["OPS-1", "OPS-2"]);
}

#[tokio::test]
async fn each_section_list_asks_the_row_fields_under_the_project_clause_by_token() {
    let fields = ROW_FIELDS.join(",");
    let first_page = fixture("issues/board-issues-page.json");
    let token = first_page["nextPageToken"].as_str().unwrap().to_owned();
    for (list, route) in [
        (
            SectionList::Sprint(14),
            "/rest/software/1.0/sprint/14/issue",
        ),
        (
            SectionList::Backlog(1),
            "/rest/software/1.0/board/1/backlog",
        ),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(route))
            .and(query_param("jql", "project = CASE"))
            .and(query_param("fields", fields.as_str()))
            .and(query_param("maxResults", "100"))
            .and(query_param("nextPageToken", token.as_str()))
            .respond_with(json_answer("issues/search-empty.json"))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(route))
            .and(query_param("jql", "project = CASE"))
            .and(query_param("fields", fields.as_str()))
            .and(query_param("maxResults", "100"))
            .and(query_param_is_missing("nextPageToken"))
            .respond_with(json_answer("issues/board-issues-page.json"))
            .expect(1)
            .mount(&server)
            .await;
        let jira = client_for(&server);
        let query = SectionQuery {
            clauses: Vec::new(),
            list,
            project_key: "CASE".to_owned(),
        };

        let first = jira.section_page(&query, None).await.unwrap();
        jira.section_page(&query, first.next_page_token.as_deref())
            .await
            .unwrap();

        let keys: Vec<&str> = first.issues.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["OPS-1", "OPS-2"], "{route}");
    }
}

#[tokio::test]
async fn a_captured_board_list_gives_each_parent_with_its_type_level() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/software/1.0/board/3/issue"))
        .respond_with(json_answer("issues/board-issues.json"))
        .mount(&server)
        .await;

    let page = client_for(&server)
        .board_issues_page(&board_query(None), None)
        .await
        .unwrap();

    let levels: Vec<(&str, Option<i32>, Option<i32>)> = page
        .issues
        .iter()
        .map(|row| {
            let own = row
                .fields
                .issuetype
                .as_ref()
                .and_then(|kind| kind.hierarchy_level);
            let parent = row
                .fields
                .parent
                .as_ref()
                .and_then(|parent| parent.fields.as_ref())
                .and_then(|fields| fields.issuetype.as_ref())
                .and_then(|kind| kind.hierarchy_level);
            (row.key.as_str(), own, parent)
        })
        .collect();
    assert_eq!(
        levels,
        [
            ("CASE1-1", Some(1), None),
            ("CASE1-2", Some(0), None),
            ("CASE1-3", Some(0), Some(1)),
            ("CASE1-4", Some(0), None),
            ("CASE1-5", Some(0), Some(1)),
            ("CASE1-6", Some(0), None),
            ("CASE1-7", Some(-1), Some(0)),
        ]
    );
    assert!(!page.continues());
}

#[tokio::test(start_paused = true)]
async fn a_429_on_a_board_read_is_sent_once() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2"))
        .mount(&server)
        .await;
    let jira = client_for(&server);

    let configuration = jira.board_configuration(3).await.unwrap_err();
    let page = jira
        .board_issues_page(&board_query(None), None)
        .await
        .unwrap_err();

    assert_eq!(configuration, JiraError::rate_limited(Some(2)));
    assert_eq!(page, JiraError::rate_limited(Some(2)));
    assert_eq!(count(&server).await, 2);
}

#[tokio::test]
async fn a_field_refusal_with_empty_error_messages_keeps_its_text_under_the_field() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/api/3/issue"))
        .respond_with(raw_answer(400, "errors/create-refused-by-field.json"))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .create_issue(&new_issue())
        .await
        .unwrap_err();

    let JiraError::Status {
        code: 400,
        messages,
        fields,
    } = error
    else {
        panic!("expected a 400 status");
    };
    assert_eq!(messages, Vec::<String>::new());
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].id, "customfield_10050");
    assert_eq!(fields[0].text, "Severity is required.");
}

#[tokio::test]
async fn comments_page_asks_oldest_first_from_the_offset_and_decodes_the_fixture() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-1/comment"))
        .and(query_param("orderBy", "created"))
        .and(query_param("startAt", "0"))
        .and(query_param("maxResults", "100"))
        .and(header("authorization", basic().as_str()))
        .respond_with(json_answer("issues/comments-page.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client_for(&server)
        .comments_page("CASE-1", 0)
        .await
        .unwrap();

    assert_eq!((page.start_at, page.max_results, page.total), (0, 100, 3));
    assert_eq!(page.comments.len(), 2);
    let first = &page.comments[0];
    assert_eq!(first.id, "10001");
    assert_eq!(
        first
            .author
            .as_ref()
            .and_then(|a| a.display_name.as_deref()),
        Some("Riley Quinn")
    );
    assert_eq!(first.created, first.updated);
    assert_ne!(page.comments[1].created, page.comments[1].updated);
    assert_eq!(first.body.as_ref().unwrap()["type"], "doc");
    let requests = server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|request| request.method.as_str() == "GET")
    );
}

#[tokio::test]
async fn comments_page_sends_the_held_count_as_the_offset() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-1/comment"))
        .and(query_param("startAt", "100"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "startAt": 100, "maxResults": 100, "total": 101, "comments": []
        })))
        .expect(1)
        .mount(&server)
        .await;

    let page = client_for(&server)
        .comments_page("CASE-1", 100)
        .await
        .unwrap();

    assert_eq!(page.total, 101);
    assert_eq!(page.comments, Vec::new());
}

#[tokio::test]
async fn comments_page_decodes_a_comment_with_nulls_and_no_author() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-1/comment"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "startAt": 0, "maxResults": 100, "total": 3,
            "comments": [
                {"id": "1", "author": {"accountId": "a", "displayName": null}, "body": null},
                {"id": "2", "body": {"type": "doc", "version": 1, "content": []}, "created": "2026-11-18T09:15:00.000+0000"},
                {"id": "3", "author": null, "updated": null}
            ]
        })))
        .mount(&server)
        .await;

    let page = client_for(&server)
        .comments_page("CASE-1", 0)
        .await
        .unwrap();

    assert_eq!(page.comments.len(), 3);
    assert_eq!(page.comments[0].author.as_ref().unwrap().display_name, None);
    assert!(page.comments[0].body.is_none());
    assert!(page.comments[1].author.is_none());
    assert!(page.comments[2].author.is_none());
}

#[tokio::test]
async fn comments_page_a_429_is_sent_once_and_returned_with_its_wait() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-1/comment"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2"))
        .mount(&server)
        .await;

    let error = client_for(&server)
        .comments_page("CASE-1", 0)
        .await
        .unwrap_err();

    assert_eq!(error, JiraError::rate_limited(Some(2)));
    assert_eq!(count(&server).await, 1);
}

#[tokio::test]
async fn comments_page_keeps_the_status_of_a_refusal_and_of_an_unreadable_answer() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-404/comment"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "errorMessages": ["Issue does not exist or you do not have permission to see it."],
            "errors": {}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/3/issue/CASE-9/comment"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .mount(&server)
        .await;
    let client = client_for(&server);

    let refused = client.comments_page("CASE-404", 0).await.unwrap_err();
    let unreadable = client.comments_page("CASE-9", 0).await.unwrap_err();

    assert_eq!(refused.status_code(), Some(404));
    assert!(matches!(unreadable, JiraError::Decode(_)));
}
