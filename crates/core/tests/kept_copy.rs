#![allow(clippy::unwrap_used)]

mod support;

#[cfg(unix)]
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use j4m_core::adapters::DiskCopyFolder;
use j4m_core::config::DebugOverrides;
use j4m_core::runner::{Core, Ports};
use j4m_core::snapshot::{
    PaletteContext, PaletteIntent, PaletteMode, Screen, SettingsTarget, SettingsView,
    SignOutReturnTarget, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, FakeConnector, FakeCredentialStore, KeychainMode, ManualClock, MemoryConfig,
    StoreOp, TEST_EMAIL, TEST_SITE, TEST_TOKEN, epics_listed, epics_open, expect_pick_serial,
    project_open, settle_core,
};
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FAKE_EPOCH, FakeJira};
use jira_api::scenario::{EpicShape, large_epic, large_epics};

use support::epics::{choose_epic, epic_keys, show, toggle_done};
use support::property::pick as pick_value;
use support::settings::{copy_world, open_settings, picks, settings_pane};
use support::{
    captured_log, describe, main_view, message_text, offered, requests_of, retitle, sign_in_view,
};

const NOTES: &str = "/home/ana/notes/jira";
const INDEX: &str = "epics/index.md";

fn epics(fake: &FakeJira) -> CoreHarness {
    let harness = epics_open(fake, "CASE");
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();
    harness
}

fn banner_text(harness: &CoreHarness) -> Option<String> {
    harness
        .snapshot()
        .copy_delete_banner
        .map(|banner| banner.text)
}

fn banner_serial(harness: &CoreHarness) -> Option<u64> {
    harness
        .snapshot()
        .copy_delete_banner
        .map(|banner| banner.serial)
}

fn settings(harness: &CoreHarness) -> SettingsView {
    settings_pane(harness).unwrap()
}

fn press(harness: &CoreHarness) {
    harness.send(Intent::PressKeepCopy);
}

fn pick(harness: &CoreHarness, folder: Option<&str>) {
    harness.send(Intent::FolderPicked {
        serial: harness.pick_serial(),
        folder: folder.map(PathBuf::from),
    });
}

fn turn_on(harness: &CoreHarness) {
    open_settings(harness);
    press(harness);
    pick(harness, Some(NOTES));
}

fn index_keys(harness: &CoreHarness) -> Vec<String> {
    let text = harness.folder.text_of(INDEX).unwrap();
    text.lines()
        .filter_map(|line| line.rsplit_once('(')?.1.split_once('/'))
        .map(|(key, _)| key.to_owned())
        .collect()
}

fn rank_reads(fake: &FakeJira) -> usize {
    fake.requests()
        .iter()
        .filter(|request| request.detail.contains("ORDER BY Rank ASC"))
        .count()
}

fn saved_folder(harness: &CoreHarness) -> Option<PathBuf> {
    harness
        .config
        .current()
        .and_then(|config| config.copy_folder)
}

fn sorted(mut keys: Vec<String>) -> Vec<String> {
    keys.sort_by_key(|key| {
        key.rsplit_once('-')
            .and_then(|(_, number)| number.parse::<u64>().ok())
    });
    keys
}

#[test]
fn the_copy_starts_off_with_no_folder() {
    let harness = project_open(&copy_world(), "CASE");
    open_settings(&harness);

    let pane = settings(&harness);

    assert_eq!((pane.on, pane.busy), (false, false));
    assert_eq!(pane.folder, copy::NO_FOLDER);
    assert_eq!(pane.refusal, None);
}

#[test]
fn the_picker_opens_once_and_cancel_changes_nothing() {
    let harness = project_open(&copy_world(), "CASE");
    open_settings(&harness);
    let saves = harness.config.saves().len();

    harness.send(Intent::ChooseFolder);
    press(&harness);
    harness.send(Intent::ChooseFolder);

    assert_eq!(picks(&harness), 1);
    let waiting = settings(&harness);
    assert_eq!((waiting.on, waiting.busy), (false, true));

    pick(&harness, None);

    let after = settings(&harness);
    assert_eq!((after.on, after.busy), (false, false));
    assert_eq!(after.focus.target, SettingsTarget::Keep);
    assert!(after.focus.serial > waiting.focus.serial);
    assert_eq!(harness.folder.judged(), []);
    assert_eq!(harness.folder.written(), []);
    assert_eq!(harness.config.saves().len(), saves);
}

#[test]
fn an_accepted_folder_turns_the_copy_on_and_writes_the_epics_then_the_index_in_rank_order() {
    let fake = copy_world();
    let shape = EpicShape {
        children: 0,
        done_first: 0,
        done_all: 0,
    };
    large_epic(&fake, "CASE", "Say \"hi\" #2 notes", shape);
    let harness = epics(&fake);
    let listed = epic_keys(&harness);
    assert_eq!(listed.len(), 4);

    turn_on(&harness);

    let pane = settings(&harness);
    assert_eq!((pane.on, pane.busy), (true, false));
    assert_eq!(pane.folder, "~/notes/jira");
    assert_eq!(pane.focus.target, SettingsTarget::Keep);
    assert_eq!(saved_folder(&harness).as_deref(), Some(Path::new(NOTES)));
    let paths = harness.folder.written_paths();
    let mut files: Vec<String> = listed
        .iter()
        .map(|key| format!("epics/{key}/epic.md"))
        .collect();
    assert_eq!(paths.len(), 5);
    assert_eq!(paths.last().map(String::as_str), Some(INDEX));
    let mut written = paths[..4].to_vec();
    written.sort();
    files.sort();
    assert_eq!(written, files);
    assert_eq!(index_keys(&harness), sorted(listed.clone()));
    assert_ne!(
        index_keys(&harness),
        listed,
        "the view orders by update time"
    );
    assert_eq!(rank_reads(&fake), 1);
    let first = harness.folder.text_of(&files[0]).unwrap();
    assert!(first.contains("\nsource: jira\nsite: https://acme-labs.atlassian.net\n"));
    for (_, file) in harness.folder.written() {
        assert!(!file.text.contains(TEST_TOKEN) && !file.text.contains(TEST_EMAIL));
    }
}

#[test]
fn done_epics_shown_are_in_the_one_index() {
    let fake = copy_world();
    let harness = epics(&fake);
    toggle_done(&harness);
    harness.settle_until(|snapshot| epics_listed(snapshot) == 5);
    harness.settle();

    turn_on(&harness);

    assert_eq!(index_keys(&harness), sorted(epic_keys(&harness)));
    assert_eq!(index_keys(&harness).len(), 5);
    assert_eq!(harness.folder.written().len(), 6);
}

#[test]
fn with_no_epic_listed_the_index_is_written_alone_and_jira_is_not_asked() {
    let fake = copy_world();
    let harness = project_open(&fake, "CASE");
    show(&harness, ViewKind::Issues);
    harness.settle();
    let asked = fake.requests().len();

    turn_on(&harness);

    let paths = harness.folder.written_paths();
    assert_eq!(paths.last().map(String::as_str), Some(INDEX));
    assert!(paths.len() > 1);
    assert!(
        paths[..paths.len() - 1]
            .iter()
            .all(|path| path.starts_with("backlogs/CASE/") && path.ends_with("/record.md")),
        "{paths:?}"
    );
    assert_eq!(index_keys(&harness), Vec::<String>::new());
    assert_eq!(rank_reads(&fake), 0);
    assert_eq!(fake.requests().len(), asked);

    let fake = copy_world();
    fake.refuse_next(Call::SearchEpicRows, 400);
    let harness = epics_open(&fake, "CASE");
    harness.settle();

    turn_on(&harness);

    assert_eq!(harness.folder.written_paths(), [INDEX]);
    assert_eq!(rank_reads(&fake), 0);
}

#[test]
fn a_refused_folder_says_why_and_returns_to_the_control_that_asked() {
    let harness = project_open(&copy_world(), "CASE");
    harness.folder.refuse("/home/ana/notes");
    open_settings(&harness);
    let saves = harness.config.saves().len();

    harness.send(Intent::ChooseFolder);
    pick(&harness, Some("/home/ana/notes"));

    let refused = settings(&harness);
    assert_eq!(
        refused.refusal.as_deref(),
        Some("Pick an empty folder. ~/notes holds files the app did not write.")
    );
    assert_eq!((refused.on, refused.busy), (false, false));
    assert_eq!(refused.folder, copy::NO_FOLDER);
    assert_eq!(refused.focus.target, SettingsTarget::Choose);
    assert_eq!(harness.folder.written(), []);
    assert_eq!(harness.config.saves().len(), saves);

    press(&harness);
    assert_eq!(
        settings(&harness).refusal,
        None,
        "the line goes with the next picker"
    );
    pick(&harness, Some("/home/ana/notes"));
    assert_eq!(settings(&harness).focus.target, SettingsTarget::Keep);

    harness.send(Intent::CloseSettings);
    open_settings(&harness);
    assert_eq!(settings(&harness).refusal, None);
}

#[test]
fn a_relaunch_keeps_the_copy_on_and_writes_each_issue_once_at_its_first_view() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    let written = harness.folder.written().len();

    let harness = harness.relaunch();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    harness.settle();
    open_settings(&harness);

    let pane = settings(&harness);
    assert_eq!((pane.on, pane.folder.as_str()), (true, "~/notes/jira"));
    let after: Vec<String> = harness.folder.written_paths()[written..].to_vec();
    let mut once = after.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), after.len(), "{after:?}");
    assert!(
        after.iter().all(|path| std::path::Path::new(path)
            .extension()
            .is_some_and(|ext| ext == "md")),
        "{after:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_folder_whose_name_is_not_text_stays_on_after_a_relaunch() {
    use std::os::unix::ffi::OsStringExt;

    let folder = PathBuf::from(OsString::from_vec(b"/home/ana/notes-\xff".to_vec()));
    let harness = epics(&copy_world());
    open_settings(&harness);
    press(&harness);
    harness.send(Intent::FolderPicked {
        serial: harness.pick_serial(),
        folder: Some(folder.clone()),
    });
    assert_eq!(saved_folder(&harness), Some(folder));

    let harness = harness.relaunch();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    harness.settle();
    open_settings(&harness);

    assert!(settings(&harness).on);
}

#[test]
fn a_session_expiry_keeps_the_copy_for_the_same_site_and_explicit_keep_turns_it_off() {
    let fake = copy_world();
    let harness = CoreHarness::builder()
        .jira(fake.clone())
        .other_site("https://other-labs.atlassian.net", copy_world())
        .start();
    harness.sign_in();
    turn_on(&harness);

    fake.refuse_next(Call::SearchOpen, 401);
    harness.send(Intent::Refresh);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness.sign_in();
    open_settings(&harness);
    assert!(settings(&harness).on);
    assert_eq!(saved_folder(&harness).as_deref(), Some(Path::new(NOTES)));

    fake.refuse_next(Call::SearchOpen, 401);
    harness.send(Intent::Refresh);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness.send(Intent::SignIn {
        site: "https://other-labs.atlassian.net".to_owned(),
        email: TEST_EMAIL.to_owned(),
        token: TEST_TOKEN.to_owned(),
    });
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    open_settings(&harness);

    assert!(
        !settings(&harness).on,
        "other site kept copy on: {:?}, saved_folder={:?}",
        settings(&harness),
        saved_folder(&harness)
    );
    assert_eq!(saved_folder(&harness), None);

    press(&harness);
    pick(&harness, Some(NOTES));
    assert!(settings(&harness).on);
    harness.send(Intent::SignOut);
    assert!(main_view(&harness).sign_out_prompt.is_some());
    harness.send(Intent::KeepCopyAndSignOut);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness.send(Intent::SignIn {
        site: "https://other-labs.atlassian.net".to_owned(),
        email: TEST_EMAIL.to_owned(),
        token: TEST_TOKEN.to_owned(),
    });
    open_settings(&harness);
    assert!(!settings(&harness).on);
    assert_eq!(saved_folder(&harness), None);
}

fn world_ranked_unlike_the_view() -> FakeJira {
    let fake = copy_world();
    let shape = EpicShape {
        children: 0,
        done_first: 0,
        done_all: 0,
    };
    large_epic(&fake, "CASE", "Newest of all", shape);
    fake
}

fn says_the_index_is_unranked(harness: &CoreHarness) -> bool {
    message_text(harness).as_deref() == Some(copy::INDEX_NOT_RANKED)
}

fn ranked_keys() -> Vec<String> {
    let harness = epics(&world_ranked_unlike_the_view());
    turn_on(&harness);
    index_keys(&harness)
}

#[test]
fn a_rank_read_that_fails_keeps_the_index_and_says_its_order_is_not_jiras() {
    let failures = [
        JiraError::Unreachable,
        JiraError::Plain {
            code: 400,
            line: "no".to_owned(),
        },
        JiraError::Plain {
            code: 503,
            line: "down".to_owned(),
        },
    ];
    for failure in failures {
        let fake = world_ranked_unlike_the_view();
        let harness = epics(&fake);
        fake.fail_next(Call::Search, failure.clone());

        turn_on(&harness);

        assert!(settings(&harness).on, "{failure:?}");
        assert_eq!(index_keys(&harness), epic_keys(&harness), "{failure:?}");
        assert_eq!(
            message_text(&harness).as_deref(),
            Some(copy::INDEX_NOT_RANKED),
            "{failure:?}"
        );
    }
}

#[test]
fn a_ranked_index_is_written_with_no_message() {
    let harness = epics(&world_ranked_unlike_the_view());
    assert_ne!(epic_keys(&harness), ranked_keys());

    turn_on(&harness);

    assert_eq!(index_keys(&harness), ranked_keys());
    assert!(!says_the_index_is_unranked(&harness));
}

#[test]
fn a_session_expiry_during_the_rank_read_lets_it_finish_and_writes_the_ranked_index() {
    let fake = world_ranked_unlike_the_view();
    let harness = epics(&fake);
    let held = fake.hold(Call::Search);
    turn_on(&harness);
    assert_eq!(harness.folder.text_of(INDEX), None);

    fake.refuse_next(Call::SearchEpicRows, 401);
    harness.send(Intent::Refresh);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert_eq!(harness.folder.text_of(INDEX), None);
    held.release();
    harness.settle();

    sign_in_view(&harness);
    assert_eq!(index_keys(&harness), ranked_keys());
    assert!(!says_the_index_is_unranked(&harness));
}

#[test]
fn a_rank_read_that_fails_after_a_session_expiry_still_writes_the_index_and_says_so() {
    let failures = [
        JiraError::Unreachable,
        JiraError::Plain {
            code: 401,
            line: "gone".to_owned(),
        },
    ];
    for failure in failures {
        let fake = copy_world();
        let harness = epics(&fake);
        let listed = epic_keys(&harness);
        fake.fail_next(Call::Search, failure.clone());
        let held = fake.hold(Call::Search);
        turn_on(&harness);

        fake.refuse_next(Call::SearchEpicRows, 401);
        harness.send(Intent::Refresh);
        harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
        held.release();
        harness.settle();

        sign_in_view(&harness);
        assert_eq!(index_keys(&harness), listed, "{failure:?}");
        assert!(says_the_index_is_unranked(&harness), "{failure:?}");
    }
}

#[test]
fn keep_copy_and_sign_out_during_the_rank_read_drops_the_result() {
    let fake = world_ranked_unlike_the_view();
    let harness = epics(&fake);
    let held = fake.hold(Call::Search);
    turn_on(&harness);
    assert_eq!(harness.folder.text_of(INDEX), None);

    harness.send(Intent::SignOut);
    assert!(main_view(&harness).sign_out_prompt.is_some());
    harness.send(Intent::KeepCopyAndSignOut);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    held.release();
    harness.settle();

    sign_in_view(&harness);
    assert_eq!(harness.folder.text_of(INDEX), None);
    assert_eq!(saved_folder(&harness), None);
}

#[test]
fn a_refused_token_on_the_rank_read_signs_out_and_still_writes_the_index_and_says_so() {
    let fake = copy_world();
    let harness = epics(&fake);
    let listed = epic_keys(&harness);
    fake.refuse_next(Call::Search, 401);

    turn_on(&harness);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness.settle();

    sign_in_view(&harness);
    assert_eq!(index_keys(&harness), listed);
    assert_eq!(
        message_text(&harness).as_deref(),
        Some(copy::INDEX_NOT_RANKED)
    );
}

#[test]
fn a_rank_read_of_several_pages_stops_at_the_last_listed_key() {
    for (newest_ranked_last, pages) in [(false, 1), (true, 2)] {
        let fake = FakeJira::mockup_world();
        large_epics(&fake, "CASE", 1100, 0);
        if newest_ranked_last {
            let shape = EpicShape {
                children: 0,
                done_first: 0,
                done_all: 0,
            };
            large_epic(&fake, "CASE", "Newest of all", shape);
        }
        let harness = epics(&fake);
        let listed = epic_keys(&harness);

        turn_on(&harness);

        assert_eq!(index_keys(&harness), sorted(listed));
        assert_eq!(rank_reads(&fake), pages);
    }
}

#[test]
fn a_pick_outlives_the_pane_and_moves_no_focus() {
    let harness = project_open(&copy_world(), "CASE");
    harness.folder.refuse("/home/ana/full");
    open_settings(&harness);
    press(&harness);
    harness.send(Intent::CloseSettings);

    pick(&harness, Some("/home/ana/full"));

    assert_eq!(main_view(&harness).settings, None);
    open_settings(&harness);
    let reopened = settings(&harness);
    assert_eq!((reopened.on, reopened.refusal), (false, None));

    press(&harness);
    harness.send(Intent::CloseSettings);
    pick(&harness, Some(NOTES));
    assert_eq!(main_view(&harness).settings, None);
    open_settings(&harness);
    assert!(settings(&harness).on);
}

#[test]
fn a_late_answer_leaves_a_reopened_pane_with_no_refusal_and_no_focus_move() {
    for folder in [Some("/home/ana/full"), Some(NOTES), None] {
        for judging in [false, true] {
            if folder.is_none() && judging {
                continue;
            }
            let harness = project_open(&copy_world(), "CASE");
            harness.folder.refuse("/home/ana/full");
            open_settings(&harness);
            harness.send(Intent::ChooseFolder);
            let held = judging.then(|| harness.folder.hold_judge());
            if judging {
                pick(&harness, folder);
            }
            harness.send(Intent::CloseSettings);
            open_settings(&harness);
            let reopened = settings(&harness);

            match held {
                Some(held) => held.release(),
                None => pick(&harness, folder),
            }
            harness.settle();

            let after = settings(&harness);
            assert_eq!(after.focus, reopened.focus, "{folder:?} judging {judging}");
            assert_eq!(after.refusal, None, "{folder:?} judging {judging}");
            assert_eq!(after.on, folder == Some(NOTES));
        }
    }
}

#[test]
fn an_edit_jira_has_not_confirmed_is_not_in_the_files() {
    let plain = epics(&copy_world());
    let key = epic_keys(&plain)[0].clone();
    let path = format!("epics/{key}/epic.md");
    turn_on(&plain);
    let confirmed = plain.folder.text_of(&path).unwrap();

    for (status, listed) in [("In Progress", true), ("Done", false)] {
        let fake = copy_world();
        let harness = epics(&fake);
        choose_epic(&harness, &key);
        harness.settle();
        let title = fake.hold(Call::EditIssue);
        let transition = fake.hold(Call::RunTransition);
        retitle(&harness, &key, "Intake revamp");
        harness.send(Intent::PickStatus {
            key: key.clone(),
            status_id: offered(&fake, &key, status)["to"]["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        });

        turn_on(&harness);

        assert_eq!(
            harness.folder.text_of(&path),
            listed.then(|| confirmed.clone()),
            "{status}"
        );
        assert_eq!(index_keys(&harness).contains(&key), listed, "{status}");
        assert!(!harness.folder.text_of(INDEX).unwrap().contains("revamp"));
        title.release();
        transition.release();
        harness.settle();
    }
}

fn filed(harness: &CoreHarness, key: &str) -> String {
    turn_on(harness);
    harness
        .folder
        .text_of(&format!("epics/{key}/epic.md"))
        .unwrap()
}

fn time_of(file: &str) -> &str {
    file.lines()
        .find_map(|line| line.strip_prefix("updated: "))
        .unwrap()
}

fn edit_epic(harness: &CoreHarness, fake: &FakeJira, key: &str, edit: &str) {
    match edit {
        "title" => retitle(harness, key, "Intake revamp"),
        "description" => describe(harness, key, "description", "Claimants file once."),
        "priority" => pick_value(harness, "Priority", "Lowest"),
        _ => edit_epic_status(harness, fake, key, "In Progress"),
    }
}

fn edited_epic(edit: &str, failing: Option<Call>) -> (String, String, String) {
    let fake = copy_world();
    let before = epics(&fake);
    let key = epic_keys(&before)[0].clone();
    let before = filed(&before, &key);
    let harness = epics(&fake);
    choose_epic(&harness, &key);
    harness.settle();
    harness.advance(Duration::from_secs(3600));
    if let Some(call) = failing {
        fake.fail_next(call, JiraError::Unreachable);
    }
    edit_epic(&harness, &fake, &key, edit);
    harness.settle();
    let after = filed(&harness, &key);
    (before, after, filed(&epics(&fake), &key))
}

#[test]
fn a_confirmed_edit_is_filed_as_jira_reports_it_with_its_updated_time() {
    for edit in ["title", "description", "priority", "status"] {
        let (before, after, jiras) = edited_epic(edit, None);

        assert_ne!(time_of(&jiras), time_of(&before), "{edit}");
        assert_eq!(after, jiras, "{edit}");
    }
}

#[test]
fn two_edits_are_filed_with_jiras_later_time_whatever_the_computers_clock_says() {
    let pairs = [
        ["status", "title"],
        ["title", "status"],
        ["status", "priority"],
        ["priority", "title"],
    ];
    for skew in [-86_400, 86_400] {
        for pair in pairs {
            let fake = copy_world();
            let key = epic_keys(&epics(&fake))[0].clone();
            let harness = epics(&fake);
            harness.clock.set_now_unix(FAKE_EPOCH + skew);
            choose_epic(&harness, &key);
            harness.settle();

            for edit in pair {
                edit_epic(&harness, &fake, &key, edit);
                harness.settle();
            }

            assert_eq!(
                filed(&harness, &key),
                filed(&epics(&fake), &key),
                "{pair:?} with a clock {skew} s off"
            );
        }
    }
}

fn parked_epic(fake: &FakeJira) -> (CoreHarness, String) {
    let key = epic_keys(&epics(fake))[0].clone();
    let harness = epics(fake);
    harness.clock.set_now_unix(FAKE_EPOCH + 86_400);
    choose_epic(&harness, &key);
    harness.settle();
    edit_epic_status(&harness, fake, &key, "Done");
    harness.settle();
    (harness, key)
}

fn rename_without_a_read_back(harness: &CoreHarness, fake: &FakeJira, key: &str) {
    fake.fail_next(Call::ReadSummary, JiraError::Unreachable);
    retitle(harness, key, "Intake revamp");
    harness.settle();
}

fn jiras_time_of_a_done_epic(fake: &FakeJira, key: &str) -> String {
    let harness = epics(fake);
    toggle_done(&harness);
    harness.settle();
    time_of(&filed(&harness, key)).to_owned()
}

#[test]
fn a_page_that_lands_after_an_unread_edit_is_filed_with_its_own_time() {
    let fake = copy_world();
    let (harness, key) = parked_epic(&fake);
    let search = fake.hold(Call::SearchDoneEpics);
    toggle_done(&harness);
    rename_without_a_read_back(&harness, &fake, &key);

    search.release();
    harness.settle();

    let jiras = jiras_time_of_a_done_epic(&fake, &key);
    assert_eq!(time_of(&filed(&harness, &key)), jiras);
}

#[test]
fn an_unread_edit_is_filed_with_the_time_the_opened_epic_was_read_at() {
    let fake = copy_world();
    let key = epic_keys(&epics(&fake))[0].clone();
    let harness = epics(&fake);
    let listed = time_of(&filed(&epics(&fake), &key)).to_owned();
    let elsewhere = epics(&fake);
    choose_epic(&elsewhere, &key);
    elsewhere.settle();
    edit_epic(&elsewhere, &fake, &key, "priority");
    elsewhere.settle();
    let read = time_of(&filed(&epics(&fake), &key)).to_owned();
    assert_ne!(read, listed);
    choose_epic(&harness, &key);
    harness.settle();

    rename_without_a_read_back(&harness, &fake, &key);

    assert_eq!(time_of(&filed(&harness, &key)), read);
}

#[test]
fn a_parked_epic_renamed_without_a_read_back_is_filed_with_the_last_time_jira_gave() {
    let fake = copy_world();
    let (harness, key) = parked_epic(&fake);
    let given = jiras_time_of_a_done_epic(&fake, &key);
    rename_without_a_read_back(&harness, &fake, &key);
    let search = fake.hold(Call::SearchDoneEpics);

    toggle_done(&harness);

    assert_eq!(time_of(&filed(&harness, &key)), given);
    search.release();
}

fn edit_epic_status(harness: &CoreHarness, fake: &FakeJira, key: &str, status: &str) {
    harness.send(Intent::PickStatus {
        key: key.to_owned(),
        status_id: offered(fake, key, status)["to"]["id"]
            .as_str()
            .unwrap()
            .to_owned(),
    });
}

#[test]
fn an_edit_that_cannot_be_read_back_is_filed_with_the_last_time_jira_gave() {
    let reads = [
        ("title", Call::ReadSummary),
        ("description", Call::ReadContent),
        ("priority", Call::ReadContent),
        ("status", Call::ReadStatus),
    ];
    for (edit, read) in reads {
        let (before, after, _) = edited_epic(edit, Some(read));

        assert_eq!(time_of(&after), time_of(&before), "{edit}");
    }
}

#[test]
fn a_pick_answered_after_a_sign_out_is_dropped_and_the_next_press_asks_again() {
    let harness = project_open(&copy_world(), "CASE");
    open_settings(&harness);
    press(&harness);
    harness.send(Intent::SignOut);

    harness.sign_in();
    open_settings(&harness);
    press(&harness);
    assert_eq!(picks(&harness), 1, "one picker is open at most");
    pick(&harness, Some(NOTES));

    assert_eq!(harness.folder.judged(), []);
    assert!(!settings(&harness).on);
    press(&harness);
    assert_eq!(picks(&harness), 1);
}

#[test]
fn a_verdict_that_arrives_after_a_sign_out_writes_nothing() {
    let harness = project_open(&copy_world(), "CASE");
    open_settings(&harness);
    press(&harness);
    let held = harness.folder.hold_judge();
    pick(&harness, Some(NOTES));
    let judging = settings(&harness);
    assert_eq!((judging.on, judging.busy), (false, false));
    press(&harness);
    assert_eq!(picks(&harness), 1);

    harness.send(Intent::SignOut);
    held.release();
    harness.settle();

    assert_eq!(harness.folder.written(), []);
}

#[test]
fn a_write_that_fails_keeps_the_copy_on_and_warns_once() {
    let log = captured_log();
    let harness = epics(&copy_world());
    let listed = epic_keys(&harness);
    harness
        .folder
        .refuse_writes(&format!("epics/{}/epic.md", listed[0]));

    turn_on(&harness);

    assert!(settings(&harness).on);
    assert_eq!(harness.folder.written().len(), 3);
    let held = std::fs::read_to_string(log.path()).unwrap();
    assert_eq!(held.matches("the copy was not written whole").count(), 1);
}

#[test]
fn the_folder_of_the_copy_is_shown_from_home() {
    let harness = project_open(&copy_world(), "CASE");
    open_settings(&harness);
    press(&harness);

    pick(&harness, Some("/home/ana"));

    assert_eq!(settings(&harness).folder, "~");
    assert_eq!(harness.folder.judged()[0].0, Path::new("/home/ana"));
}

const OTHER: &str = "/home/ana/work/copy";

#[test]
fn turning_off_enters_deleting_blocks_writes_finishes_cleanly_and_persists_across_relaunch() {
    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);
    assert_eq!(picks(&harness), 1);
    harness.folder.clear_written();
    let held = harness.folder.hold_delete();

    press(&harness);

    let deleting = settings(&harness);
    assert_eq!(
        (deleting.on, deleting.busy, deleting.deleting),
        (false, false, true)
    );
    assert_eq!(deleting.folder, "~/notes/jira");
    assert_eq!(saved_folder(&harness), None);
    assert_eq!(banner_text(&harness), None);

    press(&harness);
    harness.send(Intent::ChooseFolder);
    assert_eq!(picks(&harness), 0);
    harness.send(Intent::Refresh);
    harness.settle();
    assert_eq!(harness.folder.written(), []);

    held.release();
    harness.settle();

    let after = settings(&harness);
    assert_eq!(
        (after.on, after.busy, after.deleting),
        (false, false, false)
    );
    assert_eq!(after.folder, copy::NO_FOLDER);
    assert_eq!(after.focus.target, SettingsTarget::Keep);
    assert!(after.focus.serial > deleting.focus.serial);
    assert_eq!(banner_text(&harness), None);
    assert_eq!(
        harness.folder.deleted(),
        vec![(
            PathBuf::from(NOTES),
            "https://acme-labs.atlassian.net".to_owned()
        )]
    );
    assert_eq!(harness.folder.delete_kept(), vec![None]);

    harness.send(Intent::ChooseFolder);
    assert_eq!(picks(&harness), 1);
    pick(&harness, None);

    let relaunched = harness.relaunch();
    relaunched.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    relaunched.settle();
    open_settings(&relaunched);
    let pane = settings(&relaunched);
    assert_eq!((pane.on, pane.deleting), (false, false));
    assert_eq!(pane.folder, copy::NO_FOLDER);
    assert_eq!(banner_text(&relaunched), None);
}

#[test]
fn a_failed_deletion_raises_one_banner_and_clears_on_turn_on_turn_off_move_or_relaunch() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 1);

    press(&harness);

    let settled = settings(&harness);
    assert_eq!(
        (settled.on, settled.busy, settled.deleting),
        (false, false, false)
    );
    assert_eq!(settled.folder, copy::NO_FOLDER);
    assert_eq!(settled.focus.target, SettingsTarget::Keep);
    assert_eq!(
        banner_text(&harness).as_deref(),
        Some(
            "1 file of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder."
        )
    );
    harness.send(Intent::CloseSettings);
    assert!(banner_text(&harness).is_some());

    open_settings(&harness);
    harness.folder.refuse("/home/ana/full");
    press(&harness);
    pick(&harness, None);
    assert!(banner_text(&harness).is_some());
    press(&harness);
    pick(&harness, Some("/home/ana/full"));
    assert!(banner_text(&harness).is_some());

    press(&harness);
    pick(&harness, Some(NOTES));
    assert_eq!(banner_text(&harness), None);

    harness.folder.fail_delete(NOTES, 3);
    press(&harness);
    assert_eq!(
        banner_text(&harness).as_deref(),
        Some(
            "3 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder."
        )
    );

    let relaunched = harness.relaunch();
    relaunched.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    relaunched.settle();
    assert_eq!(banner_text(&relaunched), None);

    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));
    assert!(banner_text(&harness).is_some());
    let held = harness.folder.hold_delete();
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some("/home/ana/work/third"));
    assert_eq!(banner_text(&harness), None);
    held.release();
    harness.settle();

    harness.folder.fail_delete("/home/ana/work/third", 2);
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some("/home/ana/work/fourth"));
    assert!(banner_text(&harness).is_some());
    press(&harness);
    assert_eq!(banner_text(&harness), None);
}

#[test]
fn turning_off_clears_existing_refusal_and_write_failure_lines() {
    let harness = epics(&copy_world());
    harness.folder.refuse_writes(INDEX);
    harness.folder.refuse("/home/ana/full");
    turn_on(&harness);
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some("/home/ana/full"));
    let before = settings(&harness);
    assert!(before.write_failed.is_some());
    assert!(before.refusal.is_some());
    let held = harness.folder.hold_delete();

    press(&harness);

    let during = settings(&harness);
    assert_eq!(during.write_failed, None);
    assert_eq!(during.refusal, None);
    held.release();
    harness.settle();
}

#[test]
fn choosing_a_folder_while_on_keeps_writing_to_the_old_folder_and_cancels_to_choose() {
    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);
    assert_eq!(picks(&harness), 1);
    harness.folder.clear_written();
    harness.folder.fail_delete(NOTES, 1);

    harness.send(Intent::ChooseFolder);
    let waiting = settings(&harness);
    assert_eq!(
        (waiting.on, waiting.busy, waiting.deleting),
        (true, true, false)
    );
    assert_eq!(waiting.folder, "~/notes/jira");
    assert_eq!(picks(&harness), 1);

    press(&harness);
    harness.send(Intent::ChooseFolder);
    assert_eq!(picks(&harness), 0);
    assert_eq!(harness.folder.deleted(), []);

    toggle_done(&harness);
    harness.settle();
    let written = harness.folder.written();
    assert_ne!(written.len(), 0);
    assert!(written.iter().all(|(folder, _)| folder == Path::new(NOTES)));

    pick(&harness, None);

    let after = settings(&harness);
    assert_eq!((after.on, after.busy, after.deleting), (true, false, false));
    assert_eq!(after.folder, "~/notes/jira");
    assert_eq!(after.focus.target, SettingsTarget::Choose);
    assert!(after.focus.serial > waiting.focus.serial);
    assert_eq!(harness.folder.deleted(), []);
}

#[test]
fn moving_to_an_accepted_folder_writes_only_an_empty_index_deletes_old_in_background_and_persists()
{
    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);
    assert_eq!(picks(&harness), 1);
    harness.folder.clear_written();
    let held = harness.folder.hold_delete();

    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));

    let after = settings(&harness);
    assert_eq!((after.on, after.busy, after.deleting), (true, false, false));
    assert_eq!(after.folder, "~/work/copy");
    assert_eq!(after.focus.target, SettingsTarget::Choose);
    assert_eq!(saved_folder(&harness).as_deref(), Some(Path::new(OTHER)));

    let written = harness.folder.written();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].0, Path::new(OTHER));
    assert_eq!(written[0].1.path, INDEX);
    assert!(!written[0].1.text.contains("]("));

    harness.folder.clear_written();
    harness.send(Intent::Refresh);
    harness.settle();
    let refreshed = harness.folder.written();
    assert!(refreshed.len() > 1);
    assert!(
        refreshed
            .iter()
            .all(|(folder, _)| folder == Path::new(OTHER))
    );

    held.release();
    harness.settle();
    assert_eq!(
        harness.folder.judged(),
        [
            (PathBuf::from(NOTES), TEST_SITE.to_owned()),
            (PathBuf::from(OTHER), TEST_SITE.to_owned()),
        ]
    );
    assert_eq!(
        harness.folder.deleted(),
        [(PathBuf::from(NOTES), TEST_SITE.to_owned())]
    );

    let relaunched = harness.relaunch();
    relaunched.settle_until(|snapshot| matches!(snapshot.screen, Screen::Main(_)));
    relaunched.settle();
    open_settings(&relaunched);
    assert_eq!(
        (
            settings(&relaunched).on,
            settings(&relaunched).folder.as_str()
        ),
        (true, "~/work/copy")
    );
}

#[test]
fn choosing_the_same_folder_short_circuits_before_judge_and_keeps_copy_state() {
    let fake = copy_world();
    let harness = epics(&fake);
    harness.folder.refuse_writes(INDEX);
    turn_on(&harness);
    harness.folder.clear_written();
    let judged_before = harness.folder.judged().len();
    harness.folder.refuse(NOTES);

    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(NOTES));

    let after = settings(&harness);
    assert_eq!((after.on, after.busy, after.deleting), (true, false, false));
    assert_eq!(after.folder, "~/notes/jira");
    assert_eq!(after.refusal, None);
    assert!(after.write_failed.is_some());
    assert_eq!(after.focus.target, SettingsTarget::Choose);
    assert_eq!(harness.folder.judged().len(), judged_before);
    assert_eq!(harness.folder.deleted(), []);
    assert_eq!(harness.folder.written(), []);
}

#[test]
fn a_failed_deletion_during_move_names_the_old_folder_and_a_refused_move_keeps_the_old_copy() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 3);

    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));

    assert!(settings(&harness).on);
    assert_eq!(settings(&harness).folder, "~/work/copy");
    assert_eq!(
        banner_text(&harness).as_deref(),
        Some(
            "3 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder."
        )
    );

    harness.folder.refuse("/home/ana/work/artifacts");
    harness.folder.clear_deleted();
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some("/home/ana/work/artifacts"));

    let refused = settings(&harness);
    assert_eq!(
        (refused.on, refused.busy, refused.deleting),
        (true, false, false)
    );
    assert_eq!(refused.folder, "~/work/copy");
    assert_eq!(
        refused.refusal.as_deref(),
        Some("Pick an empty folder. ~/work/artifacts holds files the app did not write.")
    );
    assert_eq!(refused.focus.target, SettingsTarget::Choose);
    assert_eq!(harness.folder.deleted(), []);
    assert!(banner_text(&harness).is_some());

    harness.send(Intent::ChooseFolder);
    assert_eq!(settings(&harness).refusal, None);
    pick(&harness, None);

    harness.send(Intent::ChooseFolder);
    pick(&harness, Some("/home/ana/work/artifacts"));
    assert!(settings(&harness).refusal.is_some());
    harness.send(Intent::CloseSettings);
    open_settings(&harness);
    assert_eq!(settings(&harness).refusal, None);
}

#[test]
fn a_stale_background_move_deletion_finishing_after_a_later_turn_off_or_move_raises_no_banner() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    let stale_move = harness.folder.hold_delete();

    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));
    press(&harness);

    stale_move.release();
    harness.settle();

    assert_eq!(banner_text(&harness), None);

    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    let first_move = harness.folder.hold_delete();

    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some("/home/ana/work/third"));

    first_move.release();
    harness.settle();

    assert_eq!(banner_text(&harness), None);
}

#[test]
fn moving_to_an_unwritable_empty_folder_raises_write_failed_for_the_new_folder() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.clear_written();
    harness
        .folder
        .refuse_writes_in("/home/ana/read-only", INDEX);

    harness.send(Intent::ChooseFolder);
    pick(&harness, Some("/home/ana/read-only"));

    let pane = settings(&harness);
    assert!(pane.on);
    assert_eq!(pane.folder, "~/read-only");
    assert_eq!(
        pane.write_failed.as_deref(),
        Some("The copy can't be written to ~/read-only.")
    );
    assert_eq!(harness.folder.written(), []);
    assert_eq!(
        harness.folder.judged(),
        [
            (PathBuf::from(NOTES), TEST_SITE.to_owned()),
            (PathBuf::from("/home/ana/read-only"), TEST_SITE.to_owned()),
        ]
    );
    assert_eq!(
        harness.folder.deleted(),
        [(PathBuf::from(NOTES), TEST_SITE.to_owned())]
    );
}

#[test]
fn signing_out_or_closing_settings_mid_deletion_leaves_no_stuck_deleting_state() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    let held = harness.folder.hold_delete();

    press(&harness);
    harness.send(Intent::CloseSettings);
    held.release();
    harness.settle();

    assert_eq!(main_view(&harness).settings, None);
    assert_eq!(
        banner_text(&harness).as_deref(),
        Some(
            "2 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder."
        )
    );
    open_settings(&harness);
    assert_eq!(
        (settings(&harness).on, settings(&harness).deleting),
        (false, false)
    );

    press(&harness);
    pick(&harness, Some(NOTES));
    let held = harness.folder.hold_delete();
    press(&harness);
    harness.send(Intent::SignOut);
    held.release();
    harness.settle();

    harness.sign_in();
    open_settings(&harness);
    let after_sign_in = settings(&harness);
    assert_eq!((after_sign_in.on, after_sign_in.deleting), (false, false));
    assert_eq!(banner_text(&harness), None);
}

#[test]
fn signing_out_mid_deletion_or_judge_unwinds_state_and_rejects_stale_pick_serial() {
    let other_site = "https://other-labs.atlassian.net";
    let harness = CoreHarness::builder()
        .jira(copy_world())
        .other_site(other_site, copy_world())
        .start();
    harness.sign_in();
    turn_on(&harness);

    let held = harness.folder.hold_delete();
    press(&harness);
    harness.send(Intent::SignOut);
    harness.send(Intent::SignIn {
        site: other_site.to_owned(),
        email: TEST_EMAIL.to_owned(),
        token: TEST_TOKEN.to_owned(),
    });
    open_settings(&harness);
    let pane = settings(&harness);
    assert_eq!((pane.on, pane.busy, pane.deleting), (false, false, false));
    held.release();
    harness.settle();

    let held_judge = harness.folder.hold_judge();
    press(&harness);
    let live_serial = harness.pick_serial();
    harness.send(Intent::FolderPicked {
        serial: live_serial.wrapping_add(99),
        folder: Some(PathBuf::from(OTHER)),
    });
    assert_eq!(
        (settings(&harness).on, settings(&harness).busy),
        (false, true)
    );
    harness.send(Intent::FolderPicked {
        serial: live_serial,
        folder: Some(PathBuf::from(NOTES)),
    });
    harness.send(Intent::SignOut);
    harness.sign_in();
    open_settings(&harness);
    let _ = picks(&harness);
    press(&harness);
    assert_eq!(picks(&harness), 1);
    let after_judge_serial = harness.pick_serial();
    assert_ne!(after_judge_serial, live_serial);
    held_judge.release();
    harness.settle();
    harness.send(Intent::FolderPicked {
        serial: after_judge_serial,
        folder: Some(PathBuf::from(NOTES)),
    });
    assert_eq!(
        (settings(&harness).on, settings(&harness).folder.as_str()),
        (true, "~/notes/jira")
    );
}

#[test]
fn choosing_a_canonical_alias_short_circuits_and_moving_to_a_subfolder_guards_it_from_deletion() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.clear_written();
    let judged_before = harness.folder.judged().len();
    let alias = "/home/ana/notes-link";
    harness.folder.alias(alias, NOTES);
    harness.folder.refuse(alias);

    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(alias));

    let after = settings(&harness);
    assert_eq!((after.on, after.busy, after.deleting), (true, false, false));
    assert_eq!(after.folder, "~/notes/jira");
    assert_eq!(after.refusal, None);
    assert_eq!(after.focus.target, SettingsTarget::Choose);
    assert_eq!(harness.folder.judged().len(), judged_before);
    assert_eq!(harness.folder.deleted(), []);
    assert_eq!(harness.folder.written(), []);

    let nested = "/home/ana/notes/jira/sub";
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(nested));

    assert_eq!(settings(&harness).folder, "~/notes/jira/sub");
    assert_eq!(
        harness.folder.delete_kept(),
        vec![Some(PathBuf::from(nested))]
    );
}

#[test]
fn a_stale_save_config_cannot_overwrite_a_later_save_sign_in() {
    let other_site = "https://other-labs.atlassian.net";
    let harness = CoreHarness::builder()
        .jira(copy_world())
        .other_site(other_site, copy_world())
        .start();
    harness.sign_in();
    turn_on(&harness);

    let saves_before = harness.config.saves().len();
    let held = harness.config.hold_save();
    press(&harness);
    assert_eq!(harness.config.held_calls(), 1);

    harness.send(Intent::SignOut);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    harness.send(Intent::SignIn {
        site: other_site.to_owned(),
        email: TEST_EMAIL.to_owned(),
        token: TEST_TOKEN.to_owned(),
    });
    assert_eq!(harness.config.held_calls(), 1);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));

    held.release();
    harness.settle();

    assert!(matches!(harness.snapshot().screen, Screen::Main(_)));
    assert_eq!(
        harness.config.current().map(|config| config.site),
        Some(other_site.to_owned())
    );
    let saves = harness.config.saves();
    let after: Vec<(&str, Option<&Path>, Option<&str>)> = saves[saves_before..]
        .iter()
        .map(|config| {
            (
                config.site.as_str(),
                config.copy_folder.as_deref(),
                config.last_project.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        after,
        vec![
            (TEST_SITE, None, Some("CASE")),
            (other_site, None, None),
            (other_site, None, Some("CASE")),
        ]
    );
}

#[test]
fn folder_operations_serialize_per_folder_and_stay_concurrent_across_disjoint_folders() {
    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);

    let write_hold = harness.folder.hold_write();
    toggle_done(&harness);
    assert_eq!(harness.folder.held_calls(), 1);

    press(&harness);
    let deleting = settings(&harness);
    assert_eq!((deleting.on, deleting.deleting), (false, true));
    assert_eq!(harness.folder.deleted(), []);

    write_hold.release();
    harness.settle();
    assert!(!settings(&harness).deleting);
    assert!(!settings(&harness).on);
    assert_eq!(harness.folder.deleted().len(), 1);
    assert_eq!(harness.folder.deleted()[0].0, Path::new(NOTES));

    harness.folder.clear_deleted();
    harness.folder.clear_written();
    press(&harness);
    pick(&harness, Some(NOTES));
    harness.folder.clear_written();

    let delete_hold = harness.folder.hold_delete();
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));
    assert_eq!(settings(&harness).folder, "~/work/copy");
    assert!(!settings(&harness).busy);
    assert_eq!(
        written_paths(&harness),
        vec![(PathBuf::from(OTHER), INDEX.to_owned())]
    );
    assert_eq!(harness.folder.held_calls(), 1);

    let judged_before = harness.folder.judged().len();
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(NOTES));
    assert_eq!(settings(&harness).folder, "~/work/copy");
    assert_eq!(harness.folder.judged().len(), judged_before);
    assert_eq!(harness.folder.deleted(), []);

    delete_hold.release();
    harness.settle();
    assert_eq!(harness.folder.deleted().len(), 2);
    assert_eq!(harness.folder.deleted()[0].0, Path::new(NOTES));
    assert_eq!(harness.folder.deleted()[1].0, Path::new(OTHER));
    assert_eq!(harness.folder.judged().len(), judged_before + 1);
    assert_eq!(settings(&harness).folder, "~/notes/jira");
    assert!(settings(&harness).on);
}

fn written_paths(harness: &CoreHarness) -> Vec<(PathBuf, String)> {
    harness
        .folder
        .written()
        .into_iter()
        .map(|(folder, file)| (folder, file.path))
        .collect()
}

fn assert_held_move_finished(
    harness: &CoreHarness,
    judged_before: usize,
    target: &str,
    shown: &str,
) {
    harness.settle();
    assert_eq!(harness.folder.judged().len(), judged_before + 1);
    assert_eq!(
        harness.folder.judged().last(),
        Some(&(PathBuf::from(target), TEST_SITE.to_owned()))
    );
    assert_eq!(settings(harness).folder, shown);
    assert_eq!(
        harness
            .folder
            .deleted()
            .iter()
            .map(|(folder, _)| folder.as_path())
            .collect::<Vec<_>>(),
        vec![Path::new(NOTES), Path::new(OTHER)]
    );
}

#[test]
fn overlapping_folder_commands_serialize_without_head_of_line_blocking_disjoint_folders() {
    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);

    let delete_hold = harness.folder.hold_delete();
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));
    assert_eq!(settings(&harness).folder, "~/work/copy");
    assert_eq!(harness.folder.held_calls(), 1);

    let child = "/home/ana/notes/jira/sub";
    let judged_before = harness.folder.judged().len();
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(child));
    assert!(harness.waits_only_on(1));
    assert_eq!(harness.folder.held_calls(), 1);
    assert_eq!(harness.folder.judged().len(), judged_before);
    assert_eq!(settings(&harness).folder, "~/work/copy");

    harness.folder.clear_written();
    toggle_done(&harness);
    assert!(harness.waits_only_on(1));
    assert_eq!(harness.folder.held_calls(), 1);
    assert_eq!(harness.folder.judged().len(), judged_before);
    let mut written = written_paths(&harness);
    written.sort();
    assert_eq!(
        written,
        vec![
            (PathBuf::from(OTHER), "epics/CASE-12/epic.md".to_owned()),
            (PathBuf::from(OTHER), "epics/CASE-13/epic.md".to_owned()),
            (PathBuf::from(OTHER), INDEX.to_owned()),
        ]
    );

    delete_hold.release();
    assert_held_move_finished(&harness, judged_before, child, "~/notes/jira/sub");
}

#[test]
fn canonical_alias_commands_share_one_folder_lane() {
    let fake = copy_world();
    let harness = epics(&fake);
    let alias = "/home/ana/link";
    harness.folder.alias(alias, NOTES);
    turn_on(&harness);

    let delete_hold = harness.folder.hold_delete();
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));
    let judged_before = harness.folder.judged().len();
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(alias));
    assert!(harness.waits_only_on(1));
    assert_eq!(harness.folder.held_calls(), 1);
    assert_eq!(harness.folder.judged().len(), judged_before);
    assert_eq!(settings(&harness).folder, "~/work/copy");

    delete_hold.release();
    assert_held_move_finished(&harness, judged_before, alias, "~/link");
}

#[test]
fn moving_from_child_epics_folder_to_parent_preserves_new_index_on_disk() {
    let parent = tempfile::tempdir().unwrap();
    let child_epics = parent.path().join("epics");
    fs::create_dir(&child_epics).unwrap();
    let child_sub = parent.path().join("sub");
    fs::create_dir(&child_sub).unwrap();

    let handle = Core::start(Ports {
        connector: Arc::new(FakeConnector::new(copy_world())),
        credentials: Arc::new(FakeCredentialStore::new(KeychainMode::Works)),
        config: Arc::new(MemoryConfig::new()),
        copy_folder: Arc::new(DiskCopyFolder::new()),
        clock: Arc::new(ManualClock::new()),
        overrides: DebugOverrides::default(),
    });
    let events = handle.events();
    settle_core(&handle, || 0);

    handle.send(Intent::SignIn {
        site: TEST_SITE.to_owned(),
        email: TEST_EMAIL.to_owned(),
        token: TEST_TOKEN.to_owned(),
    });
    settle_core(&handle, || 0);
    handle.send(Intent::OpenSettings);
    settle_core(&handle, || 0);

    handle.send(Intent::PressKeepCopy);
    settle_core(&handle, || 0);
    let serial = expect_pick_serial(&events);
    handle.send(Intent::FolderPicked {
        serial,
        folder: Some(child_epics.clone()),
    });
    settle_core(&handle, || 0);
    assert!(child_epics.join("epics/index.md").is_file());

    handle.send(Intent::ChooseFolder);
    settle_core(&handle, || 0);
    let serial = expect_pick_serial(&events);
    handle.send(Intent::FolderPicked {
        serial,
        folder: Some(parent.path().to_path_buf()),
    });
    settle_core(&handle, || 0);

    assert!(
        parent.path().join("epics/index.md").is_file(),
        "new epics/index.md in parent must survive moving from parent/epics -> parent"
    );
    assert!(!child_epics.join("epics").exists());

    handle.send(Intent::ChooseFolder);
    settle_core(&handle, || 0);
    let serial = expect_pick_serial(&events);
    handle.send(Intent::FolderPicked {
        serial,
        folder: Some(child_sub.clone()),
    });
    settle_core(&handle, || 0);

    assert!(child_sub.join("epics/index.md").is_file());
    assert!(!parent.path().join("epics").exists());
}

fn open_palette_with_focus(harness: &CoreHarness, focused: Option<&str>) {
    harness.send(Intent::Palette(PaletteIntent::Open {
        context: PaletteContext {
            focused: focused.map(str::to_owned),
            ..PaletteContext::default()
        },
        mode: PaletteMode::Commands,
    }));
}

fn sign_out_from_palette(harness: &CoreHarness, focused: Option<&str>) {
    open_palette_with_focus(harness, focused);
    let token = main_view(harness)
        .palette
        .as_ref()
        .unwrap()
        .list
        .rows
        .iter()
        .find(|row| row.label == "Sign out")
        .unwrap()
        .token
        .clone();
    harness.send(Intent::Palette(PaletteIntent::Choose { token }));
}

#[test]
fn sign_out_with_copy_on_formats_folder_title_and_cancel_returns_focus() {
    let cases = [
        (NOTES, "Delete the copy in ~/notes/jira too?"),
        (
            "/tmp/outside/jira",
            "Delete the copy in /tmp/outside/jira too?",
        ),
        (
            "/home/ana2/notes/jira",
            "Delete the copy in /home/ana2/notes/jira too?",
        ),
    ];
    for (folder, expected_title) in cases {
        let harness = epics(&copy_world());
        open_settings(&harness);
        press(&harness);
        pick(&harness, Some(folder));
        harness.folder.clear_written();
        harness.folder.clear_deleted();

        harness.send(Intent::SignOut);
        let prompt = main_view(&harness).sign_out_prompt.clone().unwrap();
        assert_eq!(prompt.title, expected_title);
        assert!(!prompt.deleting);
        assert_eq!(saved_folder(&harness).as_deref(), Some(Path::new(folder)));
        assert_eq!(harness.folder.deleted(), []);
        assert_eq!(harness.folder.written(), []);

        harness.send(Intent::CancelSignOut);
        let main = main_view(&harness);
        assert_eq!(main.sign_out_prompt, None);
        assert_eq!(
            main.sign_out_return.as_ref().map(|r| &r.target),
            Some(&SignOutReturnTarget::Sidebar)
        );
        assert!(settings(&harness).on);
        assert_eq!(saved_folder(&harness).as_deref(), Some(Path::new(folder)));
        assert_eq!(harness.folder.deleted(), []);

        sign_out_from_palette(&harness, Some("project-CASE-epics"));
        assert!(main_view(&harness).sign_out_prompt.is_some());
        harness.send(Intent::CancelSignOut);
        assert_eq!(
            main_view(&harness)
                .sign_out_return
                .as_ref()
                .map(|r| &r.target),
            Some(&SignOutReturnTarget::Control(Some(
                "project-CASE-epics".to_owned()
            )))
        );

        sign_out_from_palette(&harness, None);
        assert!(main_view(&harness).sign_out_prompt.is_some());
        harness.send(Intent::CancelSignOut);
        assert_eq!(
            main_view(&harness)
                .sign_out_return
                .as_ref()
                .map(|r| &r.target),
            Some(&SignOutReturnTarget::Control(None))
        );
    }
}

#[test]
fn keep_copy_and_sign_out_turns_copy_off_preserves_files_and_existing_banner() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));
    let expected_banner =
        "2 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder.";
    assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));
    let serial_before = banner_serial(&harness);
    harness.folder.clear_deleted();
    harness.folder.clear_written();

    harness.send(Intent::SignOut);
    harness.send(Intent::KeepCopyAndSignOut);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));

    assert_eq!(saved_folder(&harness), None);
    assert_eq!(harness.folder.deleted(), []);
    assert_eq!(harness.folder.written(), []);
    assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));
    assert_eq!(banner_serial(&harness), serial_before);

    harness.sign_in();
    assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));
    assert_eq!(banner_serial(&harness), serial_before);
    open_settings(&harness);
    assert!(!settings(&harness).on);
}

#[test]
fn keep_copy_and_sign_out_refused_by_keychain_keeps_copy_on_and_shows_message() {
    let harness = CoreHarness::builder()
        .jira(copy_world())
        .keychain(KeychainMode::RefusesDelete)
        .start();
    harness.sign_in();
    turn_on(&harness);
    harness.folder.clear_deleted();

    harness.send(Intent::SignOut);
    harness.send(Intent::KeepCopyAndSignOut);
    harness.settle();

    let main = main_view(&harness);
    assert_eq!(main.sign_out_prompt, None);
    assert_eq!(
        message_text(&harness).as_deref(),
        Some(copy::SIGN_OUT_REFUSED)
    );
    assert!(settings(&harness).on);
    assert_eq!(saved_folder(&harness).as_deref(), Some(Path::new(NOTES)));
    assert_eq!(harness.folder.deleted(), []);
}

#[test]
fn delete_copy_and_sign_out_blocks_other_actions_clears_old_banner_and_deletes_only_apps_files() {
    let dir = tempfile::tempdir().unwrap();
    let handle = Core::start(Ports {
        connector: Arc::new(FakeConnector::new(copy_world())),
        credentials: Arc::new(FakeCredentialStore::new(KeychainMode::Works)),
        config: Arc::new(MemoryConfig::new()),
        copy_folder: Arc::new(DiskCopyFolder::new()),
        clock: Arc::new(ManualClock::new()),
        overrides: DebugOverrides::default(),
    });
    let events = handle.events();
    settle_core(&handle, || 0);
    handle.send(Intent::SignIn {
        site: TEST_SITE.to_owned(),
        email: TEST_EMAIL.to_owned(),
        token: TEST_TOKEN.to_owned(),
    });
    settle_core(&handle, || 0);
    handle.send(Intent::OpenSettings);
    settle_core(&handle, || 0);
    handle.send(Intent::PressKeepCopy);
    settle_core(&handle, || 0);
    let serial = expect_pick_serial(&events);
    let clean_dir = dir.path().join("clean");
    fs::create_dir(&clean_dir).unwrap();
    handle.send(Intent::FolderPicked {
        serial,
        folder: Some(clean_dir.clone()),
    });
    settle_core(&handle, || 0);
    assert!(clean_dir.join("epics/index.md").is_file());

    let foreign_after = clean_dir.join("personal.txt");
    fs::write(&foreign_after, "do not touch").unwrap();

    handle.send(Intent::SignOut);
    settle_core(&handle, || 0);
    handle.send(Intent::DeleteCopyAndSignOut);
    settle_core(&handle, || 0);

    assert!(matches!(handle.latest().screen, Screen::SignIn(_)));
    assert!(!clean_dir.join("epics").exists());
    assert_eq!(fs::read_to_string(&foreign_after).unwrap(), "do not touch");

    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));
    assert!(banner_text(&harness).is_some());
    harness.folder.clear_written();

    let held = harness.folder.hold_delete();
    harness.send(Intent::SignOut);
    harness.send(Intent::DeleteCopyAndSignOut);

    let prompt = main_view(&harness).sign_out_prompt.clone().unwrap();
    assert!(prompt.deleting);
    assert_eq!(banner_text(&harness), None);
    assert_eq!(saved_folder(&harness), None);
    assert_eq!(harness.folder.written(), []);

    harness.send(Intent::CancelSignOut);
    harness.send(Intent::KeepCopyAndSignOut);
    harness.send(Intent::DeleteCopyAndSignOut);
    harness.send(Intent::SignOut);
    open_palette_with_focus(&harness, Some("sign-out"));
    assert_eq!(main_view(&harness).palette, None);
    assert!(
        main_view(&harness)
            .sign_out_prompt
            .as_ref()
            .unwrap()
            .deleting
    );

    held.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert_eq!(banner_text(&harness), None);
    assert_eq!(harness.folder.written(), []);
}

#[test]
fn delete_copy_and_sign_out_failure_shows_banner_across_sign_in_and_clears_on_turn_on_or_relaunch()
{
    let cases = [
        (
            NOTES,
            1,
            "1 file of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder.",
        ),
        (
            NOTES,
            3,
            "3 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder.",
        ),
        (
            "/tmp/outside/jira",
            2,
            "2 files of the copy in /tmp/outside/jira couldn't be deleted. Delete them from the folder.",
        ),
    ];
    for (folder, count, expected_banner) in cases {
        let harness = epics(&copy_world());
        open_settings(&harness);
        press(&harness);
        pick(&harness, Some(folder));
        harness.folder.fail_delete(folder, count);

        harness.send(Intent::SignOut);
        harness.send(Intent::DeleteCopyAndSignOut);
        harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));

        let sign_in_serial = banner_serial(&harness);
        assert!(sign_in_serial.is_some_and(|serial| serial > 0));
        assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));

        harness.sign_in();
        assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));
        assert_eq!(banner_serial(&harness), sign_in_serial);

        let relaunched = harness.relaunch();
        assert_eq!(banner_text(&relaunched), None);
    }

    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    harness.send(Intent::SignOut);
    harness.send(Intent::DeleteCopyAndSignOut);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness.sign_in();
    assert!(banner_text(&harness).is_some());
    open_settings(&harness);
    press(&harness);
    pick(&harness, Some(OTHER));
    assert_eq!(banner_text(&harness), None);
}

#[test]
fn delete_copy_and_sign_out_refused_by_keychain_leaves_copy_off_and_shows_banner_on_main() {
    let harness = CoreHarness::builder()
        .jira(copy_world())
        .keychain(KeychainMode::RefusesDelete)
        .start();
    harness.sign_in();
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);

    harness.send(Intent::SignOut);
    harness.send(Intent::DeleteCopyAndSignOut);
    harness.settle();

    let main = main_view(&harness);
    assert_eq!(main.sign_out_prompt, None);
    assert_eq!(
        message_text(&harness).as_deref(),
        Some(copy::SIGN_OUT_REFUSED)
    );
    assert!(!settings(&harness).on);
    assert_eq!(saved_folder(&harness), None);
    assert_eq!(
        banner_text(&harness).as_deref(),
        Some(
            "2 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder."
        )
    );
}

#[test]
fn sign_out_while_choosing_or_judging_on_opens_prompt_and_discards_pick() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    let held_judge = harness.folder.hold_judge();
    harness.send(Intent::ChooseFolder);
    let live_serial = harness.pick_serial();
    harness.send(Intent::FolderPicked {
        serial: live_serial,
        folder: Some(PathBuf::from(OTHER)),
    });

    harness.send(Intent::SignOut);
    assert!(main_view(&harness).sign_out_prompt.is_some());
    harness.send(Intent::KeepCopyAndSignOut);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    held_judge.release();
    harness.settle();

    assert_eq!(saved_folder(&harness), None);
    assert_eq!(harness.folder.deleted(), []);
    harness.sign_in();
    open_settings(&harness);
    assert!(!settings(&harness).on);
}

#[test]
fn sign_out_with_copy_off_choosing_or_settings_deleting_skips_prompt_and_preserves_banner() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    press(&harness);
    let expected_banner =
        "2 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder.";
    assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));

    harness.send(Intent::SignOut);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));

    harness.sign_in();
    open_settings(&harness);
    press(&harness);
    harness.send(Intent::SignOut);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));

    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    let held_delete = harness.folder.hold_delete();
    harness.send(Intent::PressKeepCopy);
    assert!(settings(&harness).deleting);

    harness.send(Intent::SignOut);
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
    held_delete.release();
    harness.settle();

    assert_eq!(banner_text(&harness), None);
    harness.sign_in();
    open_settings(&harness);
    assert!(!settings(&harness).on);
    assert!(!settings(&harness).deleting);
}

#[test]
fn session_expiry_during_prompt_or_deleting_skips_prompt_and_preserves_banner() {
    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    harness.send(Intent::ChooseFolder);
    pick(&harness, Some(OTHER));
    let expected_banner =
        "2 files of the copy in ~/notes/jira couldn't be deleted. Delete them from the folder.";
    assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));

    fake.refuse_next(Call::SearchEpicRows, 401);
    let held_401 = fake.hold(Call::SearchEpicRows);
    harness.send_without_settling(Intent::Refresh);
    harness.send(Intent::SignOut);
    assert!(main_view(&harness).sign_out_prompt.is_some());
    held_401.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));
    harness.sign_in();
    open_settings(&harness);
    assert!(settings(&harness).on);

    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    let held_delete = harness.folder.hold_delete();
    fake.refuse_next(Call::SearchEpicRows, 401);
    let held_401 = fake.hold(Call::SearchEpicRows);
    harness.send_without_settling(Intent::Refresh);
    harness.send(Intent::SignOut);
    harness.send(Intent::DeleteCopyAndSignOut);
    assert!(
        main_view(&harness)
            .sign_out_prompt
            .as_ref()
            .unwrap()
            .deleting
    );
    held_401.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    held_delete.release();
    harness.settle();
    assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));
    assert_eq!(saved_folder(&harness), None);

    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);
    harness.folder.clear_deleted();
    let held_token = harness.keychain.hold(StoreOp::Delete);
    fake.refuse_next(Call::SearchEpicRows, 401);
    let held_401 = fake.hold(Call::SearchEpicRows);
    harness.send_without_settling(Intent::Refresh);
    harness.send(Intent::SignOut);
    harness.send(Intent::KeepCopyAndSignOut);
    assert!(main_view(&harness).signing_out);
    held_401.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    held_token.release();
    harness.settle();
    assert_eq!(saved_folder(&harness), None);
    assert_eq!(harness.folder.deleted(), []);
    harness.sign_in();
    open_settings(&harness);
    assert!(!settings(&harness).on);

    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);
    harness.folder.fail_delete(NOTES, 2);
    let held_token = harness.keychain.hold(StoreOp::Delete);
    fake.refuse_next(Call::SearchEpicRows, 401);
    let held_401 = fake.hold(Call::SearchEpicRows);
    harness.send_without_settling(Intent::Refresh);
    harness.send(Intent::SignOut);
    harness.send(Intent::DeleteCopyAndSignOut);
    assert!(main_view(&harness).signing_out);
    held_401.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    held_token.release();
    harness.settle();
    assert_eq!(banner_text(&harness).as_deref(), Some(expected_banner));
}

#[test]
fn in_flight_folder_pick_and_judge_drop_during_sign_out_prompt_and_signing_out() {
    let harness = epics(&copy_world());
    turn_on(&harness);
    harness.send(Intent::ChooseFolder);
    let serial = harness.pick_serial();
    harness.send(Intent::SignOut);
    assert!(main_view(&harness).sign_out_prompt.is_some());
    harness.folder.clear_deleted();
    harness.send(Intent::FolderPicked {
        serial,
        folder: Some(PathBuf::from(OTHER)),
    });
    harness.settle();
    assert_eq!(
        main_view(&harness).sign_out_prompt.as_ref().unwrap().title,
        "Delete the copy in ~/notes/jira too?"
    );
    harness.send(Intent::KeepCopyAndSignOut);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert_eq!(harness.folder.deleted(), []);
    assert_eq!(saved_folder(&harness), None);

    let harness = epics(&copy_world());
    turn_on(&harness);
    let held_judge = harness.folder.hold_judge();
    harness.send(Intent::ChooseFolder);
    let serial = harness.pick_serial();
    harness.send_without_settling(Intent::FolderPicked {
        serial,
        folder: Some(PathBuf::from(OTHER)),
    });
    harness.send(Intent::SignOut);
    harness.folder.clear_deleted();
    let held_token = harness.keychain.hold(StoreOp::Delete);
    harness.send(Intent::KeepCopyAndSignOut);
    assert!(main_view(&harness).signing_out);
    held_judge.release();
    harness.settle_until(|_| harness.waits_only_on(1));
    held_token.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert_eq!(harness.folder.deleted(), []);
    assert_eq!(saved_folder(&harness), None);

    let harness = epics(&copy_world());
    open_settings(&harness);
    press(&harness);
    let serial = harness.pick_serial();
    let held_token = harness.keychain.hold(StoreOp::Delete);
    harness.send(Intent::SignOut);
    assert!(main_view(&harness).signing_out);
    harness.send(Intent::FolderPicked {
        serial,
        folder: Some(PathBuf::from(NOTES)),
    });
    held_token.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert_eq!(saved_folder(&harness), None);
    harness.sign_in();
    open_settings(&harness);
    assert!(!settings(&harness).on);
}

#[test]
fn non_prompt_intents_blocked_while_prompt_open_and_copy_settings_blocked_while_signing_out() {
    let fake = copy_world();
    let harness = epics(&fake);
    turn_on(&harness);
    harness.folder.clear_deleted();
    let refreshes_before = requests_of(&harness, Call::SearchEpicRows).len();

    harness.send(Intent::SignOut);
    assert!(main_view(&harness).sign_out_prompt.is_some());
    harness.send(Intent::PressKeepCopy);
    harness.send(Intent::ChooseFolder);
    harness.send(Intent::Refresh);
    open_palette_with_focus(&harness, Some("settings"));
    harness.send(Intent::Palette(PaletteIntent::Chord {
        mode: PaletteMode::Commands,
    }));
    harness.send(Intent::SignOut);

    assert!(main_view(&harness).sign_out_prompt.is_some());
    assert_eq!(main_view(&harness).palette, None);
    assert_eq!(harness.folder.deleted(), []);
    assert_eq!(
        requests_of(&harness, Call::SearchEpicRows).len(),
        refreshes_before
    );

    let held_token = harness.keychain.hold(StoreOp::Delete);
    harness.send(Intent::KeepCopyAndSignOut);
    assert!(main_view(&harness).signing_out);
    harness.send(Intent::PressKeepCopy);
    harness.send(Intent::ChooseFolder);
    assert_eq!(harness.folder.deleted(), []);
    held_token.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert_eq!(harness.folder.deleted(), []);
    assert_eq!(saved_folder(&harness), None);
}

#[test]
fn sign_out_return_cleared_on_second_sign_out_and_keep_or_delete_copy() {
    let harness = epics(&copy_world());
    turn_on(&harness);

    harness.send(Intent::SignOut);
    harness.send(Intent::CancelSignOut);
    assert_eq!(
        main_view(&harness)
            .sign_out_return
            .as_ref()
            .map(|r| &r.target),
        Some(&SignOutReturnTarget::Sidebar)
    );

    harness.send(Intent::SignOut);
    assert!(main_view(&harness).sign_out_prompt.is_some());
    assert_eq!(main_view(&harness).sign_out_return, None);

    harness.send(Intent::CancelSignOut);
    assert!(main_view(&harness).sign_out_return.is_some());
    sign_out_from_palette(&harness, Some("settings"));
    assert_eq!(main_view(&harness).sign_out_return, None);
    harness.send(Intent::CancelSignOut);
    assert!(main_view(&harness).sign_out_return.is_some());
    harness.send(Intent::PressKeepCopy);
    harness.settle();
    let held_token = harness.keychain.hold(StoreOp::Delete);
    harness.send(Intent::SignOut);
    assert!(main_view(&harness).signing_out);
    assert_eq!(main_view(&harness).sign_out_prompt, None);
    assert_eq!(main_view(&harness).sign_out_return, None);
    held_token.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));

    harness.sign_in();
    turn_on(&harness);
    harness.send(Intent::SignOut);
    harness.send(Intent::CancelSignOut);
    assert!(main_view(&harness).sign_out_return.is_some());
    harness.send(Intent::SignOut);
    let held_token = harness.keychain.hold(StoreOp::Delete);
    harness.send(Intent::KeepCopyAndSignOut);
    assert!(main_view(&harness).signing_out);
    assert_eq!(main_view(&harness).sign_out_return, None);
    held_token.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));

    harness.sign_in();
    turn_on(&harness);
    harness.send(Intent::SignOut);
    harness.send(Intent::CancelSignOut);
    assert!(main_view(&harness).sign_out_return.is_some());
    let held_delete = harness.folder.hold_delete();
    harness.send(Intent::SignOut);
    assert_eq!(main_view(&harness).sign_out_return, None);
    harness.send(Intent::DeleteCopyAndSignOut);
    assert!(
        main_view(&harness)
            .sign_out_prompt
            .as_ref()
            .is_some_and(|p| p.deleting)
    );
    assert_eq!(main_view(&harness).sign_out_return, None);
    held_delete.release();
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
}

#[test]
fn pending_palette_pick_does_not_settle_while_sign_out_prompt_is_open() {
    use j4m_core::snapshot::{PaneBody, PropertyControl};

    let fake = copy_world();
    let harness = project_open(&fake, "CASE");
    harness.settle_until(
        |snapshot| matches!(&snapshot.screen, Screen::Main(main) if main.issues.is_some()),
    );
    harness.settle();
    turn_on(&harness);
    harness.send(Intent::CloseSettings);
    let key = support::row_keys(&harness).into_iter().next().unwrap();

    for token in ["change-status", "change-priority"] {
        let held_read = fake.hold(Call::ReadIssue);
        harness.send(Intent::SelectIssue { key: key.clone() });
        open_palette_with_focus(&harness, Some("issue-list"));
        harness.send(Intent::Palette(PaletteIntent::Choose {
            token: token.to_owned(),
        }));
        harness.send(Intent::SignOut);
        assert!(main_view(&harness).sign_out_prompt.is_some());
        held_read.release();
        harness.settle();

        let main = main_view(&harness);
        assert!(main.sign_out_prompt.is_some());
        let pane = main.pane.as_ref().unwrap();
        assert_eq!(pane.status_ask, 0, "token {token}");
        let PaneBody::Shown { properties, .. } = &pane.body else {
            panic!(
                "expected read issue body to load for {token}, got {:?}",
                pane.body
            );
        };
        assert!(properties.list.is_none(), "token {token}");
        assert!(
            properties
                .rows
                .iter()
                .all(|row| !matches!(row.control, PropertyControl::Open { .. })),
            "token {token}"
        );
        harness.send(Intent::CancelSignOut);
        harness.send(Intent::ClosePane);
        harness.settle();
    }
}

#[test]
fn palette_sign_out_with_copy_off_skips_prompt() {
    let harness = epics(&copy_world());
    sign_out_from_palette(&harness, Some("settings"));
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
}
