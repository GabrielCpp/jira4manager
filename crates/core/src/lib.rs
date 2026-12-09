pub mod adapters;
pub mod commands;
pub mod config;
pub mod copy;
pub mod jql;
pub mod ports;
pub mod runner;
pub mod snapshot;

mod activity;
mod app_model;
mod check;
mod state;
#[cfg(test)]
mod test_rows;

#[cfg(feature = "test-support")]
pub mod test_support;

pub use config::{DebugOverrides, DebugSession};
pub use jira_api::shows_atlassian_suffix;
pub use ports::{
    Clock, Config, ConfigError, ConfigStore, CredentialStore, JiraConnector, KeychainError,
    SaveFailure, View,
};
pub use runner::{Core, CoreHandle, Ports};
pub use snapshot::{CoreEvent, Intent, Snapshot};
pub use state::pause::PAUSE;
