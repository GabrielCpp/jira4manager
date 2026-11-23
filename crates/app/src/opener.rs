use std::fmt;
use std::process::{Command, Stdio};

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
        launch(open::commands(url))
    }
}

pub fn launch(commands: Vec<Command>) -> Result<(), OpenFailed> {
    for mut command in commands {
        let outcome = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match outcome {
            Ok(status) if status.success() => return Ok(()),
            Ok(status) => tracing::debug!(%status, "a launcher exited with a failure"),
            Err(error) => tracing::debug!(%error, "a launcher could not start"),
        }
    }
    Err(OpenFailed)
}
