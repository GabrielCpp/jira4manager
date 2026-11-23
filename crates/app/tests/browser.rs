#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::Duration;

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::fake::{Call, FakeJira};
use support::{TOKEN, Ui};
use tracing_subscriber::fmt::MakeWriter;

mod support;

const CASE_3_URL: &str = "https://acme-labs.atlassian.net/browse/CASE-3";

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
    static INIT: Once = Once::new();
    static LOGS: Mutex<Option<Logs>> = Mutex::new(None);
    INIT.call_once(|| {
        let logs = Logs::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(logs.clone())
            .finish();
        let _ = tracing::subscriber::set_global_default(subscriber);
        *LOGS.lock().unwrap_or_else(PoisonError::into_inner) = Some(logs);
    });
    LOGS.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap()
}

fn open_with_failing_browser(ui: &mut Ui<'_>) {
    ui.rig.opener.refuse(true);
    ui.tab_to("pane-open-in-browser");
    ui.activate("space");
    ui.settle();
}

fn assert_labels_hold_no_token(ui: &mut Ui<'_>) {
    for node in ui.nodes() {
        assert!(!node.label.contains(TOKEN), "{}", node.id);
        assert!(!node.tooltip.clone().unwrap_or_default().contains(TOKEN));
    }
}

fn pane_key(ui: &mut Ui<'_>) -> Option<String> {
    ui.find("issue-pane")
        .and_then(|node| node.label.split(' ').next_back().map(str::to_string))
}

#[gpui::test]
fn open_in_browser_hands_the_opener_the_browse_address_once_and_keeps_the_pane(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    ui.click("pane-open-in-browser");
    assert_eq!(ui.opened_urls(), [CASE_3_URL]);
    assert_eq!(pane_key(&mut ui).as_deref(), Some("CASE-3"));
    assert!(!ui.has("message-dismiss"));
}

#[gpui::test]
fn space_on_the_focused_open_button_opens_once_and_enter_on_close_closes_for_good(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    ui.tab_to("pane-open-in-browser");
    ui.activate("space");
    assert_eq!(ui.opened_urls(), [CASE_3_URL]);
    assert!(ui.has("issue-pane"));
    ui.tab_to("pane-close");
    ui.activate("enter");
    assert!(!ui.has("issue-pane"));
    ui.settle();
    assert!(!ui.has("issue-pane"));
    assert_eq!(ui.opened_urls().len(), 1);
}

#[gpui::test]
fn a_browser_that_cannot_open_shows_a_toast_for_four_seconds(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    open_with_failing_browser(&mut ui);
    assert_eq!(ui.opened_urls(), Vec::<String>::new());
    assert_eq!(ui.label("message"), copy::browser_failed(CASE_3_URL));
    assert!(ui.has("message-dismiss"));
    assert!(!ui.has("message-open-in-browser"));
    assert!(ui.has("issue-pane"));
    ui.tab_to("message-dismiss");
    ui.advance(Duration::from_millis(3900));
    assert!(ui.has("message-dismiss"));
    ui.advance(Duration::from_millis(100));
    assert!(!ui.has("message-dismiss"));
    assert!(ui.has("issue-pane"));
}

#[gpui::test]
fn dismiss_clears_the_toast_and_a_second_failure_restarts_the_four_seconds(
    cx: &mut TestAppContext,
) {
    let mut ui = Ui::signed_in(cx);
    ui.open_issue("CASE-3");
    open_with_failing_browser(&mut ui);
    ui.tab_to("message-dismiss");
    ui.activate("enter");
    assert!(!ui.has("message-dismiss"));
    open_with_failing_browser(&mut ui);
    ui.advance(Duration::from_secs(3));
    assert!(ui.has("message-dismiss"));
    ui.open_issue("CASE-4");
    open_with_failing_browser(&mut ui);
    assert_eq!(
        ui.label("message"),
        copy::browser_failed("https://acme-labs.atlassian.net/browse/CASE-4")
    );
    ui.advance(Duration::from_millis(3900));
    assert!(ui.has("message-dismiss"));
    ui.advance(Duration::from_millis(100));
    assert!(!ui.has("message-dismiss"));
}

#[gpui::test]
fn the_keys_keep_working_after_every_pane_and_toast_button(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    let rows = ui.rows();
    assert!(rows.len() >= 6);
    ui.open_issue(&rows[0]);

    ui.tab_to("pane-close");
    ui.activate("enter");
    ui.press("j");
    assert_eq!(ui.selected_rows(), [rows[1].clone()]);

    ui.press("enter");
    ui.tab_to("pane-open-in-browser");
    ui.activate("space");
    ui.press("j");
    assert_eq!(ui.selected_rows(), [rows[2].clone()]);

    ui.rig.jira.refuse_next_on(Call::ReadIssue, &rows[3], 404);
    ui.press("j");
    assert!(ui.has("pane-error"));
    ui.tab_to("pane-retry");
    ui.activate("enter");
    assert!(ui.has("pane-title"));
    ui.press("j");
    assert_eq!(ui.selected_rows(), [rows[4].clone()]);

    open_with_failing_browser(&mut ui);
    ui.tab_to("message-dismiss");
    ui.activate("enter");
    assert!(!ui.has("message-dismiss"));
    ui.press("j");
    assert_eq!(ui.selected_rows(), [rows[5].clone()]);
}

#[gpui::test]
fn every_pane_and_toast_control_has_a_role_a_label_and_a_unique_id(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);
    ui.rig.jira.refuse_next_on(Call::ReadIssue, "CASE-3", 404);
    ui.open_issue("CASE-3");
    open_with_failing_browser(&mut ui);
    assert!(ui.label("issue-pane").contains("CASE-3"));
    for id in [
        "pane-close",
        "pane-open-in-browser",
        "pane-retry",
        "message-dismiss",
    ] {
        let node = ui.node(id);
        assert_eq!(node.role, Role::Button, "{id}");
        assert!(!node.label.is_empty(), "{id}");
    }
    let ids: Vec<String> = ui.nodes().into_iter().map(|node| node.id).collect();
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), ids.len());
    for id in ["pane-retry", "pane-close", "message-dismiss"] {
        ui.tab_to(id);
    }
    ui.tab_to("pane-retry");
    ui.activate("space");
    assert!(ui.has("pane-title"));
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
        Some(JiraError::RateLimited { retry_after: None }),
    ];
    for failure in failures {
        let failed = failure.is_some();
        if let Some(error) = failure {
            fake.fail_next(Call::ReadIssue, error);
        }
        ui.open_issue("CASE-3");
        assert_eq!(ui.has("pane-error"), failed);
        assert_labels_hold_no_token(&mut ui);
        ui.click("pane-close");
        ui.open_issue("CASE-4");
        ui.click("pane-close");
    }
    ui.open_issue("CASE-3");
    ui.click("pane-open-in-browser");
    open_with_failing_browser(&mut ui);
    assert_labels_hold_no_token(&mut ui);
    for url in ui.opened_urls() {
        assert!(!url.contains(TOKEN));
    }
    let written =
        String::from_utf8_lossy(&logs.0.lock().unwrap_or_else(PoisonError::into_inner)).to_string();
    assert_ne!(written, "");
    assert!(!written.contains(TOKEN));
}
