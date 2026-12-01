#![allow(clippy::unwrap_used)]

use std::time::Duration;

use gpui::{AssetSource as _, Bounds, Pixels, TestAppContext, px};
use j4m_app::assets::AppAssets;
use j4m_app::strings;
use j4m_app::views::create_dialog::WARNING_ICON;
use j4m_app::views::epics_list::EMPTY_ICON;
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::fake::scenarios;
use jira_api::fake::{Call, FakeJira, status_400};
use support::epics::{
    EMPTY_NEW_EPIC, NEW_EPIC, case_world, empty_world, epics_of, focus_is, go_epics, open_dialog,
};
use support::{Ui, field_id, field_input, open_as};

mod support;

const CASE_FIELDS: [&str; 9] = [
    "Reporter",
    "Priority",
    "Assignee",
    "Labels",
    "Components",
    "Fix versions",
    "Due date",
    "Team",
    "Flagged",
];
const LAST_FIELD: usize = CASE_FIELDS.len() - 1;

fn case_dialog<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = epics_of(cx, fake);
    ui.resize(1280., 800.);
    open_dialog(&mut ui, NEW_EPIC);
    ui
}

fn cells(ui: &mut Ui<'_>) -> Vec<Bounds<Pixels>> {
    CASE_FIELDS
        .iter()
        .map(|name| {
            let field = field_id(ui, name);
            ui.bounds(&format!("create-field-{field}"))
        })
        .collect()
}

fn near(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() <= px(1.5)
}

#[gpui::test]
fn the_dialog_hangs_an_eighth_down_and_shows_every_case_field_in_two_columns(
    cx: &mut TestAppContext,
) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);

    let card = ui.bounds("create-dialog");
    assert!(near(card.size.width, px(680.)), "{card:?}");
    assert!(near(card.top(), px(96.)), "{card:?}");
    let cells = cells(&mut ui);
    let environment = field_id(&mut ui, "Environment");
    let environment = ui.bounds(&format!("create-field-{environment}"));
    let pairs = [&cells[0..2], &cells[2..4], &cells[4..6], &cells[7..9]];
    for pair in pairs {
        assert!(near(pair[0].top(), pair[1].top()), "{pair:?}");
        assert!(pair[0].right() < pair[1].left(), "{pair:?}");
        assert!(near(pair[0].size.width, pair[1].size.width), "{pair:?}");
    }
    let due = cells[6];
    assert!(near(due.left(), cells[0].left()), "{due:?} {cells:?}");
    assert!(near(due.size.width, cells[0].size.width), "{due:?}");
    assert!(environment.top() >= due.bottom(), "{environment:?} {due:?}");
    assert!(near(environment.left(), cells[0].left()), "{environment:?}");
    assert!(
        near(environment.right(), cells[1].right()),
        "{environment:?} {cells:?}"
    );
    assert!(cells[7].top() >= environment.bottom(), "{cells:?}");
    for cell in &cells {
        assert!(cell.size.height <= px(34.), "{cell:?}");
    }
    let submit = ui.bounds("create-submit");
    assert!(
        cells[LAST_FIELD].bottom() < submit.top(),
        "{cells:?} {submit:?}"
    );
    assert!(card.bottom() <= px(800.), "{card:?}");
}

#[gpui::test]
fn a_field_name_sits_beside_its_value(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);

    let field = field_id(&mut ui, "Priority");
    let cell = ui.bounds(&format!("create-field-{field}"));
    let value = ui.bounds(&format!("create-field-{field}-picker"));
    assert!(
        near(value.left() - cell.left(), px(118.)),
        "{cell:?} {value:?}"
    );
    assert!(near(value.right(), cell.right()), "{cell:?} {value:?}");
    assert!(value.size.height <= px(28.), "{value:?}");
}

#[gpui::test]
fn a_narrow_window_stacks_the_fields_in_one_column(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);

    ui.resize(640., 800.);
    let cells = cells(&mut ui);
    for pair in cells.windows(2) {
        assert!(pair[1].top() >= pair[0].bottom(), "{pair:?}");
        assert!(near(pair[0].left(), pair[1].left()), "{pair:?}");
    }
}

#[gpui::test]
fn the_text_boxes_come_first_and_the_project_line_sits_under_the_fields(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);

    assert_eq!(
        ui.node("create-summary").placeholder.as_deref(),
        Some(strings::SUMMARY)
    );
    assert_eq!(
        ui.node("create-description").placeholder.as_deref(),
        Some("Description, in Markdown")
    );
    let description = ui.bounds("create-description");
    assert!(description.size.height >= px(108.), "{description:?}");
    let header = ui.bounds("create-fields-header");
    assert!(header.top() >= description.bottom(), "{header:?}");
    let last = cells(&mut ui)[LAST_FIELD];
    let line = ui.bounds("create-line");
    let cancel = ui.bounds("create-cancel");
    assert!(line.top() >= last.bottom(), "{line:?} {last:?}");
    assert!(line.right() <= cancel.left(), "{line:?} {cancel:?}");
    assert!(
        line.top() < cancel.bottom() && cancel.top() < line.bottom(),
        "{line:?} {cancel:?}"
    );
}

#[gpui::test]
fn the_head_ends_in_a_close_button_that_closes_the_dialog(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);

    let card = ui.bounds("create-dialog");
    let title = ui.bounds("create-title");
    let close = ui.bounds("create-close");
    assert!(
        card.right() - close.right() <= px(18.),
        "{close:?} {card:?}"
    );
    assert!(
        close.top() < title.bottom() && title.top() < close.bottom(),
        "{close:?} {title:?}"
    );
    assert!(close.bottom() <= ui.bounds("create-summary").top());
    assert_eq!(ui.label("create-close"), strings::CLOSE);

    ui.click("create-close");

    assert!(!ui.has("create-dialog"));
    focus_is(&mut ui, NEW_EPIC);
}

#[gpui::test]
fn every_icon_on_the_dialog_and_the_top_bar_is_bundled(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);

    let marks: Vec<(String, String)> = ui
        .nodes()
        .into_iter()
        .filter_map(|node| node.mark.map(|mark| (node.id, mark)))
        .collect();

    let drawn = marks
        .iter()
        .map(|(id, mark)| (id.as_str(), mark.as_str()))
        .chain([
            ("create-result", WARNING_ICON),
            ("epics-empty-icon", EMPTY_ICON),
        ]);
    for (id, mark) in drawn {
        assert!(
            matches!(AppAssets.load(mark), Ok(Some(_))),
            "{id} draws the missing icon {mark}"
        );
    }
    for id in ["create-close", "refresh", NEW_EPIC] {
        assert!(marks.iter().any(|(known, _)| known == id), "{id}");
    }
}

#[gpui::test]
fn the_close_button_is_locked_while_a_create_is_in_flight(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);
    let held = fake.hold(Call::CreateIssue);
    ui.type_summary("Checkout in one step");

    ui.activate("ctrl-enter");

    assert!(ui.node("create-close").disabled);
    held.release();
    ui.settle();
}

#[gpui::test]
fn a_failed_create_sits_in_a_box_between_the_fields_and_the_footer(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);
    ui.type_summary("Checkout in one step");
    fake.fail_next(
        Call::CreateIssue,
        JiraError::status(500, vec!["The index is offline".to_owned()]),
    );

    ui.click("create-submit");

    let last = cells(&mut ui)[LAST_FIELD];
    let alert = ui.bounds("create-result");
    let error = ui.bounds("create-error");
    let outcome = ui.bounds("create-outcome");
    let submit = ui.bounds("create-submit");
    assert!(alert.top() >= last.bottom(), "{alert:?} {last:?}");
    assert!(alert.bottom() < submit.top(), "{alert:?} {submit:?}");
    for line in [error, outcome] {
        assert!(alert.contains(&line.origin), "{alert:?} {line:?}");
        assert!(line.bottom() <= alert.bottom(), "{alert:?} {line:?}");
    }
    assert_eq!(ui.label("create-outcome"), copy::NOTHING_CREATED);
}

#[gpui::test]
fn the_unfillable_field_is_explained_across_both_columns(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::epic_create_records(&fake);
    let mut ui = epics_of(cx, &fake);
    ui.resize(1280., 800.);
    go_epics(&mut ui, "OPS");
    open_dialog(&mut ui, NEW_EPIC);

    let field = field_id(&mut ui, "Affected service");
    let card = ui.bounds("create-dialog");
    let half = field_id(&mut ui, "Priority");
    let half = ui.bounds(&format!("create-field-{half}"));
    let cell = ui.bounds(&format!("create-field-{field}"));
    let stop = ui.bounds(&format!("create-field-{field}-stop"));
    let link = ui.bounds(&format!("create-field-{field}-browser"));
    let submit = ui.bounds("create-submit");
    assert!(near(cell.size.width, half.size.width), "{cell:?} {half:?}");
    assert!(stop.size.width + link.size.width > half.size.width * 1.5);
    assert!(card.right() - link.right() <= px(32.), "{link:?} {card:?}");
    assert!(link.left() >= stop.right(), "{link:?} {stop:?}");
    assert!(stop.top() >= cell.bottom(), "{stop:?} {cell:?}");
    assert!(stop.bottom() < submit.top(), "{stop:?} {submit:?}");
}

#[gpui::test]
fn the_explanation_of_an_unfillable_field_offers_the_browser(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::epic_create_records(&fake);
    let mut ui = epics_of(cx, &fake);
    ui.resize(1280., 800.);
    go_epics(&mut ui, "OPS");
    open_dialog(&mut ui, NEW_EPIC);
    let field = field_id(&mut ui, "Affected service");
    let link = format!("create-field-{field}-browser");
    assert_eq!(ui.label(&link), strings::CREATE_IN_BROWSER);

    ui.click(&link);
    ui.settle();

    assert_eq!(ui.rig.opener.opened().len(), 1);
}

#[gpui::test]
fn new_epic_ends_the_top_bar_at_both_widths(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);

    for width in [1280., 860.] {
        ui.resize(width, 800.);
        let bar = ui.bounds("header");
        let refresh = ui.bounds("refresh");
        let new_epic = ui.bounds(NEW_EPIC);
        let toolbar = ui.bounds("epics-show-done");
        assert!(near(bar.size.height, px(44.)), "{bar:?}");
        assert!(bar.contains(&new_epic.center()), "{new_epic:?} {bar:?}");
        assert!(new_epic.left() >= refresh.right(), "{new_epic:?}");
        assert!(bar.right() - new_epic.right() <= px(14.), "{new_epic:?}");
        assert!(new_epic.bottom() <= toolbar.top(), "{toolbar:?}");
    }
}

#[gpui::test]
fn the_top_bar_reads_as_a_trail_with_an_icon_refresh(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    ui.resize(1280., 800.);

    let project = ui.bounds("header-project");
    let view = ui.bounds("header-view");
    assert!(project.right() < view.left(), "{project:?} {view:?}");
    assert_eq!(ui.label("refresh"), copy::REFRESH);
    let refresh = ui.bounds("refresh");
    assert!(refresh.size.width <= px(30.), "{refresh:?}");
}

#[gpui::test]
fn the_empty_view_offers_new_epic_with_its_icon_under_the_explanation(cx: &mut TestAppContext) {
    let fake = empty_world();
    let mut ui = epics_of(cx, &fake);
    ui.resize(1280., 800.);

    let block = ui.bounds("epics-empty");
    let icon = ui.bounds("epics-empty-icon");
    let heading = ui.bounds("epics-empty-heading");
    let line = ui.bounds("epics-empty-line");
    let action = ui.bounds(EMPTY_NEW_EPIC);
    assert!(action.top() >= line.bottom(), "{action:?} {line:?}");
    assert!(line.size.width <= px(381.), "{line:?}");
    assert_eq!(ui.node(EMPTY_NEW_EPIC).mark, ui.node(NEW_EPIC).mark);
    assert!(near(icon.top() - block.top(), px(80.)), "{icon:?}");
    assert!(near(icon.size.height, px(28.)), "{icon:?}");
    assert!(near(heading.top() - icon.bottom(), px(10.)), "{heading:?}");
}

#[gpui::test]
fn the_no_epic_type_view_keeps_its_mark_and_place(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenarios::no_epic_type(&fake, "CASE");
    let mut ui = epics_of(cx, &fake);
    ui.resize(1280., 800.);

    let block = ui.bounds("epics-no-type");
    let heading = ui.bounds("epics-no-type-heading");
    assert!(
        near(heading.top() - block.top(), px(60.)),
        "{heading:?} {block:?}"
    );
}

#[gpui::test]
fn the_created_toast_floats_at_the_bottom_centre_and_moves_nothing(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = epics_of(cx, &fake);
    ui.resize(1280., 800.);
    let before = (ui.bounds("header"), ui.bounds("epics-show-done"));
    open_dialog(&mut ui, NEW_EPIC);
    ui.type_summary("Checkout in one step");

    ui.click("create-submit");
    ui.await_has("message-open");

    assert_eq!((ui.bounds("header"), ui.bounds("epics-show-done")), before);
    let toast = ui.bounds("message-toast");
    assert!(near(toast.center().x, px(640.)), "{toast:?}");
    assert!(near(toast.bottom(), px(782.)), "{toast:?}");
    assert!(toast.size.height <= px(48.), "{toast:?}");
    let open = ui.bounds("message-open");
    assert!(toast.contains(&open.center()), "{toast:?} {open:?}");
    assert!(toast.contains(&ui.bounds("message").center()));

    ui.click("message-open");
    assert!(!ui.has("message-open"));
    assert!(ui.cx.debug_bounds("message-toast").is_none());
}

#[gpui::test]
fn a_toast_over_the_dialog_leaves_by_itself_and_esc_still_cancels(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = Ui::signed_in_to_epics(cx, &fake);
    ui.resize(1280., 460.);
    open_dialog(&mut ui, NEW_EPIC);
    let toast = ui.bounds("message-toast");
    assert!(ui.bounds("create-dialog").intersects(&toast), "{toast:?}");

    ui.press("escape");
    assert!(!ui.has("create-dialog"));
    open_dialog(&mut ui, NEW_EPIC);
    ui.advance(Duration::from_secs(5));
    assert!(ui.cx.debug_bounds("message-toast").is_none());

    ui.click("create-cancel");
    assert!(!ui.has("create-dialog"));
}

#[gpui::test]
fn a_long_field_name_wraps_before_its_value(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.resize(1280., 800.);
    ui.click("project-CASE1");
    open_as(&mut ui, "Story");
    let field = field_id(&mut ui, "Story point estimate");

    let name = ui.bounds(&format!("create-field-{field}-name"));
    let value = ui.bounds(&format!("create-field-{field}-input"));
    assert!(name.right() <= value.left(), "{name:?} {value:?}");
}

#[gpui::test]
fn a_choice_wider_than_its_column_stays_inside_it(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    ui.click("project-OPS");
    open_as(&mut ui, "Story");
    ui.resize(240., 800.);
    let field = field_id(&mut ui, "Escalation");

    let cell = ui.bounds(&format!("create-field-{field}"));
    let prefix = format!("create-field-{field}-option-");
    let options: Vec<String> = ui
        .nodes()
        .into_iter()
        .map(|node| node.id)
        .filter(|id| id.starts_with(&prefix))
        .collect();
    assert_eq!(options.len(), 4);
    for option in options {
        let bounds = ui.bounds(&option);
        assert!(bounds.right() <= cell.right(), "{bounds:?} {cell:?}");
    }
}

#[gpui::test]
fn the_empty_boxes_of_the_dialog_say_what_to_type(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");

    let due = field_input(&mut ui, "Due date");
    assert_eq!(
        ui.node(&due).placeholder.as_deref(),
        Some(strings::DATE_HINT)
    );
    let criteria = field_input(&mut ui, "Acceptance criteria");
    assert_eq!(
        ui.node(&criteria).placeholder.as_deref(),
        Some("Acceptance criteria, in Markdown")
    );
}

#[gpui::test]
fn a_narrow_issue_dialog_keeps_the_footer_notes_clear_of_cancel(cx: &mut TestAppContext) {
    let mut ui = Ui::signed_in_with(cx, &FakeJira::mockup_world());
    open_as(&mut ui, "Story");
    ui.resize(360., 800.);

    let cancel = ui.bounds("create-cancel");
    for note in ["create-line", "create-landing"] {
        let bounds = ui.bounds(note);
        assert!(bounds.right() <= cancel.left(), "{note} {bounds:?}");
    }
}

#[gpui::test]
fn the_borderless_text_box_with_focus_is_underlined(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);
    ui.focus_node("create-summary");
    assert!(ui.cx.debug_bounds("create-summary-focus").is_some());
    assert!(ui.cx.debug_bounds("create-description-focus").is_none());

    ui.focus_node("create-description");

    assert!(ui.cx.debug_bounds("create-summary-focus").is_none());
    assert!(ui.cx.debug_bounds("create-description-focus").is_some());
}

#[gpui::test]
fn a_refused_description_keeps_its_text_off_the_red_border(cx: &mut TestAppContext) {
    let (fake, _) = case_world();
    let mut ui = case_dialog(cx, &fake);
    ui.type_summary("Checkout in one step");
    let inset = |ui: &mut Ui<'_>| {
        let border = ui.bounds("create-description").left();
        ui.bounds("create-description-text").left() - border
    };
    let plain = inset(&mut ui);
    fake.fail_next(
        Call::CreateIssue,
        status_400(&[], &[("description", "Too long")]),
    );

    ui.click("create-submit");

    assert!(ui.node("create-description").invalid);
    assert!(near(inset(&mut ui) - plain, px(6.)), "{plain:?}");
}
