#![allow(clippy::unwrap_used)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;
use std::process::Command;

use j4m_core::adapters::DiskCopyFolder;
use j4m_core::{CopyError, CopyFile, CopyFolder as _, Verdict, Wrote};
use support::captured_log;
use tempfile::TempDir;

const SITE: &str = "https://acme-labs.atlassian.net";

fn front(source: &str, site: &str) -> String {
    format!("---\nsource: {source}\nsite: {site}\n---\n# x\n")
}

fn ours() -> String {
    front("jira", SITE)
}

fn put(dir: &Path, path: &str, text: &str) {
    let target = dir.join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, text).unwrap();
}

fn held(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(dir).unwrap().display().to_string();
            let kind = fs::symlink_metadata(&path).unwrap();
            if kind.is_dir() {
                pending.push(path);
                found.insert(name, Vec::new());
            } else if kind.is_file() {
                found.insert(name, fs::read(&path).unwrap_or_default());
            } else {
                found.insert(name, Vec::new());
            }
        }
    }
    found
}

fn verdict(arrange: impl FnOnce(&Path)) -> Verdict {
    let dir = TempDir::new().unwrap();
    arrange(dir.path());
    let before = held(dir.path());
    let verdict = DiskCopyFolder::new().judge(dir.path(), SITE);
    assert_eq!(held(dir.path()), before, "the judged folder changed");
    verdict
}

#[test]
fn an_empty_folder_and_a_folder_of_only_the_apps_files_are_taken() {
    let slashed = front("jira", &format!("{SITE}/"));

    assert_eq!(verdict(|_| {}), Verdict::Accepted);
    assert_eq!(
        verdict(|dir| {
            put(dir, "epics/index.md", &ours());
            put(dir, "epics/CASE-1/epic.md", &ours());
            put(dir, "epics/CASE-9/stories/CASE-10/story.md", &ours());
        }),
        Verdict::Accepted
    );
    assert_eq!(
        verdict(|dir| put(dir, "epics/CASE-1/epic.md", &ours())),
        Verdict::Accepted
    );
    assert_eq!(
        verdict(|dir| put(dir, "epics/CASE-1/epic.md", &slashed)),
        Verdict::Accepted
    );
}

#[test]
fn what_the_app_leaves_behind_does_not_refuse_its_own_copy() {
    let empty_folders = |dir: &Path| fs::create_dir_all(dir.join("epics/CASE-2/stories")).unwrap();
    let partial = "epics/CASE-1/.jira4manager-4321-7.part";

    assert_eq!(
        verdict(|dir| {
            put(dir, "epics/CASE-1/epic.md", &ours());
            empty_folders(dir);
        }),
        Verdict::Accepted
    );
    assert_eq!(
        verdict(|dir| {
            put(dir, "epics/CASE-1/epic.md", &ours());
            put(dir, partial, "---\nsou");
        }),
        Verdict::Accepted
    );
    assert_eq!(verdict(|dir| put(dir, partial, "")), Verdict::Accepted);
    assert_eq!(verdict(empty_folders), Verdict::Refused);
    for name in [
        ".jira4manager-notes.part",
        ".jira4manager-1-2.part.bak",
        ".jira4manager--2.part",
        "jira4manager-1-2.part",
        ".jira4manager-1.part",
    ] {
        assert_eq!(
            verdict(|dir| put(dir, name, "mine")),
            Verdict::Refused,
            "{name}"
        );
    }
}

#[test]
fn a_partial_file_the_app_did_not_write_for_this_site_is_refused() {
    let partial = "epics/CASE-1/.jira4manager-4321-7.part";
    let other = front("jira", "https://other.atlassian.net");
    let longer = front("jira", &format!("{SITE}.example"));
    let cut_in_the_site = "---\nsource: jira\nsite: https://other";
    let cut_after_the_site = "---\ntype: epic\nsite: https://other.atlassian.net\nupd";
    let texts = [
        other.as_str(),
        longer.as_str(),
        cut_in_the_site,
        cut_after_the_site,
        "mine",
        "# notes\n",
        "---\ntitle: mine\nauthor: me\n",
        "---\nsource: github\n",
        "---\nsource: jira\n---\n",
    ];

    for text in texts {
        assert_eq!(
            verdict(|dir| put(dir, partial, text)),
            Verdict::Refused,
            "{text:?}"
        );
    }
}

#[test]
fn a_leftover_partial_file_does_not_stop_a_later_write() {
    let dir = TempDir::new().unwrap();
    let leftover = format!(".jira4manager-{}-0.part", std::process::id());
    put(dir.path(), &leftover, "cut off");

    let written = DiskCopyFolder::new().write(dir.path(), SITE, &[file("index.md", &ours())]);

    assert_eq!(written, vec![Ok(Wrote::Written)]);

    assert_eq!(held(dir.path())["index.md"], ours().into_bytes());
    assert_eq!(held(dir.path())[leftover.as_str()], b"cut off");
}

#[test]
fn a_folder_with_any_file_the_app_did_not_write_is_refused() {
    let other_site = front("jira", "https://other.atlassian.net");
    let texts = [
        ("a note", "mine".to_owned()),
        ("another site", other_site),
        (
            "no source",
            "---\nsite: https://acme-labs.atlassian.net\n---\n".to_owned(),
        ),
        ("no site", "---\nsource: jira\n---\n".to_owned()),
        ("never closed", format!("---\nsource: jira\nsite: {SITE}\n")),
    ];
    for (name, text) in texts {
        assert_eq!(
            verdict(|dir| {
                put(dir, "epics/index.md", &ours());
                put(dir, "note.md", &text);
            }),
            Verdict::Refused,
            "{name}"
        );
    }
    assert_eq!(verdict(|dir| put(dir, ".DS_Store", "x")), Verdict::Refused);
    assert_eq!(
        verdict(|dir| fs::create_dir(dir.join("epics")).unwrap()),
        Verdict::Refused
    );
}

#[test]
fn a_link_a_pipe_and_a_file_that_cannot_be_read_are_refused_unopened() {
    let outside = TempDir::new().unwrap();
    put(outside.path(), "epic.md", &ours());

    assert_eq!(
        verdict(|dir| symlink(outside.path(), dir.join("linked")).unwrap()),
        Verdict::Refused
    );
    assert_eq!(
        verdict(|dir| symlink(outside.path().join("epic.md"), dir.join("epic.md")).unwrap()),
        Verdict::Refused
    );
    assert_eq!(
        verdict(|dir| {
            let made = Command::new("mkfifo").arg(dir.join("pipe")).status();
            assert!(made.unwrap().success());
        }),
        Verdict::Refused
    );
    assert_eq!(
        verdict(|dir| {
            put(dir, "epic.md", &ours());
            fs::set_permissions(dir.join("epic.md"), fs::Permissions::from_mode(0o000)).unwrap();
        }),
        Verdict::Refused
    );
}

#[test]
fn a_folder_that_is_gone_or_cannot_be_listed_is_refused() {
    let dir = TempDir::new().unwrap();
    let folder = DiskCopyFolder::new();
    assert_eq!(
        folder.judge(&dir.path().join("gone"), SITE),
        Verdict::Refused
    );
    let closed = dir.path().join("closed");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();

    assert_eq!(folder.judge(&closed, SITE), Verdict::Refused);

    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
}

fn file(path: &str, text: &str) -> CopyFile {
    CopyFile {
        path: path.to_owned(),
        text: text.to_owned(),
        issue: None,
    }
}

fn issue(path: &str, key: &str, text: &str) -> CopyFile {
    CopyFile {
        issue: Some(key.to_owned()),
        ..file(path, text)
    }
}

#[test]
fn a_write_replaces_its_own_paths_and_leaves_every_other_file() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "epics/index.md", &ours());
    put(dir.path(), "epics/CASE-9/epic.md", &ours());
    put(dir.path(), "note.md", "mine");
    let files = [
        issue("epics/CASE-1/epic.md", "CASE-1", &ours()),
        file("epics/index.md", &format!("{}- [a](a/epic.md)\n", ours())),
    ];

    let written = DiskCopyFolder::new().write(dir.path(), SITE, &files);

    assert_eq!(written, vec![Ok(Wrote::Written), Ok(Wrote::Written)]);

    let after = held(dir.path());
    assert_eq!(after["epics/CASE-9/epic.md"], ours().into_bytes());
    assert_eq!(after["note.md"], b"mine");
    assert_eq!(after["epics/index.md"], files[1].text.clone().into_bytes());
    assert_eq!(
        after.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "epics",
            "epics/CASE-1",
            "epics/CASE-1/epic.md",
            "epics/CASE-9",
            "epics/CASE-9/epic.md",
            "epics/index.md",
            "note.md",
        ]
    );
}

#[test]
fn a_write_skips_a_path_that_is_not_ours_and_goes_on() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "epics/CASE-1/epic.md", "mine");
    put(
        dir.path(),
        "epics/index.md",
        "---\nsource: jira\nsite: https://other.atlassian.net\n---\n",
    );
    let files = [
        issue("epics/CASE-1/epic.md", "CASE-1", &ours()),
        file("epics/index.md", &ours()),
        issue("epics/CASE-3/epic.md", "CASE-3", &ours()),
    ];

    let written = DiskCopyFolder::new().write(dir.path(), SITE, &files);

    assert_eq!(
        written,
        vec![Ok(Wrote::Skipped), Ok(Wrote::Skipped), Ok(Wrote::Written)]
    );
    let after = held(dir.path());
    assert_eq!(after["epics/CASE-1/epic.md"], b"mine");
    assert_eq!(after["epics/CASE-3/epic.md"], ours().into_bytes());
}

#[test]
fn a_link_or_a_file_where_a_folder_belongs_is_left_and_the_rest_goes_on() {
    let dir = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    put(dir.path(), "epics/CASE-1", "mine");
    symlink(outside.path(), dir.path().join("epics/CASE-2")).unwrap();
    let files = [
        issue("epics/CASE-1/stories/CASE-5/story.md", "CASE-5", &ours()),
        issue("epics/CASE-2/epic.md", "CASE-2", &ours()),
        issue("epics/CASE-3/epic.md", "CASE-3", &ours()),
    ];

    let written = DiskCopyFolder::new().write(dir.path(), SITE, &files);

    assert_eq!(
        written,
        vec![Ok(Wrote::Skipped), Ok(Wrote::Skipped), Ok(Wrote::Written)]
    );
    let after = held(dir.path());
    assert_eq!(after["epics/CASE-1"], b"mine");
    assert_eq!(after["epics/CASE-3/epic.md"], ours().into_bytes());
    assert_eq!(held(outside.path()), BTreeMap::new());
}

#[test]
fn a_folder_that_is_gone_is_not_made_again() {
    let dir = TempDir::new().unwrap();
    let gone = dir.path().join("gone");

    let written = DiskCopyFolder::new().write(&gone, SITE, &[file("epics/index.md", &ours())]);

    assert!(matches!(written[..], [Err(CopyError::Unwritable { .. })]));
    assert!(!gone.exists());
}

const OLD_STORY: &str = "epics/CASE-1/stories/CASE-5/story.md";
const NEW_STORY: &str = "epics/CASE-2/stories/CASE-5/story.md";
const RECORD: &str = "backlogs/CASE/task/CASE-5/record.md";

fn story(path: &str) -> CopyFile {
    issue(path, "CASE-5", &format!("{}moved\n", ours()))
}

fn move_to(dir: &Path, path: &str) -> Vec<Result<Wrote, CopyError>> {
    DiskCopyFolder::new().write(dir, SITE, &[story(path)])
}

fn files(dir: &Path) -> Vec<String> {
    held(dir)
        .into_keys()
        .filter(|name| dir.join(name).is_file())
        .collect()
}

fn lock(dir: &Path, path: &str, mode: u32) {
    fs::set_permissions(dir.join(path), fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn an_issue_that_changed_epic_leaves_its_old_folder() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "epics/CASE-1/epic.md", &ours());
    put(dir.path(), OLD_STORY, &ours());

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    assert_eq!(files(dir.path()), ["epics/CASE-1/epic.md", NEW_STORY]);
    assert_eq!(
        held(dir.path())[NEW_STORY],
        story(NEW_STORY).text.into_bytes()
    );
    assert!(!dir.path().join("epics/CASE-1/stories/CASE-5").exists());
    assert!(dir.path().join("epics/CASE-1/stories").exists());
}

#[test]
fn an_issue_moves_between_an_epic_and_the_backlog() {
    for (from, to) in [(RECORD, NEW_STORY), (NEW_STORY, RECORD)] {
        let dir = TempDir::new().unwrap();
        put(dir.path(), from, &ours());

        assert_eq!(move_to(dir.path(), to), vec![Ok(Wrote::Written)]);

        assert_eq!(files(dir.path()), [to]);
        assert!(!dir.path().join(from).parent().unwrap().exists(), "{from}");
    }
}

#[test]
fn a_file_of_an_earlier_launch_is_found_and_moved() {
    let dir = TempDir::new().unwrap();
    assert_eq!(move_to(dir.path(), OLD_STORY), vec![Ok(Wrote::Written)]);

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    assert_eq!(files(dir.path()), [NEW_STORY]);
}

#[test]
fn the_old_folder_stays_with_a_file_of_the_manager() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), OLD_STORY, &ours());
    put(dir.path(), "epics/CASE-1/stories/CASE-5/notes.md", "mine");

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    assert_eq!(
        files(dir.path()),
        ["epics/CASE-1/stories/CASE-5/notes.md", NEW_STORY]
    );
    assert_eq!(
        held(dir.path())["epics/CASE-1/stories/CASE-5/notes.md"],
        b"mine"
    );
}

#[test]
fn the_new_folder_holds_only_the_file_of_the_new_kind() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "epics/CASE-2/stories/CASE-5/record.md", &ours());

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    assert_eq!(files(dir.path()), [NEW_STORY]);
}

#[test]
fn a_file_of_the_manager_at_the_new_path_blocks_the_move() {
    let beside_story = "epics/CASE-2/stories/CASE-5/record.md";
    let record = "backlogs/CASE/task/CASE-5/record.md";
    let beside_record = "backlogs/CASE/task/CASE-5/story.md";
    for (new, theirs, left) in [
        (NEW_STORY, NEW_STORY, None),
        (NEW_STORY, beside_story, None),
        (NEW_STORY, beside_story, Some(NEW_STORY)),
        (record, beside_record, Some(record)),
    ] {
        let case = format!("{theirs}, left {left:?}");
        let dir = TempDir::new().unwrap();
        put(dir.path(), OLD_STORY, &ours());
        put(dir.path(), theirs, "mine");
        if let Some(left) = left {
            put(dir.path(), left, &ours());
        }
        let other = "epics/CASE-2/stories/CASE-6/story.md";

        let written = DiskCopyFolder::new().write(
            dir.path(),
            SITE,
            &[story(new), issue(other, "CASE-6", &ours())],
        );

        assert_eq!(written, vec![Ok(Wrote::Skipped), Ok(Wrote::Written)]);
        let after = held(dir.path());
        assert_eq!(after[OLD_STORY], ours().into_bytes(), "{case}");
        assert_eq!(after[theirs], b"mine", "{case}");
        if let Some(left) = left {
            assert_eq!(after[left], ours().into_bytes(), "{case}");
        }
        assert_eq!(
            files(dir.path()).len(),
            3 + usize::from(left.is_some()),
            "{case}"
        );
    }
}

#[test]
fn a_file_of_the_manager_beside_the_apps_file_does_not_stop_its_update() {
    let dir = TempDir::new().unwrap();
    let theirs = "epics/CASE-2/stories/CASE-5/record.md";
    put(dir.path(), NEW_STORY, &ours());
    put(dir.path(), theirs, "mine");

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    let after = held(dir.path());
    assert_eq!(after[NEW_STORY], story(NEW_STORY).text.into_bytes());
    assert_eq!(after[theirs], b"mine");
}

#[test]
fn another_file_in_the_new_folder_does_not_block() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), OLD_STORY, &ours());
    put(dir.path(), "epics/CASE-2/stories/CASE-5/notes.md", "mine");

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    assert_eq!(
        files(dir.path()),
        ["epics/CASE-2/stories/CASE-5/notes.md", NEW_STORY]
    );
}

#[test]
fn a_move_leaves_the_epic_files_and_the_index() {
    let dir = TempDir::new().unwrap();
    let typed = format!("{}typed by hand\n", ours());
    put(dir.path(), "epics/index.md", &typed);
    put(dir.path(), "epics/CASE-1/epic.md", &typed);
    put(dir.path(), OLD_STORY, &ours());

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    let after = held(dir.path());
    assert_eq!(after["epics/index.md"], typed.clone().into_bytes());
    assert_eq!(after["epics/CASE-1/epic.md"], typed.into_bytes());
    assert!(!dir.path().join("epics/CASE-2/epic.md").exists());
}

#[test]
fn an_epic_file_removes_its_own_issues_files_and_no_other_issues() {
    let earlier = "backlogs/CASE/task/CASE-2/record.md";
    let dir = TempDir::new().unwrap();
    put(dir.path(), earlier, &ours());
    put(dir.path(), OLD_STORY, &ours());
    put(dir.path(), NEW_STORY, &ours());

    DiskCopyFolder::new().write(
        dir.path(),
        SITE,
        &[
            issue("epics/CASE-2/epic.md", "CASE-2", &ours()),
            file("epics/index.md", &ours()),
        ],
    );

    assert_eq!(
        files(dir.path()),
        [
            OLD_STORY,
            "epics/CASE-2/epic.md",
            NEW_STORY,
            "epics/index.md"
        ]
    );
}

#[test]
fn a_folder_of_an_epic_goes_once_nothing_is_left_in_it() {
    let epic = "epics/CASE-2/epic.md";
    let story_of_it = "epics/CASE-2/stories/CASE-5/story.md";
    let task = issue("backlogs/CASE/task/CASE-2/record.md", "CASE-2", &ours());
    let moved = story(OLD_STORY);
    for (held_first, batches) in [
        (vec![epic], vec![vec![&task]]),
        (vec![epic, story_of_it], vec![vec![&task, &moved]]),
        (vec![epic, story_of_it], vec![vec![&moved, &task]]),
        (vec![epic, story_of_it], vec![vec![&task], vec![&moved]]),
        (vec![epic, story_of_it], vec![vec![&moved], vec![&task]]),
        (vec![story_of_it], vec![vec![&moved, &task]]),
    ] {
        let dir = TempDir::new().unwrap();
        for path in &held_first {
            put(dir.path(), path, &ours());
        }
        fs::create_dir_all(dir.path().join("epics/CASE-2/stories")).unwrap();

        for batch in &batches {
            let files: Vec<CopyFile> = batch.iter().map(|&file| file.clone()).collect();
            let written = DiskCopyFolder::new().write(dir.path(), SITE, &files);
            assert_eq!(written, vec![Ok(Wrote::Written); files.len()]);
        }

        assert!(
            !dir.path().join("epics/CASE-2").exists(),
            "{held_first:?} {batches:?}"
        );
    }
}

#[test]
fn a_folder_of_a_former_epic_stays_with_anything_of_the_manager() {
    for (theirs, text) in [
        ("epics/CASE-2/notes.md", "mine".to_owned()),
        ("epics/CASE-2/stories/notes.md", "mine".to_owned()),
        ("epics/CASE-2/epic.md", front("manager", SITE)),
    ] {
        let dir = TempDir::new().unwrap();
        put(dir.path(), "epics/CASE-2/stories/CASE-5/story.md", &ours());
        put(dir.path(), theirs, &text);

        assert_eq!(move_to(dir.path(), OLD_STORY), vec![Ok(Wrote::Written)]);

        assert_eq!(files(dir.path()), [OLD_STORY, theirs], "{theirs}");
    }
}

#[test]
fn a_file_that_cannot_be_removed_stays_until_a_later_write() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), OLD_STORY, &ours());
    lock(dir.path(), "epics/CASE-1/stories/CASE-5", 0o500);

    let written = move_to(dir.path(), NEW_STORY);
    let doubled = files(dir.path());
    lock(dir.path(), "epics/CASE-1/stories/CASE-5", 0o700);

    assert_eq!(written, vec![Ok(Wrote::Written)]);
    assert_eq!(doubled, [OLD_STORY, NEW_STORY]);
    assert_eq!(held(dir.path())[OLD_STORY], ours().into_bytes());

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    assert_eq!(files(dir.path()), [NEW_STORY]);
    assert!(!dir.path().join("epics/CASE-1/stories/CASE-5").exists());
}

#[test]
fn a_refused_write_at_the_new_path_leaves_the_old_file() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), OLD_STORY, &ours());
    fs::create_dir_all(dir.path().join("epics/CASE-2")).unwrap();
    lock(dir.path(), "epics/CASE-2", 0o500);

    let written = move_to(dir.path(), NEW_STORY);
    lock(dir.path(), "epics/CASE-2", 0o700);

    assert!(matches!(written[..], [Err(CopyError::Unwritable { .. })]));
    assert_eq!(files(dir.path()), [OLD_STORY]);
    assert_eq!(held(dir.path())[OLD_STORY], ours().into_bytes());
}

#[test]
fn only_the_apps_file_at_the_old_path_is_removed() {
    let slashed = front("jira", &format!("{SITE}/"));
    for (old, kept) in [
        (front("manager", SITE), true),
        (front("jira", "https://other.atlassian.net"), true),
        (slashed, false),
    ] {
        let dir = TempDir::new().unwrap();
        put(dir.path(), OLD_STORY, &old);

        assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

        assert_eq!(dir.path().join(OLD_STORY).exists(), kept, "{old}");
        assert!(dir.path().join(NEW_STORY).exists(), "{old}");
    }
}

#[test]
fn a_file_behind_a_link_is_left() {
    let dir = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    put(outside.path(), "stories/CASE-5/story.md", &ours());
    fs::create_dir(dir.path().join("epics")).unwrap();
    symlink(outside.path(), dir.path().join("epics/CASE-1")).unwrap();

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    assert!(outside.path().join("stories/CASE-5/story.md").exists());
}

#[test]
fn a_doubled_issue_that_returns_is_written_over() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), OLD_STORY, &ours());
    put(dir.path(), NEW_STORY, &ours());

    assert_eq!(move_to(dir.path(), OLD_STORY), vec![Ok(Wrote::Written)]);

    assert_eq!(files(dir.path()), [OLD_STORY]);
    assert_eq!(
        held(dir.path())[OLD_STORY],
        story(OLD_STORY).text.into_bytes()
    );
}

#[test]
fn a_leftover_partial_file_does_not_keep_the_old_folder() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), OLD_STORY, &ours());
    put(
        dir.path(),
        "epics/CASE-1/stories/CASE-5/.jira4manager-7-0.part",
        "---\nsource: jira\nsi",
    );

    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);

    assert!(!dir.path().join("epics/CASE-1/stories/CASE-5").exists());
}

#[test]
fn a_move_clears_exactly_the_partial_files_a_folder_is_taken_with() {
    let part = "epics/CASE-1/stories/CASE-5/.jira4manager-7-0.part";
    for text in [
        ours(),
        "---\nsource: jira\nsi".to_owned(),
        front("jira", "https://other.atlassian.net"),
        "notes".to_owned(),
    ] {
        let dir = TempDir::new().unwrap();
        put(dir.path(), part, &text);
        let taken = DiskCopyFolder::new().judge(dir.path(), SITE) == Verdict::Accepted;

        move_to(dir.path(), NEW_STORY);

        assert_eq!(!dir.path().join(part).exists(), taken, "{text:?}");
    }
}

#[test]
fn a_folder_that_cannot_be_searched_for_the_old_file_is_logged_once() {
    let log = captured_log();
    for (locked, mode, unsearched) in [
        ("epics/CASE-1/stories", 0o000, "epics/CASE-1/stories"),
        ("epics/CASE-1/stories", 0o600, "epics/CASE-1/stories/CASE-5"),
        ("epics", 0o000, "epics"),
        ("epics", 0o600, "epics/CASE-1"),
    ] {
        let dir = TempDir::new().unwrap();
        put(dir.path(), OLD_STORY, &ours());
        lock(dir.path(), locked, mode);
        let before = fs::read_to_string(log.path()).unwrap().len();

        let wrote =
            DiskCopyFolder::new().write(dir.path(), SITE, &[issue(RECORD, "CASE-5", &ours())]);

        lock(dir.path(), locked, 0o755);
        assert_eq!(wrote, vec![Ok(Wrote::Written)]);
        let logged = fs::read_to_string(log.path()).unwrap();
        let lines = logged[before..]
            .lines()
            .filter(|line| line.contains("not searched") && line.ends_with(unsearched))
            .count();
        assert_eq!(lines, 1, "{locked} {mode:o}: {}", &logged[before..]);
    }
}
