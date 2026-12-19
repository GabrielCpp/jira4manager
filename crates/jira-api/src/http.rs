use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::dns::Resolve;
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::credentials::Credentials;
use crate::dns::SystemLookup;
use crate::error::{FieldError, JiraError, LONGEST_WAIT, NoSuchHost};
use crate::model::{
    BoardConfiguration, BoardsPage, CommentPage, CreateField, Created, IssueContent, IssueDetail,
    IssueEdit, IssueRow, IssueStatus, IssueSummary, IssueType, LabelPage, Myself, NewIssue, Paged,
    Person, PriorityPage, ProjectPage, SavedFilter, SearchPage, SprintPage, Transition,
    Transitions, TypeStatuses,
};
use crate::port::{
    AssignableIn, BacklogSearch, BoardIssueQuery, JiraApi, LABEL_PAGE_SIZE, PAGE_SIZE,
    PRIORITY_PAGE_SIZE, ROW_FIELDS, SectionQuery, SprintStates,
};

const MAX_ATTEMPTS: u32 = 4;
const TYPE_PAGE_SIZE: u32 = 50;
const TYPE_PAGES: u32 = 20;
const FIELD_PAGE_SIZE: u32 = 200;
const PEOPLE_PAGE_SIZE: u32 = 50;
const LINE_LIMIT: usize = 200;

#[derive(Clone)]
pub struct HttpJira {
    credentials: Credentials,
    client: reqwest::Client,
}

impl fmt::Debug for HttpJira {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpJira")
            .field("site", &self.credentials.site.as_str())
            .finish_non_exhaustive()
    }
}

#[must_use]
pub fn default_client() -> reqwest::Client {
    client_resolving_with(Arc::new(SystemLookup))
}

#[must_use]
pub fn client_resolving_with<R: Resolve + 'static>(resolver: Arc<R>) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("jira4manager")
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(resolver)
        .build()
        .unwrap_or_default()
}

fn names_no_host(error: &reqwest::Error) -> bool {
    let mut source = std::error::Error::source(error);
    while let Some(link) = source {
        if link.is::<NoSuchHost>() {
            return true;
        }
        source = link.source();
    }
    false
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ErrorBody {
    #[serde(default)]
    error_messages: Vec<String>,
    #[serde(default, deserialize_with = "crate::ordered::entries")]
    errors: Vec<(String, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Retry {
    Safe,
    Never,
}

impl HttpJira {
    #[must_use]
    pub fn new(credentials: Credentials, client: reqwest::Client) -> Self {
        Self {
            credentials,
            client,
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let pair = format!(
            "{}:{}",
            self.credentials.email,
            self.credentials.token.expose()
        );
        let header = format!("Basic {}", STANDARD.encode(pair));
        self.client
            .request(method, self.credentials.site.url(path))
            .header(reqwest::header::AUTHORIZATION, header)
            .header(reqwest::header::ACCEPT, "application/json")
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
        retry: Retry,
    ) -> Result<Response, JiraError> {
        let mut attempt = 1;
        loop {
            let mut builder = self.request(method.clone(), path);
            if !query.is_empty() {
                builder = builder.query(query);
            }
            if let Some(body) = body {
                builder = builder.json(body);
            }
            let response = builder.send().await.map_err(|error| {
                if names_no_host(&error) {
                    tracing::debug!(method = %method, path, "jira host not found");
                    JiraError::NoSuchHost
                } else {
                    tracing::debug!(method = %method, path, "jira unreachable");
                    JiraError::Unreachable
                }
            })?;
            let status = response.status();
            tracing::debug!(method = %method, path, status = status.as_u16(), "jira answered");
            if status.is_success() {
                return Ok(response);
            }
            if status == StatusCode::TOO_MANY_REQUESTS
                && retry == Retry::Safe
                && attempt < MAX_ATTEMPTS
                && let Some(wait) = retry_after(&response)
            {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                attempt += 1;
                continue;
            }
            return Err(refusal(status, response).await);
        }
    }

    async fn read<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, JiraError> {
        self.get(path, query, Retry::Safe).await
    }

    async fn token_list(
        &self,
        path: &str,
        jql: Option<String>,
        fields: &[&str],
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let mut parameters = vec![
            ("fields", fields.join(",")),
            ("maxResults", PAGE_SIZE.to_string()),
        ];
        if let Some(jql) = jql {
            parameters.insert(0, ("jql", jql));
        }
        if let Some(token) = next_page_token {
            parameters.push(("nextPageToken", token.to_owned()));
        }
        self.read_once(path, &parameters).await
    }

    async fn read_once<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, JiraError> {
        self.get(path, query, Retry::Never).await
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        retry: Retry,
    ) -> Result<T, JiraError> {
        let response = self.send(Method::GET, path, query, None, retry).await?;
        decode(response).await
    }

    async fn read_fields<T: DeserializeOwned>(
        &self,
        key: &str,
        fields: String,
    ) -> Result<T, JiraError> {
        let response = self
            .send(
                Method::GET,
                &format!("/rest/api/3/issue/{key}"),
                &[("fields", fields)],
                None,
                Retry::Never,
            )
            .await?;
        decode(response).await
    }

    async fn send_move(&self, path: &str, keys: &[String]) -> Result<(), JiraError> {
        let body = json!({ "issues": keys });
        let response = self
            .send(Method::POST, path, &[], Some(&body), Retry::Never)
            .await?;
        no_content(&response)
    }

    async fn paged<P: DeserializeOwned, T>(
        &self,
        path: &str,
        size: u32,
        split: impl Fn(P) -> (Vec<T>, u32, Option<u32>),
    ) -> Result<Vec<T>, JiraError> {
        let mut all = Vec::new();
        let mut start: u32 = 0;
        for _ in 0..TYPE_PAGES {
            let page: P = self
                .read(
                    path,
                    &[
                        ("startAt", start.to_string()),
                        ("maxResults", size.to_string()),
                    ],
                )
                .await?;
            let (items, max_results, total) = split(page);
            let count = u32::try_from(items.len()).unwrap_or(u32::MAX);
            let asked = if max_results == 0 { size } else { max_results };
            all.extend(items);
            start = start.saturating_add(count);
            if count == 0 || total.map_or(count < asked, |total| start >= total) {
                break;
            }
        }
        Ok(all)
    }
}

fn no_content(response: &Response) -> Result<(), JiraError> {
    if response.status() != StatusCode::NO_CONTENT {
        return Err(JiraError::status(response.status().as_u16(), Vec::new()));
    }
    Ok(())
}

fn retry_after(response: &Response) -> Option<u64> {
    retry_after_seconds(
        response
            .headers()
            .get(reqwest::header::RETRY_AFTER)?
            .to_str()
            .ok()?,
    )
}

fn retry_after_seconds(value: &str) -> Option<u64> {
    let value = value.trim();
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value
        .parse()
        .ok()
        .filter(|seconds| *seconds <= LONGEST_WAIT)
}

fn field_errors(errors: Vec<(String, String)>) -> Vec<FieldError> {
    errors
        .into_iter()
        .map(|(id, text)| FieldError { id, text })
        .collect()
}

async fn refusal(status: StatusCode, response: Response) -> JiraError {
    if status == StatusCode::TOO_MANY_REQUESTS {
        let retry_after = retry_after(&response);
        let bytes = response.bytes().await.unwrap_or_default();
        let Ok(body) = serde_json::from_slice::<ErrorBody>(&bytes) else {
            return JiraError::rate_limited(retry_after);
        };
        return JiraError::RateLimited {
            retry_after,
            messages: body.error_messages,
            fields: field_errors(body.errors),
        };
    }
    let bytes = response.bytes().await.unwrap_or_default();
    let Ok(body) = serde_json::from_slice::<ErrorBody>(&bytes) else {
        return match first_line(&bytes) {
            Some(line) => JiraError::Plain {
                code: status.as_u16(),
                line,
            },
            None => JiraError::status(status.as_u16(), Vec::new()),
        };
    };
    JiraError::Status {
        code: status.as_u16(),
        messages: body.error_messages,
        fields: field_errors(body.errors),
    }
}

fn first_line(bytes: &[u8]) -> Option<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(LINE_LIMIT).collect())
}

async fn decode<T: DeserializeOwned>(response: Response) -> Result<T, JiraError> {
    let bytes = response.bytes().await.map_err(|_| JiraError::Unreachable)?;
    serde_json::from_slice(&bytes).map_err(|error| JiraError::Decode(error.to_string()))
}

fn offer_request(key: &str) -> (String, [(&'static str, String); 1]) {
    (
        format!("/rest/api/3/issue/{key}/transitions"),
        [("expand", "transitions.fields".to_owned())],
    )
}

#[async_trait]
impl JiraApi for HttpJira {
    async fn myself(&self) -> Result<Myself, JiraError> {
        let response = self
            .send(Method::GET, "/rest/api/3/myself", &[], None, Retry::Never)
            .await?;
        if response.status() != StatusCode::OK {
            return Err(JiraError::status(response.status().as_u16(), Vec::new()));
        }
        decode(response).await
    }

    async fn projects_page(&self, start_at: u32) -> Result<ProjectPage, JiraError> {
        self.read(
            "/rest/api/3/project/search",
            &[
                ("startAt", start_at.to_string()),
                ("maxResults", PAGE_SIZE.to_string()),
                ("orderBy", "name".to_owned()),
            ],
        )
        .await
    }

    async fn creatable_types(&self, project_key: &str) -> Result<Vec<IssueType>, JiraError> {
        self.paged(
            &format!("/rest/api/3/issue/createmeta/{project_key}/issuetypes"),
            TYPE_PAGE_SIZE,
            |page: Paged<IssueType>| (page.items, page.max_results, page.total),
        )
        .await
    }

    async fn project_issue_types(&self, project_id: &str) -> Result<Vec<IssueType>, JiraError> {
        self.read(
            "/rest/api/3/issuetype/project",
            &[("projectId", project_id.to_owned())],
        )
        .await
    }

    async fn create_fields(
        &self,
        project_key: &str,
        type_id: &str,
    ) -> Result<Vec<CreateField>, JiraError> {
        self.paged(
            &format!("/rest/api/3/issue/createmeta/{project_key}/issuetypes/{type_id}"),
            FIELD_PAGE_SIZE,
            |page: Paged<CreateField>| (page.items, page.max_results, page.total),
        )
        .await
    }

    async fn project_boards(
        &self,
        project_key: &str,
        start_at: u32,
    ) -> Result<BoardsPage, JiraError> {
        let mut parameters = vec![("projectKeyOrId", project_key.to_owned())];
        if start_at > 0 {
            parameters.push(("startAt", start_at.to_string()));
        }
        self.read_once("/rest/agile/1.0/board", &parameters).await
    }

    async fn board_configuration(&self, board_id: u64) -> Result<BoardConfiguration, JiraError> {
        self.read_once(
            &format!("/rest/agile/1.0/board/{board_id}/configuration"),
            &[],
        )
        .await
    }

    async fn board_issues_page(
        &self,
        query: &BoardIssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let jql = Some(query.jql());
        self.token_list(&query.path(), jql, &ROW_FIELDS, next_page_token)
            .await
    }

    async fn assignable_people(
        &self,
        scope: AssignableIn<'_>,
        query: Option<&str>,
        start_at: u32,
    ) -> Result<Vec<Person>, JiraError> {
        let (name, key) = match scope {
            AssignableIn::Project(key) => ("project", key),
            AssignableIn::Issue(key) => ("issueKey", key),
        };
        let mut params = vec![
            (name, key.to_owned()),
            ("maxResults", PEOPLE_PAGE_SIZE.to_string()),
        ];
        if let Some(text) = query {
            params.push(("query", text.to_owned()));
        }
        if start_at > 0 {
            params.push(("startAt", start_at.to_string()));
        }
        self.read_once("/rest/api/3/user/assignable/search", &params)
            .await
    }

    async fn find_people(&self, query: &str) -> Result<Vec<Person>, JiraError> {
        self.read_once(
            "/rest/api/3/user/search",
            &[
                ("query", query.to_owned()),
                ("maxResults", PEOPLE_PAGE_SIZE.to_string()),
            ],
        )
        .await
    }

    async fn labels_page(&self, start_at: u32) -> Result<LabelPage, JiraError> {
        self.read_once(
            "/rest/api/3/label",
            &[
                ("startAt", start_at.to_string()),
                ("maxResults", LABEL_PAGE_SIZE.to_string()),
            ],
        )
        .await
    }

    async fn priorities_page(&self, start_at: u32) -> Result<PriorityPage, JiraError> {
        self.read_once(
            "/rest/api/3/priority/search",
            &[
                ("startAt", start_at.to_string()),
                ("maxResults", PRIORITY_PAGE_SIZE.to_string()),
            ],
        )
        .await
    }

    async fn board_sprints(
        &self,
        board_id: u64,
        states: SprintStates,
        start_at: u32,
    ) -> Result<SprintPage, JiraError> {
        self.read_once(
            &format!("/rest/agile/1.0/board/{board_id}/sprint"),
            &[
                ("state", states.query().to_owned()),
                ("startAt", start_at.to_string()),
            ],
        )
        .await
    }

    async fn section_page(
        &self,
        query: &SectionQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        self.token_list(&query.path(), query.jql(), query.fields(), next_page_token)
            .await
    }

    async fn filter_jql(&self, filter_id: &str) -> Result<String, JiraError> {
        let filter: SavedFilter = self
            .read_once(&format!("/rest/api/3/filter/{filter_id}"), &[])
            .await?;
        Ok(filter.jql)
    }

    async fn backlog_search_page(
        &self,
        query: &BacklogSearch,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        self.search_jql(&query.jql, query.fields(), PAGE_SIZE, next_page_token)
            .await
    }

    async fn move_to_sprint(&self, sprint_id: u64, keys: &[String]) -> Result<(), JiraError> {
        self.send_move(&format!("/rest/agile/1.0/sprint/{sprint_id}/issue"), keys)
            .await
    }

    async fn move_to_backlog(&self, keys: &[String]) -> Result<(), JiraError> {
        self.send_move("/rest/agile/1.0/backlog/issue", keys).await
    }

    async fn create_issue(&self, issue: &NewIssue) -> Result<Created, JiraError> {
        let response = self
            .send(
                Method::POST,
                "/rest/api/3/issue",
                &[],
                Some(&issue.body()),
                Retry::Never,
            )
            .await?;
        let code = response.status().as_u16();
        let bytes = response.bytes().await.map_err(|_| JiraError::Unreachable)?;
        serde_json::from_slice(&bytes).map_err(|_| JiraError::Plain {
            code,
            line: first_line(&bytes).unwrap_or_default(),
        })
    }

    async fn project_statuses(&self, project_key: &str) -> Result<Vec<TypeStatuses>, JiraError> {
        self.read(&format!("/rest/api/3/project/{project_key}/statuses"), &[])
            .await
    }

    async fn search_jql(
        &self,
        jql: &str,
        fields: &[&str],
        max_results: u32,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let mut body = json!({
            "jql": jql,
            "maxResults": max_results,
            "fields": fields,
        });
        if let Some(token) = next_page_token {
            body["nextPageToken"] = json!(token);
        }
        let response = self
            .send(
                Method::POST,
                "/rest/api/3/search/jql",
                &[],
                Some(&body),
                Retry::Never,
            )
            .await?;
        decode(response).await
    }

    async fn read_issue(&self, key: &str) -> Result<IssueDetail, JiraError> {
        let response = self
            .send(
                Method::GET,
                &format!("/rest/api/3/issue/{key}"),
                &[
                    ("fields", "*all".to_owned()),
                    ("expand", "names,schema,editmeta".to_owned()),
                ],
                None,
                Retry::Never,
            )
            .await?;
        decode(response).await
    }

    async fn comments_page(&self, key: &str, start_at: u32) -> Result<CommentPage, JiraError> {
        self.read_once(
            &format!("/rest/api/3/issue/{key}/comment"),
            &[
                ("orderBy", "created".to_owned()),
                ("startAt", start_at.to_string()),
                ("maxResults", PAGE_SIZE.to_string()),
            ],
        )
        .await
    }

    async fn read_status(&self, key: &str) -> Result<IssueStatus, JiraError> {
        self.read(
            &format!("/rest/api/3/issue/{key}"),
            &[("fields", "status,updated".to_owned())],
        )
        .await
    }

    async fn read_row(&self, key: &str, fields: &[&str]) -> Result<IssueRow, JiraError> {
        self.read_fields(key, fields.join(",")).await
    }

    async fn transitions(&self, key: &str) -> Result<Vec<Transition>, JiraError> {
        let (path, query) = offer_request(key);
        let page: Transitions = self.read(&path, &query).await?;
        Ok(page.transitions)
    }

    async fn move_offer(&self, key: &str) -> Result<Vec<Transition>, JiraError> {
        let (path, query) = offer_request(key);
        let page: Transitions = self.read_once(&path, &query).await?;
        Ok(page.transitions)
    }

    async fn run_transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError> {
        let body = json!({ "transition": { "id": transition_id } });
        let response = self
            .send(
                Method::POST,
                &format!("/rest/api/3/issue/{key}/transitions"),
                &[],
                Some(&body),
                Retry::Never,
            )
            .await?;
        no_content(&response)
    }

    async fn edit_issue(&self, key: &str, edit: &IssueEdit) -> Result<(), JiraError> {
        let response = self
            .send(
                Method::PUT,
                &format!("/rest/api/3/issue/{key}"),
                &[],
                Some(&edit.body()),
                Retry::Never,
            )
            .await?;
        no_content(&response)
    }

    async fn read_summary(&self, key: &str) -> Result<IssueSummary, JiraError> {
        self.read_fields(key, "summary,updated".to_owned()).await
    }

    async fn read_content(&self, key: &str, fields: &[&str]) -> Result<IssueContent, JiraError> {
        self.read_fields(key, format!("{},updated", fields.join(",")))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::retry_after_seconds;

    #[test]
    fn a_whole_number_of_seconds_up_to_the_longest_is_waited_out() {
        for (value, seconds) in [("0", 0), ("1", 1), ("30", 30), ("05", 5), (" 5 ", 5)] {
            assert_eq!(retry_after_seconds(value), Some(seconds), "{value:?}");
        }
    }

    #[test]
    fn every_other_value_is_not_waited_out() {
        for value in [
            "31",
            "45",
            "",
            "soon",
            "Wed, 21 Oct 2026 07:28:00 GMT",
            "1.5",
            "-1",
            "+5",
            "5s",
            "99999999999999999999999",
        ] {
            assert_eq!(retry_after_seconds(value), None, "{value:?}");
        }
    }
}
