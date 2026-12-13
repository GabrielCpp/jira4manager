#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::TestAppContext;
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};
use support::{TOKEN, Ui, assert_no_token, open_with_failing_browser};
use tracing_subscriber::fmt::MakeWriter;

mod support;

#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl Write for Logs {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Logs {
    type Writer = Logs;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn captured_logs() -> Logs {
    let logs = Logs::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(logs.clone())
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    logs
}

#[gpui::test]
fn the_token_appears_in_no_label_address_or_log_line(cx: &mut TestAppContext) {
    let logs = captured_logs();
    let fake = FakeJira::mockup_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let failures: [Option<JiraError>; 5] = [
        None,
        Some(JiraError::Status {
            code: 404,
            messages: vec!["Issue does not exist.".into()],
            fields: Vec::new(),
        }),
        Some(JiraError::Status {
            code: 500,
            messages: Vec::new(),
            fields: Vec::new(),
        }),
        Some(JiraError::Unreachable),
        Some(JiraError::rate_limited(None)),
    ];
    for failure in failures {
        let failed = failure.is_some();
        if let Some(error) = failure {
            fake.fail_next(Call::ReadIssue, error);
        }
        ui.open_issue("CASE-3");
        assert_eq!(ui.has("pane-error"), failed);
        assert_no_token(&mut ui);
        ui.click("pane-close");
        ui.open_issue("CASE-4");
        ui.click("pane-close");
    }
    ui.open_issue("CASE-3");
    ui.click("pane-open-in-browser");
    open_with_failing_browser(&mut ui);
    assert_no_token(&mut ui);
    for url in ui.opened_urls() {
        assert!(!url.contains(TOKEN));
    }
    let written =
        String::from_utf8_lossy(&logs.0.lock().unwrap_or_else(PoisonError::into_inner)).to_string();
    assert_ne!(written, "");
    assert!(!written.contains(TOKEN));
}
