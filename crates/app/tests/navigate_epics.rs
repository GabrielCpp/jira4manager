#![allow(clippy::unwrap_used)]

use support::epics::focus_is;

mod support;

use gpui::{Bounds, Pixels, Role, TestAppContext, px};
use j4m_app::strings;
use j4m_app::views::child_row::HEADING_ID;
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario::{self, NavigationKeys};
use support::{LIST_SEARCH, Ui, none, open_property, save_title, some, value_button};

const TITLE: &str = "Look up a claimant";
const LONG_CHIP: usize = 255;

struct Open<'a> {
    ui: Ui<'a>,
    fake: FakeJira,
    keys: NavigationKeys,
}

impl Open<'_> {
    fn epic(&self) -> String {
        self.keys.case.with_children.clone()
    }

    fn child(&self) -> String {
        self.keys.case.children[0].clone()
    }

    fn chip(&self) -> String {
        format!("issue-{}-epic", self.child())
    }

    fn child_row(&self) -> String {
        format!("epic-child-{}", self.child())
    }

    fn open_epic(&mut self) {
        let chip = self.chip();
        self.ui.pointer_click_id(&chip);
    }

    fn open_child(&mut self) {
        self.open_epic();
        let row = self.child_row();
        self.ui.click(&row);
    }

    fn open_child_from_epics(&mut self) {
        let row = format!("epic-{}", self.epic());
        self.ui.click(&row);
        let child = self.child_row();
        self.ui.click(&child);
    }
}

fn open(cx: &mut TestAppContext) -> Open<'_> {
    open_with(cx, |_, _| {})
}

fn open_with(
    cx: &mut TestAppContext,
    arrange: impl FnOnce(&FakeJira, &NavigationKeys),
) -> Open<'_> {
    let fake = FakeJira::mockup_world();
    let keys = scenario::navigation_records(&fake);
    arrange(&fake, &keys);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.resize(1280., 800.);
    Open { ui, fake, keys }
}

fn add_issues(fake: &FakeJira, count: usize, priority: &str) {
    for at in 1..=count {
        fake.with_world(|world| {
            world.add_issue(
                "CASE",
                "Task",
                &format!("Intake step {at}"),
                "To Do",
                priority,
            );
        });
    }
}

fn shows_issue(ui: &mut Ui<'_>, key: &str) {
    assert_eq!(ui.pane_key().as_deref(), Some(key));
    none(ui.find("epic-pane"));
}

fn shows_epic(ui: &mut Ui<'_>, key: &str) {
    assert_eq!(
        ui.label("epic-pane"),
        format!("{} {key}", strings::EPIC_PANE)
    );
    none(ui.find("issue-pane"));
}

fn closed(ui: &mut Ui<'_>) {
    none(ui.find("epic-pane"));
    none(ui.find("issue-pane"));
}

fn drawn(ui: &mut Ui<'_>, id: &str) -> Bounds<Pixels> {
    ui.bounds(id)
}

#[gpui::test]
fn a_row_chip_is_a_button_and_a_row_in_no_epic_has_none(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (chip, epic) = (open.chip(), open.epic());

    let node = open.ui.node(&chip);

    assert_eq!(node.role, Role::Button);
    assert_eq!(node.label, copy::open_epic_label(&epic));
    assert_eq!(node.description, Some(format!("{epic} Intake form v3")));
    none(
        open.ui
            .find(&format!("issue-{}-epic", open.keys.case.no_epic)),
    );
    open.ui.assert_unique_ids();
}

#[gpui::test]
fn a_long_epic_name_is_cut_inside_its_row(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let child = open.keys.case.long_epic_child.clone();

    let row = drawn(&mut open.ui, &format!("issue-{child}"));
    let chip = drawn(&mut open.ui, &format!("issue-{child}-epic"));
    let summary = drawn(&mut open.ui, &format!("issue-{child}-summary"));

    assert!(chip.size.width <= px(240.), "{chip:?}");
    assert!(chip.right() < row.right(), "{chip:?} in {row:?}");
    assert!(summary.size.width > px(100.), "{summary:?}");
}

#[gpui::test]
fn a_chip_opens_its_epic_by_pointer_enter_and_space_and_not_its_row(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (chip, epic, child) = (open.chip(), open.epic(), open.child());

    for way in ["pointer", "enter", "space"] {
        match way {
            "pointer" => open.ui.pointer_click_id(&chip),
            key => {
                open.ui.tab_to(&chip);
                open.ui.activate(key);
            }
        }

        shows_epic(&mut open.ui, &epic);
        assert_eq!(open.ui.selected_rows(), Vec::<String>::new(), "{way}");
        focus_is(&mut open.ui, "epic-pane-header");
        open.ui.press("escape");
        closed(&mut open.ui);
        focus_is(&mut open.ui, &chip);
    }

    open.ui.pointer_click_id(&format!("issue-{child}-summary"));
    shows_issue(&mut open.ui, &child);
    open.ui.press("escape");
    open.ui.tab_to(&format!("issue-{}", open.keys.case.no_epic));
    open.ui.activate("enter");
    shows_issue(&mut open.ui, &open.keys.case.no_epic.clone());
}

#[gpui::test]
fn the_list_keeps_its_filter_groups_selection_and_scroll_behind_an_epic(cx: &mut TestAppContext) {
    for width in [1280., 700.] {
        let mut open = open_with(cx, |fake, _| add_issues(fake, 30, "Highest"));
        open.ui.resize(width, 500.);
        open.ui.focus_filter();
        open.ui.type_text("a");
        open.ui.press("escape");
        open.ui.press("j");
        let group = open.ui.groups()[0].clone();
        open.ui.click(&group);
        open.ui.scroll_to_end();
        let before = (
            open.ui.issues_view(),
            open.ui.filter_value(),
            open.ui.scroll_top().item_ix,
        );
        assert!(before.2 > 0, "{width}: the list did not scroll");
        let chip = open
            .ui
            .rows()
            .into_iter()
            .map(|key| format!("issue-{key}-epic"))
            .find(|id| open.ui.has(id))
            .unwrap();

        open.ui.click(&chip);
        some(open.ui.find("epic-pane"));
        open.ui.press("escape");

        let after = (
            open.ui.issues_view(),
            open.ui.filter_value(),
            open.ui.scroll_top().item_ix,
        );
        assert_eq!(after, before, "{width}");
        assert!(open.ui.label("header-project").ends_with("CASE"), "{width}");
    }
}

#[gpui::test]
fn a_child_row_opens_the_child_by_pointer_enter_and_space(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (row, child) = (open.child_row(), open.child());
    open.open_epic();
    let node = open.ui.node(&row);
    assert_eq!(
        (node.role, node.label),
        (Role::Button, copy::open_child_label(&child))
    );
    open.ui.assert_unique_ids();

    for way in ["pointer", "enter", "space"] {
        match way {
            "pointer" => open.ui.pointer_click_id(&row),
            key => {
                open.ui.tab_to(&row);
                open.ui.activate(key);
            }
        }

        shows_issue(&mut open.ui, &child);
        assert_eq!(open.ui.label("pane-title"), TITLE, "{way}");
        some(open.ui.find("prop-parent"));
        focus_is(&mut open.ui, "pane-header");
        open.ui.pointer_click_id("pane-epic");
        shows_epic(&mut open.ui, &open.keys.case.with_children.clone());
    }
}

#[gpui::test]
fn the_header_chip_follows_the_header_and_opens_the_epic(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (epic, row, child) = (open.epic(), open.child_row(), open.child());
    open.open_child();
    let node = open.ui.node("pane-epic");
    assert_eq!(node.role, Role::Button);
    assert_eq!(node.label, copy::open_epic_label(&epic));
    assert_eq!(node.description, Some(format!("{epic} Intake form v3")));
    assert_eq!(open.ui.node("pane-header").role, Role::Heading);
    assert!(open.ui.label("pane-header").ends_with(&child));
    open.ui.assert_unique_ids();

    for key in ["enter", "space"] {
        focus_is(&mut open.ui, "pane-header");
        open.ui.press("tab");
        focus_is(&mut open.ui, "pane-epic");
        open.ui.activate(key);

        shows_epic(&mut open.ui, &epic);
        some(open.ui.find(&row));
        focus_is(&mut open.ui, "epic-pane-header");
        open.ui.click(&row);
    }
}

#[gpui::test]
fn a_long_epic_summary_is_cut_and_the_header_stays_one_line(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (epic, child) = (
        open.keys.case.long_epic.clone(),
        open.keys.case.long_epic_child.clone(),
    );
    let chip = format!("issue-{child}-epic");
    open.ui.click(&chip);
    open.ui.click(&format!("epic-child-{child}"));
    let tooltip = open.ui.node("pane-epic").description.unwrap();
    assert_eq!(tooltip.chars().count(), epic.len() + 1 + LONG_CHIP);

    let mut cut = Vec::new();
    for width in [1280., 860., 600.] {
        open.ui.resize(width, 800.);
        let header = drawn(&mut open.ui, "pane-header");
        let key = drawn(&mut open.ui, "pane-crumb-key");
        let epic_key = drawn(&mut open.ui, "pane-epic-key");
        let summary = drawn(&mut open.ui, "pane-epic-summary");
        let chip = drawn(&mut open.ui, "pane-epic");
        let pane = drawn(&mut open.ui, "issue-pane");
        let mut right = header.right();
        for id in ["pane-epic", "pane-open-in-browser"] {
            let next = drawn(&mut open.ui, id);
            assert!(next.left() >= right, "{id} at {width}: {next:?}");
            assert!(
                next.center().y > header.top() && next.center().y < header.bottom(),
                "{id} leaves the line at {width}: {next:?} {header:?}"
            );
            right = next.right();
        }
        assert!(right <= pane.right(), "{width}");
        assert!(header.size.height < px(30.), "{width}: {header:?}");
        assert!(key.right() <= header.right(), "{width}");
        assert!(key.size.width > px(30.), "{width}: {key:?}");
        assert!(epic_key.size.width > px(30.), "{width}: {epic_key:?}");
        assert!(epic_key.right() <= chip.right(), "{width}");
        assert!(summary.right() <= chip.right(), "{width}");
        assert!(summary.size.width > px(0.), "{width}");
        assert!(summary.size.width < pane.size.width, "{width}");
        cut.push(summary.size.width);
    }
    assert!(cut[2] < cut[1], "{cut:?}");
}

#[gpui::test]
fn a_short_epic_summary_is_drawn_whole(cx: &mut TestAppContext) {
    let mut open = open(cx);
    open.open_child();

    let chip = drawn(&mut open.ui, "pane-epic");
    open.ui.resize(1600., 800.);
    open.ui.settle();

    assert_eq!(drawn(&mut open.ui, "pane-epic").size, chip.size);
}

#[gpui::test]
fn the_keys_open_the_highlighted_row_after_a_navigated_close(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let child = open.child();
    open.ui.tab_to(&format!("issue-{child}"));
    open.ui.activate("enter");
    open.ui.tab_to("pane-epic");
    open.ui.activate("enter");
    open.ui.press("escape");
    focus_is(&mut open.ui, &format!("issue-{child}"));

    open.ui.press("j");
    let next = open.ui.selected_rows()[0].clone();
    assert_ne!(next, child);
    open.ui.activate("enter");

    shows_issue(&mut open.ui, &next);
}

#[gpui::test]
fn in_epics_the_keys_open_the_selected_row_after_a_navigated_close(cx: &mut TestAppContext) {
    let mut open = open(cx);
    open.ui.show_epics("CASE");
    open.open_child_from_epics();
    let first = format!("epic-{}", open.epic());
    open.ui.press("escape");
    focus_is(&mut open.ui, &first);

    open.ui.press("j");
    let next = open.ui.selected_epics()[0].clone();
    assert_ne!(format!("epic-{next}"), first);
    open.ui.activate("enter");

    shows_epic(&mut open.ui, &next);
}

#[gpui::test]
fn an_issue_in_no_epic_has_no_header_chip(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let key = open.keys.case.no_epic.clone();
    open.ui.open_issue(&key);

    none(open.ui.find("pane-epic"));
    open.ui.tab_to("pane-header");
    open.ui.press("tab");
    focus_is(&mut open.ui, "pane-open-in-browser");
}

#[gpui::test]
fn the_epic_property_edits_and_never_navigates(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let child = open.child();
    open.open_child();
    let reads = open.ui.read_count();

    open_property(&mut open.ui, "parent");
    shows_issue(&mut open.ui, &child);
    some(open.ui.options());
    open.ui.press("escape");
    open.ui.tab_to(&value_button("parent"));
    open.ui.activate("enter");

    shows_issue(&mut open.ui, &child);
    some(open.ui.options());
    assert_eq!(open.ui.read_count(), reads);
}

#[gpui::test]
fn a_round_trip_by_keyboard_alone_ends_on_the_chip(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (chip, row, epic, child) = (open.chip(), open.child_row(), open.epic(), open.child());

    open.ui.tab_to(&chip);
    open.ui.activate("enter");
    shows_epic(&mut open.ui, &epic);
    open.ui.tab_to(&row);
    open.ui.activate("enter");
    shows_issue(&mut open.ui, &child);
    open.ui.tab_to("pane-epic");
    open.ui.activate("enter");
    shows_epic(&mut open.ui, &epic);
    open.ui.press("escape");

    closed(&mut open.ui);
    focus_is(&mut open.ui, &chip);
}

#[gpui::test]
fn above_860_close_shows_with_its_tip_and_no_back(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let chip = open.chip();
    open.open_epic();

    for (close, back, next) in [
        ("epic-pane-close", "epic-pane-back", open.child_row()),
        ("pane-close", "pane-back", "pane-epic".to_owned()),
        ("epic-pane-close", "epic-pane-back", open.child_row()),
    ] {
        let node = open.ui.node(close);
        assert_eq!(node.role, Role::Button);
        assert_eq!(node.description.as_deref(), Some(strings::CLOSE_TIP));
        none(open.ui.find(back));
        some(open.ui.rows());
        open.ui.click(&next);
    }
    open.ui.click("pane-close");

    closed(&mut open.ui);
    focus_is(&mut open.ui, &chip);
}

#[gpui::test]
fn at_720_back_names_the_starting_view_through_the_path(cx: &mut TestAppContext) {
    for (epics_view, label) in [(false, copy::BACK_TO_ISSUES), (true, copy::BACK_TO_EPICS)] {
        let mut open = open(cx);
        let (epic, row) = (open.epic(), open.child_row());
        if epics_view {
            open.ui.show_epics("CASE");
        }
        open.ui.resize(720., 800.);
        let origin = if epics_view {
            let origin = format!("epic-{epic}");
            open.ui.click(&origin);
            origin
        } else {
            let origin = open.chip();
            open.open_epic();
            origin
        };

        for (pane, close, back, next) in [
            (
                "epic-pane",
                "epic-pane-close",
                "epic-pane-back",
                row.as_str(),
            ),
            ("issue-pane", "pane-close", "pane-back", "pane-epic"),
            ("epic-pane", "epic-pane-close", "epic-pane-back", ""),
        ] {
            assert_eq!(drawn(&mut open.ui, pane).size.width, px(720.), "{pane}");
            let node = open.ui.node(back);
            assert_eq!((node.role, node.label.as_str()), (Role::Button, label));
            none(open.ui.find(close));
            none(open.ui.within("sidebar"));
            if !next.is_empty() {
                open.ui.click(next);
            }
        }
        open.ui.click("epic-pane-back");

        closed(&mut open.ui);
        some(open.ui.within(if epics_view { "epics" } else { "issues" }));
        focus_is(&mut open.ui, &origin);
    }
}

#[gpui::test]
fn at_1000_close_shows_and_below_it_a_row_opened_pane_covers_the_list(cx: &mut TestAppContext) {
    let mut open = open(cx);
    open.ui.resize(1000., 800.);
    open.open_epic();
    some(open.ui.find("epic-pane-close"));
    none(open.ui.find("epic-pane-back"));
    some(open.ui.rows());
    open.ui.press("escape");

    open.ui.resize(999., 800.);
    let key = open.keys.case.no_epic.clone();
    open.ui.open_issue(&key);

    assert_eq!(open.ui.label("pane-back"), copy::BACK_TO_ISSUES);
    none(open.ui.find("pane-close"));
    some(open.ui.within("sidebar"));
    assert!(!open.ui.shown(&format!("issue-{key}")));
    assert_eq!(drawn(&mut open.ui, "issue-pane").size.width, px(759.));
}

#[gpui::test]
fn focus_moves_to_the_header_and_stays_through_the_load(cx: &mut TestAppContext) {
    for way in ["pointer", "enter"] {
        let mut open = open(cx);
        let (chip, epic) = (open.chip(), open.epic());
        let held = open.fake.hold_on(Call::ReadIssue, &epic);

        if way == "pointer" {
            open.ui.pointer_click_id(&chip);
        } else {
            open.ui.tab_to(&chip);
            open.ui.activate("enter");
        }

        some(open.ui.find("epic-loading"));
        assert!(open.ui.label("epic-pane-header").ends_with(&epic));
        none(open.ui.find("pane-title"));
        none(open.ui.find("description-heading"));
        none(open.ui.find("epic-children"));
        focus_is(&mut open.ui, "epic-pane-header");
        held.release();
        open.ui.await_has("description-heading");
        open.ui.settle();
        focus_is(&mut open.ui, "epic-pane-header");
    }
}

#[gpui::test]
fn a_failed_read_moves_focus_to_try_again_and_back_to_the_header(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (epic, row, child) = (open.epic(), open.child_row(), open.child());
    scenario::refuse_epic_read(&open.fake, &epic, 403, 1);
    scenario::refuse_child_read(&open.fake, &child, 1);

    open.open_epic();
    assert_eq!(
        open.ui.label("pane-error"),
        "HTTP 403: The fake refused this call with 403."
    );
    focus_is(&mut open.ui, "pane-retry");
    some(open.ui.rows());
    open.ui.activate("enter");
    focus_is(&mut open.ui, "epic-pane-header");
    open.ui.click(&row);

    assert_eq!(
        open.ui.label("pane-error"),
        "HTTP 500: The fake refused this call with 500."
    );
    none(open.ui.find("pane-title-loading"));
    none(open.ui.find("pane-title"));
    focus_is(&mut open.ui, "pane-retry");
    let held = open.fake.hold_on(Call::ReadIssue, &child);
    open.ui.activate("enter");
    focus_is(&mut open.ui, "pane-header");
    some(open.ui.find("pane-title-loading"));
    held.release();
    open.ui.await_has("pane-title");
    open.ui.settle();
    none(open.ui.find("pane-error"));
    focus_is(&mut open.ui, "pane-header");
}

#[gpui::test]
fn closing_returns_focus_to_the_control_the_manager_started_from(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let chip = open.chip();
    for (width, close) in [
        (1280., None),
        (1280., Some("pane-close")),
        (700., Some("pane-back")),
        (700., None),
    ] {
        open.ui.resize(width, 800.);
        open.open_child();
        match close {
            Some(id) => open.ui.click(id),
            None => open.ui.press("escape"),
        }
        closed(&mut open.ui);
        focus_is(&mut open.ui, &chip);
    }

    open.ui.resize(1280., 800.);
    open.ui.show_epics("CASE");
    let row = format!("epic-{}", open.epic());
    for (width, close) in [
        (1280., None),
        (1280., Some("pane-close")),
        (700., Some("pane-back")),
    ] {
        open.ui.resize(width, 800.);
        open.open_child_from_epics();
        match close {
            Some(id) => open.ui.click(id),
            None => open.ui.press("escape"),
        }
        closed(&mut open.ui);
        focus_is(&mut open.ui, &row);
    }
}

#[gpui::test]
fn closing_scrolls_the_origin_chip_back_into_view(cx: &mut TestAppContext) {
    let mut open = open_with(cx, |fake, _| add_issues(fake, 60, "Lowest"));
    open.ui.resize(1280., 400.);
    let chip = open
        .ui
        .rows()
        .into_iter()
        .map(|key| format!("issue-{key}-epic"))
        .find(|id| open.ui.has(id))
        .unwrap();
    open.ui.click(&chip);
    open.ui.scroll_to_end();
    none(open.ui.find(&chip));

    open.ui.click("epic-pane-close");
    open.ui.settle();

    focus_is(&mut open.ui, &chip);
}

#[gpui::test]
fn a_hidden_origin_sends_focus_to_the_list(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let chip = open.chip();
    open.open_epic();
    for kind in ["Bug", "Story", "Task"] {
        open.ui.tick_type(kind);
        if open.ui.find(&chip).is_none() {
            break;
        }
        open.ui.tick_type(kind);
    }
    none(open.ui.find(&chip));

    open.ui.click("epic-pane-close");

    closed(&mut open.ui);
    focus_is(&mut open.ui, "issue-list");
}

#[gpui::test]
fn an_open_edit_is_discarded_without_a_prompt_and_nothing_is_sent(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let row = open.child_row();
    open.open_child();

    open.ui.click("pane-title");
    open.ui.type_text(" and more");
    open.ui.pointer_click_id("pane-epic");
    some(open.ui.find("epic-pane"));
    open.ui.click(&row);
    assert_eq!(open.ui.label("pane-title"), TITLE);
    none(open.ui.find("pane-title-field"));

    open.ui.open_editor("description");
    open.ui.type_markdown("Unsaved words");
    open.ui.pointer_click_id("pane-epic");
    some(open.ui.find("epic-pane"));
    open.ui.click(&row);

    some(open.ui.find("description-edit"));
    none(open.ui.find("description-save"));
    assert_eq!(open.ui.writes(), 0);
}

#[gpui::test]
fn a_save_refused_after_leaving_shows_in_the_issues_next_showing(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (row, child) = (open.child_row(), open.child());
    open.open_child();
    open.fake.refuse_next_on(Call::EditIssue, &child, 400);
    let held = open.fake.hold_on(Call::EditIssue, &child);
    open.ui.click("pane-title");
    open.ui.type_text(" and more");
    open.ui.press("enter");
    some(open.ui.find("pane-title-saving"));

    open.ui.pointer_click_id("pane-epic");
    none(open.ui.find("pane-title-saving"));
    held.release();
    open.ui.settle();
    none(open.ui.find("pane-save-failure-0"));
    open.ui.click(&row);

    let line = open.ui.node("pane-save-failure-0");
    assert_eq!(line.role, Role::Alert);
    assert_eq!(
        line.label,
        "Title not saved: HTTP 400: The fake refused this call with 400."
    );
    open.ui.assert_unique_ids();
}

#[gpui::test]
fn the_window_takes_input_while_a_child_loads(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (child, row) = (open.child(), open.child_row());
    open.open_epic();
    let held = open.fake.hold_on(Call::ReadIssue, &child);
    open.ui.click(&row);
    some(open.ui.find("pane-title-loading"));

    open.ui.resize(1100., 700.);
    assert!(drawn(&mut open.ui, "issue-pane").right() <= px(1100.));
    open.ui.press("j");

    assert_eq!(open.ui.selected_rows().len(), 1);
    held.release();
}

#[gpui::test]
fn a_resize_hands_focus_from_close_to_back_and_back_again(cx: &mut TestAppContext) {
    let mut open = open(cx);
    open.open_epic();
    for (close, back) in [
        ("epic-pane-close", "epic-pane-back"),
        ("pane-close", "pane-back"),
    ] {
        open.ui.tab_to(close);
        open.ui.resize(860., 800.);
        open.ui.settle();
        focus_is(&mut open.ui, back);
        open.ui.resize(1280., 800.);
        open.ui.settle();
        focus_is(&mut open.ui, close);
        if close == "epic-pane-close" {
            let row = open.child_row();
            open.ui.click(&row);
        }
    }
}

#[gpui::test]
fn in_epics_a_childs_pane_takes_the_issue_keys(cx: &mut TestAppContext) {
    for width in [1280., 700.] {
        let mut open = open(cx);
        open.ui.show_epics("CASE");
        open.ui.resize(width, 800.);
        open.open_child_from_epics();
        let child = open.child();

        open.ui.press("/");
        none(open.ui.find("create-dialog"));
        shows_issue(&mut open.ui, &child);
        open.ui.press("s");
        assert!(
            open.ui.focused_id().unwrap().starts_with("status-"),
            "{:?}",
            open.ui.focused_id()
        );
        open.ui.press("a");
        some(open.ui.options());
        open.ui.press("escape");
        shows_issue(&mut open.ui, &child);
        open.ui.press("escape");

        closed(&mut open.ui);
        let row = format!("epic-{}", open.epic());
        focus_is(&mut open.ui, &row);
    }
}

#[gpui::test]
fn in_issues_an_epic_pane_scrolls_ignores_the_epic_lead_and_closes_on_esc(cx: &mut TestAppContext) {
    let mut open = open_with(cx, |fake, keys| {
        let epic = &keys.case.with_children;
        for at in 1..=30 {
            fake.with_world(|world| {
                let key = world.add_issue("CASE", "Task", &format!("Step {at}"), "Done", "Low");
                world.issue_mut(&key).unwrap().parent = Some(epic.clone());
            });
        }
    });
    let epic = open.epic();
    open.open_epic();
    let reads = open.ui.read_count();

    open.ui.press("e");
    shows_epic(&mut open.ui, &epic);
    none(open.ui.find("prop-list-search"));
    assert_eq!(open.ui.read_count(), reads);
    open.ui.press("s");
    assert_eq!(open.ui.focused_id().as_deref(), Some("status-options"));
    for key in ["a", "p", "l"] {
        open.ui.press(key);

        assert!(open.ui.has(LIST_SEARCH), "{key}");
        open.ui.press("escape");
        assert!(!open.ui.has(LIST_SEARCH), "{key}");
    }
    open.ui.tab_to("epic-pane-main");
    let before = drawn(&mut open.ui, "epic-children-heading").top();
    open.ui.press("pagedown");
    open.ui.redraw();
    assert!(drawn(&mut open.ui, "epic-children-heading").top() < before);
    assert_eq!(open.ui.selected_rows(), Vec::<String>::new());
    open.ui.press("escape");

    closed(&mut open.ui);
}

#[gpui::test]
fn in_issues_an_epic_pane_fits_and_keeps_its_focus_around_the_narrow_width(
    cx: &mut TestAppContext,
) {
    let mut open = open(cx);
    open.open_epic();
    open.ui.await_has("properties");
    open.ui.settle();

    open.ui.resize(861., 800.);

    assert!(drawn(&mut open.ui, "epic-pane").right() <= gpui::px(861.));
    open.ui.tab_to("prop-priority-value");
    for width in [860., 861.] {
        open.ui.resize(width, 800.);

        assert_eq!(open.ui.focused_id().as_deref(), Some("prop-priority-value"));
    }
}

#[gpui::test]
fn a_navigated_load_hides_a_title_still_being_saved(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (epic, child) = (open.epic(), open.child_row());
    open.open_epic();
    open.ui.await_has("pane-title");
    open.ui.settle();
    let save = open.fake.hold(Call::EditIssue);
    save_title(&mut open.ui, "Renamed");
    open.ui.click(&child);
    open.ui.await_has("pane-epic");
    let read = open.fake.hold_on(Call::ReadIssue, &epic);

    open.ui.pointer_click_id("pane-epic");

    some(open.ui.find("epic-loading"));
    none(open.ui.find("pane-title"));
    read.release();
    save.release();
}

#[gpui::test]
fn back_by_keyboard_returns_focus_to_the_chip(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let chip = open.chip();
    open.ui.resize(700., 800.);
    for (child, back, key) in [
        (true, "pane-back", "enter"),
        (true, "pane-back", "space"),
        (true, "pane-back", "escape"),
        (false, "epic-pane-back", "enter"),
        (false, "epic-pane-back", "escape"),
    ] {
        open.open_epic();
        if child {
            let row = open.child_row();
            open.ui.click(&row);
        }
        open.ui.tab_to(back);

        if key == "escape" {
            open.ui.press(key);
        } else {
            open.ui.activate(key);
        }

        closed(&mut open.ui);
        focus_is(&mut open.ui, &chip);
    }
}

#[gpui::test]
fn a_pane_that_covers_the_list_keeps_the_keyboard(cx: &mut TestAppContext) {
    for way in ["title", "description", "slash", "widened list"] {
        let mut open = open(cx);
        if way == "widened list" {
            open.open_epic();
            open.ui.tab_to("issue-list");
            open.ui.resize(700., 800.);
            open.ui.settle();
            focus_is(&mut open.ui, "epic-pane");
        } else {
            open.ui.resize(700., 800.);
            open.open_child();
            match way {
                "title" => {
                    open.ui.click("pane-title");
                    open.ui.press("escape");
                }
                "description" => {
                    open.ui.open_editor("description");
                    open.ui.press("escape");
                }
                _ => open.ui.press("/"),
            }
            focus_is(&mut open.ui, "pane-header");
        }

        open.ui.press("tab");
        assert!(open.ui.focused_id().is_some(), "{way}");
        open.ui.press("escape");

        closed(&mut open.ui);
        assert!(open.ui.focused_id().is_some(), "{way}");
    }
}

#[gpui::test]
fn a_row_opened_by_key_over_a_pane_takes_the_focus_it_held(cx: &mut TestAppContext) {
    for from_a_child_row in [false, true] {
        let mut open = open(cx);
        open.open_epic();
        if from_a_child_row {
            let row = open.child_row();
            open.ui.tab_to(&row);
        } else {
            focus_is(&mut open.ui, "epic-pane-header");
        }

        open.ui.press("j");

        some(open.ui.find("issue-pane"));
        focus_is(&mut open.ui, "pane-header");
        open.ui.press("escape");
        closed(&mut open.ui);
        assert!(open.ui.focused_id().is_some(), "{from_a_child_row}");
    }
}

#[gpui::test]
fn a_child_retry_in_issues_keeps_focus_in_the_pane(cx: &mut TestAppContext) {
    for width in [1280., 700.] {
        let mut open = open_with(cx, |fake, _| fake.refuse_next(Call::SearchChildren, 503));
        open.ui.resize(width, 800.);
        open.open_epic();
        open.ui.tab_to("epic-children-more");
        let held = open.fake.hold_on(Call::SearchChildren, "CASE");

        open.ui.activate("enter");

        some(open.ui.find("epic-children-loading"));
        focus_is(&mut open.ui, HEADING_ID);
        held.release();
        let row = open.child_row();
        open.ui.await_has(&row);
        open.ui.settle();
        focus_is(&mut open.ui, HEADING_ID);
    }
}

#[gpui::test]
fn closing_shows_an_origin_chip_scrolled_just_out_of_sight(cx: &mut TestAppContext) {
    for above in [20., 60., 120.] {
        let mut open = open_with(cx, |fake, _| add_issues(fake, 60, "Lowest"));
        open.ui.resize(1280., 400.);
        let chip = open
            .ui
            .rows()
            .into_iter()
            .map(|key| format!("issue-{key}-epic"))
            .find(|id| open.ui.has(id))
            .unwrap();
        open.ui.click(&chip);
        let row = drawn(&mut open.ui, chip.trim_end_matches("-epic"));
        let list = open.ui.rows_viewport();
        open.ui
            .scroll_rows_by(row.bottom() - list.top() + px(above));

        open.ui.click("epic-pane-close");
        open.ui.settle();

        focus_is(&mut open.ui, &chip);
        let shown = drawn(&mut open.ui, &chip);
        let list = open.ui.rows_viewport();
        assert!(
            shown.top() >= list.top() && shown.bottom() <= list.bottom(),
            "{above}: {shown:?} outside {list:?}"
        );
    }
}

#[gpui::test]
fn a_chip_leaves_the_list_where_a_selected_row_is_out_of_sight(cx: &mut TestAppContext) {
    let mut open = open_with(cx, |fake, _| add_issues(fake, 40, "Highest"));
    open.ui.resize(1280., 400.);
    open.ui.press("j");
    open.ui.press("escape");
    assert_eq!(open.ui.selected_rows().len(), 1);
    open.ui.scroll_to_end();
    let before = open.ui.scroll_top().item_ix;
    let chip = open
        .ui
        .rows()
        .into_iter()
        .map(|key| format!("issue-{key}-epic"))
        .find(|id| open.ui.has(id))
        .unwrap();

    open.ui.click(&chip);

    some(open.ui.find("epic-pane"));
    assert_eq!(open.ui.scroll_top().item_ix, before);
    open.ui.click("epic-pane-close");
    closed(&mut open.ui);
    assert_eq!(open.ui.scroll_top().item_ix, before);
}

#[gpui::test]
fn another_projects_epic_chip_is_a_label_with_its_tip(cx: &mut TestAppContext) {
    let mut open = open(cx);
    let (child, epic) = (open.keys.foreign_child.clone(), open.epic());
    open.ui.click("project-OPS");
    let row_chip = format!("issue-{child}-epic");
    let full = format!("{epic} Intake form v3");
    let reads = open.ui.read_count();

    for (chip, tooltip) in [(row_chip.as_str(), epic.clone()), ("pane-epic", full)] {
        if chip == "pane-epic" {
            open.ui.click(&format!("issue-{child}"));
        }
        let reads = open.ui.read_count();

        let node = open.ui.node(chip);

        assert_eq!(node.role, Role::Label, "{chip}");
        assert_eq!(node.description, Some(tooltip), "{chip}");
        assert!(node.focus.is_none() && node.handler.is_none(), "{chip}");
        open.ui.pointer_click_id(chip);
        none(open.ui.find("epic-pane"));
        if chip == "pane-epic" {
            assert_eq!(open.ui.read_count(), reads);
        }
    }
    assert!(open.ui.read_count() > reads);
}
