use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyFile {
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Accepted,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CopyError {
    #[error("{path} holds something the app did not write")]
    NotOurs { path: String },
    #[error("{path} cannot be written: {reason}")]
    Unwritable { path: String, reason: String },
}

pub trait CopyFolder: Send + Sync {
    fn judge(&self, folder: &Path, site: &str) -> Verdict;
    fn write(&self, folder: &Path, site: &str, files: &[CopyFile]) -> Result<(), CopyError>;
    fn home(&self) -> Option<PathBuf>;
}
