use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenFailed;

impl fmt::Display for OpenFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no browser could be opened")
    }
}

impl std::error::Error for OpenFailed {}

pub trait Opener: Send + Sync {
    fn open(&self, url: &str) -> Result<(), OpenFailed>;
}

pub struct SystemOpener;

impl Opener for SystemOpener {
    fn open(&self, url: &str) -> Result<(), OpenFailed> {
        open::that_detached(url).map_err(|error| {
            tracing::debug!(%error, "the system opener failed");
            OpenFailed
        })
    }
}
