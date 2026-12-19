use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyFile {
    pub path: String,
    pub text: String,
    pub issue: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Accepted,
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrote {
    Written,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CopyError {
    #[error("{path} cannot be written: {reason}")]
    Unwritable { path: String, reason: String },
}

pub trait CopyFolder: Send + Sync {
    fn canonical(&self, folder: &Path) -> PathBuf {
        folder.to_path_buf()
    }
    fn same_folder(&self, current: &Path, candidate: &Path) -> bool {
        current == candidate || self.canonical(current) == self.canonical(candidate)
    }
    fn judge(&self, folder: &Path, site: &str) -> Verdict;
    fn write(&self, folder: &Path, site: &str, files: &[CopyFile])
    -> Vec<Result<Wrote, CopyError>>;
    fn delete_copy(&self, folder: &Path, site: &str, keep: Option<&Path>) -> usize;
    fn home(&self) -> Option<PathBuf>;
}
