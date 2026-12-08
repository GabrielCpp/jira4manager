use std::sync::Arc;

use jira_api::{Credentials, HttpJira, JiraApi, Queued};

use crate::ports::JiraConnector;

#[derive(Debug, Clone, Copy, Default)]
pub struct HttpConnector;

impl HttpConnector {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl JiraConnector for HttpConnector {
    fn connect(&self, credentials: &Credentials) -> Arc<dyn JiraApi> {
        Arc::new(Queued::new(Arc::new(HttpJira::new(
            credentials.clone(),
            jira_api::default_client(),
        ))))
    }
}
