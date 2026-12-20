#![allow(dead_code)]

use accesskit::Live;
use gpui::{Role, TestAppContext};
use jira_api::local_jira::FakeJira;
use jira_api::scenario::large_epics;

use j4m_app::views::settings::SWITCH_ID;
use j4m_app::views::sidebar::SETTINGS_ID;

use super::Ui;

pub const NOTES: &str = "/home/ana/notes/jira";
pub const OTHER: &str = "/home/ana/work/copy";
pub use j4m_app::views::shell::COPY_DELETE_BANNER_ID as BANNER;

pub fn signed_in(cx: &mut TestAppContext) -> Ui<'_> {
    let fake = FakeJira::mockup_world();
    large_epics(&fake, "CASE", 3, 2);
    Ui::signed_in_with(cx, &fake)
}

pub fn answer(ui: &mut Ui<'_>, folder: Option<&str>) {
    ui.rig.picker.answer(folder);
    ui.cx.run_until_parked();
    ui.settle();
}

pub fn turn_on(ui: &mut Ui<'_>, folder: &str) {
    ui.click(SETTINGS_ID);
    ui.click(SWITCH_ID);
    answer(ui, Some(folder));
    assert_eq!(ui.node(SWITCH_ID).toggled, Some(true));
}

pub fn assert_delete_banner(ui: &mut Ui<'_>, live: Option<Live>, text: &str) {
    let banner = ui.node(BANNER);
    assert_eq!(banner.role, Role::Alert);
    assert_eq!(banner.live, live);
    assert!(banner.focus.is_none());
    assert!(banner.handler.is_none());
    assert_eq!(banner.label, text);
}
