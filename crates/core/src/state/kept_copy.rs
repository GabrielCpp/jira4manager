use std::collections::HashMap;
use std::path::{Path, PathBuf};

use jira_api::IssueRow;

use crate::copy_folder::CopyFile;
use crate::state::copy_file::{index_file, same_site};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum KeptCopy {
    #[default]
    Off,
    Choosing {
        epoch: u64,
    },
    Judging {
        epoch: u64,
        folder: PathBuf,
    },
    On {
        folder: PathBuf,
        site: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    Judge(PathBuf),
    Cancelled,
    Dropped,
}

impl KeptCopy {
    pub fn press(&mut self, epoch: u64) -> bool {
        let off = matches!(self, Self::Off);
        if off {
            *self = Self::Choosing { epoch };
        }
        off
    }

    pub fn picked(&mut self, live: Option<u64>, folder: Option<PathBuf>) -> Picked {
        let Self::Choosing { epoch } = *self else {
            return Picked::Dropped;
        };
        *self = Self::Off;
        if live != Some(epoch) {
            return Picked::Dropped;
        }
        let Some(folder) = folder else {
            return Picked::Cancelled;
        };
        *self = Self::Judging {
            epoch,
            folder: folder.clone(),
        };
        Picked::Judge(folder)
    }

    pub fn judged(&mut self, live: Option<u64>, epoch: u64, folder: &Path) -> bool {
        let Self::Judging {
            epoch: asked,
            folder: judged,
        } = &*self
        else {
            return false;
        };
        let applies = *asked == epoch && judged == folder && live == Some(epoch);
        *self = Self::Off;
        applies
    }

    pub fn signed_in(&mut self, site: &str) {
        if matches!(self, Self::On { site: held, .. } if !same_site(held, site)) {
            *self = Self::Off;
        }
    }

    #[must_use]
    pub fn folder_for(&self, site: &str) -> Option<PathBuf> {
        match self {
            Self::On { folder, site: held } if same_site(held, site) => Some(folder.clone()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OwedIndex {
    pub serial: u64,
    folder: PathBuf,
    site: String,
    rows: Vec<IssueRow>,
    ranks: Option<Vec<String>>,
    files_written: bool,
}

impl OwedIndex {
    #[must_use]
    pub fn new(serial: u64, folder: PathBuf, site: String, rows: Vec<IssueRow>) -> Self {
        let ranks = (rows.len() < 2).then(Vec::new);
        Self {
            serial,
            folder,
            site,
            rows,
            ranks,
            files_written: false,
        }
    }

    #[must_use]
    pub fn needs_ranks(&self) -> bool {
        self.ranks.is_none()
    }

    pub fn files_written(&mut self) {
        self.files_written = true;
    }

    pub fn ranked(&mut self, ranks: Vec<String>) {
        self.ranks = Some(ranks);
    }

    #[must_use]
    pub fn ready(&self) -> bool {
        self.files_written && self.ranks.is_some()
    }

    #[must_use]
    pub fn into_write(mut self) -> (u64, PathBuf, String, CopyFile) {
        let position: HashMap<String, usize> = self
            .ranks
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(at, key)| (key, at))
            .collect();
        self.rows
            .sort_by_key(|row| position.get(&row.key).copied().unwrap_or(usize::MAX));
        let index = index_file(&self.rows, &self.site);
        (self.serial, self.folder, self.site, index)
    }
}

#[must_use]
pub fn shown_path(folder: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => folder.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::row_with;

    #[test]
    fn a_path_under_home_is_shown_from_the_tilde_by_whole_components() {
        let home = Path::new("/home/ana");
        let shown = |folder: &str| shown_path(Path::new(folder), Some(home));

        assert_eq!(shown("/home/ana"), "~");
        assert_eq!(shown("/home/ana/my notes"), "~/my notes");
        assert_eq!(shown("/home/ana-notes"), "/home/ana-notes");
        assert_eq!(shown("/srv/x"), "/srv/x");
        assert_eq!(shown_path(Path::new("/srv/x"), None), "/srv/x");
    }

    #[test]
    fn an_index_waits_for_the_files_and_the_ranks_and_keeps_unranked_keys_last() {
        let rows = ["CASE-1", "CASE-2", "CASE-3"].map(|key| row_with(key, key, "To Do"));
        let mut owed = OwedIndex::new(7, "/notes".into(), "https://a.test".to_owned(), rows.into());
        assert!(owed.needs_ranks());
        assert!(!owed.ready());

        owed.ranked(vec!["CASE-3".to_owned(), "CASE-2".to_owned()]);
        assert!(!owed.ready());
        owed.files_written();
        assert!(owed.ready());

        let (serial, folder, _, index) = owed.into_write();
        assert_eq!(serial, 7);
        assert_eq!(folder, Path::new("/notes"));
        let keys: Vec<&str> = index
            .text
            .lines()
            .filter_map(|line| line.rsplit_once('(')?.1.split_once('/'))
            .map(|(key, _)| key)
            .collect();
        assert_eq!(keys, ["CASE-3", "CASE-2", "CASE-1"]);
    }

    #[test]
    fn an_answer_for_an_earlier_session_is_dropped() {
        let mut copy = KeptCopy::Off;
        assert!(copy.press(1));
        assert!(!copy.press(1));

        assert_eq!(copy.picked(Some(2), Some("/notes".into())), Picked::Dropped);
        assert_eq!(copy, KeptCopy::Off);
    }
}
