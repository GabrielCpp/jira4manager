use std::sync::Arc;

use jira_api::{Credentials, JiraApi};

pub trait JiraConnector: Send + Sync {
    fn connect(&self, credentials: &Credentials) -> Arc<dyn JiraApi>;
}
