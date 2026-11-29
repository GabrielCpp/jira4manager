mod board;
mod clock;
mod content;
mod create;
mod epics;
mod harness;
mod issues;
mod navigate;
mod stores;

pub use board::{
    NO_ANSWER, await_sent, board_card, board_columns, board_content, board_failure, board_line,
    board_line_of, board_loaded, board_named, board_of, board_open, board_ready, board_sync,
    board_view, capped_board, card_keys, choice_of, choose_board, column_counts, column_keys,
    column_status_id, drawn_card, drawn_columns, edit_issue_record, empty_line, named_columns,
    open_board_card, picker_of, retry_board, sent_calls, sent_details, show_board, status_clause,
};
pub use clock::{GatedClock, ManualClock};
pub use content::content_blocks;
pub use create::epic_request;
pub use epics::{epics_open, project_open};
pub use harness::{CoreHarness, FakeConnector, HarnessBuilder, start_core};
pub use issues::{jira_with_open_issues, labelled_world, open_issue_order, requests_of, searches};
pub use navigate::navigation_open;
pub use stores::{
    FakeCredentialStore, KeychainMode, MemoryConfig, StoreCall, StoreHold, StoreOp,
    arranged_stores, remembered_boards,
};

pub const TEST_SITE: &str = "https://acme-labs.atlassian.net";
pub const TEST_EMAIL: &str = "ana.ruiz@acme-labs.test";
pub const TEST_TOKEN: &str = "fake-jira-token";
