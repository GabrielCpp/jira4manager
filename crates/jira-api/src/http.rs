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
use crate::error::{FieldError, JiraError, NoSuchHost};
use crate::model::{
    CreatableTypes, IssueDetail, IssueStatus, IssueType, Myself, ProjectPage, SearchPage,
    Transition, Transitions, TypeStatuses,
};
use crate::port::{IssueQuery, JiraApi, PAGE_SIZE};

const MAX_ATTEMPTS: u32 = 4;
const TYPE_PAGE_SIZE: u32 = 50;
const TYPE_PAGES: u32 = 20;
const LONGEST_WAIT: u64 = 30;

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
        let response = self
            .send(Method::GET, path, query, None, Retry::Safe)
            .await?;
        decode(response).await
    }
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

async fn refusal(status: StatusCode, response: Response) -> JiraError {
    if status == StatusCode::TOO_MANY_REQUESTS {
        return JiraError::RateLimited {
            retry_after: retry_after(&response),
        };
    }
    let body = match response.bytes().await {
        Ok(bytes) => serde_json::from_slice::<ErrorBody>(&bytes).unwrap_or_default(),
        Err(_) => ErrorBody::default(),
    };
    JiraError::Status {
        code: status.as_u16(),
        messages: body.error_messages,
        fields: body
            .errors
            .into_iter()
            .map(|(id, text)| FieldError { id, text })
            .collect(),
    }
}

async fn decode<T: DeserializeOwned>(response: Response) -> Result<T, JiraError> {
    let bytes = response.bytes().await.map_err(|_| JiraError::Unreachable)?;
    serde_json::from_slice(&bytes).map_err(|error| JiraError::Decode(error.to_string()))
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
        let path = format!("/rest/api/3/issue/createmeta/{project_key}/issuetypes");
        let mut all = Vec::new();
        let mut start: u32 = 0;
        for _ in 0..TYPE_PAGES {
            let page: CreatableTypes = self
                .read(
                    &path,
                    &[
                        ("startAt", start.to_string()),
                        ("maxResults", TYPE_PAGE_SIZE.to_string()),
                    ],
                )
                .await?;
            let count = u32::try_from(page.issue_types.len()).unwrap_or(u32::MAX);
            let asked = if page.max_results == 0 {
                TYPE_PAGE_SIZE
            } else {
                page.max_results
            };
            all.extend(page.issue_types);
            start = start.saturating_add(count);
            let finished = count == 0 || page.total.map_or(count < asked, |total| start >= total);
            if finished {
                break;
            }
        }
        Ok(all)
    }

    async fn project_statuses(&self, project_key: &str) -> Result<Vec<TypeStatuses>, JiraError> {
        self.read(&format!("/rest/api/3/project/{project_key}/statuses"), &[])
            .await
    }

    async fn search_page(
        &self,
        query: &IssueQuery,
        next_page_token: Option<&str>,
    ) -> Result<SearchPage, JiraError> {
        let mut body = json!({
            "jql": query.jql(),
            "maxResults": PAGE_SIZE,
            "fields": query.fields(),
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

    async fn read_status(&self, key: &str) -> Result<IssueStatus, JiraError> {
        self.read(
            &format!("/rest/api/3/issue/{key}"),
            &[("fields", "status,updated".to_owned())],
        )
        .await
    }

    async fn transitions(&self, key: &str) -> Result<Vec<Transition>, JiraError> {
        let page: Transitions = self
            .read(
                &format!("/rest/api/3/issue/{key}/transitions"),
                &[("expand", "transitions.fields".to_owned())],
            )
            .await?;
        Ok(page.transitions)
    }

    async fn run_transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError> {
        let body = json!({ "transition": { "id": transition_id } });
        self.send(
            Method::POST,
            &format!("/rest/api/3/issue/{key}/transitions"),
            &[],
            Some(&body),
            Retry::Never,
        )
        .await?;
        Ok(())
    }
}
