#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::Intent;
use j4m_core::snapshot::{BoardTab, EpicsContent, MainView, SettingsTarget, ViewKind};
use j4m_core::test_support::{CoreHarness, epics_listed, epics_open, project_open};
use jira_api::local_jira::{Call, FakeJira};

use support::epics::{choose_epic, show};
use support::settings::{copy_world, open_settings, picks, settings_pane};
use support::{main_view, select_project};

fn first_epic(harness: &CoreHarness) -> String {
    harness.settle_until(|snapshot| epics_listed(snapshot) > 0);
    harness.settle();
    let Some(epics) = main_view(harness).epics else {
        panic!("the Epics view is not shown");
    };
    let EpicsContent::Groups { groups, .. } = epics.content else {
        panic!("no epic is listed");
    };
    groups[0].rows[0].key.clone()
}

fn closed_without_a_return(main: &MainView) {
    assert_eq!(main.settings, None);
    assert_eq!(main.settings_return, 0);
}

#[test]
fn settings_takes_the_place_of_an_open_epic_and_close_leaves_it_closed() {
    let fake = copy_world();
    let harness = epics_open(&fake, "CASE");
    let epic = first_epic(&harness);
    choose_epic(&harness, &epic);
    assert_ne!(main_view(&harness).pane, None);

    open_settings(&harness);

    let shown = main_view(&harness);
    assert_eq!(shown.pane, None);
    assert_eq!(shown.nav, None);
    let pane = shown.settings.unwrap();
    assert_eq!(pane.focus.target, SettingsTarget::Keep);
    harness.send(Intent::ChooseFolder);
    harness.send(Intent::FolderPicked {
        serial: harness.pick_serial(),
        folder: None,
    });
    let answered = settings_pane(&harness).unwrap().focus;
    open_settings(&harness);
    let again = settings_pane(&harness).unwrap().focus;
    assert_eq!(again.target, SettingsTarget::Keep);
    assert!(
        again.serial > answered.serial,
        "a second press asks for focus"
    );

    harness.send(Intent::CloseSettings);

    let after = main_view(&harness);
    assert_eq!(after.settings, None);
    assert_eq!(after.settings_return, 1);
    assert_eq!(after.pane, None);
}

#[test]
fn opening_an_epic_or_leaving_the_view_closes_settings_and_returns_no_focus() {
    let fake = copy_world();
    let harness = epics_open(&fake, "CASE");
    let epic = first_epic(&harness);
    open_settings(&harness);
    choose_epic(&harness, &epic);
    closed_without_a_return(&main_view(&harness));

    open_settings(&harness);
    show(&harness, ViewKind::Epics);
    assert_ne!(
        settings_pane(&harness),
        None,
        "the current view is not left"
    );
    show(&harness, ViewKind::Board);
    closed_without_a_return(&main_view(&harness));

    open_settings(&harness);
    select_project(&harness, "CASE1");
    closed_without_a_return(&main_view(&harness));
}

#[test]
fn a_switch_of_board_tab_closes_settings() {
    let fake = FakeJira::mockup_world();
    let harness = project_open(&fake, "CASE1");
    show(&harness, ViewKind::Board);
    open_settings(&harness);

    harness.send(Intent::Board(j4m_core::snapshot::BoardIntent::ShowTab {
        tab: BoardTab::Backlog,
    }));

    closed_without_a_return(&main_view(&harness));
}

#[test]
fn settings_opened_while_the_projects_load_stays_open_when_they_arrive() {
    let fake = FakeJira::mockup_world();
    let held = fake.hold(Call::Projects);
    let harness = CoreHarness::builder().jira(fake.clone()).start();
    harness.sign_in();
    open_settings(&harness);
    assert_ne!(settings_pane(&harness), None);

    held.release();
    harness.settle_until(|snapshot| format!("{snapshot:?}").contains("Loaded"));
    harness.settle();

    assert_ne!(settings_pane(&harness), None);
}

#[test]
fn a_sign_out_drops_the_pane_and_a_press_without_it_asks_for_nothing() {
    let fake = FakeJira::mockup_world();
    let harness = project_open(&fake, "CASE");
    harness.send(Intent::PressKeepCopy);
    assert_eq!(picks(&harness), 0);
    open_settings(&harness);

    harness.send(Intent::SignOut);
    harness.sign_in();

    assert_eq!(settings_pane(&harness), None);
}
