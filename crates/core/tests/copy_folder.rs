#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;
use std::process::Command;

use j4m_core::adapters::DiskCopyFolder;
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
    }
}

#[test]
fn a_write_replaces_its_own_paths_and_leaves_every_other_file() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "epics/index.md", &ours());
    put(dir.path(), "epics/CASE-9/epic.md", &ours());
    put(dir.path(), "note.md", "mine");
    let files = [
        file("epics/CASE-1/epic.md", &ours()),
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
        file("epics/CASE-1/epic.md", &ours()),
        file("epics/index.md", &ours()),
        file("epics/CASE-3/epic.md", &ours()),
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
        file("epics/CASE-1/stories/CASE-5/story.md", &ours()),
        file("epics/CASE-2/epic.md", &ours()),
        file("epics/CASE-3/epic.md", &ours()),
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
