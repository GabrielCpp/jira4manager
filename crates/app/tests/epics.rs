#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::fake::scenarios;
use jira_api::fake::world::MANAGER_ID;
use jira_api::fake::{Call, FakeJira};
use support::{Setup, Ui, none, some};

use support::epics::{case_world, focus_is, row};

mod support;

fn pane_label(ui: &mut Ui<'_>) -> String {
    ui.label("epic-pane")
}

fn open_epic(ui: &mut Ui<'_>, key: &str) {
    ui.click(&row(key));
    assert_eq!(pane_label(ui), format!("{} {key}", strings::EPIC_PANE));
}

fn assert_named(ui: &mut Ui<'_>) {
    ui.assert_unique_ids();
    for node in ui.nodes() {
        assert_ne!(node.label.trim(), "", "{} has no label", node.id);
        assert_ne!(node.role, Role::Unknown, "{} has no role", node.id);
    }
}

#[gpui::test]
fn a_group_header_collapses_by_click_and_by_enter(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let before = ui.epic_rows();
    let group = ui.epic_groups()[0].clone();
    assert!(ui.label(&group).ends_with(strings::EXPANDED));

    ui.click(&group);

    assert!(ui.label(&group).ends_with(strings::COLLAPSED));
    assert!(ui.epic_rows().len() < before.len());

    ui.tab_to(&group);
    ui.activate("enter");

    assert!(ui.label(&group).ends_with(strings::EXPANDED));
    assert_eq!(ui.epic_rows(), before);
    none(ui.find("epic-pane"));
}

#[gpui::test]
fn a_row_shows_the_epics_fields(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let key = epics.with_children.clone();
    fake.with_world(|world| {
        world.issue_mut(&key).unwrap().assignee = Some(MANAGER_ID.to_owned());
    });
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let id = row(&key);

    assert_eq!(ui.label(&id), format!("{key} Intake form v3 In Progress"));
    assert_eq!(ui.label(&format!("{id}-status")), "In Progress");
    assert_eq!(
        ui.label(&format!("{id}-progress")),
        copy::progress_label(1, 1, 3)
    );
    assert_eq!(ui.label(&format!("{id}-progress-text")), "1 of 3");
    assert_eq!(
        ui.node(&format!("{id}-assignee")).tooltip.as_deref(),
        Some("Ana Ruiz")
    );
    assert_ne!(ui.label(&format!("{id}-age")), "");
    assert_eq!(
        ui.label(&format!("{}-assignee", row(&epics.childless))),
        copy::UNASSIGNED
    );
    assert_eq!(
        ui.label(&format!("{}-progress", row(&epics.childless))),
        copy::NO_ISSUES
    );
    let track = ui.bounds(&format!("{id}-progress-track"));
    let done = ui.bounds(&format!("{id}-progress-done"));
    let doing = ui.bounds(&format!("{id}-progress-in-progress"));
    let third = track.size.width / 3.;
    assert!(
        (done.size.width - third).abs() <= gpui::px(1.5),
        "{done:?} {track:?}"
    );
    assert!(
        (doing.size.width - third).abs() <= gpui::px(1.5),
        "{doing:?} {track:?}"
    );
    assert!(doing.left() >= done.right() - gpui::px(0.5));
    let childless = ui.bounds(&format!("{}-progress-track", row(&epics.childless)));
    assert_eq!(childless.size.width, track.size.width);
}

#[gpui::test]
fn the_keys_move_the_selection_and_enter_or_a_click_opens(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let rows = ui.epic_rows();
    none(ui.selected_epics());

    for (key, expected) in [
        ("j", 0),
        ("j", 1),
        ("down", 2),
        ("k", 1),
        ("up", 0),
        ("down", 1),
    ] {
        ui.press(key);
        assert_eq!(ui.selected_epics(), [rows[expected].clone()], "{key}");
    }
    none(ui.find("epic-pane"));

    ui.press("enter");

    assert_eq!(
        pane_label(&mut ui),
        format!("{} {}", strings::EPIC_PANE, rows[1])
    );

    open_epic(&mut ui, &rows[3]);
    assert_eq!(ui.selected_epics(), [rows[3].clone()]);
}

#[gpui::test]
fn the_toolbar_holds_the_toggle_and_the_count_under_the_top_bar(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    let toolbar: Vec<String> = ui
        .within("epics")
        .into_iter()
        .map(|node| node.id)
        .take_while(|id| id != "epic-list")
        .collect();
    assert_eq!(toolbar, ["epics-show-done", "epics-count"]);
    let new_epic = ui.bounds("epics-new-epic");
    assert!(new_epic.bottom() <= ui.bounds("epics-show-done").top());
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("issues-")),
    );
    assert_eq!(ui.node("epics-show-done").role, Role::Switch);
    assert_eq!(ui.label("epics-count"), "5 epics");

    ui.click("epics-show-done");

    assert!(ui.node("epics-show-done").selected);
    assert_eq!(ui.label("epics-show-done"), copy::SHOWING_DONE_EPICS);
    assert_eq!(ui.label("epics-count"), "7 epics");

    ui.click("epics-show-done");

    assert_eq!(ui.label("epics-count"), "5 epics");
}

#[gpui::test]
fn one_epic_is_counted_in_the_singular(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::open_epics(&fake, "CASE", 1);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    assert_eq!(ui.label("epics-count"), "1 epic");
}

#[gpui::test]
fn the_issues_keys_do_nothing_in_the_epics_view(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    for key in ["/", "s", "a", "p", "e", "l"] {
        ui.press(key);
    }

    none(ui.find("create-dialog"));
    none(ui.ids_labelled(copy::NEW_ISSUE));
    some(ui.epic_rows());
}

#[gpui::test]
fn progress_loads_behind_the_list_and_the_window_takes_keys(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let held = fake.hold(Call::SearchProgress);

    ui.show_epics("CASE");

    let progress = format!("{}-progress", row(&epics.with_children));
    assert_eq!(ui.label(&progress), copy::PROGRESS_LOADING);
    none(ui.find(&format!("{progress}-text")));
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    ui.press("j");
    some(ui.selected_epics());

    held.release();
    ui.settle();

    assert_eq!(ui.label(&progress), copy::progress_label(1, 1, 3));
    assert_eq!(ui.label("refresh-status"), copy::UPDATED_JUST_NOW);
}

#[gpui::test]
fn a_failed_progress_query_is_named_and_try_again_counts(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    fake.refuse_next(Call::SearchProgress, 503);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let progress = format!("{}-progress", row(&epics.with_children));
    assert_eq!(ui.label(&progress), copy::PROGRESS_UNAVAILABLE);
    let banner = ui.node("epics-progress-error");
    assert_eq!(banner.role, Role::Alert);
    assert!(banner.label.contains("503"), "{}", banner.label);
    assert_named(&mut ui);

    ui.tab_to("epics-progress-retry");
    ui.activate("enter");

    assert_eq!(ui.label(&progress), copy::progress_label(1, 1, 3));
    none(ui.find("epics-progress-error"));
    focus_is(&mut ui, "epic-list");
}

#[gpui::test]
fn choosing_an_epic_opens_and_replaces_the_pane(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    open_epic(&mut ui, &epics.with_children);
    assert_eq!(ui.label("epic-summary"), "Intake form v3");
    assert_eq!(ui.label("epic-description-empty"), copy::NO_DESCRIPTION);
    assert!(ui.label("epic-crumb").ends_with(&epics.with_children));
    for child in &epics.children {
        let node = ui.node(&format!("epic-child-{child}"));
        assert_eq!(node.role, Role::Button);
        assert_eq!(node.label, copy::open_child_label(child), "{}", node.label);
        assert!(node.handler.is_some());
    }
    assert_eq!(
        ui.label("epic-children-progress"),
        copy::progress_label(1, 1, 3)
    );
    assert_eq!(ui.label("epic-children-progress-text"), "1 of 3");

    open_epic(&mut ui, &epics.childless);

    assert_eq!(ui.label("epic-summary"), "Attachments");
    assert_eq!(ui.label("epic-children-empty"), copy::NO_CHILDREN);
    assert_eq!(ui.label("header-view"), copy::EPICS);
    none(ui.find("issue-pane"));
    none(ui.find("pane-open-in-browser"));
}

#[gpui::test]
fn closing_the_pane_keeps_the_selection_and_focuses_its_row(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let key = epics.to_do.clone();

    open_epic(&mut ui, &key);
    ui.press("escape");

    none(ui.find("epic-pane"));
    assert_eq!(ui.selected_epics(), std::slice::from_ref(&key));
    assert_eq!(ui.current_projects(), ["CASE"]);
    focus_is(&mut ui, &row(&key));

    open_epic(&mut ui, &key);
    ui.tab_to("epic-pane-close");
    ui.activate("enter");

    none(ui.find("epic-pane"));
    assert_eq!(ui.selected_epics(), std::slice::from_ref(&key));
    focus_is(&mut ui, &row(&key));
}

#[gpui::test]
fn the_children_section_loads_with_no_bar_and_no_empty_text(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let held = fake.hold(Call::SearchChildren);

    open_epic(&mut ui, &epics.with_children);

    assert_eq!(ui.label("epic-children-loading"), strings::LOADING_CHILDREN);
    assert_eq!(ui.label("epic-summary"), "Intake form v3");
    assert!(ui.has("epic-description-empty"));
    none(ui.find("epic-children-progress"));
    none(ui.find("epic-children-empty"));
    assert_named(&mut ui);

    held.release();
    ui.settle();

    none(ui.find("epic-children-loading"));
    assert!(ui.has(&format!("epic-child-{}", epics.children[0])));
}

#[gpui::test]
fn a_failed_children_read_retries_and_focus_stays_in_the_pane(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    fake.refuse_next(Call::SearchChildren, 503);
    open_epic(&mut ui, &epics.with_children);
    let error = ui.node("epic-children-error");
    assert!(
        error.label.starts_with(copy::CHILDREN_FAILED),
        "{}",
        error.label
    );
    assert!(error.label.contains("503"), "{}", error.label);
    assert_named(&mut ui);

    ui.tab_to("epic-children-retry");
    ui.activate("enter");

    some(ui.find(&format!("epic-child-{}", epics.children[0])));
    focus_is(&mut ui, "epic-pane");
}

#[gpui::test]
fn a_failed_epic_read_offers_try_again(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    fake.refuse_next(Call::ReadIssue, 503);
    open_epic(&mut ui, &epics.with_children);
    assert_eq!(ui.node("epic-pane-error").role, Role::Alert);
    assert_named(&mut ui);

    ui.click("epic-pane-retry");

    none(ui.find("epic-pane-error"));
    assert!(ui.has("epic-description-empty"));
}

#[gpui::test]
fn the_first_load_shows_a_loading_state_and_no_count(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let held = fake.hold(Call::SearchEpicRows);

    ui.show_epics("CASE");

    assert_eq!(ui.label("epics-loading"), strings::LOADING_EPICS);
    none(ui.find("epics-count"));
    none(ui.epic_rows());
    assert_named(&mut ui);

    held.release();
    ui.settle();

    none(ui.find("epics-loading"));
    assert_eq!(ui.epic_rows().len(), 5);
}

#[gpui::test]
fn show_done_loads_below_the_open_epics(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let open = ui.epic_rows();
    let held = fake.hold(Call::SearchDoneEpics);
    let progress = fake.hold(Call::SearchProgress);

    ui.click("epics-show-done");

    assert!(ui.node("epics-show-done").pending);
    assert_eq!(ui.label("epics-done-loading"), strings::LOADING_DONE_EPICS);
    assert_eq!(ui.epic_rows(), open);
    assert_named(&mut ui);

    held.release();
    ui.settle();

    none(ui.find("epics-done-loading"));
    assert!(!ui.node("epics-show-done").pending);
    for key in &epics.done {
        assert_eq!(
            ui.label(&format!("{}-progress", row(key))),
            copy::PROGRESS_LOADING
        );
    }
    progress.release();
}

#[gpui::test]
fn a_failed_done_read_shows_below_the_open_epics_and_retries(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    fake.refuse_next(Call::SearchDoneEpics, 503);

    ui.click("epics-show-done");

    let error = ui.node("epics-done-error");
    assert!(
        error.label.starts_with(copy::DONE_EPICS_FAILED),
        "{}",
        error.label
    );
    assert!(ui.node("epics-show-done").selected);
    assert_eq!(ui.epic_rows().len(), 5);
    assert_named(&mut ui);

    ui.click("epics-done-retry");

    none(ui.find("epics-done-error"));
    assert!(ui.has(&row(&epics.done[0])));
}

#[gpui::test]
fn the_empty_view_explains_epics_with_the_toggle_off_and_on(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.remove_project_issues("CASE"));
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    assert_eq!(
        ui.label("epics-empty"),
        copy::no_open_epics("Case Platform")
    );
    assert_eq!(ui.label("epics-empty-line"), copy::EPICS_EXPLAIN);
    assert_named(&mut ui);

    ui.click("epics-show-done");

    assert_eq!(ui.label("epics-empty"), copy::no_epics("Case Platform"));
}

#[gpui::test]
fn no_epic_type_is_said_and_no_empty_state_shows(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::no_epic_type(&fake, "CASE");
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    assert_eq!(ui.label("epics-no-type"), copy::NO_EPIC_TYPE);
    assert_eq!(ui.label("epics-no-type-line"), copy::NO_EPIC_TYPE_LINE);
    none(ui.find("epics-empty"));
    none(ui.find("epics-count"));
    assert_named(&mut ui);
}

#[gpui::test]
fn a_failed_epics_read_retries_into_the_list(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    fake.refuse_next(Call::SearchEpicRows, 503);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    assert!(ui.label("epics-error").starts_with(copy::EPICS_FAILED));
    assert!(ui.label("epics-error-line").contains("503"));
    assert_named(&mut ui);
    let held = fake.hold(Call::SearchEpicRows);

    ui.click("epics-retry");

    assert!(ui.has("epics-loading"));
    held.release();
    ui.settle();
    assert_eq!(ui.epic_rows().len(), 5);
}

#[gpui::test]
fn the_refresh_button_starts_a_refresh(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let refresh = ui.node("refresh");
    assert_eq!(refresh.role, Role::Button);
    assert_eq!(refresh.label, copy::REFRESH);
    assert_eq!(ui.node("refresh-status").role, Role::Status);
    fake.clear_requests();
    let held = fake.hold(Call::SearchEpicRows);

    ui.click("refresh");

    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
    assert_eq!(ui.epic_rows().len(), 5);
    held.release();
    ui.settle();
    assert_eq!(ui.rig.requests_of(Call::SearchEpicRows).len(), 1);
    assert_eq!(ui.label("refresh-status"), copy::UPDATED_JUST_NOW);
}

#[gpui::test]
fn a_failed_refresh_keeps_the_rows_and_says_so(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    fake.refuse_next(Call::SearchEpicRows, 503);

    ui.click("refresh");

    assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
    assert_eq!(ui.epic_rows().len(), 5);
    none(ui.find("epics-error"));
}

#[gpui::test]
fn a_narrow_top_bar_still_says_the_refresh_failed(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.resize(860., 800.);
    fake.refuse_next(Call::SearchEpicRows, 503);

    ui.click("refresh");

    assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
    let status = ui.bounds("refresh-status");
    let bar = ui.bounds("header");
    assert!(status.size.width > gpui::px(0.), "{status:?}");
    assert!(bar.contains(&status.center()), "{status:?} {bar:?}");
    assert!(status.right() <= ui.bounds("refresh").left(), "{status:?}");
}

#[gpui::test]
fn at_860_px_the_sidebar_hides_and_the_pane_fills_the_window(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let key = epics.with_children.clone();
    open_epic(&mut ui, &key);

    ui.resize(860., 800.);

    none(ui.within("sidebar"));
    none(ui.epic_rows());
    assert_eq!(ui.bounds("epic-pane").size.width, gpui::px(860.));
    assert_eq!(ui.label("epic-pane-back"), copy::BACK_TO_EPICS);
    assert_eq!(ui.node("epic-pane-back").role, Role::Button);
    some(ui.find("epic-children-progress"));
    some(ui.find("epic-children-progress-text"));
    assert_named(&mut ui);

    ui.click("epic-pane-back");

    assert!(ui.has("sidebar-menu"));
    assert_eq!(ui.label("sidebar-menu"), strings::PROJECTS);
    none(ui.within("sidebar"));
    none(ui.find("epics-count"));
    some(ui.find(&format!("{}-progress", row(&key))));
    none(ui.find(&format!("{}-progress-text", row(&key))));
    assert_eq!(ui.selected_epics(), std::slice::from_ref(&key));
    focus_is(&mut ui, &row(&key));

    ui.resize(861., 800.);

    some(ui.within("sidebar"));
    none(ui.find("sidebar-menu"));
    assert!(ui.has("epics-count"));
    assert!(ui.has(&format!("{}-progress-text", row(&key))));
    open_epic(&mut ui, &key);
    none(ui.find("epic-pane-back"));
    assert!(ui.has("epic-children-progress-text"));
    some(ui.epic_rows());
    assert!(ui.bounds("epic-pane").size.width < gpui::px(861.));
}

#[gpui::test]
fn the_child_issues_bar_keeps_the_rows_count_at_every_width(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.resize(1600., 800.);
    let counted = ui.label(&format!("{}-progress-text", row(&epics.with_children)));
    open_epic(&mut ui, &epics.with_children);

    for width in [390., 480., 700., 860., 861., 1100., 1600.] {
        ui.resize(width, 800.);
        assert_eq!(ui.label("epic-children-progress-text"), counted, "{width}");
        let pane = ui.bounds("epic-pane");
        for id in [
            "epic-children-progress-track",
            "epic-children-progress-text",
        ] {
            let drawn = ui.bounds(id);
            assert!(drawn.size.width > gpui::px(0.), "{id} at {width}");
            assert_inside(&mut ui, id, pane.left(), pane.right(), width);
        }
    }
}

#[gpui::test]
fn back_to_epics_returns_by_keyboard(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.resize(700., 800.);
    ui.press("j");
    ui.press("j");
    let chosen = ui.selected_epics();

    ui.press("enter");

    focus_is(&mut ui, "epic-pane");
    ui.tab_to("epic-pane-back");
    ui.activate("enter");

    none(ui.find("epic-pane"));
    assert_eq!(ui.selected_epics(), chosen);
    focus_is(&mut ui, &row(&chosen[0]));
}

#[gpui::test]
fn the_narrow_menu_shows_the_sidebar_until_a_choice_or_escape(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.resize(700., 800.);

    ui.click("sidebar-menu");

    some(ui.within("sidebar"));
    assert!(ui.node("sidebar-menu").selected);
    focus_is(&mut ui, "project-CASE-epics");
    assert_named(&mut ui);

    ui.press("escape");

    none(ui.within("sidebar"));
    focus_is(&mut ui, "sidebar-menu");

    ui.click("sidebar-menu");
    ui.click("project-OPS");

    none(ui.within("sidebar"));
    assert!(ui.label("header-project").ends_with("OPS"));
    assert_eq!(ui.label("header-view"), copy::EPICS);
}

#[gpui::test]
fn the_sidebar_entries_move_between_the_views_and_keep_the_filters(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Setup::new().jira(&fake).open(cx);
    ui.sign_in();
    assert!(ui.node("project-CASE-issues").selected);
    let issues = ui.rows();
    ui.press("/");
    ui.type_text("Safari");
    let filtered = ui.rows();
    assert!(filtered.len() < issues.len());

    ui.show_epics("CASE");

    assert!(ui.node("project-CASE-epics").selected);
    assert!(!ui.node("project-CASE-issues").selected);
    none(ui.find("issue-list"));
    none(ui.find("issues-new-issue"));

    ui.click("project-CASE-issues");

    assert_eq!(ui.rows(), filtered);
    assert_eq!(ui.filter_value(), "Safari");
    none(ui.find("epic-list"));
    none(ui.find("refresh"));
    none(ui.find("sidebar-menu"));
}

#[gpui::test]
fn the_issues_layout_is_unchanged_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in(cx);

    ui.resize(700., 800.);

    some(ui.within("sidebar"));
    none(ui.find("sidebar-menu"));
}

#[gpui::test]
fn every_list_and_pane_control_has_a_role_a_label_and_a_unique_id(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.click("epics-show-done");
    open_epic(&mut ui, &epics.with_children);

    assert_named(&mut ui);
    for (id, role) in [
        ("epics-show-done", Role::Switch),
        ("epic-list", Role::ListBox),
        ("epic-pane-close", Role::Button),
        ("epic-children", Role::Group),
        ("epic-summary", Role::Heading),
    ] {
        assert_eq!(ui.node(id).role, role, "{id}");
    }
}

#[gpui::test]
fn a_long_list_scrolls_the_selection_into_view_and_back_to_it(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::open_epics(&fake, "CASE", 60);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.resize(1000., 400.);
    for _ in 0..40 {
        ui.press("j");
    }
    let chosen = ui.selected_epics();
    some(&chosen);

    ui.press("enter");
    ui.resize(700., 400.);
    ui.press("escape");

    assert_eq!(ui.selected_epics(), chosen);
    focus_is(&mut ui, &row(&chosen[0]));

    ui.activate("enter");
    assert!(ui.has("epic-pane"));
    ui.resize(1000., 400.);
    ui.scroll_epics_to(0);
    none(ui.find(&row(&chosen[0])));
    ui.press("escape");

    none(ui.find("epic-pane"));
    focus_is(&mut ui, &row(&chosen[0]));
}

#[gpui::test]
fn an_open_pane_wraps_the_rows_only_when_the_list_is_squeezed(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let id = row(&epics.with_children);
    let wraps = |ui: &mut Ui<'_>| {
        let status = ui.bounds(&format!("{id}-status"));
        ui.bounds(&format!("{id}-summary")).top() >= status.bottom()
    };
    ui.resize(1200., 800.);
    assert!(!wraps(&mut ui));
    ui.click("epics-show-done");
    let natural = ["epics-show-done", "epics-new-epic", "epics-count"]
        .map(|id| (id, ui.bounds(id).size.width));

    open_epic(&mut ui, &epics.with_children);

    assert!(wraps(&mut ui));
    for width in [861., 1100., 1200.] {
        ui.resize(width, 800.);
        let pane = ui.bounds("epic-pane");
        for id in ["refresh", "refresh-status", "epics-new-epic", "epics-count"] {
            assert!(ui.bounds(id).right() <= pane.left(), "{id} at {width}");
        }
        for (id, wide) in natural {
            assert_eq!(ui.bounds(id).size.width, wide, "{id} at {width}");
        }
    }
    ui.resize(1600., 800.);
    assert!(!wraps(&mut ui));
}

fn assert_retry_inside(ui: &mut Ui<'_>, banner: &str, left: f32, right: gpui::Pixels, at: f32) {
    let retry = banner.replace("-error", "-retry");
    let (area, button) = (ui.bounds(banner), ui.bounds(&retry));
    assert!(
        area.left() >= gpui::px(left) && area.right() <= right,
        "{banner} at {at}: {area:?} outside {left}..{right:?}"
    );
    assert!(
        button.left() >= area.left() && button.right() <= area.right(),
        "{retry} at {at}: {button:?} outside {area:?}"
    );
    assert!(
        button.top() >= area.top() && button.bottom() <= area.bottom(),
        "{retry} at {at}: {button:?} outside {area:?}"
    );
}

#[gpui::test]
fn every_failure_banner_keeps_try_again_inside_the_list(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    fake.refuse_next(Call::SearchProgress, 503);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    fake.refuse_next(Call::SearchDoneEpics, 503);
    ui.click("epics-show-done");
    ui.resize(1600., 900.);
    let banners = ["epics-progress-error", "epics-done-error"];
    let natural = ["epics-progress-retry", "epics-done-retry"].map(|id| ui.bounds(id).size.width);

    let one_line = banners.map(|id| ui.bounds(id).size.height);
    ui.resize(390., 900.);
    for (banner, one_line) in banners.iter().zip(one_line) {
        let height = ui.bounds(banner).size.height;
        assert!(height > one_line, "{banner} text does not wrap: {height}");
    }

    for open in [false, true] {
        if open {
            ui.resize(1600., 900.);
            open_epic(&mut ui, &epics.with_children);
        }
        for width in [1600., 1100., 861., 860., 420., 390.] {
            if open && width <= 860. {
                continue;
            }
            ui.resize(width, 900.);
            let left = if width > 860. { 240. } else { 0. };
            let right = if open {
                ui.bounds("epic-pane").left()
            } else {
                gpui::px(width)
            };
            for (banner, natural) in banners.iter().zip(natural) {
                assert_retry_inside(&mut ui, banner, left, right, width);
                let retry = banner.replace("-error", "-retry");
                let drawn = ui.bounds(Box::leak(retry.into_boxed_str())).size.width;
                assert_eq!(drawn, natural, "{banner} at {width}");
            }
        }
    }
}

const LONG_MESSAGE: &str = "The value 'CASE' does not exist for the field 'project', or you \
do not have permission to see it. Ask the administrator of this Jira site to check the project \
key and the permission scheme.";

fn long_refusal() -> JiraError {
    JiraError::status(400, vec![LONG_MESSAGE.to_owned()])
}

fn assert_inside(ui: &mut Ui<'_>, id: &str, left: gpui::Pixels, right: gpui::Pixels, at: f32) {
    let drawn = ui.bounds(id);
    assert!(
        drawn.left() >= left && drawn.right() <= right,
        "{id} at {at}: {drawn:?} outside {left:?}..{right:?}"
    );
}

#[gpui::test]
fn a_long_jira_message_wraps_inside_the_epics_error(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    fake.fail_next(Call::SearchEpicRows, long_refusal());
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    assert_eq!(
        ui.label("epics-error-line"),
        format!("Jira answered with 400 Bad Request: {LONG_MESSAGE}")
    );
    ui.resize(1600., 900.);
    let wide = ui.bounds("epics-error-line").size.height;
    for width in [1600., 861., 860., 390.] {
        ui.resize(width, 900.);
        let left = if width > 860. { 240. } else { 0. };
        assert_inside(
            &mut ui,
            "epics-error-line",
            gpui::px(left),
            gpui::px(width),
            width,
        );
    }
    assert!(ui.bounds("epics-error-line").size.height > wide);
}

#[gpui::test]
fn long_jira_messages_keep_the_banners_and_pane_errors_inside(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    fake.fail_next(Call::SearchProgress, long_refusal());
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    fake.fail_next(Call::SearchDoneEpics, long_refusal());
    ui.click("epics-show-done");
    fake.fail_next(Call::SearchChildren, long_refusal());
    fake.fail_next(Call::ReadIssue, long_refusal());
    ui.resize(1600., 2000.);
    open_epic(&mut ui, &epics.with_children);

    for width in [1600., 1100., 861.] {
        ui.resize(width, 2000.);
        let pane = ui.bounds("epic-pane");
        for banner in ["epics-progress-error", "epics-done-error"] {
            assert!(ui.label(banner).contains(LONG_MESSAGE), "{banner}");
            assert_retry_inside(&mut ui, banner, 240., pane.left(), width);
        }
        for id in ["epic-pane-error", "epic-children-error"] {
            assert!(ui.label(id).contains(LONG_MESSAGE), "{id}");
            assert_inside(&mut ui, id, pane.left(), pane.right(), width);
        }
    }
    for width in [860., 390.] {
        ui.resize(width, 2000.);
        for id in ["epic-pane-error", "epic-children-error"] {
            assert_inside(&mut ui, id, gpui::px(0.), gpui::px(width), width);
        }
    }
    ui.click("epic-pane-back");
    for banner in ["epics-progress-error", "epics-done-error"] {
        assert_retry_inside(&mut ui, banner, 0., gpui::px(390.), 390.);
    }
}

#[gpui::test]
fn a_narrow_row_shows_the_summary_on_its_own_line(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    fake.with_world(|world| {
        world.issue_mut(&epics.with_children).unwrap().assignee = Some(MANAGER_ID.to_owned());
    });
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let id = row(&epics.with_children);

    for width in [390., 480., 700., 860.] {
        ui.resize(width, 800.);
        let whole = ui.bounds(&id);
        let [status, summary, track, assignee, age] =
            ["status", "summary", "progress-track", "assignee", "age"]
                .map(|part| ui.bounds(&format!("{id}-{part}")));
        for (part, bounds) in [
            ("status", status),
            ("summary", summary),
            ("progress", track),
            ("assignee", assignee),
            ("age", age),
        ] {
            assert!(bounds.size.width > gpui::px(0.), "{part} at {width}");
            assert!(
                bounds.left() >= whole.left() && bounds.right() <= whole.right(),
                "{part} at {width}: {bounds:?} outside {whole:?}"
            );
        }
        assert!(summary.size.width >= gpui::px(150.), "{width}: {summary:?}");
        assert!(summary.top() >= status.bottom(), "{width}: {summary:?}");
        assert!(track.left() >= summary.right(), "{width}: {track:?}");
        none(ui.find(&format!("{id}-progress-text")));
    }
}

fn assert_progress_words_stay_clear(ui: &mut Ui<'_>, key: &str, words: &str) {
    let id = row(key);
    assert_eq!(ui.label(&format!("{id}-progress-text")), words);
    for width in [390., 480., 700., 860., 861., 1100., 1600.] {
        ui.resize(width, 800.);
        let whole = ui.bounds(&id);
        let [summary, column, text, assignee] =
            ["summary", "progress", "progress-text", "assignee"]
                .map(|part| ui.bounds(&format!("{id}-{part}")));
        assert!(
            text.left() >= column.left() && text.right() <= column.right(),
            "{words} at {width}: {text:?} outside {column:?}"
        );
        assert!(
            column.right() <= whole.right(),
            "{words} at {width}: {column:?} outside {whole:?}"
        );
        assert!(!text.intersects(&assignee), "{words} at {width}: {text:?}");
        assert!(
            summary.right() <= column.left(),
            "{words} at {width}: {summary:?} {column:?}"
        );
    }
}

#[gpui::test]
fn the_words_in_place_of_a_count_stay_inside_their_column(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let capped = scenarios::epic_with_children(&fake, "CASE", 1200);
    fake.refuse_next(Call::SearchProgress, 503);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.await_has(&format!("{}-progress-text", row(&epics.childless)));
    assert_progress_words_stay_clear(&mut ui, &epics.childless, copy::PROGRESS_UNAVAILABLE);

    ui.click("epics-progress-retry");
    ui.await_has(&format!("{}-progress-text", row(&capped)));

    assert_progress_words_stay_clear(&mut ui, &capped, copy::COUNT_UNAVAILABLE);
    assert_progress_words_stay_clear(&mut ui, &epics.childless, copy::NO_ISSUES);
}

#[gpui::test]
fn a_child_row_wraps_before_its_summary_is_squeezed_out(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let child = epics.children[1].clone();
    fake.with_world(|world| {
        let issue = world.issue_mut(&child).unwrap();
        issue.assignee = Some(MANAGER_ID.to_owned());
        issue.summary = "Look up a claimant by name, case number or claim date".repeat(3);
    });
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    open_epic(&mut ui, &epics.with_children);
    let id = format!("epic-child-{child}");
    let unassigned = format!("epic-child-{}", epics.children[0]);

    for width in [390., 700., 860., 861., 880., 905., 1000., 1100., 1600.] {
        ui.resize(width, 800.);
        let pane = ui.bounds("epic-pane");
        for id in [&id, &unassigned] {
            let [kind, key, status, summary, assignee] =
                ["type", "key", "status", "summary", "assignee"]
                    .map(|part| ui.bounds(&format!("{id}-{part}")));
            for (part, bounds, least) in [
                ("type", kind, 36.),
                ("key", key, 72.),
                ("status", status, 84.),
                ("summary", summary, 120.),
                ("assignee", assignee, 22.),
            ] {
                assert!(
                    bounds.size.width >= gpui::px(least),
                    "{part} at {width}: {bounds:?}"
                );
                assert!(
                    bounds.left() >= pane.left() && bounds.right() <= pane.right(),
                    "{part} at {width}: {bounds:?} outside {pane:?}"
                );
            }
            assert!(!summary.intersects(&assignee), "{width}: {summary:?}");
            assert!(!summary.intersects(&status), "{width}: {summary:?}");
            assert!(!summary.intersects(&key), "{width}: {summary:?}");
        }
    }
    let wraps = |ui: &mut Ui<'_>| {
        let key = ui.bounds(&format!("{id}-key"));
        ui.bounds(&format!("{id}-summary")).top() >= key.bottom()
    };
    assert!(!wraps(&mut ui));
    ui.resize(861., 800.);
    assert!(wraps(&mut ui));
}

fn assert_the_keys_scroll_the_pane(ui: &mut Ui<'_>, epic: &str, first: &str, last: &str) {
    let top = |ui: &mut Ui<'_>| ui.bounds(first).top();
    open_epic(ui, epic);
    let opened = pane_label(ui);
    ui.tab_to("epic-pane-main");
    let (main, ring) = (
        ui.bounds("epic-pane-main"),
        ui.bounds("epic-pane-main-ring"),
    );
    assert_eq!(ring, main);
    let start = top(ui);

    ui.press("down");
    let line = start - top(ui);
    assert!(line > gpui::px(0.), "down did not scroll");
    ui.press("up");
    assert_eq!(top(ui), start);
    ui.press("up");
    assert_eq!(top(ui), start);

    ui.press("pagedown");
    let page = start - top(ui);
    assert!(page > line, "{page} after pagedown, {line} after down");
    ui.press("pageup");
    assert_eq!(top(ui), start);

    for _ in 0..20 {
        ui.press("pagedown");
    }
    let end = ui.bounds(last).bottom();
    assert!(end <= main.bottom(), "{end} below {main:?}");
    assert!(end >= main.bottom() - gpui::px(20.), "{end} above {main:?}");
    ui.press("up");
    assert_eq!(ui.bounds(last).bottom(), end + line);
    assert_eq!(pane_label(ui), opened);
}

#[gpui::test]
fn the_keyboard_scrolls_the_epic_pane_wide_and_narrow(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let long = scenarios::epic_with_children(&fake, "CASE", 40);
    let number: usize = long.strip_prefix("CASE-").unwrap().parse().unwrap();
    let [first, last] = [1, 40].map(|at| format!("epic-child-CASE-{}", number + at));
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    for width in [1100., 700.] {
        ui.resize(width, 600.);
        assert_the_keys_scroll_the_pane(&mut ui, &long, &first, &last);

        let opened = pane_label(&mut ui);
        ui.press("j");
        assert_ne!(pane_label(&mut ui), opened, "{width}");
        ui.press("k");
        assert_eq!(pane_label(&mut ui), opened, "{width}");
        focus_is(&mut ui, "epic-pane-main");

        ui.press("escape");
        none(ui.find("epic-pane"));
        focus_is(&mut ui, &row(&long));
    }
}

#[gpui::test]
fn the_arrows_stay_in_the_pane_from_a_control_inside_it(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    fake.refuse_next(Call::SearchChildren, 503);
    open_epic(&mut ui, &epics.with_children);
    let opened = pane_label(&mut ui);
    ui.tab_to("epic-children-retry");

    for key in ["down", "up", "pagedown", "pageup"] {
        ui.press(key);
        assert_eq!(pane_label(&mut ui), opened, "{key}");
    }

    ui.tab_to("epic-pane-close");
    ui.press("down");

    assert_ne!(pane_label(&mut ui), opened);
}

#[gpui::test]
fn opening_an_epic_closes_the_narrow_menu(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.resize(700., 800.);
    let id = row(&epics.with_children);

    for leave in ["escape", "back"] {
        ui.click("sidebar-menu");
        some(ui.within("sidebar"));

        ui.pointer_click_id(&id);

        assert!(ui.has("epic-pane"), "{leave}");
        none(ui.within("sidebar"));
        match leave {
            "escape" => ui.press("escape"),
            _ => ui.click("epic-pane-back"),
        }
        none(ui.find("epic-pane"));
        none(ui.within("sidebar"));
        assert!(!ui.node("sidebar-menu").selected, "{leave}");
        focus_is(&mut ui, &id);
    }

    ui.click("sidebar-menu");
    ui.tab_to(&id);
    ui.activate("enter");
    ui.press("escape");

    none(ui.find("epic-pane"));
    none(ui.within("sidebar"));
}

#[gpui::test]
fn the_menu_button_says_whether_the_menu_is_open(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.resize(700., 800.);
    let states = |ui: &mut Ui<'_>| {
        let menu = ui.node("sidebar-menu");
        (menu.expanded, menu.toggled)
    };
    assert_eq!(states(&mut ui), (Some(false), Some(false)));

    ui.click("sidebar-menu");

    assert_eq!(states(&mut ui), (Some(true), Some(true)));

    ui.press("escape");

    assert_eq!(states(&mut ui), (Some(false), Some(false)));
}

fn assert_drawn(ui: &mut Ui<'_>, id: &str, words: &str) {
    assert_eq!(ui.label(id), words);
    let bounds = ui.bounds(id);
    assert!(bounds.size.width > gpui::px(0.), "{id}: {bounds:?}");
}

fn assert_no_bar(ui: &mut Ui<'_>, progress: &str) {
    let track: &'static str = Box::leak(format!("{progress}-track").into_boxed_str());
    assert_eq!(ui.cx.debug_bounds(track), None, "{track}");
}

#[gpui::test]
fn more_than_a_thousand_epics_are_said_to_be_cut_off(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::open_epics(&fake, "CASE", 1100);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);

    ui.await_has("epics-count");

    assert_drawn(
        &mut ui,
        "epics-cap-notice",
        "Showing the first 1,000 epics. Open Jira to see the rest.",
    );
    assert_eq!(ui.label("epics-count"), "1,000+ epics");
}

#[gpui::test]
fn an_epic_past_the_children_cap_shows_no_count_on_its_row_or_pane(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let capped = scenarios::epic_with_children(&fake, "CASE", 1200);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let progress = format!("{}-progress", row(&capped));
    ui.await_has(&format!("{progress}-text"));

    assert_drawn(&mut ui, &format!("{progress}-text"), "Count unavailable");
    assert_no_bar(&mut ui, &progress);

    open_epic(&mut ui, &capped);
    ui.await_has("epic-children-list");

    assert_drawn(
        &mut ui,
        "epic-children-notice",
        "Showing the first 1,000 children. Open Jira to see the rest.",
    );
    let listed = ui
        .nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("epic-child-") && node.role == Role::Button)
        .count();
    assert_eq!(listed, 1000);
    none(ui.find("epic-children-progress"));
    none(ui.find("epic-children-progress-text"));
    assert_no_bar(&mut ui, "epic-children-progress");
}

#[gpui::test]
fn a_wide_window_that_squeezes_the_list_keeps_each_summary_readable(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let summary = format!("{}-summary", row(&epics.with_children));

    for width in [861., 900., 939., 940., 1000., 1100.] {
        ui.resize(width, 800.);
        let shown = ui.bounds(&summary).size.width;
        assert!(shown >= gpui::px(120.), "closed at {width}: {shown:?}");
    }

    open_epic(&mut ui, &epics.with_children);

    for width in [1100., 1520., 1599., 1600.] {
        ui.resize(width, 800.);
        let shown = ui.bounds(&summary).size.width;
        assert!(shown >= gpui::px(100.), "open at {width}: {shown:?}");
    }
}
