#![allow(clippy::unwrap_used)]

mod support;

#[cfg(unix)]
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use j4m_core::snapshot::{Screen, SettingsTarget, SettingsView, ViewKind};
use j4m_core::test_support::{
    CoreHarness, TEST_EMAIL, TEST_TOKEN, epics_listed, epics_open, project_open,
};
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FAKE_EPOCH, FakeJira};
use jira_api::scenario::{EpicShape, large_epic, large_epics};

use support::epics::{choose_epic, epic_keys, show, toggle_done};
use support::property::pick as pick_value;
use support::settings::{copy_world, open_settings, picks, settings_pane};
use support::{captured_log, describe, main_view, message_text, offered, retitle, sign_in_view};

const NOTES: &str = "/home/ana/notes/jira";
const INDEX: &str = "epics/index.md";

fn epics(fake: &FakeJira) -> CoreHarness {
    let harness = epics_open(fake, "CASE");
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();
    harness
}

fn settings(harness: &CoreHarness) -> SettingsView {
    settings_pane(harness).unwrap()
}

fn press(harness: &CoreHarness) {
    harness.send(Intent::PressKeepCopy);
}

fn pick(harness: &CoreHarness, folder: Option<&str>) {
    harness.send(Intent::FolderPicked {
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
fn a_sign_out_keeps_the_copy_for_the_same_site_alone() {
    let harness = CoreHarness::builder()
        .jira(copy_world())
        .other_site("https://other-labs.atlassian.net", copy_world())
        .start();
    harness.sign_in();
    turn_on(&harness);

    harness.send(Intent::SignOut);
    harness.sign_in();
    open_settings(&harness);
    assert!(settings(&harness).on);
    assert_eq!(saved_folder(&harness).as_deref(), Some(Path::new(NOTES)));

    harness.send(Intent::SignOut);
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
fn a_sign_out_during_the_rank_read_lets_it_finish_and_writes_the_ranked_index() {
    let fake = world_ranked_unlike_the_view();
    let harness = epics(&fake);
    let held = fake.hold(Call::Search);
    turn_on(&harness);
    assert_eq!(harness.folder.text_of(INDEX), None);

    harness.send(Intent::SignOut);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    assert_eq!(harness.folder.text_of(INDEX), None);
    held.release();
    harness.settle();

    sign_in_view(&harness);
    assert_eq!(index_keys(&harness), ranked_keys());
    assert!(!says_the_index_is_unranked(&harness));
}

#[test]
fn a_rank_read_that_fails_after_a_sign_out_still_writes_the_index_and_says_so() {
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

        harness.send(Intent::SignOut);
        harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
        held.release();
        harness.settle();

        sign_in_view(&harness);
        assert_eq!(index_keys(&harness), listed, "{failure:?}");
        assert!(says_the_index_is_unranked(&harness), "{failure:?}");
    }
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
