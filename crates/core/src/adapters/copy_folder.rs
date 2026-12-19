use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::copy_folder::{CopyError, CopyFile, CopyFolder, Verdict, Wrote};
use crate::state::copy_file::{
    self, EPIC_FILE, EPICS, ISSUE_FOLDERS, RECORD_FILE, STORIES, STORY_FILE,
};

const FRONT_LIMIT: u64 = 64 * 1024;
const PART_HEAD: &str = ".jira4manager-";
const PART_TAIL: &str = ".part";

#[derive(Debug, Default)]
pub struct DiskCopyFolder {
    parts: AtomicU64,
}

impl DiskCopyFolder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn new_part(&self, parent: &Path) -> std::io::Result<(PathBuf, File)> {
        loop {
            let number = self.parts.fetch_add(1, Ordering::Relaxed);
            let part = parent.join(format!(
                "{PART_HEAD}{}-{number}{PART_TAIL}",
                std::process::id()
            ));
            match OpenOptions::new().write(true).create_new(true).open(&part) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                opened => return opened.map(|held| (part, held)),
            }
        }
    }

    fn write_one(
        &self,
        folder: &Path,
        site: &str,
        file: &CopyFile,
        elsewhere: &[PathBuf],
    ) -> Result<Wrote, CopyError> {
        let unwritable = |error: std::io::Error| CopyError::Unwritable {
            path: file.path.clone(),
            reason: error.to_string(),
        };
        let mut parent = folder.to_path_buf();
        let mut names = file.path.split('/').peekable();
        let mut target = parent.clone();
        while let Some(name) = names.next() {
            target = parent.join(name);
            if names.peek().is_none() {
                break;
            }
            match fs::symlink_metadata(&target) {
                Ok(held) if held.is_dir() => {}
                Ok(_) => return Ok(Wrote::Skipped),
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    if let Err(error) = fs::create_dir(&target)
                        && error.kind() != ErrorKind::AlreadyExists
                    {
                        return Err(unwritable(error));
                    }
                }
                Err(error) => return Err(unwritable(error)),
            }
            parent.clone_from(&target);
        }
        let theirs_beside = other_kind(&target).is_some_and(|other| is_not_ours(&other, site));
        match fs::symlink_metadata(&target) {
            Ok(held)
                if held.is_file()
                    && is_ours(&target, site)
                    && !(theirs_beside && is_held_elsewhere(&target, elsewhere, site)) => {}
            Ok(_) => return Ok(Wrote::Skipped),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                if theirs_beside {
                    return Ok(Wrote::Skipped);
                }
            }
            Err(error) => return Err(unwritable(error)),
        }
        let (part, mut held) = self.new_part(&parent).map_err(unwritable)?;
        let written = held
            .write_all(file.text.as_bytes())
            .and_then(|()| fs::rename(&part, &target));
        if let Err(error) = written {
            if let Err(left) = fs::remove_file(&part) {
                tracing::debug!(%left, "a partial file of the copy was left behind");
            }
            return Err(unwritable(error));
        }
        Ok(Wrote::Written)
    }
}

fn head_of(path: &Path) -> Option<String> {
    let mut head = Vec::new();
    File::open(path)
        .ok()?
        .take(FRONT_LIMIT)
        .read_to_end(&mut head)
        .ok()?;
    Some(String::from_utf8_lossy(&head).into_owned())
}

fn is_ours(path: &Path, site: &str) -> bool {
    head_of(path).is_some_and(|head| copy_file::ours(&head, site))
}

fn is_cut_short(path: &Path, site: &str) -> bool {
    head_of(path).is_some_and(|head| copy_file::cut_short(&head, site))
}

fn is_not_ours(path: &Path, site: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|held| !(held.is_file() && is_ours(path, site)))
}

fn other_kind(target: &Path) -> Option<PathBuf> {
    let other = match target.file_name()?.to_str()? {
        STORY_FILE => RECORD_FILE,
        RECORD_FILE => STORY_FILE,
        _ => return None,
    };
    Some(target.with_file_name(other))
}

fn real_folders_in(folder: &Path, path: &Path) -> Vec<PathBuf> {
    let unsearched = |at: &Path, error: &std::io::Error| {
        if error.kind() != ErrorKind::NotFound {
            let at = at.strip_prefix(folder).unwrap_or(at).display();
            tracing::warn!(%error, path = %at, "a folder of the copy was not searched for earlier files");
        }
    };
    let is_real = |at: &Path| {
        fs::symlink_metadata(at)
            .inspect_err(|error| unsearched(at, error))
            .is_ok_and(|held| held.is_dir())
    };
    if !is_real(path) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(path).inspect_err(|error| unsearched(path, error)) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.inspect_err(|error| unsearched(path, error)).ok())
        .map(|entry| entry.path())
        .filter(|path| is_real(path))
        .collect()
}

fn folders_at(
    folder: &Path,
    levels: &[Option<&str>],
    listed: &mut HashMap<PathBuf, Vec<PathBuf>>,
) -> Vec<PathBuf> {
    let mut within = |path: &PathBuf| {
        listed
            .entry(path.clone())
            .or_insert_with(|| real_folders_in(folder, path))
            .clone()
    };
    let parents = levels
        .iter()
        .fold(vec![folder.to_path_buf()], |held, level| match level {
            Some(name) => held.iter().map(|path| path.join(name)).collect(),
            None => held.iter().flat_map(&mut within).collect(),
        });
    parents.iter().flat_map(within).collect()
}

fn folders_of(folder: &Path, keys: &HashSet<&str>) -> HashMap<String, Vec<PathBuf>> {
    let mut found: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut listed = HashMap::new();
    for path in ISSUE_FOLDERS
        .iter()
        .flat_map(|levels| folders_at(folder, levels, &mut listed))
    {
        if let Some(key) = path.file_name().and_then(OsStr::to_str)
            && keys.contains(key)
        {
            found.entry(key.to_owned()).or_default().push(path);
        }
    }
    found
}

fn is_left_by_the_app(path: &Path, site: &str) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    if !fs::symlink_metadata(path).is_ok_and(|held| held.is_file()) {
        return false;
    }
    if name == EPIC_FILE || name == STORY_FILE || name == RECORD_FILE {
        is_ours(path, site)
    } else {
        is_app_part(path, site)
    }
}

fn is_held_elsewhere(target: &Path, folders: &[PathBuf], site: &str) -> bool {
    folders
        .iter()
        .filter(|folder| Some(folder.as_path()) != target.parent())
        .any(|folder| {
            [EPIC_FILE, STORY_FILE, RECORD_FILE]
                .iter()
                .any(|name| is_left_by_the_app(&folder.join(name), site))
        })
}

fn remove_if_empty(folder: &Path) -> std::io::Result<()> {
    match fs::remove_dir(folder) {
        Err(error)
            if !matches!(
                error.kind(),
                ErrorKind::DirectoryNotEmpty | ErrorKind::NotFound
            ) =>
        {
            Err(error)
        }
        _ => Ok(()),
    }
}

fn remove_bare_epic_folder(epic: &Path) -> std::io::Result<()> {
    let held = fs::symlink_metadata(epic.join(EPIC_FILE));
    if !held.is_err_and(|error| error.kind() == ErrorKind::NotFound) {
        return Ok(());
    }
    let stories = epic.join(STORIES);
    if fs::symlink_metadata(&stories).is_ok_and(|held| held.is_dir()) {
        remove_if_empty(&stories)?;
    }
    remove_if_empty(epic)
}

fn empty_folder_of_the_app(folder: &Path, site: &str) -> std::io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    let mut failed = None;
    for entry in entries {
        let path = entry?.path();
        if is_left_by_the_app(&path, site)
            && let Err(error) = fs::remove_file(&path)
        {
            failed = Some(error);
        }
    }
    if let Some(error) = failed {
        return Err(error);
    }
    remove_if_empty(folder)
}

fn remove_elsewhere(
    root: &Path,
    target: &Path,
    folders: &[PathBuf],
    site: &str,
) -> std::io::Result<()> {
    let epics = root.join(EPICS);
    let mut failed = None;
    if let Some(other) = other_kind(target)
        && is_left_by_the_app(&other, site)
        && let Err(error) = fs::remove_file(&other)
    {
        failed = Some(error);
    }
    for folder in folders {
        if Some(folder.as_path()) == target.parent() {
            continue;
        }
        let emptied = empty_folder_of_the_app(folder, site).and_then(|()| {
            folder
                .ancestors()
                .find(|path| path.parent() == Some(&epics))
                .map_or(Ok(()), remove_bare_epic_folder)
        });
        if let Err(error) = emptied {
            failed = Some(error);
        }
    }
    failed.map_or(Ok(()), Err)
}

fn is_app_part(path: &Path, site: &str) -> bool {
    path.file_name().is_some_and(is_part) && (is_ours(path, site) || is_cut_short(path, site))
}

fn is_part(name: &OsStr) -> bool {
    let digits = |held: &str| !held.is_empty() && held.bytes().all(|byte| byte.is_ascii_digit());
    name.to_str()
        .and_then(|name| name.strip_prefix(PART_HEAD)?.strip_suffix(PART_TAIL))
        .and_then(|numbers| numbers.split_once('-'))
        .is_some_and(|(process, number)| digits(process) && digits(number))
}

impl CopyFolder for DiskCopyFolder {
    fn judge(&self, folder: &Path, site: &str) -> Verdict {
        let mut pending = vec![folder.to_path_buf()];
        let (mut files, mut folders) = (false, false);
        while let Some(held) = pending.pop() {
            let Ok(entries) = fs::read_dir(&held) else {
                return Verdict::Refused;
            };
            for entry in entries {
                let Ok(entry) = entry else {
                    return Verdict::Refused;
                };
                let path = entry.path();
                let Ok(kind) = fs::symlink_metadata(&path) else {
                    return Verdict::Refused;
                };
                if kind.is_dir() {
                    folders = true;
                    pending.push(path);
                } else if kind.is_file() && (is_ours(&path, site) || is_app_part(&path, site)) {
                    files = true;
                } else {
                    return Verdict::Refused;
                }
            }
        }
        if files || !folders {
            Verdict::Accepted
        } else {
            Verdict::Refused
        }
    }

    fn write(
        &self,
        folder: &Path,
        site: &str,
        files: &[CopyFile],
    ) -> Vec<Result<Wrote, CopyError>> {
        let keys: HashSet<&str> = files
            .iter()
            .filter_map(|file| file.issue.as_deref())
            .collect();
        let folders = if keys.is_empty() {
            HashMap::new()
        } else {
            folders_of(folder, &keys)
        };
        files
            .iter()
            .map(|file| {
                let elsewhere = file
                    .issue
                    .as_ref()
                    .and_then(|key| folders.get(key))
                    .map_or(&[][..], Vec::as_slice);
                let wrote = self.write_one(folder, site, file, elsewhere);
                if let (Ok(Wrote::Written), Some(key)) = (&wrote, &file.issue) {
                    let target = folder.join(&file.path);
                    if let Err(error) = remove_elsewhere(folder, &target, elsewhere, site) {
                        tracing::warn!(%error, issue = %key, "a file of the copy was not removed");
                    }
                }
                wrote
            })
            .collect()
    }

    fn home(&self) -> Option<PathBuf> {
        directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::copy_file::{Home, issue_file};
    use crate::test_rows::row_with;

    const SITE: &str = "https://acme-labs.atlassian.net";

    fn files_in(path: &Path) -> Vec<PathBuf> {
        fs::read_dir(path)
            .unwrap()
            .flat_map(|entry| {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    files_in(&path)
                } else {
                    vec![path]
                }
            })
            .collect()
    }

    #[test]
    fn an_issue_leaves_every_place_the_app_gave_it() {
        let dir = tempfile::tempdir().unwrap();
        let folder = DiskCopyFolder::new();
        let row = row_with("AA-9", "Held", "To Do");
        let story = |epic: &str| Home::Story {
            epic: epic.to_owned(),
        };
        for home in [
            story("AA-1"),
            Home::Record,
            story("AA-2"),
            Home::Epic,
            story("AA-1"),
            Home::Epic,
            Home::Record,
        ] {
            let file = issue_file(&row, &home, None, SITE).unwrap();

            let wrote = folder.write(dir.path(), SITE, std::slice::from_ref(&file));

            assert!(matches!(wrote[..], [Ok(Wrote::Written)]), "{wrote:?}");
            assert_eq!(files_in(dir.path()), vec![dir.path().join(&file.path)]);
        }
    }
}
