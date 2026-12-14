use j4m_core::Intent;
use std::time::Duration;

use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::{ListEnd, ListId};
use j4m_core::test_support::{CoreHarness, NO_ANSWER, board_end};

use jira_api::local_jira::Call;

use super::{MILLI, assert_waits, just_under};

pub fn end_of(harness: &CoreHarness) -> Option<ListEnd> {
    board_end(harness).map(|view| view.end)
}

pub fn board_more(rows: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(rows),
        name: copy::load_more_in(ListPlace::Board, rows),
        busy: false,
    }
}

pub fn board_page_failed(rows: usize) -> ListEnd {
    ListEnd::PageFailed {
        line: copy::page_failed_line(rows),
        name: copy::try_again_in(ListPlace::Board, rows),
    }
}

pub fn load_more(harness: &CoreHarness) {
    harness.send(Intent::LoadMore {
        list: ListId::Board,
    });
}

pub fn whole(harness: &CoreHarness) {
    harness.settle_until(|_| end_of(harness).is_none());
    harness.settle();
}

pub fn first_page_gives_up(harness: &CoreHarness) {
    harness.advance(just_under(NO_ANSWER));
    assert_eq!(end_of(harness), Some(ListEnd::Loading));
    harness.advance(MILLI);
    harness.settle_until(|_| end_of(harness) == Some(board_page_failed(0)));
}

pub fn rate_limited_page_fails(
    harness: &CoreHarness,
    call: Call,
    still_reading: impl Fn(&CoreHarness),
) {
    for sent in 2..5 {
        assert_waits(harness, call, 1, sent, &still_reading);
    }
    harness.settle_until(|_| end_of(harness) == Some(board_page_failed(100)));
    harness.advance(Duration::from_secs(60));
}
