use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;

use super::jql::{self, Field};
use super::{Call, FakeJira, ListedIssues, PageAsk};
use crate::port::{
    CANDIDATE_FIELDS, EPIC_ROW_FIELDS, LOOKUP_FIELDS, MEMBERSHIP_FIELDS, ROW_FIELDS,
};
use crate::world::{MANAGER_EMAIL, Outcome, Refusal, World, is_open_list};

const TOKEN: &str = "fake-jira-token";
const BODY_LIMIT: usize = 4 * 1024 * 1024;
const BAD_PAYLOAD: &str =
    "Invalid request payload. Refer to the REST API documentation and try again.";

pub fn router(fake: FakeJira) -> Router {
    Router::new().fallback(handle).with_state(fake)
}

fn authorised(headers: &HeaderMap) -> bool {
    let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let Some(encoded) = value.strip_prefix("Basic ") else {
        return false;
    };
    let Ok(decoded) = STANDARD.decode(encoded.trim()) else {
        return false;
    };
    decoded == format!("{MANAGER_EMAIL}:{TOKEN}").as_bytes()
}

fn reply(outcome: Outcome) -> Response {
    let (status, body, retry_after) = match outcome {
        Ok(answer) => (answer.status, answer.body, None),
        Err(refusal) => {
            let wait = refusal
                .retry_after
                .map(|seconds| seconds.to_string())
                .or(refusal.wait_text);
            (refusal.status, refusal.body, wait)
        }
    };
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut response = if body.is_null() {
        code.into_response()
    } else {
        (
            code,
            [(header::CONTENT_TYPE, "application/json")],
            body.to_string(),
        )
            .into_response()
    };
    if let Some(wait) = retry_after.and_then(|text| HeaderValue::from_str(&text).ok()) {
        response.headers_mut().insert(header::RETRY_AFTER, wait);
    }
    response
}

async fn handle(State(fake): State<FakeJira>, request: Request<Body>) -> Response {
    let (parts, body) = request.into_parts();
    if !authorised(&parts.headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(bytes) = axum::body::to_bytes(body, BODY_LIMIT).await else {
        return reply(Err(Refusal::new(400, BAD_PAYLOAD)));
    };
    let path = parts.uri.path().to_owned();
    let raw_query = parts.uri.query().unwrap_or_default().to_owned();
    let query: Vec<(String, String)> = url::form_urlencoded::parse(raw_query.as_bytes())
        .into_owned()
        .collect();
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    let Some(outcome) = route(&fake, &parts.method, &segments, &query, &raw_query, &bytes).await
    else {
        let line = format!("fake-jira does not serve {} {path}", parts.method);
        eprintln!("{line}");
        return (StatusCode::NOT_FOUND, line).into_response();
    };
    reply(outcome)
}

fn param<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn number(query: &[(String, String)], name: &str) -> Option<u32> {
    param(query, name).and_then(|v| v.parse().ok())
}

fn listed_fields(query: &[(String, String)]) -> Vec<String> {
    param(query, "fields").map_or_else(
        || vec!["*navigable".to_owned()],
        |list| list.split(',').map(str::to_owned).collect(),
    )
}

fn project_search_shape_ok(query: &[(String, String)]) -> bool {
    let known = ["startAt", "maxResults", "orderBy"];
    query.iter().all(|(key, _)| known.contains(&key.as_str()))
        && number(query, "startAt").is_some()
        && number(query, "maxResults").is_some_and(|size| (1..=100).contains(&size))
        && param(query, "orderBy").is_some_and(|order| order.trim().eq_ignore_ascii_case("name"))
}

fn reads_row(fields: &str) -> bool {
    [
        &EPIC_ROW_FIELDS[..],
        &ROW_FIELDS[..],
        &LOOKUP_FIELDS[..],
        &MEMBERSHIP_FIELDS[..],
    ]
    .iter()
    .any(|asked| fields == asked.join(","))
}

fn reads_content(fields: &str) -> bool {
    fields.split_once(',').is_some_and(|(first, rest)| {
        rest == "updated"
            && (matches!(first, "description" | "environment") || first.starts_with("customfield_"))
    })
}

fn moved_target(payload: &Value) -> String {
    payload["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(",")
}

fn json_body(bytes: &Bytes) -> Result<Value, Refusal> {
    serde_json::from_slice(bytes).map_err(|_| Refusal::new(400, BAD_PAYLOAD))
}

fn bad_payload() -> Refusal {
    Refusal::new(400, BAD_PAYLOAD)
}

struct SearchArgs {
    jql: String,
    max_results: Option<u32>,
    fields: Vec<String>,
    token: Option<String>,
}

fn search_args(value: &Value) -> Result<SearchArgs, Refusal> {
    let object = value.as_object().ok_or_else(bad_payload)?;
    let jql = match object.get("jql") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(_) => return Err(bad_payload()),
    };
    let max_results = match object.get("maxResults") {
        None | Some(Value::Null) => None,
        Some(other) => Some(
            other
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(bad_payload)?,
        ),
    };
    let fields = match object.get("fields") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => list
            .iter()
            .map(|v| v.as_str().map(str::to_owned).ok_or_else(bad_payload))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(bad_payload()),
    };
    let token = match object.get("nextPageToken") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => return Err(bad_payload()),
    };
    Ok(SearchArgs {
        jql,
        max_results,
        fields,
        token,
    })
}

pub(super) fn search_call(text: &str, fields: &[String]) -> Call {
    if fields.iter().map(String::as_str).eq(LOOKUP_FIELDS) {
        return Call::SearchPalette;
    }
    if jql::parse(text).is_ok_and(|query| is_open_list(&query)) {
        return Call::SearchOpen;
    }
    if fields.iter().map(String::as_str).eq(CANDIDATE_FIELDS) {
        return Call::SearchCandidates;
    }
    if text.ends_with("ORDER BY Rank ASC") {
        return Call::Search;
    }
    if text.contains("statusCategory") && text.ends_with("ORDER BY priority DESC, updated DESC") {
        return Call::Search;
    }
    let by_parent =
        jql::parse(text).is_ok_and(|query| query.filters.iter().any(|f| f.field == Field::Parent));
    if by_parent {
        return if text.ends_with("ORDER BY status ASC") {
            Call::SearchChildren
        } else {
            Call::SearchProgress
        };
    }
    if !text.contains("statusCategory") {
        return Call::SearchEpics;
    }
    if text.ends_with("ORDER BY key ASC") {
        if text.contains("statusCategory = Done") {
            Call::SearchDoneEpics
        } else {
            Call::SearchOpenEpics
        }
    } else if !text.ends_with("ORDER BY updated DESC") {
        Call::Search
    } else if text.contains("statusCategory = Done") {
        Call::SearchDoneEpics
    } else {
        Call::SearchEpicRows
    }
}

pub(super) fn project_of(text: &str) -> String {
    jql::parse(text)
        .ok()
        .and_then(|query| {
            query
                .filters
                .into_iter()
                .find(|f| f.field == Field::Project)
                .and_then(|f| f.values.into_iter().next())
        })
        .unwrap_or_default()
}

fn transition_id(value: &Value) -> Result<String, Refusal> {
    value
        .get("transition")
        .and_then(|t| t.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(bad_payload)
}

async fn moved(fake: &FakeJira, bytes: &Bytes, sprint: Option<&str>) -> Outcome {
    let payload = json_body(bytes)?;
    let target = moved_target(&payload);
    let (call, detail) = match sprint {
        Some(id) => (Call::MoveToSprint, format!("{id} {payload}")),
        None => (Call::MoveToBacklog, payload.to_string()),
    };
    fake.run(Some(call), &target, &detail, true, |w| match sprint {
        Some(id) => w.move_to_sprint(id, &payload),
        None => w.move_to_backlog(&payload),
    })
    .await
}

async fn listed(
    fake: &FakeJira,
    call: Call,
    id: &str,
    detail: &str,
    query: &[(String, String)],
    list: ListedIssues,
) -> Outcome {
    let fields = listed_fields(query);
    let ask = PageAsk {
        text: param(query, "jql"),
        max_results: number(query, "maxResults"),
        fields: &fields,
        token: param(query, "nextPageToken"),
    };
    fake.run(Some(call), id, detail, false, |w| list(w, id, &ask))
        .await
}

#[allow(clippy::too_many_lines)]
async fn route(
    fake: &FakeJira,
    method: &Method,
    segments: &[&str],
    query: &[(String, String)],
    raw_query: &str,
    bytes: &Bytes,
) -> Option<Outcome> {
    let outcome = match (method.as_str(), segments) {
        ("GET", ["rest", "api", "3", "myself"]) => {
            fake.run(Some(Call::Myself), "", raw_query, false, World::myself)
                .await
        }
        ("GET", ["rest", "api", "3", "project", "search"]) => {
            if project_search_shape_ok(query) {
                fake.run(Some(Call::Projects), "", raw_query, false, |w| {
                    w.search_projects(
                        number(query, "startAt"),
                        number(query, "maxResults"),
                        param(query, "orderBy"),
                    )
                })
                .await
            } else {
                Err(bad_payload())
            }
        }
        ("GET", ["rest", "api", "3", "issuetype", "project"]) => {
            let id = param(query, "projectId");
            fake.run(
                Some(Call::ListProjectIssueTypes),
                id.unwrap_or_default(),
                raw_query,
                false,
                |w| w.project_issue_types(id),
            )
            .await
        }
        ("GET", ["rest", "api", "3", "project", key, "statuses"]) => {
            fake.run(Some(Call::ProjectStatuses), key, raw_query, false, |w| {
                w.project_statuses(key)
            })
            .await
        }
        ("GET", ["rest", "api", "3", "issue", "createmeta", key, "issuetypes"]) => {
            fake.run(Some(Call::CreatableTypes), key, raw_query, false, |w| {
                w.creatable_types(key, number(query, "startAt"), number(query, "maxResults"))
            })
            .await
        }
        (
            "GET",
            [
                "rest",
                "api",
                "3",
                "issue",
                "createmeta",
                key,
                "issuetypes",
                type_id,
            ],
        ) => {
            fake.run(Some(Call::CreateFields), key, type_id, false, |w| {
                w.create_fields(
                    key,
                    type_id,
                    number(query, "startAt"),
                    number(query, "maxResults"),
                )
            })
            .await
        }
        ("GET", ["rest", "api", "3", "filter", id]) => {
            fake.run(Some(Call::Filter), id, id, false, |w| w.read_filter(id))
                .await
        }
        ("PUT", ["rest", "agile", "1.0", "issue", "rank"]) => {
            let payload = match json_body(bytes) {
                Ok(payload) => payload,
                Err(refusal) => return Some(Err(refusal)),
            };
            let moved = moved_target(&payload);
            fake.run(
                Some(Call::RankIssues),
                &moved,
                &payload.to_string(),
                true,
                |w| w.rank_issues(&payload),
            )
            .await
        }
        ("POST", ["rest", "api", "3", "search", "jql"]) => {
            let args = match json_body(bytes).and_then(|v| search_args(&v)) {
                Ok(args) => args,
                Err(refusal) => return Some(Err(refusal)),
            };
            let target = project_of(&args.jql);
            let call = search_call(&args.jql, &args.fields);
            let token = args.token.as_deref();
            fake.run_with_token(Some(call), &target, &args.jql, token, false, |w| {
                w.search(&args.jql, args.max_results, &args.fields, token)
            })
            .await
        }
        ("POST", ["rest", "api", "3", "issue"]) => {
            let payload = match json_body(bytes) {
                Ok(payload) => payload,
                Err(refusal) => return Some(Err(refusal)),
            };
            let project = payload
                .pointer("/fields/project/key")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let summary = payload
                .pointer("/fields/summary")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            fake.run(Some(Call::CreateIssue), &project, &summary, true, |w| {
                w.create_issue(&payload)
            })
            .await
        }
        ("GET", ["rest", "api", "3", "issue", key]) => {
            let fields = param(query, "fields");
            let call = match fields.map(str::trim) {
                None | Some("*all") => Call::ReadIssue,
                Some("summary,updated") => Call::ReadSummary,
                Some(list) if reads_row(list) => Call::ReadRow,
                Some(list) if reads_content(list) => Call::ReadContent,
                Some(_) => Call::ReadStatus,
            };
            fake.run(Some(call), key, fields.unwrap_or_default(), false, |w| {
                w.read_issue(key, fields, param(query, "expand"))
            })
            .await
        }
        ("PUT", ["rest", "api", "3", "issue", key]) => {
            let payload = match json_body(bytes) {
                Ok(payload) => payload,
                Err(refusal) => return Some(Err(refusal)),
            };
            let body = payload.to_string();
            fake.run(Some(Call::EditIssue), key, &body, true, |w| {
                w.edit_issue(key, &payload)
            })
            .await
        }
        ("DELETE", ["rest", "api", "3", "issue", key]) => {
            fake.run(None, key, raw_query, true, |w| w.delete_issue(key))
                .await
        }
        ("GET", ["rest", "api", "3", "issue", key, "comment"]) => {
            fake.run(
                Some(Call::IssueComments),
                key,
                &format!("startAt={}", number(query, "startAt").unwrap_or(0)),
                false,
                |w| {
                    w.issue_comments(
                        key,
                        number(query, "startAt"),
                        number(query, "maxResults"),
                        param(query, "orderBy"),
                    )
                },
            )
            .await
        }
        ("POST", ["rest", "api", "3", "issue", key, "comment"]) => match json_body(bytes) {
            Ok(payload) => {
                fake.run(None, key, raw_query, true, |w| {
                    w.write_comment(key, &payload)
                })
                .await
            }
            Err(refusal) => Err(refusal),
        },
        ("PUT", ["rest", "api", "3", "issue", key, "comment", id]) => match json_body(bytes) {
            Ok(payload) => {
                fake.run(None, key, raw_query, true, |w| {
                    w.edit_comment(key, id, &payload)
                })
                .await
            }
            Err(refusal) => Err(refusal),
        },
        ("GET", ["rest", "api", "3", "issue", key, "transitions"]) => {
            fake.run(Some(Call::Transitions), key, raw_query, false, |w| {
                w.transitions(key)
            })
            .await
        }
        ("POST", ["rest", "api", "3", "issue", key, "transitions"]) => {
            let id = match json_body(bytes).and_then(|v| transition_id(&v)) {
                Ok(id) => id,
                Err(refusal) => return Some(Err(refusal)),
            };
            fake.run(Some(Call::RunTransition), key, &id, true, |w| {
                w.run_transition(key, &id)
            })
            .await
        }
        ("GET", ["rest", "agile", "1.0", "board"]) => {
            let project = param(query, "projectKeyOrId").unwrap_or_default();
            fake.run(Some(Call::Boards), project, raw_query, false, |w| {
                w.boards(
                    param(query, "projectKeyOrId"),
                    number(query, "startAt"),
                    number(query, "maxResults"),
                )
            })
            .await
        }
        ("GET", ["rest", "api", "3", "user", "assignable", "search"]) => {
            let issue = param(query, "issueKey");
            let project = param(query, "project");
            let target = issue.or(project).unwrap_or_default();
            fake.run(
                Some(Call::AssignablePeople),
                target,
                raw_query,
                false,
                |w| {
                    w.assignable_for(
                        project,
                        issue,
                        param(query, "query"),
                        number(query, "startAt"),
                        number(query, "maxResults"),
                    )
                },
            )
            .await
        }
        ("GET", ["rest", "api", "3", "user", "search"]) => {
            fake.run(Some(Call::People), "", raw_query, false, |w| {
                w.find_people(param(query, "query"))
            })
            .await
        }
        ("GET", ["rest", "api", "3", "label"]) => {
            fake.run(Some(Call::Labels), "", raw_query, false, |w| {
                w.labels(number(query, "startAt"), number(query, "maxResults"))
            })
            .await
        }
        ("GET", ["rest", "api", "3", "priority", "search"]) => {
            fake.run(Some(Call::Priorities), "", raw_query, false, |w| {
                w.priorities(number(query, "startAt"), number(query, "maxResults"))
            })
            .await
        }
        ("GET", ["rest", "agile", "1.0", "board", id, "configuration"]) => {
            fake.run(Some(Call::BoardConfiguration), id, "", false, |w| {
                w.board_configuration(id)
            })
            .await
        }
        ("GET", ["rest", "agile", "1.0", "board", id, "sprint"]) => {
            fake.run(Some(Call::Sprints), id, raw_query, false, |w| {
                w.board_sprints(
                    id,
                    param(query, "state"),
                    number(query, "startAt"),
                    number(query, "maxResults"),
                )
            })
            .await
        }
        ("GET", ["rest", "software", "1.0", "board", id, "issue"]) => {
            let jql = param(query, "jql").unwrap_or_default();
            let call = Call::BoardIssues;
            listed(fake, call, id, jql, query, World::board_issues).await
        }
        ("GET", ["rest", "software", "1.0", "board", id, "backlog"]) => {
            let jql = param(query, "jql").unwrap_or_default();
            let call = Call::BoardBacklog;
            listed(fake, call, id, jql, query, World::board_backlog).await
        }
        ("GET", ["rest", "software", "1.0", "sprint", id, "issue"]) => {
            let call = Call::SprintIssues;
            listed(fake, call, id, raw_query, query, World::sprint_issues).await
        }
        ("POST", ["rest", "agile", "1.0", "sprint", id]) => {
            let payload = match json_body(bytes) {
                Ok(payload) => payload,
                Err(refusal) => return Some(Err(refusal)),
            };
            fake.run(None, id, &payload.to_string(), true, |w| {
                w.update_sprint(id, &payload)
            })
            .await
        }
        ("POST", ["rest", "agile", "1.0", "sprint", id, "issue"]) => {
            moved(fake, bytes, Some(id)).await
        }
        ("POST", ["rest", "agile", "1.0", "backlog", "issue"]) => moved(fake, bytes, None).await,
        _ => return None,
    };
    Some(outcome)
}

pub async fn serve(listener: tokio::net::TcpListener, fake: FakeJira) -> std::io::Result<()> {
    axum::serve(listener, router(fake)).await
}
