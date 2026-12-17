use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::copy_folder::{CopyError, CopyFile, CopyFolder, Verdict};
use crate::state::copy_file;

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

    fn write_one(&self, folder: &Path, site: &str, file: &CopyFile) -> Result<(), CopyError> {
        let unwritable = |error: std::io::Error| CopyError::Unwritable {
            path: file.path.clone(),
            reason: error.to_string(),
        };
        let not_ours = || CopyError::NotOurs {
            path: file.path.clone(),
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
                Ok(_) => return Err(not_ours()),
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
        match fs::symlink_metadata(&target) {
            Ok(held) if held.is_file() && is_ours(&target, site) => {}
            Ok(_) => return Err(not_ours()),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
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
        Ok(())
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
                } else if kind.is_file()
                    && (is_ours(&path, site)
                        || is_part(&entry.file_name()) && is_cut_short(&path, site))
                {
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

    fn write(&self, folder: &Path, site: &str, files: &[CopyFile]) -> Result<(), CopyError> {
        let mut first = Ok(());
        for file in files {
            let written = self.write_one(folder, site, file);
            if first.is_ok() {
                first = written;
            }
        }
        first
    }

    fn home(&self) -> Option<PathBuf> {
        directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf())
    }
}
