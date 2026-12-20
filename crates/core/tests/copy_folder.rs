#![allow(clippy::unwrap_used)]

mod support;

use std::collections::BTreeMap;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;
use std::process::Command;

use j4m_core::adapters::DiskCopyFolder;
#[cfg(unix)]
use j4m_core::test_support::with_captured_log;
use j4m_core::{CopyError, CopyFile, CopyFolder as _, Verdict, Wrote};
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
            let name = path
                .strip_prefix(dir)
                .unwrap()
                .display()
                .to_string()
                .replace('\\', "/");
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

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_searched_for_the_old_file_is_logged_once() {
    for (locked, mode, unsearched) in [
        ("epics/CASE-1/stories", 0o000, "epics/CASE-1/stories"),
        ("epics/CASE-1/stories", 0o600, "epics/CASE-1/stories/CASE-5"),
        ("epics", 0o000, "epics"),
        ("epics", 0o600, "epics/CASE-1"),
    ] {
        let dir = TempDir::new().unwrap();
        put(dir.path(), OLD_STORY, &ours());
        lock(dir.path(), locked, mode);

        let (wrote, logged) = with_captured_log(|| {
            DiskCopyFolder::new().write(dir.path(), SITE, &[issue(RECORD, "CASE-5", &ours())])
        });

        lock(dir.path(), locked, 0o755);
        assert_eq!(wrote, vec![Ok(Wrote::Written)]);
        let lines = logged
            .lines()
            .filter(|line| line.contains("not searched") && line.ends_with(unsearched))
            .count();
        assert_eq!(lines, 1, "{locked} {mode:o}: {logged}");
    }
}

#[cfg(unix)]
#[test]
fn delete_copy_removes_only_this_sites_files_and_empty_subfolders() {
    let dir = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    put(outside.path(), "outside.md", &ours());
    put(outside.path(), "nested/epic.md", &ours());

    for (path, text) in [
        ("epics/index.md", ours()),
        ("epics/CASE-1/epic.md", ours()),
        ("epics/CASE-1/stories/CASE-2/story.md", ours()),
        (
            "epics/CASE-9/stories/CASE-10/story.md",
            front("jira", &format!("{SITE}/")),
        ),
        ("backlogs/CASE/story/CASE-3/record.md", ours()),
        (
            "epics/CASE-9/.jira4manager-1-0.part",
            "---\nsource: jira\nsi".to_owned(),
        ),
    ] {
        put(dir.path(), path, &text);
    }

    let kept = [
        ("note.md", "mine".to_owned()),
        (
            "epics/CASE-1/stories/CASE-2/notes.md",
            "beside story".to_owned(),
        ),
        ("other.md", front("jira", "https://other.atlassian.net")),
        ("no-source.md", format!("---\nsite: {SITE}\n---\n# x\n")),
        ("no-site.md", "---\nsource: jira\n---\n# x\n".to_owned()),
        ("not-jira.md", front("manager", SITE)),
        ("unclosed.md", format!("---\nsource: jira\nsite: {SITE}\n")),
        ("manager.part", "partial note".to_owned()),
        ("kept/.jira4manager-1-0.part", "mine".to_owned()),
    ];
    for (path, text) in &kept {
        put(dir.path(), path, text);
    }
    put(dir.path(), "locked.md", &ours());
    lock(dir.path(), "locked.md", 0o000);
    put(dir.path(), "closed/epic.md", &ours());
    lock(dir.path(), "closed", 0o000);
    symlink(
        outside.path().join("outside.md"),
        dir.path().join("linked-file.md"),
    )
    .unwrap();
    symlink(outside.path().join("nested"), dir.path().join("linked-dir")).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(dir.path().join("pipe"))
            .status()
            .unwrap()
            .success()
    );

    let failed = DiskCopyFolder::new().delete_copy(dir.path(), SITE, None);

    lock(dir.path(), "locked.md", 0o600);
    lock(dir.path(), "closed", 0o700);

    assert_eq!(failed, 0);
    assert!(dir.path().exists());
    for gone in [
        "epics/index.md",
        "epics/CASE-1/epic.md",
        "epics/CASE-1/stories/CASE-2/story.md",
        "epics/CASE-9",
        "backlogs",
    ] {
        assert!(!dir.path().join(gone).exists(), "{gone}");
    }

    let after = held(dir.path());
    for (path, text) in kept {
        assert_eq!(after[path], text.into_bytes(), "{path}");
    }
    assert_eq!(after["locked.md"], ours().into_bytes());
    assert_eq!(after["closed/epic.md"], ours().into_bytes());
    for link in ["linked-file.md", "linked-dir"] {
        assert!(
            fs::symlink_metadata(dir.path().join(link))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
    assert!(fs::symlink_metadata(dir.path().join("pipe")).is_ok());
    assert_eq!(
        fs::read_to_string(outside.path().join("outside.md")).unwrap(),
        ours()
    );
    assert_eq!(
        fs::read_to_string(outside.path().join("nested/epic.md")).unwrap(),
        ours()
    );
}

#[test]
fn delete_copy_on_a_missing_folder_returns_zero_and_does_not_create_it() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("gone");

    let failed = DiskCopyFolder::new().delete_copy(&missing, SITE, None);

    assert_eq!(failed, 0);
    assert!(!missing.exists());
}

#[cfg(unix)]
#[test]
fn delete_copy_counts_undeletable_app_files_continues_and_warns_once() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "epics/CASE-1/epic.md", &ours());
    put(dir.path(), "epics/CASE-1/story-a.md", &ours());
    put(dir.path(), "epics/CASE-1/story-b.md", &ours());
    put(dir.path(), "epics/CASE-2/epic.md", &ours());
    put(dir.path(), "backlogs/CASE/task/CASE-3/record.md", &ours());
    lock(dir.path(), "epics/CASE-1", 0o500);

    let (failed, logged) =
        with_captured_log(|| DiskCopyFolder::new().delete_copy(dir.path(), SITE, None));

    lock(dir.path(), "epics/CASE-1", 0o700);
    assert_eq!(failed, 3);
    assert!(!dir.path().join("epics/CASE-2").exists());
    assert!(!dir.path().join("backlogs").exists());
    assert_eq!(
        files(dir.path()),
        [
            "epics/CASE-1/epic.md",
            "epics/CASE-1/story-a.md",
            "epics/CASE-1/story-b.md",
        ]
    );
    let lines = logged
        .lines()
        .filter(|line| line.contains("files of the copy could not be deleted"))
        .count();
    assert_eq!(lines, 1, "{logged}");
}

#[cfg(unix)]
#[test]
fn delete_copy_follows_a_root_symlink_and_logs_an_unreadable_root() {
    let target = TempDir::new().unwrap();
    let holder = TempDir::new().unwrap();
    put(target.path(), "epics/CASE-1/epic.md", &ours());
    put(target.path(), "note.md", "mine");
    let link = holder.path().join("copy-link");
    symlink(target.path(), &link).unwrap();

    let failed = DiskCopyFolder::new().delete_copy(&link, SITE, None);

    assert_eq!(failed, 0);
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(!target.path().join("epics").exists());
    assert_eq!(
        fs::read_to_string(target.path().join("note.md")).unwrap(),
        "mine"
    );

    let file_target = holder.path().join("plain.md");
    fs::write(&file_target, ours()).unwrap();
    let file_link = holder.path().join("file-link");
    symlink(&file_target, &file_link).unwrap();
    assert_eq!(DiskCopyFolder::new().delete_copy(&file_link, SITE, None), 0);
    assert!(file_target.exists());

    let unreadable = holder.path().join("unreadable");
    fs::create_dir(&unreadable).unwrap();
    put(&unreadable, "epics/CASE-1/epic.md", &ours());
    lock(holder.path(), "unreadable", 0o000);

    let (failed, logged) =
        with_captured_log(|| DiskCopyFolder::new().delete_copy(&unreadable, SITE, None));

    lock(holder.path(), "unreadable", 0o700);
    assert_eq!(failed, 0);
    let warnings = logged
        .lines()
        .filter(|line| line.contains("the copy folder could not be read for deletion"))
        .count();
    assert_eq!(warnings, 1, "{logged}");
}

#[cfg(unix)]
#[test]
fn delete_copy_keeps_preexisting_empty_subfolders_and_logs_dir_removal_errors() {
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join("empty-user")).unwrap();
    fs::create_dir_all(dir.path().join("nested-empty/child")).unwrap();
    fs::create_dir_all(dir.path().join("mixed/empty-sub")).unwrap();
    put(dir.path(), "mixed/epic.md", &ours());
    put(dir.path(), "epics/CASE-1/epic.md", &ours());

    let failed = DiskCopyFolder::new().delete_copy(dir.path(), SITE, None);

    assert_eq!(failed, 0);
    assert!(dir.path().join("empty-user").is_dir());
    assert!(dir.path().join("nested-empty/child").is_dir());
    assert!(dir.path().join("mixed/empty-sub").is_dir());
    assert!(!dir.path().join("mixed/epic.md").exists());
    assert!(!dir.path().join("epics").exists());

    let locked = TempDir::new().unwrap();
    put(locked.path(), "parent/child/epic.md", &ours());
    lock(locked.path(), "parent", 0o500);

    let (failed, logged) =
        with_captured_log(|| DiskCopyFolder::new().delete_copy(locked.path(), SITE, None));

    lock(locked.path(), "parent", 0o700);
    assert_eq!(failed, 0);
    assert!(!locked.path().join("parent/child/epic.md").exists());
    assert!(locked.path().join("parent/child").is_dir());
    let warnings = logged
        .lines()
        .filter(|line| line.contains("an empty folder of the copy could not be removed"))
        .count();
    assert_eq!(warnings, 1, "{logged}");
}

#[cfg(unix)]
#[test]
fn same_folder_matches_canonical_aliases_and_delete_copy_preserves_nested_target() {
    let dir = TempDir::new().unwrap();
    let holder = TempDir::new().unwrap();
    let nested = dir.path().join("nest/new-copy");
    fs::create_dir_all(&nested).unwrap();
    put(dir.path(), "epics/CASE-1/epic.md", &ours());
    put(dir.path(), "nest/stale.md", &ours());
    put(&nested, "epics/index.md", &ours());

    let link = holder.path().join("alias");
    symlink(dir.path(), &link).unwrap();
    let dotdot = dir.path().join("nest/..");

    let disk = DiskCopyFolder::new();
    assert!(disk.same_folder(dir.path(), &link));
    assert!(disk.same_folder(dir.path(), &dotdot));
    assert!(!disk.same_folder(dir.path(), &nested));

    assert_eq!(disk.delete_copy(dir.path(), SITE, Some(&link)), 0);
    assert!(dir.path().join("epics/CASE-1/epic.md").exists());

    assert_eq!(disk.delete_copy(&link, SITE, Some(&nested)), 0);
    assert!(!dir.path().join("epics").exists());
    assert!(!dir.path().join("nest/stale.md").exists());
    assert!(nested.join("epics/index.md").exists());
}

#[test]
fn delete_copy_removes_empty_copy_layout_dirs_left_by_moves_so_judge_accepts_again() {
    let dir = TempDir::new().unwrap();
    let disk = DiskCopyFolder::new();
    assert_eq!(
        disk.write(dir.path(), SITE, &[issue(RECORD, "CASE-5", &ours())]),
        vec![Ok(Wrote::Written)]
    );
    assert_eq!(
        disk.write(
            dir.path(),
            SITE,
            &[
                issue("epics/CASE-1/epic.md", "CASE-1", &ours()),
                issue(OLD_STORY, "CASE-5", &ours()),
            ]
        ),
        vec![Ok(Wrote::Written), Ok(Wrote::Written)]
    );
    assert_eq!(move_to(dir.path(), NEW_STORY), vec![Ok(Wrote::Written)]);
    assert!(dir.path().join("backlogs/CASE/task").is_dir());
    assert!(dir.path().join("epics/CASE-1/stories").is_dir());

    assert_eq!(disk.delete_copy(dir.path(), SITE, None), 0);
    assert!(!dir.path().join("backlogs").exists());
    assert!(!dir.path().join("epics").exists());
    assert_eq!(disk.judge(dir.path(), SITE), Verdict::Accepted);

    let unicode_and_digits = TempDir::new().unwrap();
    put(unicode_and_digits.path(), "epics/index.md", &ours());
    fs::create_dir_all(unicode_and_digits.path().join("backlogs/2FA/task/2FA-5")).unwrap();
    fs::create_dir_all(
        unicode_and_digits
            .path()
            .join("backlogs/TÂCHE/tâche/TÂCHE-5"),
    )
    .unwrap();
    fs::create_dir_all(unicode_and_digits.path().join("epics/2FA-1/stories/2FA-5")).unwrap();
    fs::create_dir_all(unicode_and_digits.path().join("epics/TÂCHE-1/stories")).unwrap();
    assert_eq!(disk.delete_copy(unicode_and_digits.path(), SITE, None), 0);
    assert!(!unicode_and_digits.path().join("backlogs").exists());
    assert!(!unicode_and_digits.path().join("epics").exists());
    assert_eq!(
        disk.judge(unicode_and_digits.path(), SITE),
        Verdict::Accepted
    );

    let mixed = TempDir::new().unwrap();
    put(mixed.path(), "epics/index.md", &ours());
    fs::create_dir_all(mixed.path().join("backlogs/CASE/story")).unwrap();
    fs::create_dir_all(mixed.path().join("backlogs/personal/drafts")).unwrap();
    fs::create_dir_all(mixed.path().join("epics/CASE-1/stories")).unwrap();
    fs::create_dir_all(mixed.path().join("epics/CASE-1/my-notes")).unwrap();
    fs::create_dir_all(mixed.path().join("epics/my-notes")).unwrap();
    fs::create_dir_all(mixed.path().join("epics/foo/stories/bar")).unwrap();
    fs::create_dir_all(mixed.path().join("my-notes")).unwrap();

    assert_eq!(disk.delete_copy(mixed.path(), SITE, None), 0);
    assert!(!mixed.path().join("backlogs/CASE").exists());
    assert!(mixed.path().join("backlogs/personal/drafts").is_dir());
    assert!(!mixed.path().join("epics/CASE-1/stories").exists());
    assert!(mixed.path().join("epics/CASE-1/my-notes").is_dir());
    assert!(mixed.path().join("epics/my-notes").is_dir());
    assert!(mixed.path().join("epics/foo/stories/bar").is_dir());
    assert!(mixed.path().join("my-notes").is_dir());

    let no_site_files = TempDir::new().unwrap();
    fs::create_dir_all(no_site_files.path().join("backlogs/CASE/story")).unwrap();
    fs::create_dir_all(no_site_files.path().join("epics/CASE-1/stories")).unwrap();
    assert_eq!(disk.delete_copy(no_site_files.path(), SITE, None), 0);
    assert!(no_site_files.path().join("backlogs/CASE/story").is_dir());
    assert!(no_site_files.path().join("epics/CASE-1/stories").is_dir());
}

#[cfg(unix)]
#[test]
fn delete_copy_preserves_other_site_layout_dirs_and_silently_skips_non_empty_locked_dirs() {
    let disk = DiskCopyFolder::new();

    let other_site = TempDir::new().unwrap();
    put(
        other_site.path(),
        "epics/CASE-1/epic.md",
        &front("jira", "https://other-labs.atlassian.net"),
    );
    fs::create_dir_all(other_site.path().join("epics/CASE-1/stories")).unwrap();
    fs::create_dir_all(other_site.path().join("backlogs/CASE/task")).unwrap();
    assert_eq!(disk.delete_copy(other_site.path(), SITE, None), 0);
    assert!(other_site.path().join("epics/CASE-1/epic.md").is_file());
    assert!(other_site.path().join("epics/CASE-1/stories").is_dir());
    assert!(other_site.path().join("backlogs/CASE/task").is_dir());

    let hybrid = TempDir::new().unwrap();
    put(hybrid.path(), "epics/index.md", &ours());
    put(
        hybrid.path(),
        "epics/CASE-1/stories/CASE-2/story.md",
        &front("jira", "https://other-labs.atlassian.net"),
    );
    fs::create_dir_all(hybrid.path().join("epics/CASE-9/stories")).unwrap();
    fs::create_dir_all(hybrid.path().join("backlogs/CASE/task")).unwrap();
    assert_eq!(disk.delete_copy(hybrid.path(), SITE, None), 0);
    assert!(!hybrid.path().join("epics/index.md").exists());
    assert!(hybrid.path().join("epics/CASE-9/stories").is_dir());
    assert!(hybrid.path().join("backlogs/CASE/task").is_dir());

    let hybrid_part = TempDir::new().unwrap();
    put(hybrid_part.path(), "epics/index.md", &ours());
    put(
        hybrid_part.path(),
        "epics/CASE-1/.jira4manager-1-0.part",
        "---\nsource: jira\nsite: https://other-labs.atlassian.net\nupdated: 2026",
    );
    fs::create_dir_all(hybrid_part.path().join("backlogs/CASE/task")).unwrap();
    assert_eq!(disk.delete_copy(hybrid_part.path(), SITE, None), 0);
    assert!(!hybrid_part.path().join("epics/index.md").exists());
    assert!(
        hybrid_part
            .path()
            .join("epics/CASE-1/.jira4manager-1-0.part")
            .is_file()
    );
    assert!(hybrid_part.path().join("backlogs/CASE/task").is_dir());

    let empty_site = TempDir::new().unwrap();
    put(empty_site.path(), "epics/index.md", &ours());
    put(
        empty_site.path(),
        "epics/CASE-1/note.md",
        "---\nsource: jira\nsite:\n---\n",
    );
    fs::create_dir_all(empty_site.path().join("backlogs/CASE/task")).unwrap();
    assert_eq!(disk.delete_copy(empty_site.path(), SITE, None), 0);
    assert!(empty_site.path().join("epics/CASE-1/note.md").is_file());
    assert!(!empty_site.path().join("backlogs").exists());

    let locked = TempDir::new().unwrap();
    put(
        locked.path(),
        "backlogs/CASE/task/CASE-2/record.md",
        &ours(),
    );
    put(locked.path(), "epics/CASE-1/notes.md", "mine");
    fs::create_dir_all(locked.path().join("epics/CASE-1/stories")).unwrap();
    lock(locked.path(), "epics", 0o500);
    let (failed, logged) = with_captured_log(|| disk.delete_copy(locked.path(), SITE, None));
    lock(locked.path(), "epics", 0o700);
    assert_eq!(failed, 0);
    assert!(!locked.path().join("backlogs").exists());
    assert!(!locked.path().join("epics/CASE-1/stories").exists());
    assert!(locked.path().join("epics/CASE-1/notes.md").is_file());
    assert!(
        !logged.contains("an empty folder of the copy could not be removed"),
        "non-empty dir under read-only parent must not warn: {logged}"
    );

    let guarded = TempDir::new().unwrap();
    put(guarded.path(), "epics/index.md", &ours());
    let keep = guarded.path().join("epics/CASE-1");
    fs::create_dir_all(&keep).unwrap();
    fs::create_dir_all(guarded.path().join("backlogs/CASE/story")).unwrap();
    assert_eq!(disk.delete_copy(guarded.path(), SITE, Some(&keep)), 0);
    assert!(keep.is_dir());
    assert!(!guarded.path().join("backlogs").exists());
}

#[cfg(unix)]
#[test]
fn canonical_resolves_symlinked_ancestors_for_nonexistent_leaves_and_guards_delete_copy() {
    let target = TempDir::new().unwrap();
    let holder = TempDir::new().unwrap();
    let nested = target.path().join("nested");
    fs::create_dir_all(&nested).unwrap();
    put(target.path(), "epics/CASE-1/epic.md", &ours());
    put(&nested, "epics/CASE-2/epic.md", &ours());

    let link = holder.path().join("alias");
    symlink(&nested, &link).unwrap();
    let disk = DiskCopyFolder::new();

    let other_target = TempDir::new().unwrap();
    let other_link = target.path().join("other-link");
    symlink(other_target.path(), &other_link).unwrap();

    let missing_leaf = link.join("future/copy");
    let expected = fs::canonicalize(&nested).unwrap().join("future/copy");
    assert_eq!(disk.canonical(&missing_leaf), expected);

    let dotdot_missing = link.join("../future/copy");
    let expected_parent = fs::canonicalize(target.path()).unwrap().join("future/copy");
    assert_eq!(disk.canonical(&dotdot_missing), expected_parent);

    let intermediate_link_missing = link.join("../other-link/future/copy");
    let expected_other = fs::canonicalize(other_target.path())
        .unwrap()
        .join("future/copy");
    assert_eq!(disk.canonical(&intermediate_link_missing), expected_other);

    let dotdot_over_missing = target.path().join("does-not-exist/..");
    assert_ne!(
        disk.canonical(&dotdot_over_missing),
        fs::canonicalize(target.path()).unwrap()
    );
    assert!(!disk.same_folder(target.path(), &dotdot_over_missing));

    let real_missing = target.path().join("nested/future/copy");
    assert!(disk.same_folder(&missing_leaf, &real_missing));

    let dangling_abs = holder.path().join("dangling-abs");
    symlink(&real_missing, &dangling_abs).unwrap();
    assert_eq!(disk.canonical(&dangling_abs), expected);
    assert!(disk.same_folder(&dangling_abs, &real_missing));
    assert_eq!(
        disk.canonical(&dangling_abs.join("deep/leaf")),
        expected.join("deep/leaf")
    );

    let dangling_rel = target.path().join("dangling-rel");
    symlink("nested/future/copy", &dangling_rel).unwrap();
    assert_eq!(disk.canonical(&dangling_rel), expected);
    assert!(disk.same_folder(&dangling_rel, &real_missing));

    let dangling_chain = holder.path().join("dangling-chain");
    symlink(&dangling_abs, &dangling_chain).unwrap();
    assert_eq!(disk.canonical(&dangling_chain), expected);

    let loop_a = holder.path().join("loop-a");
    let loop_b = holder.path().join("loop-b");
    symlink(&loop_b, &loop_a).unwrap();
    symlink(&loop_a, &loop_b).unwrap();
    assert!(!disk.canonical(&loop_a).as_os_str().is_empty());

    let keep_via_link = link.join("epics/missing-child");
    assert_eq!(
        disk.delete_copy(target.path(), SITE, Some(&keep_via_link)),
        0
    );
    assert!(!target.path().join("epics").exists());
    assert!(!nested.join("epics/CASE-2/epic.md").exists());
    assert!(nested.join("epics").is_dir());

    put(&nested, "epics/CASE-3/epic.md", &ours());
    let dangling_keep = holder.path().join("dangling-keep");
    symlink(nested.join("epics/missing-child"), &dangling_keep).unwrap();
    assert_eq!(
        disk.delete_copy(target.path(), SITE, Some(&dangling_keep)),
        0
    );
    assert!(!nested.join("epics/CASE-3/epic.md").exists());
    assert!(nested.join("epics").is_dir());
}

#[test]
fn canonical_relative_and_empty_keep_paths_use_isolated_cwd() {
    const ENV: &str = "J4M_TEST_RELATIVE_CWD_SENTINEL";
    const SENTINEL: &str = ".j4m-isolated-cwd-sentinel";

    let cwd = fs::canonicalize(".").unwrap();
    let expected_sentinel = cwd.join(SENTINEL);
    let in_isolated_child = std::env::var_os(ENV).is_some_and(|held| {
        Path::new(&held) == expected_sentinel
            && fs::read_to_string(&expected_sentinel).ok().as_deref() == Some("isolated")
    });
    if !in_isolated_child {
        let temp = TempDir::new().unwrap();
        let sentinel = fs::canonicalize(temp.path()).unwrap().join(SENTINEL);
        fs::write(&sentinel, b"isolated").unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .current_dir(temp.path())
            .env(ENV, &sentinel)
            .args([
                "--exact",
                "canonical_relative_and_empty_keep_paths_use_isolated_cwd",
            ])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "isolated cwd child test failed:\nstdout: {stdout}\nstderr: {stderr}"
        );
        assert!(
            stdout.contains("running 1 test") && stdout.contains("1 passed"),
            "isolated cwd child did not execute:\nstdout: {stdout}\nstderr: {stderr}"
        );
        assert_eq!(fs::read_to_string(&sentinel).ok().as_deref(), Some("done"));
        return;
    }

    fs::remove_file(&expected_sentinel).unwrap();
    let disk = DiskCopyFolder::new();

    assert_eq!(disk.canonical(Path::new("")), Path::new(""));
    assert!(!disk.same_folder(Path::new("."), Path::new("")));
    assert_eq!(
        disk.canonical(Path::new("nonexistent-copy-leaf/sub")),
        cwd.join("nonexistent-copy-leaf").join("sub")
    );
    assert_eq!(
        disk.canonical(Path::new("./nonexistent-copy-leaf/sub")),
        cwd.join("nonexistent-copy-leaf").join("sub")
    );
    if let Some(parent) = cwd.parent() {
        assert_eq!(
            disk.canonical(Path::new("../nonexistent-copy-leaf/sub")),
            parent.join("nonexistent-copy-leaf").join("sub")
        );
    }

    put(Path::new("."), "epics/index.md", &ours());
    assert_eq!(
        disk.delete_copy(Path::new("."), SITE, Some(Path::new(""))),
        0
    );
    assert!(!Path::new("epics/index.md").exists());
    fs::write(&expected_sentinel, b"done").unwrap();
}
