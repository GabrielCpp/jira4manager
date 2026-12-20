use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::copy_folder::{CopyError, CopyFile, CopyFolder, Verdict, Wrote};
use crate::state::copy_file::{
    self, EPIC_FILE, EPICS, FileOwner, ISSUE_LAYOUTS, RECORD_FILE, STORIES, STORY_FILE, Slot,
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
        let write_result = held.write_all(file.text.as_bytes());
        drop(held);
        let written = write_result.and_then(|()| fs::rename(&part, &target));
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

fn classify_file(path: &Path, site: &str) -> FileOwner {
    let Some(head) = head_of(path) else {
        return FileOwner::Foreign;
    };
    if path.file_name().is_some_and(is_part) {
        copy_file::classify_part(&head, site)
    } else {
        copy_file::classify(&head, site)
    }
}

fn is_app_file(path: &Path, site: &str) -> bool {
    matches!(classify_file(path, site), FileOwner::Ours)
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
    layout: &[Slot],
    listed: &mut HashMap<PathBuf, Vec<PathBuf>>,
) -> Vec<PathBuf> {
    let mut within = |path: &PathBuf| {
        listed
            .entry(path.clone())
            .or_insert_with(|| real_folders_in(folder, path))
            .clone()
    };
    layout
        .iter()
        .fold(vec![folder.to_path_buf()], |held, slot| match slot {
            Slot::Fixed(name) => held.iter().map(|path| path.join(name)).collect(),
            Slot::Project | Slot::TypeSlug | Slot::Issue => {
                held.iter().flat_map(&mut within).collect()
            }
        })
}

fn folders_of(folder: &Path, keys: &HashSet<&str>) -> HashMap<String, Vec<PathBuf>> {
    let mut found: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut listed = HashMap::new();
    for path in ISSUE_LAYOUTS
        .iter()
        .flat_map(|layout| folders_at(folder, layout, &mut listed))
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
    path.file_name().is_some_and(is_part)
        && head_of(path)
            .is_some_and(|head| copy_file::classify_part(&head, site) == FileOwner::Ours)
}

fn is_part(name: &OsStr) -> bool {
    let digits = |held: &str| !held.is_empty() && held.bytes().all(|byte| byte.is_ascii_digit());
    name.to_str()
        .and_then(|name| name.strip_prefix(PART_HEAD)?.strip_suffix(PART_TAIL))
        .and_then(|numbers| numbers.split_once('-'))
        .is_some_and(|(process, number)| digits(process) && digits(number))
}

struct DeleteWalk {
    failed: usize,
    removed: bool,
    remaining: bool,
    other_site: bool,
}

fn is_dir_empty(folder: &Path) -> std::io::Result<bool> {
    Ok(fs::read_dir(folder)?.next().is_none())
}

fn warn_empty_dir_removal(root: &Path, path: &Path, error: &std::io::Error) {
    let at = path.strip_prefix(root).unwrap_or(path).display();
    tracing::warn!(%error, path = %at, "an empty folder of the copy could not be removed");
}

fn prune_empty_layout_dirs(root: &Path, candidates: Vec<(PathBuf, PathBuf)>, keep: Option<&Path>) {
    for (path, canon) in candidates {
        if !matches!(is_dir_empty(&path), Ok(true)) {
            continue;
        }
        if let Err(error) = remove_if_empty(&path) {
            warn_empty_dir_removal(root, &path, &error);
            continue;
        }
        let mut current = path.parent();
        let mut canon_cur = canon.parent();
        while let (Some(dir), Some(canon_dir)) = (current, canon_cur) {
            if dir == root {
                break;
            }
            let relative = dir.strip_prefix(root).unwrap_or(dir);
            if keep.is_some_and(|kept| kept.starts_with(canon_dir))
                || !copy_file::is_copy_layout_dir(relative)
                || !matches!(is_dir_empty(dir), Ok(true))
            {
                break;
            }
            if let Err(error) = remove_if_empty(dir) {
                warn_empty_dir_removal(root, dir, &error);
                break;
            }
            current = dir.parent();
            canon_cur = canon_dir.parent();
        }
    }
}

const MAX_SYMLINK_HOPS: usize = 40;

fn push_tail(base: &mut PathBuf, tail: &[Component<'_>]) {
    for comp in tail {
        if !matches!(comp, Component::CurDir) {
            base.push(comp.as_os_str());
        }
    }
}

fn canonicalize_best_effort(folder: &Path) -> PathBuf {
    if folder.as_os_str().is_empty() {
        return PathBuf::new();
    }
    if let Ok(canon) = fs::canonicalize(folder) {
        return canon;
    }
    let anchored = folder
        .components()
        .any(|comp| matches!(comp, Component::Prefix(_) | Component::RootDir));
    let mut current = if anchored {
        folder.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(folder),
            Err(_) => folder.to_path_buf(),
        }
    };
    for hop in 0..=MAX_SYMLINK_HOPS {
        if hop > 0
            && let Ok(canon) = fs::canonicalize(&current)
        {
            return canon;
        }
        let comps: Vec<Component<'_>> = current.components().collect();
        let mut resolved = None;
        for len in (1..comps.len()).rev() {
            let prefix: PathBuf = comps[..len].iter().collect();
            if let Ok(canon) = fs::canonicalize(&prefix) {
                resolved = Some((len, canon));
                break;
            }
        }
        let Some((len, mut base)) = resolved else {
            return current;
        };
        if hop < MAX_SYMLINK_HOPS
            && let Some(Component::Normal(name)) = comps.get(len)
            && let Ok(target) = fs::read_link(base.join(name))
        {
            let mut next = if target.is_absolute() {
                target
            } else {
                base.join(target)
            };
            push_tail(&mut next, &comps[len + 1..]);
            current = next;
            continue;
        }
        push_tail(&mut base, &comps[len..]);
        return base;
    }
    current
}

fn delete_dir(
    root: &Path,
    canon_dir: &Path,
    entries: fs::ReadDir,
    site: &str,
    keep: Option<&Path>,
    first_error: &mut Option<(PathBuf, std::io::Error)>,
    layout_candidates: &mut Vec<(PathBuf, PathBuf)>,
) -> DeleteWalk {
    let mut failed = 0;
    let mut removed = false;
    let mut remaining = false;
    let mut other_site = false;
    let mut local_candidates = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else {
            remaining = true;
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            remaining = true;
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            let canon_child = canon_dir.join(entry.file_name());
            if keep.is_some_and(|kept| canon_child == kept) {
                remaining = true;
                continue;
            }
            let Ok(child_entries) = fs::read_dir(&path) else {
                remaining = true;
                continue;
            };
            let child = delete_dir(
                root,
                &canon_child,
                child_entries,
                site,
                keep,
                first_error,
                &mut local_candidates,
            );
            failed += child.failed;
            if child.removed {
                removed = true;
            }
            if child.other_site {
                other_site = true;
            }
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let guarded = keep.is_some_and(|kept| kept.starts_with(&canon_child));
            if child.removed && !child.remaining && !guarded {
                if let Err(error) = remove_if_empty(&path) {
                    remaining = true;
                    warn_empty_dir_removal(root, &path, &error);
                }
            } else {
                remaining = true;
                if !child.removed
                    && !child.remaining
                    && !guarded
                    && copy_file::is_copy_layout_dir(relative)
                {
                    local_candidates.push((path, canon_child));
                }
            }
        } else if kind.is_file() {
            match classify_file(&path, site) {
                FileOwner::Ours => match fs::remove_file(&path) {
                    Ok(()) => removed = true,
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => {
                        remaining = true;
                        failed += 1;
                        if first_error.is_none() {
                            *first_error = Some((path, error));
                        }
                    }
                },
                FileOwner::OtherSite => {
                    remaining = true;
                    other_site = true;
                }
                FileOwner::Foreign => {
                    remaining = true;
                }
            }
        } else {
            remaining = true;
        }
    }
    if !other_site {
        layout_candidates.extend(local_candidates);
    }
    DeleteWalk {
        failed,
        removed,
        remaining,
        other_site,
    }
}

impl CopyFolder for DiskCopyFolder {
    fn canonical(&self, folder: &Path) -> PathBuf {
        canonicalize_best_effort(folder)
    }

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
                let Ok(kind) = entry.file_type() else {
                    return Verdict::Refused;
                };
                let path = entry.path();
                if kind.is_dir() {
                    folders = true;
                    pending.push(path);
                } else if kind.is_file() && is_app_file(&path, site) {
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

    fn delete_copy(&self, folder: &Path, site: &str, keep: Option<&Path>) -> usize {
        let meta = match fs::metadata(folder) {
            Ok(meta) => meta,
            Err(error) if error.kind() == ErrorKind::NotFound => return 0,
            Err(error) => {
                tracing::warn!(%error, "the copy folder could not be read for deletion");
                return 0;
            }
        };
        if !meta.is_dir() {
            return 0;
        }
        let canon_root = self.canonical(folder);
        let canon_keep = keep.map(|kept| self.canonical(kept));
        if canon_keep.as_deref() == Some(canon_root.as_path()) {
            return 0;
        }
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return 0,
            Err(error) => {
                tracing::warn!(%error, "the copy folder could not be read for deletion");
                return 0;
            }
        };
        let mut first_error = None;
        let mut layout_candidates = Vec::new();
        let walk = delete_dir(
            folder,
            &canon_root,
            entries,
            site,
            canon_keep.as_deref(),
            &mut first_error,
            &mut layout_candidates,
        );
        if walk.removed {
            prune_empty_layout_dirs(folder, layout_candidates, canon_keep.as_deref());
        }
        if let Some((path, error)) = first_error {
            let at = path.strip_prefix(folder).unwrap_or(&path).display();
            tracing::warn!(%error, failed = walk.failed, path = %at, "files of the copy could not be deleted");
        }
        walk.failed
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
