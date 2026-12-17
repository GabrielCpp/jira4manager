#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use j4m_core::adapters::ConfigFile;
use j4m_core::test_support::remembered_boards;
use j4m_core::{Clock as _, Config, ConfigError, ConfigStore, DebugOverrides, View};

fn sample() -> Config {
    Config {
        site: "https://acme.atlassian.net".to_owned(),
        email: "boss@acme.test".to_owned(),
        last_project: Some("PLAT".to_owned()),
        last_view: Some(View::Issues),
        copy_folder: None,
        boards: BTreeMap::new(),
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
        folder_picker: None,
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
    assert_eq!(overrides.folder_picker, None);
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

#[test]
fn debug_overrides_return_the_folder_picker_pipe_when_set() {
    let overrides =
        DebugOverrides::from_lookup(lookup(&[("JIRA4MANAGER_FOLDER_PICKER", "/tmp/j4m-pipe")]));
    assert_eq!(
        overrides.folder_picker,
        Some(PathBuf::from("/tmp/j4m-pipe"))
    );
}

fn file_with(bytes: &str) -> (tempfile::TempDir, ConfigFile) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.toml"), bytes).unwrap();
    let file = ConfigFile::in_dir(dir.path().to_path_buf());
    (dir, file)
}

#[test]
fn config_file_reads_empty_and_partial_files_as_no_session() {
    let cases = [
        "",
        "   \n\n",
        "email = \"boss@acme.test\"\n",
        "site = \"https://acme.atlassian.net\"\n",
        "site = \"\"\nemail = \"boss@acme.test\"\n",
        "site = \"https://acme.atlassian.net\"\nemail = \"  \"\n",
        "unknown = 1\n",
    ];
    for bytes in cases {
        let (_dir, file) = file_with(bytes);
        assert_eq!(file.load().unwrap(), None, "{bytes:?}");
    }
}

#[test]
fn config_file_reads_damaged_files_as_unreadable_and_leaves_them_as_they_were() {
    let cases = [
        "site = [not toml",
        "site = 1\nemail = \"boss@acme.test\"\n",
        "site = \"https://acme.atlassian.net\"\nemail = []\n",
        "site = \"https://acme.atlassian.net\"\nemail = \"boss@acme.test\"\nlast_project = 3\n",
        "site = \"https://acme.atlassian.net\"\nemail = \"boss@acme.test\"\nlast_view = true\n",
        "site = \"acme\"\nemail = \"boss@acme.test\"\n",
        "site = \"acme.atlassian.net\"\nemail = \"boss@acme.test\"\n",
        "site = \"https://\"\nemail = \"boss@acme.test\"\n",
        "site = \"ftp://acme.atlassian.net\"\nemail = \"boss@acme.test\"\n",
        "site = \"acme\"\n",
    ];
    for bytes in cases {
        let (dir, file) = file_with(bytes);
        assert!(
            matches!(file.load(), Err(ConfigError::Unreadable(_))),
            "{bytes:?}"
        );
        let after = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
        assert_eq!(after, bytes);
    }
}

#[test]
fn config_file_reads_a_directory_at_its_path_as_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("config.toml")).unwrap();
    let file = ConfigFile::in_dir(dir.path().to_path_buf());
    assert!(matches!(file.load(), Err(ConfigError::Unreadable(_))));
}

#[test]
fn config_file_save_replaces_a_damaged_file() {
    let (_dir, file) = file_with("site = [not toml");
    assert!(file.load().is_err());
    file.save(&sample()).unwrap();
    assert_eq!(file.load().unwrap(), Some(sample()));
}

#[test]
fn config_file_drops_an_unknown_view_and_a_blank_last_project() {
    let head = "site = \"https://acme.atlassian.net\"\nemail = \"boss@acme.test\"\n";
    let cases = [
        (
            "last_project = \"PLAT\"\nlast_view = \"board\"\n",
            Some("PLAT"),
            None,
        ),
        ("last_project = \"PLAT\"\n", Some("PLAT"), None),
        (
            "last_project = \"   \"\nlast_view = \"Issues\"\n",
            None,
            Some(View::Issues),
        ),
    ];
    for (tail, project, view) in cases {
        let (_dir, file) = file_with(&format!("{head}{tail}"));
        let loaded = file.load().unwrap().unwrap();
        assert_eq!(loaded.last_project.as_deref(), project, "{tail:?}");
        assert_eq!(loaded.last_view, view, "{tail:?}");
    }
}

#[test]
fn config_file_ignores_unknown_keys_and_reads_a_full_url_with_a_port() {
    let (_dir, file) = file_with(
        "site = \"https://acme.atlassian.net:8443\"\nemail = \"boss@acme.test\"\nfuture = true\n",
    );
    let loaded = file.load().unwrap().unwrap();
    assert_eq!(loaded.site, "https://acme.atlassian.net:8443");
}

#[test]
fn the_manual_clock_answers_the_offset_in_force_at_each_instant() {
    use j4m_core::test_support::ManualClock;

    let clock = ManualClock::new();
    assert_eq!(clock.offset_at(5), 0);

    clock.set_offsets(&[(1_000, 7_200), (0, 3_600)]);

    assert_eq!(clock.offset_at(-1), 0);
    assert_eq!(clock.offset_at(999), 3_600);
    assert_eq!(clock.offset_at(1_000), 7_200);
}

#[test]
fn the_system_clock_answers_an_offset_within_a_day_of_utc() {
    let offset = j4m_core::adapters::TokioClock.offset_at(1_790_000_000);

    assert!(offset.abs() <= 86_400);
}

fn with_boards(boards: &[(&str, u64)]) -> Config {
    Config {
        copy_folder: None,
        boards: remembered_boards(boards),
        ..sample()
    }
}

fn loaded_text(text: &str) -> Result<Option<Config>, ConfigError> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.toml"), text).unwrap();
    ConfigFile::in_dir(dir.path().to_path_buf()).load()
}

const ACCOUNT: &str = "site = \"https://acme.atlassian.net\"\nemail = \"boss@acme.test\"\n";

#[test]
fn config_file_round_trips_the_chosen_board_of_each_project() {
    let dir = tempfile::tempdir().unwrap();
    let file = ConfigFile::in_dir(dir.path().to_path_buf());
    let saved = with_boards(&[("CASE", 2), ("MULTI", 5)]);

    file.save(&saved).unwrap();

    assert_eq!(file.load().unwrap(), Some(saved));
    let text = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(text.contains("[boards]"), "{text}");
    assert!(text.contains("MULTI = 5"), "{text}");
    assert!(!text.to_lowercase().contains("token"));
}

#[test]
fn config_file_round_trips_the_copy_folder_untrimmed_beside_the_boards() {
    let dir = tempfile::tempdir().unwrap();
    let file = ConfigFile::in_dir(dir.path().to_path_buf());
    let saved = Config {
        copy_folder: Some("/home/ana/notes ".into()),
        ..with_boards(&[("CASE", 2)])
    };

    file.save(&saved).unwrap();

    assert_eq!(file.load().unwrap(), Some(saved));
}

#[cfg(unix)]
#[test]
fn config_file_round_trips_a_copy_folder_whose_name_is_not_text() {
    use std::os::unix::ffi::OsStringExt;

    let dir = tempfile::tempdir().unwrap();
    let file = ConfigFile::in_dir(dir.path().to_path_buf());
    let folder = std::ffi::OsString::from_vec(b"/home/ana/notes-\xff".to_vec());
    let saved = Config {
        copy_folder: Some(folder.into()),
        ..with_boards(&[("CASE", 2)])
    };

    file.save(&saved).unwrap();

    assert_eq!(file.load().unwrap(), Some(saved));
}

#[test]
fn config_file_reads_an_empty_copy_folder_as_none() {
    let loaded = loaded_text(&format!("{ACCOUNT}copy_folder = \"\"\n"))
        .unwrap()
        .unwrap();

    assert_eq!(loaded.copy_folder, None);
}

#[test]
fn config_file_reads_a_file_written_before_boards_were_stored() {
    let loaded = loaded_text(ACCOUNT).unwrap().unwrap();

    assert_eq!(loaded.boards, BTreeMap::new());
}

#[test]
fn config_file_writes_no_boards_table_when_none_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let file = ConfigFile::in_dir(dir.path().to_path_buf());

    file.save(&sample()).unwrap();

    let text = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(!text.contains("boards"), "{text}");
}

#[test]
fn config_file_reports_a_boards_entry_that_is_no_board_id_as_unreadable() {
    for entry in [
        "boards = 3",
        "boards = \"MULTI\"",
        "[boards]\nMULTI = \"x\"",
        "[boards]\nMULTI = 0",
        "[boards]\nMULTI = -2",
        "[boards]\nMULTI = 1.5",
        "[boards.MULTI]\nid = 4",
    ] {
        let result = loaded_text(&format!("{ACCOUNT}{entry}\n"));

        assert!(
            matches!(result, Err(ConfigError::Unreadable(_))),
            "{entry}: {result:?}"
        );
    }
}
