#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

mod support;

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http_body_util::BodyExt;
use jira_api::local_jira::http::router;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use jira_api::{IssueQuery, PortScope};
use serde_json::{Value, json};
use tower::ServiceExt;

fn basic(token: &str) -> String {
    format!(
        "Basic {}",
        STANDARD.encode(format!("ana.ruiz@acme-labs.test:{token}"))
    )
}

async fn send_with(
    app: &Router,
    authorization: Option<String>,
    method: &str,
    uri: &str,
    payload: Option<Value>,
) -> (StatusCode, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(value) = authorization {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    let request = match payload {
        Some(value) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    payload: Option<Value>,
) -> (StatusCode, Value) {
    let (status, text) = send_with(app, Some(basic("fake-jira-token")), method, uri, payload).await;
    let value = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    };
    (status, value)
}

fn app() -> (FakeJira, Router) {
    let fake = FakeJira::mockup_world();
    let router = router(fake.clone());
    (fake, router)
}

#[tokio::test]
async fn myself_answers_the_manager() {
    let (_, app) = app();
    let (status, body) = send(&app, "GET", "/rest/api/3/myself", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["accountId"], json!("5b10ac8d82e05b22cc7d4ef5"));
    assert_eq!(body["displayName"], json!("Ana Ruiz"));
}

#[tokio::test]
async fn another_token_is_refused_everywhere_with_an_empty_body() {
    let (_, app) = app();
    for (method, uri) in [
        ("GET", "/rest/api/3/myself"),
        ("GET", "/rest/api/3/project/search"),
        ("GET", "/rest/api/3/issue/CASE-1"),
        ("POST", "/rest/api/3/search/jql"),
        ("GET", "/rest/api/3/label"),
    ] {
        let (status, text) = send_with(&app, Some(basic("another-token")), method, uri, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        assert!(text.is_empty(), "{uri}");
    }
    let (status, text) = send_with(&app, None, "GET", "/rest/api/3/myself", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(text, "");
}

#[tokio::test]
async fn an_unserved_route_answers_404_naming_it() {
    let (_, app) = app();
    let (status, text) = send_with(
        &app,
        Some(basic("fake-jira-token")),
        "GET",
        "/rest/api/3/filter",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(text, "fake-jira does not serve GET /rest/api/3/filter");
}

#[tokio::test]
async fn projects_page_with_start_at() {
    let (fake, app) = app();
    scenario::with_projects(&fake, 150);
    let (_, first) = send(
        &app,
        "GET",
        "/rest/api/3/project/search?startAt=0&maxResults=100&orderBy=name",
        None,
    )
    .await;
    let (_, second) = send(
        &app,
        "GET",
        "/rest/api/3/project/search?startAt=100&maxResults=100&orderBy=name",
        None,
    )
    .await;
    assert_eq!(first["values"].as_array().unwrap().len(), 100);
    assert_eq!(second["values"].as_array().unwrap().len(), 50);
    assert_eq!(first["maxResults"], json!(100));
}

#[tokio::test]
async fn a_project_can_withhold_its_epic_type_or_its_standard_types() {
    let (fake, app) = app();
    scenario::apply(&fake, "no-epic-type=CASE").unwrap();
    scenario::apply(&fake, "no-standard-type=OPS").unwrap();
    let mut offered = Vec::new();
    for project in ["CASE", "OPS"] {
        let uri = format!("/rest/api/3/issue/createmeta/{project}/issuetypes");
        let (_, types) = send(&app, "GET", &uri, None).await;
        let names: Vec<String> = types["issueTypes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|kind| kind["name"].as_str().unwrap().to_owned())
            .collect();
        offered.push(names);
    }

    assert!(offered[0].contains(&"Task".to_owned()));
    assert!(!offered[0].contains(&"Epic".to_owned()));
    assert_eq!(offered[1], ["Epic"]);
    let error = scenario::apply(&fake, "no-epic-type=NONE").unwrap_err();
    assert!(error.contains("NONE"), "{error}");
}

#[tokio::test]
async fn a_type_can_need_a_description_on_its_edit_screen_alone() {
    let (fake, app) = app();
    scenario::apply(&fake, "needs-description=CASE:Task").unwrap();
    let mut needed = Vec::new();
    for key in ["CASE-1", "CASE-2"] {
        let uri = format!("/rest/api/3/issue/{key}?expand=editmeta");
        let (_, issue) = send(&app, "GET", &uri, None).await;
        needed.push(issue["editmeta"]["fields"]["description"]["required"].clone());
    }

    assert_eq!(needed, [json!(true), json!(false)]);
    let error = scenario::apply(&fake, "needs-description=CASE:Riddle").unwrap_err();
    assert!(error.contains("Riddle"), "{error}");
}

#[tokio::test]
async fn one_issue_can_hold_a_field_its_type_lacks_or_must_fill_one() {
    let (fake, app) = app();
    scenario::apply(&fake, "issue-field=CASE1-1:Components").unwrap();
    scenario::apply(&fake, "issue-field=CASE-1:Labels!").unwrap();
    let mut read = Vec::new();
    for (key, field) in [
        ("CASE1-1", "components"),
        ("CASE1-2", "components"),
        ("CASE-1", "labels"),
        ("CASE-2", "labels"),
    ] {
        let uri = format!("/rest/api/3/issue/{key}?expand=editmeta");
        let (_, issue) = send(&app, "GET", &uri, None).await;
        let meta = &issue["editmeta"]["fields"][field];
        read.push((meta["required"].clone(), meta["allowedValues"].clone()));
    }

    assert_eq!(read[0], (json!(false), json!([])));
    assert!(read[1].0.is_null());
    assert_eq!(read[2].0, json!(true));
    assert_eq!(read[3].0, json!(false));
    let error = scenario::apply(&fake, "issue-field=CASE-1:Riddle").unwrap_err();
    assert!(error.contains("Riddle"), "{error}");
}

#[tokio::test]
async fn many_labels_come_in_pages_no_larger_than_the_fake_is_told() {
    let (fake, app) = app();
    scenario::apply(&fake, "many-labels=30:2").unwrap();

    let (_, first) = send(&app, "GET", "/rest/api/3/label?maxResults=1000", None).await;
    let total = first["total"].as_u64().unwrap();
    let uri = format!("/rest/api/3/label?maxResults=1000&startAt={}", total - 2);
    let (_, last) = send(&app, "GET", &uri, None).await;

    assert!(total >= 30, "{total}");
    assert_eq!(first["values"].as_array().unwrap().len(), 2);
    assert_eq!(first["isLast"], json!(false));
    assert_eq!(last["isLast"], json!(true));
}

#[tokio::test]
async fn createmeta_lists_types_and_fields() {
    let (_, app) = app();
    let (status, types) = send(
        &app,
        "GET",
        "/rest/api/3/issue/createmeta/CASE/issuetypes",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let bug = types["issueTypes"][0]["id"].as_str().unwrap().to_owned();
    let (status, fields) = send(
        &app,
        "GET",
        &format!("/rest/api/3/issue/createmeta/CASE/issuetypes/{bug}?startAt=0&maxResults=200"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let list = fields["fields"].as_array().unwrap();
    assert_eq!(list[0]["fieldId"], json!("summary"));
    let severity = list
        .iter()
        .find(|f| f["name"] == json!("Severity"))
        .unwrap();
    assert_eq!(severity["required"], json!(true));
    let (status, _) = send(
        &app,
        "GET",
        &format!("/rest/api/3/issue/createmeta/CASE/issuetypes/{bug}?maxResults=201"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_create_screen_route_answers_each_kind_of_bad_type_id_as_the_sandbox_does() {
    let (_, app) = app();
    for unknown in ["99999", "0", "10000"] {
        let (status, text) = send_with(
            &app,
            Some(basic("fake-jira-token")),
            "GET",
            &format!("/rest/api/3/issue/createmeta/CASE/issuetypes/{unknown}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{unknown}");
        assert_eq!(
            text, "",
            "an unknown id answers 404 with no body: {unknown}"
        );
    }
    for malformed in ["abc", "Task", "%20", "1a", "-1"] {
        let (status, body) = send(
            &app,
            "GET",
            &format!("/rest/api/3/issue/createmeta/CASE/issuetypes/{malformed}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{malformed}");
        assert!(body.get("fields").is_none(), "{malformed}");
        assert_eq!(body["errors"], json!({}), "{malformed}");
        assert_eq!(body["errorMessages"].as_array().unwrap().len(), 1);
    }
    let (status, body) = send(
        &app,
        "GET",
        "/rest/api/3/issue/createmeta/CASE/issuetypes/",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.get("issueTypes").is_some() && body.get("fields").is_none());
}

#[tokio::test]
async fn blank_unknown_and_forged_searches_answer_400() {
    let (_, app) = app();
    for (payload, message) in [
        (
            json!({"jql": ""}),
            "Unbounded JQL queries are not allowed here. Please add a search restriction to your query.",
        ),
        (
            json!({"fields": ["summary"]}),
            "Unbounded JQL queries are not allowed here. Please add a search restriction to your query.",
        ),
        (
            json!({"jql": "project = CASE", "nextPageToken": "forged"}),
            "The provided next page token is invalid or expired.",
        ),
    ] {
        let (status, body) = send(&app, "POST", "/rest/api/3/search/jql", Some(payload)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["errorMessages"], json!([message]));
    }
    let (status, body) = send(
        &app,
        "POST",
        "/rest/api/3/search/jql",
        Some(json!({"jql": "project = CASE AND colour = red"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["errorMessages"].as_array().unwrap().len(), 1);
    let (status, body) = send(
        &app,
        "POST",
        "/rest/api/3/search/jql",
        Some(json!({"jql": 5})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["errorMessages"],
        json!(["Invalid request payload. Refer to the REST API documentation and try again."])
    );
}

#[tokio::test]
async fn a_two_row_page_hands_over_a_token_for_the_other_two() {
    let (fake, app) = app();
    fake.with_world(|w| {
        for at in 1..=4 {
            let key = w.add_issue("CASE", "Task", &format!("First {at}"), "To Do", "Medium");
            w.issue_mut(&key).unwrap().labels = vec!["j4m-first".to_owned()];
        }
    });
    let jql = "project = CASE AND labels = j4m-first AND statusCategory != Done";
    let (status, first) = send(
        &app,
        "POST",
        "/rest/api/3/search/jql",
        Some(json!({"jql": jql, "maxResults": 2, "fields": ["summary", "labels"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["issues"].as_array().unwrap().len(), 2);
    assert_eq!(first["isLast"], json!(false));
    let token = first["nextPageToken"].as_str().unwrap().to_owned();
    let (_, second) = send(
        &app,
        "POST",
        "/rest/api/3/search/jql",
        Some(json!({"jql": jql, "maxResults": 2, "fields": ["summary", "labels"], "nextPageToken": token})),
    )
    .await;
    assert_eq!(second["issues"].as_array().unwrap().len(), 2);
    assert_eq!(second["isLast"], json!(true));
    let seen: Vec<&str> = first["issues"]
        .as_array()
        .unwrap()
        .iter()
        .chain(second["issues"].as_array().unwrap())
        .map(|row| row["key"].as_str().unwrap())
        .collect();
    let mut unique = seen.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), 4);
}

#[tokio::test]
async fn reading_and_transitioning_an_issue() {
    let (fake, app) = app();
    let (status, issue) = send(&app, "GET", "/rest/api/3/issue/CASE-1", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(issue["fields"]["description"]["type"], json!("doc"));
    let (_, short) = send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-1?fields=status,updated",
        None,
    )
    .await;
    assert_eq!(short["fields"].as_object().unwrap().len(), 2);
    let (status, list) = send(&app, "GET", "/rest/api/3/issue/CASE-1/transitions", None).await;
    assert_eq!(status, StatusCode::OK);
    let id = list["transitions"][0]["id"].as_str().unwrap().to_owned();
    let (status, body) = send(
        &app,
        "POST",
        "/rest/api/3/issue/CASE-1/transitions",
        Some(json!({"transition": {"id": id}})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(body, Value::Null);
    let (status, again) = send(
        &app,
        "POST",
        "/rest/api/3/issue/CASE-1/transitions",
        Some(json!({"transition": {"id": "0"}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        again["errorMessages"],
        json!(["Transition id '0' is not valid for this issue."])
    );
    let (status, missing) = send(&app, "GET", "/rest/api/3/issue/CASE-99", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        missing["errorMessages"],
        json!(["Issue does not exist or you do not have permission to see it."])
    );
    let calls: Vec<Call> = fake.requests().iter().map(|r| r.call).collect();
    assert_eq!(
        calls,
        [
            Call::ReadIssue,
            Call::ReadStatus,
            Call::Transitions,
            Call::RunTransition,
            Call::RunTransition,
            Call::ReadIssue,
        ]
    );
}

#[tokio::test]
async fn a_screened_transition_lists_its_fields_and_refuses_with_the_field_key() {
    let (fake, app) = app();
    fake.transition_screen("Done");
    let (_, list) = send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-1/transitions?expand=transitions.fields",
        None,
    )
    .await;
    let done = list["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["to"]["name"] == json!("Done"))
        .unwrap();
    assert_eq!(done["fields"]["resolution"]["name"], json!("Resolution"));
    assert_eq!(done["fields"]["resolution"]["required"], json!(true));
    let id = done["id"].as_str().unwrap().to_owned();
    let (status, body) = send(
        &app,
        "POST",
        "/rest/api/3/issue/CASE-1/transitions",
        Some(json!({"transition": {"id": id}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["errors"]["resolution"],
        json!("Resolution is required.")
    );
}

#[tokio::test]
async fn creating_and_editing_over_http() {
    let (_, app) = app();
    let (status, created) = send(
        &app,
        "POST",
        "/rest/api/3/issue",
        Some(json!({"fields": {"project": {"key": "CASE"}, "issuetype": {"name": "Task"}, "summary": "Made over http"}})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let key = created["key"].as_str().unwrap().to_owned();
    assert!(created["id"].is_string());
    assert!(created["self"].is_string());
    let (status, _) = send(
        &app,
        "PUT",
        &format!("/rest/api/3/issue/{key}"),
        Some(json!({"fields": {"priority": {"id": "2"}}})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, read) = send(
        &app,
        "GET",
        &format!("/rest/api/3/issue/{key}?fields=priority"),
        None,
    )
    .await;
    assert_eq!(read["fields"]["priority"]["name"], json!("High"));
}

#[tokio::test]
async fn the_edit_and_the_summary_read_over_http_are_recorded_as_their_own_calls() {
    let (fake, app) = app();
    let payload = json!({"fields": {"summary": "Over http"}});

    let (status, _) = send(
        &app,
        "PUT",
        "/rest/api/3/issue/CASE-3",
        Some(payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, read) = send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-3?fields=summary,updated",
        None,
    )
    .await;
    send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-3?fields=status,updated",
        None,
    )
    .await;

    assert_eq!(read["fields"]["summary"], json!("Over http"));
    let calls: Vec<(Call, String)> = fake
        .requests()
        .into_iter()
        .map(|seen| (seen.call, seen.detail))
        .collect();
    assert_eq!(
        calls,
        [
            (Call::EditIssue, payload.to_string()),
            (Call::ReadSummary, "summary,updated".to_owned()),
            (Call::ReadStatus, "status,updated".to_owned()),
        ]
    );
}

#[tokio::test]
async fn a_scenario_refuses_the_next_sign_in_project_and_issue_reads_once() {
    let (fake, app) = app();
    for spec in [
        "myself-refused=403",
        "myself-refused=404",
        "projects-refused=503",
        "issue-read-refused=CASE-1:500",
    ] {
        scenario::apply(&fake, spec).unwrap();
    }
    for (uri, answers) in [
        ("/rest/api/3/myself", vec![403, 404, 200]),
        (
            "/rest/api/3/project/search?startAt=0&maxResults=100&orderBy=name",
            vec![503, 200],
        ),
        ("/rest/api/3/issue/CASE-1", vec![500, 200]),
    ] {
        for answer in answers {
            let (status, _) = send(&app, "GET", uri, None).await;
            assert_eq!(status.as_u16(), answer, "{uri}");
        }
    }
}

#[tokio::test]
async fn a_scenario_keeps_one_kind_of_read_waiting() {
    let (fake, app) = app();
    for spec in [
        "projects-delay=300",
        "issue-read-delay=CASE-1:300",
        "offers-delay=CASE-1:300",
    ] {
        scenario::apply(&fake, spec).unwrap();
    }
    for (uri, waits) in [
        (
            "/rest/api/3/project/search?startAt=0&maxResults=100&orderBy=name",
            true,
        ),
        ("/rest/api/3/issue/CASE-1", true),
        ("/rest/api/3/issue/CASE-1/transitions", true),
        ("/rest/api/3/issue/CASE-2", false),
        ("/rest/api/3/myself", false),
    ] {
        let asked = std::time::Instant::now();
        let (status, _) = send(&app, "GET", uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert_eq!(asked.elapsed().as_millis() >= 300, waits, "{uri}");
    }
    scenario::apply(&fake, "issue-edit-delay=CASE-1:300").unwrap();
    for (issue, waits) in [("CASE-1", true), ("CASE-2", false)] {
        let asked = std::time::Instant::now();
        let edit = json!({"fields": {"summary": "Another title"}});
        let uri = format!("/rest/api/3/issue/{issue}");
        let (status, _) = send(&app, "PUT", &uri, Some(edit)).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{uri}");
        assert_eq!(asked.elapsed().as_millis() >= 300, waits, "{uri}");
    }
}

#[tokio::test]
async fn a_scenario_ends_a_page_where_its_token_says_otherwise() {
    for (spec, last, token) in [
        ("open-page-ends=CASE:1:token", true, true),
        ("open-page-ends=CASE:1:no-token", false, false),
    ] {
        let (fake, app) = app();
        scenario::apply(&fake, spec).unwrap();
        let asked = json!({
            "jql": "project = \"CASE\" AND statusCategory != Done ORDER BY priority DESC, updated DESC",
            "fields": ["summary"],
            "maxResults": 2
        });
        let (status, body) = send(&app, "POST", "/rest/api/3/search/jql", Some(asked)).await;
        assert_eq!(status, StatusCode::OK, "{spec}");
        assert_eq!(body["issues"].as_array().unwrap().len(), 2, "{spec}");
        assert_eq!(body["isLast"], json!(last), "{spec}");
        assert_eq!(body["nextPageToken"].is_string(), token, "{spec}");
    }
}

#[tokio::test]
async fn a_scenario_keeps_the_updated_time_of_an_issue_that_is_edited() {
    let (fake, app) = app();
    scenario::apply(&fake, "edit-keeps-date=CASE-1").unwrap();
    for (issue, kept) in [("CASE-1", true), ("CASE-2", false)] {
        let uri = format!("/rest/api/3/issue/{issue}");
        let (_, before) = send(&app, "GET", &uri, None).await;
        let edit = json!({"fields": {"summary": "Another title"}});
        send(&app, "PUT", &uri, Some(edit)).await;
        let (_, after) = send(&app, "GET", &uri, None).await;
        assert_eq!(after["fields"]["summary"], json!("Another title"), "{uri}");
        let same = before["fields"]["updated"] == after["fields"]["updated"];
        assert_eq!(same, kept, "{uri}");
    }
}

#[tokio::test]
async fn a_scenario_limits_a_page_with_the_wait_it_names_as_often_as_it_says() {
    let (fake, app) = app();
    for spec in [
        "open-page-waits=CASE:1:-:1",
        "open-page-waits=CASE:1:soon:1",
        "open-page-waits=CASE:1:600:2",
    ] {
        scenario::apply(&fake, spec).unwrap();
    }
    let asked = json!({
        "jql": "project = \"CASE\" AND statusCategory != Done ORDER BY priority DESC, updated DESC",
        "fields": ["summary"],
        "maxResults": 100
    });
    for wait in [None, Some("soon"), Some("600"), Some("600")] {
        let request = Request::builder()
            .method("POST")
            .uri("/rest/api/3/search/jql")
            .header(header::AUTHORIZATION, basic("fake-jira-token"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(asked.to_string()))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        let header = response.headers().get(header::RETRY_AFTER);
        assert_eq!(header.map(|held| held.to_str().unwrap()), wait);
    }
    let (status, _) = send(&app, "POST", "/rest/api/3/search/jql", Some(asked)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn refused_writes_over_http() {
    let (fake, app) = app();
    fake.refuse_writes(503);
    let (status, _) = send(
        &app,
        "PUT",
        "/rest/api/3/issue/CASE-1",
        Some(json!({"fields": {"priority": {"id": "2"}}})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (status, _) = send(&app, "GET", "/rest/api/3/issue/CASE-1", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn revoke_answers_401_with_an_empty_body() {
    let (fake, app) = app();
    fake.revoke();
    let (status, text) = send_with(
        &app,
        Some(basic("fake-jira-token")),
        "GET",
        "/rest/api/3/myself",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(text, "");
}

#[tokio::test]
async fn agile_routes_describe_the_boards() {
    let (_, app) = app();
    let (status, boards) = send(
        &app,
        "GET",
        "/rest/agile/1.0/board?projectKeyOrId=CASE",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(boards["values"][0]["name"], json!("CASE board"));
    let (status, config) = send(&app, "GET", "/rest/agile/1.0/board/1/configuration", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(config["filter"]["id"], json!("10000"));
    let (status, sprints) = send(
        &app,
        "GET",
        "/rest/agile/1.0/board/1/sprint?state=active,future",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sprints["values"][0]["name"], json!("Sprint 14"));
    let (status, _) = send(&app, "GET", "/rest/agile/1.0/board/2/sprint", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn project_search_answers_400_unless_it_has_the_contract_shape() {
    let (fake, app) = app();
    scenario::apply(&fake, "alpha-to-zulu").unwrap();
    let base = "/rest/api/3/project/search";
    for query in [
        "startAt=0&maxResults=100",
        "startAt=0&maxResults=100&orderBy=key",
        "startAt=0&maxResults=200&orderBy=name",
        "startAt=0&maxResults=0&orderBy=name",
        "startAt=0&orderBy=name",
        "orderBy=name&maxResults=100",
        "startAt=-1&maxResults=100&orderBy=name",
        "startAt=0&maxResults=100&orderBy=name&query=zulu",
    ] {
        let (status, _) = send(&app, "GET", &format!("{base}?{query}"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
    }
    assert_eq!(fake.requests().len(), 0);
    for query in [
        "maxResults=1&orderBy=name&startAt=0",
        "startAt=200&maxResults=100&orderBy=name",
        "startAt=0&maxResults=100&orderBy=NAME",
        "startAt=0&maxResults=100&orderBy=%20name%20",
    ] {
        let (status, _) = send(&app, "GET", &format!("{base}?{query}"), None).await;
        assert_eq!(status, StatusCode::OK, "{query}");
    }
}

#[tokio::test]
async fn alpha_to_zulu_lists_alpha_first_and_zulu_alone_on_page_three() {
    let (fake, app) = app();
    scenario::apply(&fake, "alpha-to-zulu").unwrap();
    let page = |start: u32| {
        format!("/rest/api/3/project/search?startAt={start}&maxResults=100&orderBy=name")
    };
    let (_, first) = send(&app, "GET", &page(0), None).await;
    let (_, third) = send(&app, "GET", &page(200), None).await;
    assert_eq!(first["values"][0]["key"], json!("ALPHA"));
    assert_eq!(first["isLast"], json!(false));
    assert_eq!(third["values"].as_array().unwrap().len(), 1);
    assert_eq!(third["values"][0]["name"], json!("Zulu Unit"));
    assert_eq!(third["isLast"], json!(true));
}

#[tokio::test]
async fn the_epic_edit_scenario_serves_the_chains_one_offer() {
    let (fake, app) = app();
    scenario::apply(&fake, "epic-edit").unwrap();
    let chain = fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.project == "CASE" && issue.summary == "Chained epic")
            .unwrap()
            .key
            .clone()
    });

    let (status, body) = send(
        &app,
        "GET",
        &format!("/rest/api/3/issue/{chain}/transitions"),
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let targets: Vec<&Value> = body["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|offer| &offer["to"]["name"])
        .collect();
    assert_eq!(targets, [&json!("In Progress")]);
}

#[tokio::test]
async fn the_statuses_route_answers_each_type_with_its_categories() {
    let (fake, app) = app();

    let (status, body) = send(&app, "GET", "/rest/api/3/project/CASE/statuses", None).await;

    assert_eq!(status, StatusCode::OK);
    let entries = body.as_array().unwrap();
    assert_eq!(entries.len(), 4);
    let names: Vec<_> = entries[0]["statuses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap(),
                s["statusCategory"]["key"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            ("To Do", "new"),
            ("In Progress", "indeterminate"),
            ("In Review", "indeterminate"),
            ("Done", "done"),
        ]
    );
    let calls: Vec<_> = fake
        .requests()
        .iter()
        .map(|r| (r.call, r.target.clone()))
        .collect();
    assert_eq!(calls, [(Call::ProjectStatuses, "CASE".to_owned())]);
}

#[tokio::test]
async fn the_statuses_route_answers_404_for_an_unknown_project_and_401_when_revoked() {
    let (fake, app) = app();

    let (status, body) = send(&app, "GET", "/rest/api/3/project/NOPE/statuses", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body["errorMessages"][0]
            .as_str()
            .unwrap()
            .contains("No project")
    );

    fake.revoke();
    let (status, text) = send_with(
        &app,
        Some(basic("fake-jira-token")),
        "GET",
        "/rest/api/3/project/CASE/statuses",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(text, "");
}

#[tokio::test]
async fn the_assignable_route_takes_an_issue_key_with_or_without_a_project() {
    let app = router(FakeJira::mockup_world());

    let (by_issue, people) = send(
        &app,
        "GET",
        "/rest/api/3/user/assignable/search?issueKey=CASE-1",
        None,
    )
    .await;
    let (unknown, refusal) = send(
        &app,
        "GET",
        "/rest/api/3/user/assignable/search?issueKey=NOPE-1",
        None,
    )
    .await;
    let (with_project, _) = send(
        &app,
        "GET",
        "/rest/api/3/user/assignable/search?project=CASE&issueKey=NOPE-1",
        None,
    )
    .await;

    assert_eq!(by_issue, StatusCode::OK);
    assert_ne!(people.as_array().unwrap().len(), 0);
    assert_eq!(unknown, StatusCode::NOT_FOUND);
    assert!(
        refusal
            .to_string()
            .contains("Issue does not exist or you do not have permission to see it.")
    );
    assert_eq!(with_project, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_read_of_one_paragraph_field_and_updated_is_a_content_read() {
    let (fake, app) = app();

    for fields in [
        "description,updated",
        "environment,updated",
        "customfield_10001,updated",
        "labels,updated",
        "description,status",
    ] {
        send(
            &app,
            "GET",
            &format!("/rest/api/3/issue/CASE-3?fields={fields}"),
            None,
        )
        .await;
    }

    let calls: Vec<Call> = fake.requests().into_iter().map(|seen| seen.call).collect();
    assert_eq!(
        calls,
        [
            Call::ReadContent,
            Call::ReadContent,
            Call::ReadContent,
            Call::ReadStatus,
            Call::ReadStatus,
        ]
    );
}

#[tokio::test]
async fn a_sprint_restated_over_http_changes_on_its_board_and_on_its_issues() {
    let (_, app) = app();
    let sprint = "/rest/agile/1.0/sprint/14";
    let board = "/rest/agile/1.0/board/1/sprint?state=active";
    let body = json!({"issues": ["CASE-1"]});
    send(&app, "POST", &format!("{sprint}/issue"), Some(body)).await;

    let named = json!({"name": "Sprint 14 again", "endDate": "2027-12-11T00:30:00.000Z"});
    let (renamed, _) = send(&app, "POST", sprint, Some(named)).await;
    let (_, active) = send(&app, "GET", board, None).await;
    let (closed, _) = send(&app, "POST", sprint, Some(json!({"state": "closed"}))).await;
    let (_, none) = send(&app, "GET", board, None).await;
    let (_, backlog) = send(
        &app,
        "GET",
        "/rest/software/1.0/board/1/backlog?fields=summary",
        None,
    )
    .await;
    let (gone, _) = send(&app, "POST", "/rest/agile/1.0/sprint/99", Some(json!({}))).await;
    let (odd, _) = send(&app, "POST", sprint, Some(json!({"colour": "red"}))).await;

    assert_eq!((renamed, closed), (StatusCode::OK, StatusCode::OK));
    assert_eq!(active["values"][0]["name"], json!("Sprint 14 again"));
    assert_eq!(
        active["values"][0]["endDate"],
        json!("2027-12-11T00:30:00.000Z")
    );
    assert_eq!(none["values"], json!([]));
    assert!(backlog.to_string().contains("CASE-1"), "{backlog}");
    assert_eq!(
        (gone, odd),
        (StatusCode::NOT_FOUND, StatusCode::BAD_REQUEST)
    );
}

#[tokio::test]
async fn the_move_routes_and_the_software_sprint_list_answer_over_http() {
    let (fake, app) = app();
    let body = json!({"issues": ["CASE-1"]});

    let (moved, _) = send(
        &app,
        "POST",
        "/rest/agile/1.0/sprint/16/issue",
        Some(body.clone()),
    )
    .await;
    let (listed, list) = send(
        &app,
        "GET",
        "/rest/software/1.0/sprint/16/issue?fields=summary",
        None,
    )
    .await;
    let (back, _) = send(&app, "POST", "/rest/agile/1.0/backlog/issue", Some(body)).await;
    let (_, empty) = send(
        &app,
        "GET",
        "/rest/software/1.0/sprint/16/issue?fields=summary",
        None,
    )
    .await;
    let (gone, _) = send(&app, "GET", "/rest/software/1.0/sprint/999999/issue", None).await;

    assert_eq!(
        (moved, listed, back),
        (
            StatusCode::NO_CONTENT,
            StatusCode::OK,
            StatusCode::NO_CONTENT
        )
    );
    assert_eq!(list["issues"][0]["key"], json!("CASE-1"));
    assert_eq!(empty["issues"], json!([]));
    assert_eq!(gone, StatusCode::NOT_FOUND);
    let calls: Vec<Call> = fake.requests().into_iter().map(|call| call.call).collect();
    assert_eq!(
        calls,
        [
            Call::MoveToSprint,
            Call::SprintIssues,
            Call::MoveToBacklog,
            Call::SprintIssues,
            Call::SprintIssues
        ]
    );
}

#[tokio::test]
async fn the_faulted_and_workflow_move_settings_refuse_over_http_without_a_retry_after() {
    let sites = [
        (
            vec![
                "move-limited=Sprint 16",
                "move-limited=backlog",
                "move-fail=Sprint 15",
            ],
            [
                (Some(16), StatusCode::TOO_MANY_REQUESTS),
                (None, StatusCode::TOO_MANY_REQUESTS),
                (Some(15), StatusCode::INTERNAL_SERVER_ERROR),
                (Some(14), StatusCode::NO_CONTENT),
            ],
        ),
        (
            vec!["move-fail=backlog"],
            [
                (Some(16), StatusCode::NO_CONTENT),
                (None, StatusCode::INTERNAL_SERVER_ERROR),
                (Some(15), StatusCode::NO_CONTENT),
                (Some(14), StatusCode::NO_CONTENT),
            ],
        ),
    ];

    for (settings, answers) in sites {
        let (fake, app) = app();
        for setting in &settings {
            scenario::apply(&fake, setting).unwrap();
        }
        for (sprint, expected) in answers {
            let path = sprint.map_or_else(
                || "/rest/agile/1.0/backlog/issue".to_owned(),
                |id: u64| format!("/rest/agile/1.0/sprint/{id}/issue"),
            );
            let request = Request::post(&path)
                .header(header::AUTHORIZATION, basic("fake-jira-token"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"issues": ["CASE-1"]}).to_string()))
                .unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();

            assert_eq!(reply.status(), expected, "{settings:?} {path}");
            assert!(reply.headers().get("Retry-After").is_none(), "{path}");
        }
    }
}

#[tokio::test]
async fn the_project_issue_types_of_a_company_managed_project_carry_their_levels() {
    let (_, app) = app();

    let (status, body) = send(
        &app,
        "GET",
        "/rest/api/3/issuetype/project?projectId=10000",
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    let levels: Vec<(&str, i64)> = items
        .iter()
        .map(|t| {
            (
                t["name"].as_str().unwrap(),
                t["hierarchyLevel"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(levels, [("Bug", 0), ("Story", 0), ("Task", 0), ("Epic", 1)]);
    assert_eq!(items[0]["id"], json!("10100"));
}

#[tokio::test]
async fn project_issue_types_carry_only_the_id_name_level_and_subtask_flag() {
    let (_, app) = app();
    for (id, key) in [("10000", "CASE"), ("10001", "CASE1")] {
        let uri = format!("/rest/api/3/issuetype/project?projectId={id}");
        let creatable = format!("/rest/api/3/issue/createmeta/{key}/issuetypes");

        let (_, body) = send(&app, "GET", &uri, None).await;
        let (_, listed) = send(&app, "GET", &creatable, None).await;

        let items = body.as_array().unwrap();
        for item in items {
            let mut names: Vec<&str> = item
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            names.sort_unstable();
            assert_eq!(names, ["hierarchyLevel", "id", "name", "subtask"], "{key}");
        }
        let ids = |types: &[Value]| types.iter().map(|t| t["id"].clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(items),
            ids(listed["issueTypes"].as_array().unwrap()),
            "{key}"
        );
    }
}

#[tokio::test]
async fn project_issue_types_refuses_a_missing_a_lettered_and_an_unknown_id() {
    let (_, app) = app();
    for (uri, status, text) in [
        (
            "/rest/api/3/issuetype/project",
            StatusCode::BAD_REQUEST,
            "The projectId parameter is required.",
        ),
        (
            "/rest/api/3/issuetype/project?projectId=abc",
            StatusCode::BAD_REQUEST,
            "'abc' is not a valid ID.",
        ),
        (
            "/rest/api/3/issuetype/project?projectId=999999999",
            StatusCode::NOT_FOUND,
            "No project could be found with id '999999999'.",
        ),
    ] {
        let (answered, body) = send(&app, "GET", uri, None).await;

        assert_eq!(answered, status, "{uri}");
        assert_eq!(body["errorMessages"], json!([text]), "{uri}");
    }
}

#[tokio::test]
async fn project_issue_types_refuses_another_token() {
    let (_, app) = app();

    let (status, text) = send_with(
        &app,
        Some(basic("another-token")),
        "GET",
        "/rest/api/3/issuetype/project?projectId=10000",
        None,
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(text, "");
}

#[tokio::test]
async fn each_search_shape_is_logged_under_its_own_call() {
    let (fake, app) = app();
    let head = "project = CASE AND issuetype in (10103)";
    for jql in [
        format!("{head} AND statusCategory != Done ORDER BY updated DESC"),
        format!("{head} AND statusCategory = Done ORDER BY updated DESC"),
        "project = CASE AND parent in (CASE-1) ORDER BY updated DESC".to_owned(),
        "project = CASE AND parent = CASE-1 ORDER BY status ASC".to_owned(),
        "project = CASE AND statusCategory != Done ORDER BY priority DESC, updated DESC".to_owned(),
        format!("{head} AND statusCategory != Done ORDER BY key ASC"),
        format!("{head} ORDER BY updated DESC"),
    ] {
        let (status, _) = send(
            &app,
            "POST",
            "/rest/api/3/search/jql",
            Some(json!({"jql": jql})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{jql}");
    }

    let calls: Vec<Call> = fake.requests().iter().map(|r| r.call).collect();

    assert_eq!(
        calls,
        [
            Call::SearchEpicRows,
            Call::SearchDoneEpics,
            Call::SearchProgress,
            Call::SearchChildren,
            Call::SearchOpen,
            Call::SearchOpenEpics,
            Call::SearchEpics,
        ]
    );
}

#[tokio::test]
async fn the_candidate_search_and_the_membership_read_are_recorded_by_their_fields() {
    let (fake, app) = app();
    fake.with_world(|w| w.issue_mut("CASE-2").unwrap().parent = Some("CASE-1".to_owned()));
    fake.clear_requests();
    let jql = "project = CASE AND issuetype in (10103) AND statusCategory != Done ORDER BY key ASC";

    let (status, _) = send(
        &app,
        "POST",
        "/rest/api/3/search/jql",
        Some(json!({
            "jql": jql,
            "fields": ["summary", "status", "issuetype", "assignee", "parent", "labels", "updated"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-2?fields=parent,status,updated",
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["fields"]["parent"]["key"], json!("CASE-1"));
    assert!(body["fields"]["updated"].is_string());
    let calls: Vec<Call> = fake.requests().into_iter().map(|seen| seen.call).collect();
    assert_eq!(calls, [Call::SearchCandidates, Call::ReadRow]);
}

#[tokio::test]
async fn the_epic_and_issue_row_reads_over_http_are_recorded_apart_from_the_other_issue_reads() {
    let (fake, app) = app();
    fake.clear_requests();

    let (status, body) = send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-1?fields=summary,status,assignee,updated",
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["key"], json!("CASE-1"));
    let (status, _) = send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-2?fields=summary,status,issuetype,priority,assignee,parent,labels,updated",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let calls: Vec<Call> = fake.requests().into_iter().map(|seen| seen.call).collect();
    assert_eq!(calls, [Call::ReadRow, Call::ReadRow]);
}

#[tokio::test]
async fn the_board_configuration_and_board_list_routes_answer_over_http() {
    let (fake, app) = app();
    scenario::apply(&fake, "board-rank").unwrap();
    let (status, config) = send(&app, "GET", "/rest/agile/1.0/board/2/configuration", None).await;
    assert_eq!(status, StatusCode::OK);
    let to_do = config["columnConfig"]["columns"][1]["statuses"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let uri = format!(
        "/rest/software/1.0/board/2/issue?jql=status%20in%20({to_do})&fields=summary,status&maxResults=2"
    );

    let (status, first) = send(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["issues"][0]["key"], json!("CASE1-1"));
    assert_eq!(first["issues"][1]["key"], json!("CASE1-2"));
    assert_eq!(first["isLast"], json!(false));
    assert!(first["issues"][0]["fields"].get("priority").is_none());
    let token = first["nextPageToken"].as_str().unwrap();
    let (status, second) = send(&app, "GET", &format!("{uri}&nextPageToken={token}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["issues"][0]["key"], json!("CASE1-3"));
    assert_eq!(second["isLast"], json!(true));
    let (status, _) = send(&app, "GET", "/rest/software/1.0/board/99/issue", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let calls: Vec<Call> = fake.requests().into_iter().map(|r| r.call).collect();
    assert_eq!(
        calls,
        [
            Call::BoardConfiguration,
            Call::BoardIssues,
            Call::BoardIssues,
            Call::BoardIssues,
        ]
    );
}

#[tokio::test]
async fn the_sprint_route_narrows_by_the_scrum_jql_and_keeps_rank_order() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::sprint_mix(&fake, None);
    let app = router(fake.clone());
    let (_, configuration) = send(&app, "GET", "/rest/agile/1.0/board/1/configuration", None).await;
    let to_do = configuration["columnConfig"]["columns"][0]["statuses"][0]["id"]
        .as_str()
        .unwrap();
    let uri = format!(
        "/rest/software/1.0/sprint/14/issue?jql=project%20%3D%20CASE%20AND%20status%20in%20({to_do})&fields=summary&maxResults=100"
    );

    let (status, listed) = send(&app, "GET", &uri, None).await;

    assert_eq!(status, StatusCode::OK);
    let keys: Vec<&str> = listed["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|issue| issue["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, mix.keys[..3]);
}

#[tokio::test]
async fn the_board_list_route_pages_by_start_at_and_max_results() {
    let (fake, app) = app();

    let (status, page) = send(
        &app,
        "GET",
        "/rest/agile/1.0/board?projectKeyOrId=MULTI&startAt=1&maxResults=1",
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["values"][0]["name"], json!("MULTI flow"));
    assert_eq!(page["startAt"], json!(1));
    assert_eq!(page["isLast"], json!(false));
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test]
async fn the_backlog_route_answers_rank_order_pages_and_refusals() {
    let fake = FakeJira::mockup_world();
    let mix = scenario::backlog_mix(&fake);
    let app = router(fake.clone());
    let uri =
        "/rest/software/1.0/board/1/backlog?jql=project%20%3D%20CASE&fields=summary&maxResults=2";

    let (status, first) = send(&app, "GET", uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["issues"][0]["key"], json!(mix.epic));
    assert_eq!(first["issues"][1]["key"], json!(mix.keys[6]));
    let token = first["nextPageToken"].as_str().unwrap();
    let (status, second) = send(&app, "GET", &format!("{uri}&nextPageToken={token}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["issues"][0]["key"], json!(mix.subtask));
    assert_eq!(second["isLast"], json!(true));
    let (status, _) = send(
        &app,
        "GET",
        &format!("{uri}&nextPageToken=not-a-page-token"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(&app, "GET", "/rest/software/1.0/board/99/backlog", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let calls: Vec<Call> = fake.requests().into_iter().map(|seen| seen.call).collect();
    assert_eq!(calls, [Call::BoardBacklog; 4]);
}

#[tokio::test]
async fn the_sprint_list_route_pages_by_start_at_and_max_results() {
    let (_, app) = app();

    let (status, page) = send(
        &app,
        "GET",
        "/rest/agile/1.0/board/1/sprint?state=active,future&startAt=1&maxResults=1",
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["values"].as_array().unwrap().len(), 1);
    assert_eq!(page["values"][0]["name"], json!("Sprint 15"));
    assert_eq!(page["isLast"], json!(false));
}

#[tokio::test]
async fn the_filter_and_rank_routes_serve_the_boards_filter_and_move_the_rank() {
    let (fake, app) = app();
    let rank = scenario::kanban_rank(&fake);

    let (status, configuration) =
        send(&app, "GET", "/rest/agile/1.0/board/2/configuration", None).await;
    assert_eq!(status, StatusCode::OK);
    let id = configuration["filter"]["id"].as_str().unwrap();
    let (status, filter) = send(&app, "GET", &format!("/rest/api/3/filter/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(filter["jql"], json!("project = CASE1 ORDER BY Rank ASC"));
    let (status, _) = send(&app, "GET", "/rest/api/3/filter/999", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let moved = json!({"issues": [rank.medium], "rankBeforeIssue": rank.low});
    let (status, answer) = send(&app, "PUT", "/rest/agile/1.0/issue/rank", Some(moved)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(answer, Value::Null);
    let (_, listed) = send(&app, "GET", "/rest/software/1.0/board/2/backlog", None).await;
    assert_eq!(listed["issues"][0]["key"], json!(rank.medium));

    let calls: Vec<Call> = fake.requests().into_iter().map(|seen| seen.call).collect();
    assert_eq!(
        calls,
        [
            Call::BoardConfiguration,
            Call::Filter,
            Call::Filter,
            Call::RankIssues,
            Call::BoardBacklog,
        ]
    );
}

#[tokio::test]
async fn a_ranked_fallback_search_is_logged_as_a_search() {
    let (fake, app) = app();
    let jql = "(project = CASE1) AND status in (20010) AND labels = j4m-x ORDER BY Rank ASC";

    let (status, _) = send(
        &app,
        "POST",
        "/rest/api/3/search/jql",
        Some(json!({"jql": jql, "fields": ["summary"], "maxResults": 100})),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let seen = fake.requests().pop().unwrap();
    assert_eq!((seen.call, seen.target.as_str()), (Call::Search, "CASE1"));
}

#[tokio::test]
async fn a_deleted_issue_answers_404_everywhere_and_leaves_the_board() {
    let (fake, app) = app();
    scenario::card_move_rank(&fake);
    let board = fake
        .with_world(|world| world.board_id_named("CASE1 board"))
        .unwrap();

    let (status, _) = send(&app, "DELETE", "/rest/api/3/issue/CASE1-1", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let gone = "Issue does not exist or you do not have permission to see it.";
    for (method, uri, payload) in [
        ("GET", "/rest/api/3/issue/CASE1-1", None),
        ("GET", "/rest/api/3/issue/CASE1-1/transitions", None),
        (
            "POST",
            "/rest/api/3/issue/CASE1-1/transitions",
            Some(json!({"transition": {"id": "11"}})),
        ),
        ("DELETE", "/rest/api/3/issue/CASE1-1", None),
    ] {
        let (status, body) = send(&app, method, uri, payload).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
        assert_eq!(body["errorMessages"][0], json!(gone), "{method} {uri}");
    }
    let (_, list) = send(
        &app,
        "GET",
        &format!("/rest/software/1.0/board/{board}/issue?fields=summary"),
        None,
    )
    .await;
    let keys: Vec<&str> = list["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["CASE1-2", "CASE1-3"]);
}

#[tokio::test]
async fn the_label_route_ignores_query_and_pages_by_start_and_size() {
    let (fake, app) = app();
    fake.with_world(|world| {
        world.issue_mut("CASE-1").unwrap().labels = vec!["alpha".to_owned(), "beta".to_owned()];
        world.issue_mut("CASE-2").unwrap().labels = vec!["gamma".to_owned()];
    });

    let (status, all) = send(&app, "GET", "/rest/api/3/label?query=zzz", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all["values"], json!(["alpha", "beta", "gamma"]));
    assert_eq!(all["isLast"], json!(true));
    let (_, one) = send(
        &app,
        "GET",
        "/rest/api/3/label?startAt=0&maxResults=1",
        None,
    )
    .await;
    assert_eq!(one["values"], json!(["alpha"]));
    assert_eq!(one["isLast"], json!(false));
    let (_, last) = send(
        &app,
        "GET",
        "/rest/api/3/label?startAt=2&maxResults=1",
        None,
    )
    .await;
    assert_eq!(last["values"], json!(["gamma"]));
    assert_eq!(last["isLast"], json!(true));
    let (_, past) = send(&app, "GET", "/rest/api/3/label?startAt=9", None).await;
    assert_eq!(past["values"], json!([]));
}

#[tokio::test]
async fn a_field_refusal_leaves_error_messages_empty_and_the_text_under_the_field() {
    let (_, app) = app();

    let (status, refusal) = send(
        &app,
        "POST",
        "/rest/api/3/issue",
        Some(json!({"fields": {
            "project": {"key": "CASE1"},
            "issuetype": {"name": "Task"},
            "summary": "x",
            "priority": {"name": "High"},
        }})),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refusal["errorMessages"], json!([]));
    assert_eq!(
        refusal["errors"]["priority"],
        json!("Field 'priority' cannot be set. It is not on the appropriate screen, or unknown.")
    );
}

#[tokio::test]
async fn a_route_the_per_view_note_does_not_list_is_still_refused() {
    let (_, app) = app();
    let (status, text) = send_with(
        &app,
        Some(basic("fake-jira-token")),
        "GET",
        "/rest/api/3/serverInfo",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(text, "fake-jira does not serve GET /rest/api/3/serverInfo");
}

#[tokio::test]
async fn the_comment_read_pages_over_http_and_the_book_arrangement_routes_serve() {
    let (fake, app) = app();
    scenario::with_comments(&fake, "CASE-2", 3);
    let (status, page) = send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-2/comment?orderBy=created&startAt=1&maxResults=1",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["total"], json!(3));
    assert_eq!(page["startAt"], json!(1));
    assert_eq!(page["comments"].as_array().unwrap().len(), 1);
    let (_, past) = send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-2/comment?startAt=3&maxResults=100",
        None,
    )
    .await;
    assert_eq!(
        (past["total"].clone(), past["comments"].clone()),
        (json!(3), json!([]))
    );

    let doc = json!({"type": "doc", "version": 1, "content": []});
    let (created, made) = send(
        &app,
        "POST",
        "/rest/api/3/issue/CASE-2/comment",
        Some(json!({"body": doc})),
    )
    .await;
    assert_eq!(created, StatusCode::CREATED);
    let id = made["id"].as_str().unwrap().to_owned();
    assert_eq!(made["created"], made["updated"]);
    let (edited, remade) = send(
        &app,
        "PUT",
        &format!("/rest/api/3/issue/CASE-2/comment/{id}"),
        Some(json!({"body": doc})),
    )
    .await;
    assert_eq!(edited, StatusCode::OK);
    assert_eq!(remade["id"], made["id"]);
    assert_ne!(remade["updated"], remade["created"]);
    let (_, all) = send(&app, "GET", "/rest/api/3/issue/CASE-2/comment", None).await;
    assert_eq!(all["total"], json!(4));
}

#[tokio::test]
async fn the_comment_routes_refuse_what_jira_refuses_and_nothing_else_is_served() {
    let (_, app) = app();
    let (gone, _) = send(&app, "GET", "/rest/api/3/issue/CASE-999/comment", None).await;
    assert_eq!(gone, StatusCode::NOT_FOUND);
    let (order, _) = send(
        &app,
        "GET",
        "/rest/api/3/issue/CASE-1/comment?orderBy=-created",
        None,
    )
    .await;
    assert_eq!(order, StatusCode::BAD_REQUEST);
    let (bare, _) = send_with(&app, None, "GET", "/rest/api/3/issue/CASE-1/comment", None).await;
    assert_eq!(bare, StatusCode::UNAUTHORIZED);
    let (bad, _) = send(
        &app,
        "POST",
        "/rest/api/3/issue/CASE-1/comment",
        Some(json!({"nope": 1})),
    )
    .await;
    assert_eq!(bad, StatusCode::BAD_REQUEST);
    let (deleted, text) = send_with(
        &app,
        Some(basic("fake-jira-token")),
        "DELETE",
        "/rest/api/3/issue/CASE-1/comment/10001",
        None,
    )
    .await;
    assert_eq!(deleted, StatusCode::NOT_FOUND);
    assert!(text.contains("fake-jira does not serve"));
}

#[cfg(not(windows))]
fn process_cpu() -> std::time::Duration {
    let spec = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    std::time::Duration::new(
        u64::try_from(spec.tv_sec).unwrap_or(0),
        u32::try_from(spec.tv_nsec).unwrap_or(0),
    )
}

#[cfg(windows)]
fn process_cpu() -> std::time::Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

#[tokio::test]
async fn a_delay_on_the_comment_read_slows_that_call_alone() {
    let (fake, app) = app();
    fake.delay_on(
        Call::IssueComments,
        Some("CASE-1"),
        std::time::Duration::from_millis(300),
    );
    let started = std::time::Instant::now();
    let worked = process_cpu();
    send(&app, "GET", "/rest/api/3/issue/CASE-1", None).await;
    assert!(process_cpu().saturating_sub(worked) < std::time::Duration::from_millis(250));
    send(&app, "GET", "/rest/api/3/issue/CASE-1/comment", None).await;
    assert!(started.elapsed() >= std::time::Duration::from_millis(300));
}

fn lookup_uri(key: &str) -> String {
    format!(
        "/rest/api/3/issue/{key}?fields={}",
        jira_api::LOOKUP_FIELDS.join(",")
    )
}

#[tokio::test]
async fn the_key_lookup_over_http_is_recorded_as_a_row_read_and_names_its_project() {
    let (fake, app) = app();
    fake.clear_requests();

    let (status, body) = send(&app, "GET", &lookup_uri("CASE-1"), None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["key"], json!("CASE-1"));
    assert_eq!(body["fields"]["project"]["key"], json!("CASE"));
    let calls: Vec<(Call, String)> = fake
        .requests()
        .into_iter()
        .map(|seen| (seen.call, seen.target))
        .collect();
    assert_eq!(calls, [(Call::ReadRow, "CASE-1".to_owned())]);
}

#[tokio::test]
async fn the_key_lookup_of_an_unknown_issue_answers_404() {
    let (fake, app) = app();
    fake.clear_requests();

    let (status, _) = send(&app, "GET", &lookup_uri("CASE-9999"), None).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    let calls: Vec<Call> = fake.requests().into_iter().map(|seen| seen.call).collect();
    assert_eq!(calls, [Call::ReadRow]);
}

#[tokio::test]
async fn the_lookup_delay_scenario_holds_the_lookup_of_its_issue_and_no_other() {
    let (fake, app) = app();
    scenario::apply(&fake, "lookup-delay=CASE-1:300").unwrap();
    let (slow_uri, quick_uri) = (lookup_uri("CASE-1"), lookup_uri("CASE-2"));
    let slow = send(&app, "GET", &slow_uri, None);
    let quick = send(&app, "GET", &quick_uri, None);
    let slow = std::pin::pin!(slow);
    let quick = std::pin::pin!(quick);

    let first = tokio::select! {
        biased;
        (status, body) = quick => (status, body["key"].clone()),
        _ = slow => panic!("the delayed lookup answered before the other"),
    };

    assert_eq!(first, (StatusCode::OK, json!("CASE-2")));
    let started = std::time::Instant::now();
    let (status, _) = send(&app, "GET", &lookup_uri("CASE-1"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(started.elapsed() >= std::time::Duration::from_millis(300));
}

#[tokio::test]
async fn a_card_delay_holds_the_move_or_the_read_of_its_issue_and_not_the_other_call() {
    let held = std::time::Duration::from_millis(300);
    let mut waited = Vec::new();
    for setting in ["card-move-delay=CASE-1:300", "card-read-delay=CASE-1:300"] {
        let (fake, app) = app();
        scenario::apply(&fake, setting).unwrap();
        let moves = "/rest/api/3/issue/CASE-1/transitions";
        let (_, offered) = send(&app, "GET", moves, None).await;
        let id = offered["transitions"][0]["id"].clone();

        let started = std::time::Instant::now();
        let write = json!({"transition": {"id": id}});
        let (answered, _) = send(&app, "POST", moves, Some(write)).await;
        let move_waited = started.elapsed() >= held;
        let started = std::time::Instant::now();
        let read = "/rest/api/3/issue/CASE-1?fields=status";
        let (status, _) = send(&app, "GET", read, None).await;
        waited.push((answered, move_waited, status, started.elapsed() >= held));
    }

    assert_eq!(
        waited,
        [
            (StatusCode::NO_CONTENT, true, StatusCode::OK, false),
            (StatusCode::NO_CONTENT, false, StatusCode::OK, true),
        ]
    );
}

#[tokio::test]
async fn an_offer_delay_and_a_sprint_move_delay_hold_one_issue_alone() {
    let held = std::time::Duration::from_millis(300);
    let (fake, app) = app();
    for setting in [
        "card-offer-delay=CASE-1:300",
        "sprint-move-delay=CASE-1:300",
    ] {
        scenario::apply(&fake, setting).unwrap();
    }

    let mut waited = Vec::new();
    for key in ["CASE-1", "CASE-2"] {
        let started = std::time::Instant::now();
        let offers = format!("/rest/api/3/issue/{key}/transitions");
        let (offered, _) = send(&app, "GET", &offers, None).await;
        let offer_waited = started.elapsed() >= held;
        let started = std::time::Instant::now();
        let route = "/rest/agile/1.0/sprint/16/issue";
        let (moved, _) = send(&app, "POST", route, Some(json!({"issues": [key]}))).await;
        waited.push((offered, offer_waited, moved, started.elapsed() >= held));
    }

    assert_eq!(
        waited,
        [
            (StatusCode::OK, true, StatusCode::NO_CONTENT, true),
            (StatusCode::OK, false, StatusCode::NO_CONTENT, false),
        ]
    );
}

#[tokio::test]
async fn a_card_refusal_turns_away_one_call_about_its_issue_and_leaves_the_issue_as_it_was() {
    let moves = "/rest/api/3/issue/CASE-1/transitions";
    let mut told = Vec::new();
    for setting in [
        "card-offer-refused=CASE-1:429",
        "card-move-refused=CASE-1:503",
    ] {
        let (fake, app) = app();
        scenario::apply(&fake, setting).unwrap();
        let (offered, _) = send(&app, "GET", moves, None).await;
        let (_, offer) = send(&app, "GET", moves, None).await;
        let write = json!({"transition": {"id": offer["transitions"][0]["id"]}});
        let (first, _) = send(&app, "POST", moves, Some(write.clone())).await;
        let (_, after) = send(&app, "GET", moves, None).await;
        let (second, _) = send(&app, "POST", moves, Some(write)).await;
        told.push((
            offered.as_u16(),
            first.as_u16(),
            after == offer,
            second.as_u16(),
        ));
    }

    assert_eq!(told[0].0, 429);
    assert_eq!(told[0].1, 204);
    assert_eq!(told[1], (200, 503, true, 204));
}

#[tokio::test]
async fn an_edit_refusal_turns_away_one_edit_of_its_issue_before_the_refusal_of_every_write() {
    let (fake, app) = app();
    scenario::apply(&fake, "issue-edit-refused=CASE-1:429").unwrap();
    fake.refuse_writes(500);
    let edit = json!({"fields": {"summary": "Never kept"}});
    let issue = "/rest/api/3/issue/CASE-1";

    let (first, _) = send(&app, "PUT", issue, Some(edit.clone())).await;
    let (second, _) = send(&app, "PUT", issue, Some(edit)).await;
    let (_, read) = send(&app, "GET", issue, None).await;

    assert_eq!((first.as_u16(), second.as_u16()), (429, 500));
    assert_ne!(read["fields"]["summary"], "Never kept");
}

#[tokio::test]
async fn a_sprint_move_refusal_turns_away_one_move_of_its_issue_alone() {
    let (fake, app) = app();
    scenario::apply(&fake, "sprint-move-refused=CASE-2:500").unwrap();
    let route = "/rest/agile/1.0/sprint/16/issue";
    let one = json!({"issues": ["CASE-2"]});

    let (together, _) = send(
        &app,
        "POST",
        route,
        Some(json!({"issues": ["CASE-1", "CASE-2"]})),
    )
    .await;
    let (alone, _) = send(&app, "POST", route, Some(one.clone())).await;
    let (again, _) = send(&app, "POST", route, Some(one)).await;

    assert_eq!(
        (together.as_u16(), alone.as_u16(), again.as_u16()),
        (204, 500, 204)
    );
}

#[tokio::test]
async fn a_lost_create_answer_leaves_the_issue_made_and_the_next_create_answered() {
    let (fake, app) = app();
    scenario::apply(&fake, "create-answer-lost").unwrap();
    let made = fake.with_world(|world| world.issues.len());
    let route = "/rest/api/3/issue";
    let create = json!({"fields": {
        "project": {"key": "CASE"},
        "issuetype": {"name": "Task"},
        "summary": "Made without a word",
    }});

    let lost = tokio::time::timeout(
        Duration::from_millis(200),
        send(&app, "POST", route, Some(create.clone())),
    )
    .await;
    let after = fake.with_world(|world| world.issues.len());
    let (second, answer) = send(&app, "POST", route, Some(create)).await;

    assert!(lost.is_err());
    assert_eq!(after, made + 1);
    assert_eq!(second.as_u16(), 201, "{answer}");
}

#[test]
fn the_comment_mix_scenario_gives_an_issue_comments_whose_authors_left() {
    let fake = FakeJira::mockup_world();
    let nameless = |fake: &FakeJira| {
        fake.with_world(|world| {
            let comments = &world.issue("CASE-1").unwrap().comments;
            comments.iter().filter(|one| one.author.is_none()).count()
        })
    };
    let before = nameless(&fake);

    scenario::apply(&fake, "comment-mix=CASE-1").unwrap();

    assert_eq!((before, nameless(&fake)), (0, 1));
}

#[test]
fn the_lookup_delay_scenario_names_what_it_needs() {
    let fake = FakeJira::mockup_world();
    for (spec, needle) in [
        ("lookup-delay", "needs an argument"),
        ("lookup-delay=CASE-1", "needs <issue>:<value>"),
        ("lookup-delay=CASE-1:soon", "needs a number"),
        ("lookup-delay=CASE-9999:10", "no issue CASE-9999"),
        ("card-move-delay=CASE-9999:10", "no issue CASE-9999"),
        ("card-read-delay=CASE-1:soon", "needs a number"),
        ("card-move-refused=CASE-9999:503", "no issue CASE-9999"),
        ("card-offer-refused=CASE-1:200", "bad status 200"),
        ("issue-edit-refused=CASE-1:200", "bad status 200"),
        ("sprint-move-refused=CASE-1:200", "bad status 200"),
        ("create-answer-lost=CASE", "takes no argument"),
    ] {
        let error = scenario::apply(&fake, spec).unwrap_err();
        assert!(error.contains(needle), "{spec}: {error}");
    }
}

const LARGE_OPEN: &str =
    "project = LARGE AND statusCategory != Done ORDER BY priority DESC, updated DESC";

fn large_app(settings: &[&str]) -> (FakeJira, Router) {
    let (fake, app) = app();
    scenario::apply(&fake, "large-project=LARGE:250:300").unwrap();
    for setting in settings {
        scenario::apply(&fake, setting).unwrap();
    }
    (fake, app)
}

async fn post(app: &Router, uri: &str, payload: &Value) -> axum::response::Response {
    let request = Request::post(uri)
        .header(header::AUTHORIZATION, basic("fake-jira-token"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    app.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn a_limited_open_search_answers_429_with_its_retry_after() {
    let (_, app) = large_app(&["open-limited=LARGE:20"]);

    let limited = post(&app, "/rest/api/3/search/jql", &json!({"jql": LARGE_OPEN})).await;
    let other = post(
        &app,
        "/rest/api/3/search/jql",
        &json!({"jql": "project = CASE AND statusCategory != Done ORDER BY priority DESC, updated DESC"}),
    )
    .await;

    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.headers()["Retry-After"], "20");
    let bytes = limited.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["errorMessages"], json!(["Rate limit exceeded."]));
    assert_eq!(other.status(), StatusCode::OK);
    assert!(other.headers().get("Retry-After").is_none());
}

const OPEN_ORDER: &str = "ORDER BY priority DESC, updated DESC";

fn open_jql(type_ids: &[String]) -> String {
    let types = if type_ids.is_empty() {
        String::new()
    } else {
        format!(" AND issuetype in ({})", type_ids.join(", "))
    };
    format!("project = CASE{types} AND statusCategory != Done {OPEN_ORDER}")
}

struct Asked {
    status: StatusCode,
    retry_after: Option<String>,
    body: Value,
}

async fn search_open(app: &Router, type_ids: &[String], max_results: u32) -> Asked {
    let payload = json!({
        "jql": open_jql(type_ids),
        "maxResults": max_results,
        "fields": ["issuetype"],
    });
    let response = post(app, "/rest/api/3/search/jql", &payload).await;
    let status = response.status();
    let retry_after = response
        .headers()
        .get("Retry-After")
        .map(|value| value.to_str().unwrap().to_owned());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Asked {
        status,
        retry_after,
        body,
    }
}

fn row_keys(body: &Value) -> Vec<String> {
    body["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["key"].as_str().unwrap().to_owned())
        .collect()
}

async fn offered_types(app: &Router) -> Vec<(String, String)> {
    let (status, types) = send(
        app,
        "GET",
        "/rest/api/3/issue/createmeta/CASE/issuetypes",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    types["issueTypes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|kind| kind["hierarchyLevel"] == json!(0))
        .map(|kind| {
            (
                kind["id"].as_str().unwrap().to_owned(),
                kind["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

async fn offered_id(app: &Router, name: &str) -> String {
    offered_types(app)
        .await
        .into_iter()
        .find_map(|(id, held)| (held == name).then_some(id))
        .unwrap()
}

#[tokio::test]
async fn a_type_filter_finds_a_match_past_the_first_page_of_the_unfiltered_list() {
    let (fake, app) = app();
    let bug = fake.with_world(|world| {
        world.remove_project_issues("CASE");
        for (kind, priority) in [("Task", "Highest"), ("Story", "High"), ("Task", "Medium")] {
            world.add_issue("CASE", kind, "Open work", "To Do", priority);
        }
        world.add_issue("CASE", "Bug", "Last in the order", "To Do", "Low")
    });
    let bug_id = offered_id(&app, "Bug").await;

    let unfiltered = search_open(&app, &[], 10).await;
    let first_page = search_open(&app, &[], 2).await;
    let filtered = search_open(&app, &[bug_id], 2).await;

    assert_eq!(row_keys(&unfiltered.body).last(), Some(&bug));
    assert!(!row_keys(&first_page.body).contains(&bug));
    assert_eq!(filtered.status, StatusCode::OK);
    assert_eq!(row_keys(&filtered.body), [bug]);
    assert_eq!(filtered.body["isLast"], json!(true));
    assert_eq!(filtered.body.get("nextPageToken"), None);
}

#[tokio::test]
async fn several_types_are_joined_with_or_in_the_order_of_the_unfiltered_list() {
    let (fake, app) = app();
    fake.with_world(|world| {
        world.remove_project_issues("CASE");
        for (kind, priority) in [
            ("Story", "Highest"),
            ("Bug", "High"),
            ("Task", "Medium"),
            ("Story", "Low"),
            ("Bug", "Low"),
            ("Task", "Lowest"),
        ] {
            world.add_issue("CASE", kind, "Open work", "To Do", priority);
        }
    });
    let wanted = vec![
        offered_id(&app, "Bug").await,
        offered_id(&app, "Task").await,
    ];

    let unfiltered = search_open(&app, &[], 50).await;
    let filtered = search_open(&app, &wanted, 50).await;

    let rows = unfiltered.body["issues"].as_array().unwrap();
    let expected: Vec<String> = rows
        .iter()
        .filter(|row| row["fields"]["issuetype"]["name"] != json!("Story"))
        .map(|row| row["key"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(rows.len(), 6);
    assert_eq!(expected.len(), 4);
    assert_eq!(row_keys(&filtered.body), expected);
}

#[tokio::test]
async fn a_type_id_the_site_never_held_is_refused_with_jiras_message() {
    let (_, app) = app();

    let asked = search_open(&app, &["99999".to_owned()], 50).await;

    assert_eq!(asked.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        asked.body["errorMessages"],
        json!(["The issue type selected is invalid."])
    );
    assert_eq!(asked.body.get("issues"), None);
}

#[tokio::test]
async fn a_type_id_of_another_project_finds_nothing_instead_of_being_refused() {
    let (fake, app) = app();
    let other = fake.with_world(|world| world.type_id_of("OPS", "Task").unwrap());

    let asked = search_open(&app, &[other], 50).await;

    assert_eq!(asked.status, StatusCode::OK);
    assert_eq!(row_keys(&asked.body), Vec::<String>::new());
}

#[tokio::test]
async fn a_filter_fault_leaves_the_unfiltered_list_alone_and_meets_a_filter_by_its_kind() {
    let (fake, app) = app();
    for setting in [
        "phantom-type=CASE:Spike",
        "filter-failed=CASE:Bug",
        "filter-limited=CASE:Task",
    ] {
        scenario::apply(&fake, setting).unwrap();
    }
    let offered = offered_types(&app).await;
    let every: Vec<String> = offered.iter().map(|(id, _)| id.clone()).collect();

    let whole = search_open(&app, &every, 50).await;
    let mut met = Vec::new();
    for name in ["Spike", "Bug", "Task"] {
        let id = offered_id(&app, name).await;
        let asked = search_open(&app, &[id], 50).await;
        met.push((asked.status, asked.retry_after, asked.body));
    }

    assert!(offered.iter().any(|(_, name)| name == "Spike"));
    assert_eq!(whole.status, StatusCode::OK);
    assert_ne!(whole.body["issues"], json!([]));
    assert_eq!(met[0].0, StatusCode::BAD_REQUEST);
    assert_eq!(
        met[0].2["errorMessages"],
        json!(["The issue type selected is invalid."])
    );
    assert_eq!(
        met[1],
        (StatusCode::INTERNAL_SERVER_ERROR, None, Value::Null)
    );
    assert_eq!(met[2].0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(met[2].1.as_deref(), Some("0"));
}

#[tokio::test]
async fn a_refused_type_is_refused_before_it_can_fail_or_be_limited() {
    let (fake, app) = app();
    for setting in [
        "phantom-type=CASE:Spike",
        "filter-failed=CASE:Spike",
        "filter-limited=CASE:Spike",
    ] {
        scenario::apply(&fake, setting).unwrap();
    }
    let spike = offered_id(&app, "Spike").await;

    let asked = search_open(&app, &[spike], 50).await;

    assert_eq!(asked.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_phantom_type_is_offered_at_level_zero_after_the_projects_own_types() {
    let (fake, app) = app();
    let own: Vec<String> = offered_types(&app)
        .await
        .into_iter()
        .map(|(_, name)| name)
        .collect();

    scenario::apply(&fake, "phantom-type=CASE:Spike").unwrap();

    let held: Vec<String> = offered_types(&app)
        .await
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    let mut expected = own;
    expected.push("Spike".to_owned());
    assert_eq!(held, expected);
}

#[tokio::test]
async fn the_open_list_is_logged_as_an_open_search_and_the_done_list_stays_a_search() {
    let (fake, app) = app();
    fake.clear_requests();
    let done = "project = CASE AND statusCategory = Done AND updated >= -30d ORDER BY priority DESC, updated DESC";

    search_open(&app, &[], 50).await;
    let (status, _) = send(
        &app,
        "POST",
        "/rest/api/3/search/jql",
        Some(json!({"jql": done})),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let calls: Vec<Call> = fake.requests().iter().map(|r| r.call).collect();
    assert_eq!(calls, [Call::SearchOpen, Call::Search]);
}

fn error_text(body: &Value) -> &str {
    body["errorMessages"][0].as_str().unwrap()
}

#[tokio::test]
async fn the_priorities_come_page_by_page_in_jiras_order_and_are_logged() {
    let (fake, app) = app();
    fake.clear_requests();
    let mut pages = Vec::new();

    for start in [0, 2, 4, 5] {
        let uri = format!("/rest/api/3/priority/search?startAt={start}&maxResults=2");
        let (status, body) = send(&app, "GET", &uri, None).await;
        assert_eq!(status, StatusCode::OK, "start {start}");
        let names: Vec<String> = body["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|priority| priority["name"].as_str().unwrap().to_owned())
            .collect();
        pages.push((names, body["isLast"].clone()));
    }
    let (_, all) = send(&app, "GET", "/rest/api/3/priority/search", None).await;

    assert_eq!(
        pages,
        [
            (vec!["Highest".to_owned(), "High".to_owned()], json!(false)),
            (vec!["Medium".to_owned(), "Low".to_owned()], json!(false)),
            (vec!["Lowest".to_owned()], json!(true)),
            (vec![], json!(true)),
        ]
    );
    let ids: Vec<&str> = all["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|priority| priority["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["1", "2", "3", "4", "5"]);
    assert_eq!(all["isLast"], json!(true));
    assert_eq!(all["total"], json!(5));
    let calls: Vec<Call> = fake.requests().iter().map(|r| r.call).collect();
    assert_eq!(calls, [Call::Priorities; 5]);
}

#[tokio::test]
async fn the_priorities_route_refuses_another_token_with_an_empty_body() {
    let (_, app) = app();

    let (status, text) = send_with(
        &app,
        Some(basic("another-token")),
        "GET",
        "/rest/api/3/priority/search",
        None,
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(text, "");
}

#[tokio::test]
async fn the_in_process_fake_logs_where_a_priority_page_starts() {
    let fake = FakeJira::mockup_world();

    let first = jira_api::JiraApi::priorities_page(&fake, 0).await.unwrap();
    let past = jira_api::JiraApi::priorities_page(&fake, 5).await.unwrap();

    assert_eq!(first.values.len(), 5);
    assert_eq!(first.is_last, Some(true));
    assert_eq!(past.values, vec![]);
    let logged: Vec<(Call, String)> = fake
        .requests()
        .into_iter()
        .map(|seen| (seen.call, seen.detail))
        .collect();
    assert_eq!(
        logged,
        [
            (Call::Priorities, "startAt=0".to_owned()),
            (Call::Priorities, "startAt=5".to_owned()),
        ]
    );
}

fn epic_id(fake: &FakeJira) -> String {
    fake.with_world(|world| support::epic_type_id(world))
}

#[tokio::test]
async fn the_done_epics_search_reads_as_the_port_writes_it_and_finds_an_old_done_epic() {
    let (fake, app) = app();
    let id = epic_id(&fake);
    let old = fake.with_world(|world| {
        let long_ago = world.now() - 40 * 86_400;
        let old = world.put_issue(
            "CASE",
            "Epic",
            "Abandoned import",
            "Done",
            "Medium",
            long_ago,
        );
        world.put_issue("CASE", "Epic", "Still open", "To Do", "Medium", long_ago);
        old
    });
    let query = IssueQuery::new("CASE", std::slice::from_ref(&id), PortScope::DoneEpics);
    fake.clear_requests();

    let (status, body) = send(
        &app,
        "POST",
        "/rest/api/3/search/jql",
        Some(json!({"jql": query.jql(), "fields": query.fields()})),
    )
    .await;

    assert_eq!(
        query.jql(),
        format!(
            "project = CASE AND issuetype in ({id}) AND statusCategory = Done ORDER BY key ASC"
        )
    );
    assert_eq!(query.fields(), ["summary", "status"]);
    assert_eq!(status, StatusCode::OK);
    let found: Vec<&str> = body["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["key"].as_str().unwrap())
        .collect();
    assert!(found.contains(&old.as_str()), "{found:?}");
    assert!(
        body["issues"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["fields"]["status"]["name"] == "Done")
    );
    assert_eq!(fake.requests()[0].call, Call::SearchDoneEpics);
}

const FAULTS: [&str; 5] = [
    "large-project=CASE:2300:4400",
    "assignable-people=CASE:120:40",
    "picker-values=CASE",
    "phantom-epic=CASE:Ghost epic",
    "epics-read-fail=CASE:2",
];
const TIMEOUT: &str = "Jira did not answer in time.";
const BUSY: &str = "Jira is still busy.";

fn faulty_app(specs: &[&str]) -> (FakeJira, Router, String) {
    let fake = FakeJira::mockup_world();
    for spec in specs {
        scenario::apply(&fake, spec).unwrap();
    }
    let epic = epic_id(&fake);
    let router = router(fake.clone());
    (fake, router, epic)
}

async fn epic_read(
    app: &Router,
    epic: &str,
    category: &str,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let jql = format!(
        "project = CASE AND issuetype in ({epic}) AND statusCategory {category} ORDER BY key ASC"
    );
    let mut payload = json!({"jql": jql, "maxResults": 2, "fields": ["summary", "status"]});
    if let Some(token) = token {
        payload["nextPageToken"] = json!(token);
    }
    send(app, "POST", "/rest/api/3/search/jql", Some(payload)).await
}

async fn get_status(app: &Router, uri: &str) -> (StatusCode, Value) {
    send(app, "GET", uri, None).await
}

#[tokio::test]
async fn each_picker_read_fails_after_each_sign_in_and_then_answers() {
    let mut specs = FAULTS.to_vec();
    specs.extend([
        "labels-read-fail=CASE:1",
        "priorities-read-fail=CASE:1",
        "statuses-read-fail=CASE:1",
    ]);
    let (_, app, epic) = faulty_app(&specs);
    let view = format!("project = CASE AND issuetype in ({epic}) ORDER BY updated DESC");

    let (unarmed, _) = get_status(&app, "/rest/api/3/label").await;
    send(&app, "GET", "/rest/api/3/myself", None).await;
    let (view_statuses, _) = get_status(&app, "/rest/api/3/project/CASE/statuses").await;
    let (view_epics, _) = send(
        &app,
        "POST",
        "/rest/api/3/search/jql",
        Some(json!({"jql": view, "fields": ["summary", "status"]})),
    )
    .await;
    let first = epic_read(&app, &epic, "!= Done", None).await;
    let second = epic_read(&app, &epic, "!= Done", None).await;
    let third = epic_read(&app, &epic, "!= Done", None).await;
    let labels = [
        get_status(&app, "/rest/api/3/label").await,
        get_status(&app, "/rest/api/3/label").await,
    ];
    let priorities = [
        get_status(&app, "/rest/api/3/priority/search").await,
        get_status(&app, "/rest/api/3/priority/search").await,
    ];
    let statuses = [
        get_status(&app, "/rest/api/3/project/CASE/statuses").await,
        get_status(&app, "/rest/api/3/project/CASE/statuses").await,
    ];

    assert_eq!(unarmed, StatusCode::OK);
    assert_eq!(
        (view_statuses, view_epics),
        (StatusCode::OK, StatusCode::OK)
    );
    assert_eq!(first.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_text(&first.1), TIMEOUT);
    assert_eq!(second.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_text(&second.1), BUSY);
    assert_eq!(third.0, StatusCode::OK);
    assert_eq!(third.1["issues"].as_array().unwrap().len(), 2);
    for (read, pair) in [
        ("labels", &labels),
        ("priorities", &priorities),
        ("statuses", &statuses),
    ] {
        assert_eq!(pair[0].0, StatusCode::SERVICE_UNAVAILABLE, "{read}");
        assert_eq!(error_text(&pair[0].1), TIMEOUT, "{read}");
        assert_eq!(pair[1].0, StatusCode::OK, "{read}");
    }
    assert_eq!(
        labels[1].1["values"],
        json!(["customer-facing", "legacy", "urgent"])
    );
    assert_eq!(priorities[1].1["values"].as_array().unwrap().len(), 6);
}

#[tokio::test]
async fn a_second_page_and_a_done_search_never_count_and_another_sign_in_arms_again() {
    let (_, app, epic) = faulty_app(&FAULTS);
    let (_, opened) = epic_read(&app, &epic, "!= Done", None).await;
    let token = opened["nextPageToken"].as_str().unwrap().to_owned();
    send(&app, "GET", "/rest/api/3/myself", None).await;

    let (second_page, _) = epic_read(&app, &epic, "!= Done", Some(&token)).await;
    let first = epic_read(&app, &epic, "!= Done", None).await;
    let (done, _) = epic_read(&app, &epic, "= Done", None).await;
    let second = epic_read(&app, &epic, "!= Done", None).await;
    let (third, _) = epic_read(&app, &epic, "!= Done", None).await;
    send(&app, "GET", "/rest/api/3/myself", None).await;
    let again = epic_read(&app, &epic, "!= Done", None).await;

    assert_eq!(second_page, StatusCode::OK);
    assert_eq!(first.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_text(&first.1), TIMEOUT);
    assert_eq!(done, StatusCode::OK);
    assert_eq!(second.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_text(&second.1), BUSY);
    assert_eq!(third, StatusCode::OK);
    assert_eq!(again.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_text(&again.1), TIMEOUT);
}

#[tokio::test]
async fn one_failing_read_leaves_the_other_three_answering() {
    let (_, app, epic) = faulty_app(&FAULTS);
    send(&app, "GET", "/rest/api/3/myself", None).await;

    let (labels, _) = get_status(&app, "/rest/api/3/label").await;
    let (priorities, _) = get_status(&app, "/rest/api/3/priority/search").await;
    let (view, _) = get_status(&app, "/rest/api/3/project/CASE/statuses").await;
    let (statuses, _) = get_status(&app, "/rest/api/3/project/CASE/statuses").await;
    let (epics, _) = epic_read(&app, &epic, "!= Done", None).await;

    assert_eq!([labels, priorities, view, statuses], [StatusCode::OK; 4]);
    assert_eq!(epics, StatusCode::SERVICE_UNAVAILABLE);
}
