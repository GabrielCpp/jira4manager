mod board;
mod clock;
mod content;
mod create;
mod epics;
mod harness;
mod issues;
mod log;
mod machine_time;
mod navigate;
mod stores;

pub use crate::state::issue_filter::IssueFilter;
pub use crate::state::kept_list::Extent;
pub use crate::state::search_text::SearchText;
pub use board::{
    NO_ANSWER, await_sent, backlog_failure, backlog_loaded, backlog_of, backlog_open,
    backlog_sections, backlog_view, board_card, board_columns, board_content, board_end,
    board_failure, board_line, board_line_of, board_loaded, board_named, board_of, board_open,
    board_ready, board_sync, board_view, card_keys, choice_of, choose_board, column_counts,
    column_keys, column_status_id, drawn_card, drawn_columns, drawn_section, edit_issue_record,
    empty_line, kanban_backlog, kanban_keys, kanban_keys_of, kanban_of, named_columns,
    no_match_line, open_board_card, picker_of, retry_board, section_keys, sections_of, sent_calls,
    sent_details, show_backlog, show_board, show_tab, status_clause, tab_label, tab_strip, tabs_of,
    toggle_of,
};
pub use clock::{GatedClock, ManualClock};
pub use content::content_blocks;
pub use create::epic_request;
pub use epics::{epics_listed, epics_open, project_open};
pub use harness::{
    CoreHarness, FakeConnector, HarnessBuilder, expect_pick_serial, settle_core, start_core,
};
pub use issues::{
    jira_with_open_issues, labelled_world, move_to_review, open_issue_order, requests_of, searches,
};
pub use log::{LogBuffer, with_captured_log};
pub use machine_time::{MachineTime, budget_guard};
pub use navigate::navigation_open;
pub use stores::{
    FakeCredentialStore, KeychainMode, MemoryConfig, MemoryCopyFolder, StoreCall, StoreHold,
    StoreOp, TEST_HOME, arranged_stores, remembered_boards,
};

pub const TEST_SITE: &str = "https://acme-labs.atlassian.net";
pub const TEST_EMAIL: &str = "ana.ruiz@acme-labs.test";
pub const TEST_TOKEN: &str = "fake-jira-token";

pub const WAIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

pub fn wait_until(what: &str, reached: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + WAIT_TIMEOUT;
    while !reached() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[must_use]
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "non-string panic".to_owned()
    }
}
