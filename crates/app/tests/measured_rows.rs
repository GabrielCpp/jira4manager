#![allow(clippy::unwrap_used)]

mod support;

use gpui::TestAppContext;
use jira_api::local_jira::FakeJira;
use jira_api::scenario::with_open_issues;
use support::Ui;

#[gpui::test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "gpui records element bounds in debug builds only"
)]
fn a_row_measured_below_the_window_does_not_count_as_drawn(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    with_open_issues(&fake, "CASE1", 101);
    let mut ui: Ui<'_> = support::Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    ui.click("project-CASE1");
    for (width, height) in [(1600., 500.), (1500., 540.), (1400., 900.)] {
        ui.resize_with_no_extra_frame(width, height);

        let rows = ui.rows();

        assert!(rows.len() > 3, "{height}: {rows:?}");
        for key in rows {
            assert!(ui.shown(&format!("issue-{key}")), "{height}: {key}");
        }
    }
}
