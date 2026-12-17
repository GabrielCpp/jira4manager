#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Command, Stdio};

#[test]
fn a_fake_asked_for_port_zero_says_which_port_it_took() {
    let mut fake = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["fake-jira", "--port", "0"])
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(fake.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();

    let address = line.trim().strip_prefix("fake-jira listening on ");
    let reached = address.map(TcpStream::connect);
    fake.kill().unwrap();
    fake.wait().unwrap();

    assert!(matches!(reached, Some(Ok(_))), "{line}");
}
