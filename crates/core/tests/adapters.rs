#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::path::PathBuf;

use j4m_core::adapters::ConfigFile;
use j4m_core::{Config, ConfigError, ConfigStore, DebugOverrides, View};

fn sample() -> Config {
    Config {
        site: "acme.atlassian.net".to_owned(),
        email: "boss@acme.test".to_owned(),
        last_project: Some("PLAT".to_owned()),
        last_view: Some(View::Issues),
    }
}

fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    move |name| map.get(name).cloned()
}

#[test]
fn config_file_round_trips_a_saved_config() {
    let dir = tempfile::tempdir().unwrap();
    let file = ConfigFile::in_dir(dir.path().join("nested"));
    file.save(&sample()).unwrap();
    assert_eq!(file.load().unwrap(), Some(sample()));
}

#[test]
fn config_file_loads_none_when_the_file_is_absent() {
    let dir = tempfile::tempdir().unwrap();
    let file = ConfigFile::in_dir(dir.path().to_path_buf());
    assert_eq!(file.load().unwrap(), None);
}

#[test]
fn config_file_text_holds_the_account_and_no_token() {
    let dir = tempfile::tempdir().unwrap();
    let file = ConfigFile::in_dir(dir.path().to_path_buf());
    file.save(&sample()).unwrap();
    let text = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(text.contains("acme.atlassian.net"));
    assert!(text.contains("boss@acme.test"));
    assert!(text.contains("PLAT"));
    assert!(!text.to_lowercase().contains("token"));
}

#[test]
fn config_file_reports_garbage_toml_as_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.toml"), "site = [not toml").unwrap();
    let file = ConfigFile::in_dir(dir.path().to_path_buf());
    assert!(matches!(file.load(), Err(ConfigError::Unreadable(_))));
}

#[test]
fn config_file_locate_prefers_the_override_dir() {
    let overrides = DebugOverrides {
        session: None,
        config_dir: Some(PathBuf::from("/tmp/j4m-override")),
    };
    let located = ConfigFile::locate(&overrides).unwrap();
    assert_eq!(
        located,
        ConfigFile::in_dir(PathBuf::from("/tmp/j4m-override"))
    );
}

#[test]
fn debug_overrides_return_a_session_when_all_three_are_set() {
    let overrides = DebugOverrides::from_lookup(lookup(&[
        ("JIRA4MANAGER_SITE", "acme.atlassian.net"),
        ("JIRA4MANAGER_EMAIL", "boss@acme.test"),
        ("JIRA4MANAGER_TOKEN", "secret"),
    ]));
    let session = overrides.session.unwrap();
    assert_eq!(session.site, "acme.atlassian.net");
    assert_eq!(session.email, "boss@acme.test");
    assert_eq!(session.token.expose(), "secret");
    assert_eq!(overrides.config_dir, None);
}

#[test]
fn debug_overrides_skip_the_session_when_one_value_is_missing() {
    let overrides = DebugOverrides::from_lookup(lookup(&[
        ("JIRA4MANAGER_SITE", "acme.atlassian.net"),
        ("JIRA4MANAGER_EMAIL", "boss@acme.test"),
    ]));
    assert_eq!(overrides.session, None);
}

#[test]
fn debug_overrides_return_the_config_dir_when_set() {
    let overrides =
        DebugOverrides::from_lookup(lookup(&[("JIRA4MANAGER_CONFIG_DIR", "/tmp/j4m-config")]));
    assert_eq!(overrides.config_dir, Some(PathBuf::from("/tmp/j4m-config")));
    assert_eq!(overrides.session, None);
}
