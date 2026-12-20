#![allow(clippy::unwrap_used)]

use std::process::Command;

use j4m_app::opener::{OpenFailed, launch};

fn shell(script: &str) -> Command {
    #[cfg(windows)]
    let mut command = Command::new("cmd");
    #[cfg(windows)]
    command.args(["/C", script]);
    #[cfg(not(windows))]
    let mut command = Command::new("sh");
    #[cfg(not(windows))]
    command.args(["-c", script]);
    command
}

#[test]
fn a_launcher_that_exits_nonzero_is_a_failed_open() {
    assert_eq!(launch(vec![shell("exit 3")]), Err(OpenFailed));
}

#[test]
fn a_launcher_that_cannot_start_is_a_failed_open() {
    let missing = Command::new("/nonexistent/j4m-launcher");
    assert_eq!(launch(vec![missing]), Err(OpenFailed));
}

#[test]
fn no_launcher_at_all_is_a_failed_open() {
    assert_eq!(launch(Vec::new()), Err(OpenFailed));
}

#[test]
fn a_launcher_that_exits_zero_opens() {
    assert_eq!(launch(vec![shell("exit 0")]), Ok(()));
}

#[test]
fn the_next_launcher_is_tried_after_one_fails() {
    assert_eq!(launch(vec![shell("exit 3"), shell("exit 0")]), Ok(()));
}
