#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use gpui::{Role, TestAppContext, px};
use j4m_app::strings;
use j4m_core::copy;
use jira_api::fake::FakeJira;
use jira_api::fake::scenarios::{self, NavigationKeys};
use jira_api::fake::world::MANAGER_ID;
use support::epics::focus_is;
use support::{ROW_LINE, Ui, none, open_pill, some};

mod support;

const SIDEBAR: f32 = 240.;

fn world() -> (FakeJira, NavigationKeys) {
    let fake = FakeJira::mockup_world();
    let keys = scenarios::navigation_records(&fake);
    let child = keys.case.children[0].clone();
    fake.with_world(|world| {
        let issue = world.issue_mut(&child).unwrap();
        issue.priority = Some("High".to_owned());
        issue.labels = vec!["intake".to_owned(), "web".to_owned()];
        issue.assignee = Some(MANAGER_ID.to_owned());
    });
    (fake, keys)
}

fn row(key: &str) -> String {
    format!("issue-{key}")
}

fn many(fake: &FakeJira, count: usize) {
    for at in 1..=count {
        fake.with_world(|world| {
            world.add_issue("CASE", "Task", &format!("Intake step {at}"), "To Do", "Low");
        });
    }
}

fn last_drawn_row(ui: &mut Ui<'_>) -> String {
    ui.rows()
        .into_iter()
        .rev()
        .find(|key| {
            if !ui.shown(&row(key)) {
                return false;
            }
            let drawn = ui.bounds(&row(key));
            let viewport = ui.rows_viewport();
            drawn.bottom() <= viewport.bottom() && drawn.top() >= viewport.top()
        })
        .unwrap()
}

#[gpui::test]
fn at_1000_and_wider_the_pane_sits_beside_a_list_of_at_least_360(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue(&keys.case.children[0]);

    for (width, pane, list) in [
        (1000., 400., 360.),
        (1260., 660., 360.),
        (1440., 660., 540.),
    ] {
        ui.resize(width, 800.);

        let drawn = ui.bounds("issue-pane");
        assert_eq!(drawn.size.width, px(pane), "{width}");
        assert_eq!(drawn.left(), px(SIDEBAR + list), "{width}");
        assert_eq!(ui.label("pane-close"), strings::CLOSE);
        none(ui.find("pane-back"));
        some(ui.within("sidebar"));
        assert!(ui.shown(&row(&keys.case.children[0])), "{width}");
    }
}

#[gpui::test]
fn a_pane_under_620_stacks_its_properties_under_its_content(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue(&keys.case.children[0]);

    for (width, stacked) in [(1000., true), (1260., false), (800., true), (860., false)] {
        ui.resize(width, 800.);

        let (main, side) = (ui.bounds("pane-main"), ui.bounds("pane-properties"));
        assert_eq!(side.top() >= main.bottom(), stacked, "{width}");
        assert_eq!(side.left() >= main.right(), !stacked, "{width}");
        for id in [
            "prop-status",
            "prop-priority",
            "prop-assignee",
            "prop-labels",
        ] {
            assert!(ui.shown(id), "{id} at {width}");
        }
    }
}

#[gpui::test]
fn below_1000_a_row_opens_the_pane_over_the_list_with_back(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let key = keys.case.children[0].clone();

    for (width, pane) in [(720., 720.), (999., 759.)] {
        let mut ui = Ui::signed_in_with(cx, &fake);
        ui.resize(width, 800.);

        ui.open_issue(&key);

        assert!(!ui.shown(&row(&key)), "{width}");
        assert_eq!(ui.bounds("issue-pane").size.width, px(pane), "{width}");
        let back = ui.node("pane-back");
        assert_eq!(
            (back.role, back.label.as_str()),
            (Role::Button, copy::BACK_TO_ISSUES)
        );
        none(ui.find("pane-close"));
        assert!(ui.bounds("header").bottom() <= ui.bounds("issue-pane").top());
    }
}

#[gpui::test]
fn esc_and_back_return_to_the_same_row_and_scroll(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    many(&fake, 200);

    for leave in ["escape", "back"] {
        let mut ui = Ui::signed_in_with(cx, &fake);
        ui.resize(720., 500.);
        ui.scroll_to_end();
        let key = last_drawn_row(&mut ui);
        let scroll = ui.scroll_top();
        assert!(scroll.item_ix > 0, "the list did not scroll");

        ui.pointer_click_id(&row(&key));
        assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
        match leave {
            "escape" => ui.press("escape"),
            _ => ui.click("pane-back"),
        }

        none(ui.find("issue-pane"));
        assert_eq!(ui.selected_rows(), std::slice::from_ref(&key), "{leave}");
        assert_eq!(ui.scroll_top(), scroll, "{leave}");
        focus_is(&mut ui, &row(&key));
    }
}

#[gpui::test]
fn a_resize_across_1000_keeps_the_issue_open_in_the_new_layout(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let key = keys.case.children[0].clone();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1200., 800.);
    ui.open_issue(&key);
    let selected = ui.selected_rows();
    ui.tab_to("pane-close");

    ui.resize(900., 800.);

    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
    focus_is(&mut ui, "pane-back");
    none(ui.find("pane-close"));

    ui.resize(1200., 800.);

    assert_eq!(ui.pane_key().as_deref(), Some(key.as_str()));
    focus_is(&mut ui, "pane-close");
    none(ui.find("pane-back"));
    assert_eq!(ui.selected_rows(), selected);
}

#[gpui::test]
fn below_800_the_sidebar_hides_behind_the_toggle_in_issues_and_epics(cx: &mut TestAppContext) {
    let (fake, _) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);

    for epics in [false, true] {
        if epics {
            ui.resize(1200., 800.);
            ui.show_epics("CASE");
        }
        ui.resize(799., 800.);

        none(ui.within("sidebar"));
        let menu = ui.node("sidebar-menu");
        assert_eq!(
            (menu.role, menu.label.as_str()),
            (Role::Button, strings::PROJECTS)
        );
        assert_eq!(menu.toggled, Some(false));
        let header = ui.bounds("header");
        assert!(ui.bounds("sidebar-menu").right() <= ui.bounds("header-project").left());
        assert!(ui.bounds("sidebar-menu").left() >= header.left());

        ui.resize(800., 800.);

        some(ui.within("sidebar"));
        none(ui.find("sidebar-menu"));
    }
}

#[gpui::test]
fn the_toggle_shows_the_sidebar_over_the_view_and_focuses_the_shown_view(cx: &mut TestAppContext) {
    let (fake, _) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(760., 800.);
    let sent = ui.rig.request_total();

    ui.click("sidebar-menu");

    assert!(ui.shown("sidebar-scrim"));
    assert_eq!(ui.bounds("sidebar-overlay").size.width, px(SIDEBAR));
    assert!(ui.node("sidebar-menu").selected);
    focus_is(&mut ui, "project-CASE-issues");
    assert_eq!(ui.rig.request_total(), sent);
}

#[gpui::test]
fn a_choice_esc_a_click_outside_or_the_toggle_hides_the_sidebar(cx: &mut TestAppContext) {
    let (fake, _) = world();
    for way in [
        "project",
        "view",
        "shown view",
        "escape",
        "outside",
        "toggle",
    ] {
        let mut ui = Ui::signed_in_with(cx, &fake);
        ui.resize(760., 800.);
        let first = ui.rows()[0].clone();
        ui.click("sidebar-menu");
        some(ui.within("sidebar"));
        let sent = ui.rig.request_total();

        match way {
            "project" => ui.click("project-OPS"),
            "view" => ui.click("project-CASE-epics"),
            "shown view" => ui.click("project-CASE-issues"),
            "escape" => ui.press("escape"),
            "outside" => ui.pointer_click_id(&row(&first)),
            _ => {
                ui.tab_to("sidebar-menu");
                ui.activate("enter");
            }
        }

        none(ui.within("sidebar"));
        assert!(!ui.shown("sidebar-scrim"), "{way}");
        assert!(!ui.node("sidebar-menu").selected, "{way}");
        match way {
            "project" => assert!(ui.label("header-project").ends_with("OPS")),
            "view" => assert_eq!(ui.label("header-view"), copy::EPICS),
            "escape" | "toggle" => focus_is(&mut ui, "sidebar-menu"),
            _ => {
                none(ui.find("issue-pane"));
                assert_eq!(ui.rig.request_total(), sent, "{way}");
            }
        }
    }
}

#[gpui::test]
fn esc_closes_the_palette_then_the_sidebar_then_the_pane(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(720., 800.);
    ui.open_issue(&keys.case.children[0]);
    ui.click("sidebar-menu");
    ui.press("ctrl-k");
    some(ui.find("command-palette"));

    ui.press("escape");
    none(ui.find("command-palette"));
    some(ui.within("sidebar"));
    some(ui.find("issue-pane"));

    ui.press("escape");
    none(ui.within("sidebar"));
    some(ui.find("issue-pane"));

    ui.press("escape");
    none(ui.find("issue-pane"));
}

#[gpui::test]
fn a_palette_go_to_hides_a_shown_sidebar(cx: &mut TestAppContext) {
    let (fake, _) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(720., 800.);
    ui.click("sidebar-menu");
    ui.press("ctrl-k");

    ui.click("palette-option-go-epics");

    assert_eq!(ui.label("header-view"), copy::EPICS);
    none(ui.within("sidebar"));
    assert!(!ui.shown("sidebar-scrim"));
}

#[gpui::test]
fn a_shown_sidebar_is_forgotten_when_the_window_widens(cx: &mut TestAppContext) {
    let (fake, _) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(760., 800.);
    ui.click("sidebar-menu");

    ui.resize(1000., 800.);
    some(ui.within("sidebar"));
    none(ui.find("sidebar-menu"));

    ui.resize(760., 800.);
    none(ui.within("sidebar"));
    assert!(!ui.node("sidebar-menu").selected);
}

fn parts(ui: &mut Ui<'_>, key: &str) -> Vec<&'static str> {
    let id = row(key);
    let kept = [
        ("priority", format!("{id}-priority")),
        ("type", format!("{id}-type")),
        ("labels", format!("{id}-label-0")),
        ("epic", format!("{id}-epic")),
        ("age", format!("{id}-age")),
    ];
    kept.into_iter()
        .filter(|(_, part)| ui.shown(part))
        .map(|(name, _)| name)
        .collect()
}

#[gpui::test]
fn a_row_drops_time_then_labels_then_epic_then_kind_and_never_wraps(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let key = keys.case.children[0].clone();
    let other = keys.case.no_epic.clone();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let label = ui.label(&row(&key));

    for (width, open, kept) in [
        (
            1440.,
            false,
            &["priority", "type", "labels", "epic", "age"][..],
        ),
        (1100., false, &["priority", "type", "labels", "epic"][..]),
        (1000., false, &["priority", "type", "epic"][..]),
        (720., false, &["priority", "type", "epic"][..]),
        (900., false, &["priority", "type"][..]),
        (1000., true, &[][..]),
    ] {
        ui.resize(width, 800.);
        if open {
            ui.open_issue(&other);
        }

        assert_eq!(parts(&mut ui, &key), kept, "{width} {open}");
        let id = row(&key);
        for part in ["status", "summary", "assignee"] {
            assert!(ui.shown(&format!("{id}-{part}")), "{part} at {width}");
            ui.assert_inside(&format!("{id}-{part}"), &id);
        }
        ui.assert_one_line(&id, ROW_LINE);
        assert_eq!(ui.label(&id), label, "{width}");
        assert_eq!(ui.node(&id).role, Role::ListItem);
    }
}

#[gpui::test]
fn a_long_summary_ends_in_an_ellipsis_on_one_line_beside_the_pane(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let key = keys.case.children[0].clone();
    fake.with_world(|world| {
        let issue = world.issue_mut(&key).unwrap();
        issue.summary = "Intake ".repeat(36).trim_end().to_owned();
        issue.status = "Waiting for customer approval".to_owned();
    });
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1000., 800.);
    ui.open_issue(&keys.case.no_epic);

    let id = row(&key);
    ui.assert_one_line(&id, ROW_LINE);
    assert!(ui.bounds(&format!("{id}-summary")).size.width >= px(60.));
    let status = ui.bounds(&format!("{id}-status")).size.width;
    assert!(status <= px(110.) && status >= px(40.), "{status:?}");
    for part in ["status", "summary", "assignee"] {
        ui.assert_inside(&format!("{id}-{part}"), &id);
    }
}

#[gpui::test]
fn at_720_the_filter_bar_wraps_and_clips_no_pill(cx: &mut TestAppContext) {
    let (fake, _) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(720., 800.);
    let one_line = ui.bounds("issues-filters").size.height;

    for slug in ["epic", "label", "assignee", "priority", "status"] {
        open_pill(&mut ui, slug);
        let prefix = format!("issues-pill-{slug}-value-");
        let values: Vec<String> = ui
            .within("issues-filters")
            .into_iter()
            .filter(|node| node.id.starts_with(&prefix) && node.label.contains(", "))
            .map(|node| node.id)
            .take(3)
            .collect();
        for value in values {
            ui.click(&value);
        }
        ui.press("escape");
    }

    let bar = ui.bounds("issues-filters");
    assert!(bar.size.height > one_line, "{bar:?} did not wrap");
    let pills: Vec<String> = ui
        .nodes()
        .into_iter()
        .map(|node| node.id)
        .filter(|id| id.starts_with("issues-pill-") && !id.contains("-value-"))
        .collect();
    some(&pills);
    for id in pills.iter().chain(["issues-filter-text".to_owned()].iter()) {
        if ui.shown(id) {
            ui.assert_inside(id, "issues-filters");
            assert!(ui.bounds(id).right() <= px(720.), "{id}");
            assert!(ui.bounds(id).size.width <= px(260. + 40.), "{id}");
        }
    }
}

#[gpui::test]
fn at_720_the_create_dialog_fits_the_window_and_scrolls_its_fields(cx: &mut TestAppContext) {
    let (fake, _) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(720., 480.);

    ui.press("c");

    let dialog = ui.bounds("create-dialog");
    assert!(dialog.size.width <= px(688.), "{dialog:?}");
    assert!(
        dialog.left() >= px(0.) && dialog.right() <= px(720.),
        "{dialog:?}"
    );
    assert!(dialog.size.height <= px(480. * 0.84 + 1.), "{dialog:?}");
    let submit = ui.bounds("create-submit");
    assert!(submit.bottom() <= dialog.bottom() && submit.right() <= px(720.));
}

#[gpui::test]
fn a_resize_sends_nothing_and_keeps_the_filters_selection_pane_and_scroll(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    many(&fake, 60);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1440., 600.);
    ui.focus_filter();
    ui.type_text("Intake");
    ui.press("escape");
    ui.scroll_to_end();
    let key = last_drawn_row(&mut ui);
    ui.pointer_click_id(&row(&key));
    let before = (
        ui.filter_value(),
        ui.selected_rows(),
        ui.pane_key(),
        ui.scroll_top(),
    );
    let sent = ui.rig.request_total();

    for width in [900., 720., 1000., 1440.] {
        ui.resize(width, 600.);

        assert_eq!(ui.rig.request_total(), sent, "{width}");
        let now = (ui.filter_value(), ui.pane_key(), ui.scroll_top());
        assert_eq!(
            now,
            (before.0.clone(), before.2.clone(), before.3),
            "{width}"
        );
        if width >= 1000. {
            assert_eq!(ui.selected_rows(), before.1, "{width}");
        } else {
            assert!(!ui.shown(&row(&key)), "{width}");
        }
    }
}

#[gpui::test]
fn a_resize_keeps_a_title_edit_and_the_create_dialogs_values(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1200., 800.);
    ui.open_issue(&keys.case.children[0]);
    ui.click("pane-title");
    let editing = ui.focused_id();
    let sent = ui.rig.request_total();

    ui.resize(720., 800.);

    assert_eq!(ui.focused_id(), editing);
    assert_eq!(ui.rig.request_total(), sent);
    ui.press("escape");
    ui.press("escape");
    none(ui.find("issue-pane"));

    ui.press("c");
    ui.type_summary("Kept through a resize");
    let focused = ui.focused_id();
    let sent = ui.rig.request_total();

    ui.resize(1200., 800.);

    assert_eq!(ui.create_summary_value(), "Kept through a resize");
    assert_eq!(ui.focused_id(), focused);
    assert_eq!(ui.rig.request_total(), sent);
}

#[gpui::test]
fn focus_survives_a_breakpoint_change(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let key = keys.case.children[0].clone();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1200., 800.);
    ui.open_issue(&key);

    ui.tab_to("prop-priority-value");
    ui.resize(720., 800.);
    focus_is(&mut ui, "prop-priority-value");

    ui.resize(1200., 800.);
    ui.tab_to(&row(&key));
    ui.resize(720., 800.);
    let focused = ui.focused_id().unwrap();
    assert!(
        focused.starts_with("pane-") || focused.starts_with("prop-"),
        "{focused}"
    );

    ui.press("escape");
    ui.resize(900., 800.);
    ui.tab_to("project-CASE-issues");
    ui.resize(720., 800.);
    focus_is(&mut ui, "sidebar-menu");
}

fn identities(ui: &mut Ui<'_>) -> BTreeMap<String, (Role, String)> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.id != "pane-close" && node.id != "pane-back")
        .map(|node| (node.id, (node.role, node.label)))
        .collect()
}

#[gpui::test]
fn every_element_keeps_its_role_label_and_id_at_each_width(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let key = keys.case.children[0].clone();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1440., 800.);
    ui.open_issue(&key);
    let wide = identities(&mut ui);

    for width in [900., 720.] {
        ui.resize(width, 800.);
        let narrow = identities(&mut ui);
        for id in [
            "issue-pane",
            "pane-main",
            "prop-priority",
            "prop-labels",
            "header",
        ] {
            assert_eq!(narrow.get(id), wide.get(id), "{id} at {width}");
            assert!(narrow.contains_key(id), "{id} at {width}");
        }
        for (id, seen) in &narrow {
            if let Some(before) = wide.get(id) {
                assert_eq!(seen, before, "{id} at {width}");
            }
        }
    }
}

#[gpui::test]
fn the_keys_leave_a_covered_list_alone(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(720., 800.);
    ui.open_issue(&keys.case.children[0]);
    let selected = ui.selected_rows();
    let open = ui.pane_key();

    for key in ["j", "k", "down", "up", "/"] {
        ui.press(key);

        assert_eq!(ui.selected_rows(), selected, "{key}");
        assert_eq!(ui.pane_key(), open, "{key}");
        assert_ne!(
            ui.focused_id().as_deref(),
            Some("issues-filter-text"),
            "{key}"
        );
    }
}

fn tick_every_pill(ui: &mut Ui<'_>) {
    for slug in ["epic", "label", "assignee", "priority", "status"] {
        open_pill(ui, slug);
        let prefix = format!("issues-pill-{slug}-value-");
        let first = ui
            .within("issues-filters")
            .into_iter()
            .find(|node| node.id.starts_with(&prefix) && node.label.contains(", "))
            .map(|node| node.id);
        if let Some(first) = first {
            ui.click(&first);
        }
        ui.press("escape");
    }
}

#[gpui::test]
fn every_state_at_720_or_narrower_keeps_its_controls_inside_the_window(cx: &mut TestAppContext) {
    let (fake, keys) = world();
    let (epic_fake, epics) = support::epics::case_world();
    for state in [
        "issues-720",
        "issues-640x480",
        "issue-pane-720",
        "sidebar-shown-720",
        "create-dialog-720",
        "epics-720",
        "epic-pane-720",
    ] {
        let (width, height) = if state == "issues-640x480" {
            (640., 480.)
        } else {
            (720., 800.)
        };
        let mut ui = if state.starts_with("epic") {
            Ui::signed_in_to_epics(cx, &epic_fake)
        } else {
            Ui::signed_in_with(cx, &fake)
        };
        ui.resize(width, height);
        match state {
            "issues-720" | "issues-640x480" => tick_every_pill(&mut ui),
            "issue-pane-720" => ui.open_issue(&keys.case.children[0]),
            "sidebar-shown-720" => ui.click("sidebar-menu"),
            "create-dialog-720" => ui.press("c"),
            "epic-pane-720" => ui.click(&support::epics::row(&epics.with_children)),
            _ => {}
        }

        ui.assert_fits(state, width);
    }
}

#[gpui::test]
fn a_failed_progress_keeps_the_epic_row_inside_the_list(cx: &mut TestAppContext) {
    let (fake, epics) = support::epics::case_world();
    fake.with_world(|world| {
        world.issue_mut(&epics.with_children).unwrap().assignee = Some(MANAGER_ID.to_owned());
    });
    fake.refuse_next(jira_api::fake::Call::SearchProgress, 503);
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    let id = support::epics::row(&epics.with_children);
    assert!(ui.shown(&format!("{id}-progress-text")));

    for width in [720., 800., 1000.] {
        ui.resize(width, 800.);

        ui.assert_one_line(&id, ROW_LINE);
        for part in ["status", "summary", "assignee", "progress"] {
            ui.assert_inside(&format!("{id}-{part}"), &id);
        }
        assert!(ui.bounds(&id).right() <= px(width), "{width}");
        let progress = ui.bounds(&format!("{id}-progress")).size.width;
        assert!(progress <= px(90.), "{width}: {progress:?}");
    }
}

#[gpui::test]
fn j_k_and_the_arrows_walk_the_shown_sidebar_and_leave_the_view_alone(cx: &mut TestAppContext) {
    let (fake, _) = world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(720., 800.);
    let selected = ui.selected_rows();
    ui.click("sidebar-menu");
    focus_is(&mut ui, "project-CASE-issues");

    for (key, entry) in [
        ("down", "project-CASE-epics"),
        ("j", "project-CASE-board"),
        ("j", "project-CASE1"),
        ("k", "project-CASE-board"),
        ("up", "project-CASE-epics"),
        ("up", "project-CASE-issues"),
        ("up", "project-CASE"),
        ("up", "project-CASE"),
    ] {
        ui.press(key);

        focus_is(&mut ui, entry);
        some(ui.within("sidebar"));
        assert_eq!(ui.selected_rows(), selected, "{key}");
        assert_eq!(ui.label("header-view"), copy::ISSUES, "{key}");
    }
}
