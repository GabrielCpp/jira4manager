#![allow(clippy::unwrap_used)]

use adf::{from_markdown, to_markdown};
use gpui::{Role, ScrollDelta, ScrollEvent, TestAppContext, point, px};
use j4m_core::copy;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use serde_json::{Value, json};
use support::content::{
    CANCEL, DESCRIPTION, EDIT, FIELD, OTHER, PREVIEW, PREVIEW_TAB, REQUIRED_PREFIX, STORY, WRITE,
    leave_the_story_and_return, open_with_a_required_paragraph, opened, seeded,
};
use support::screen_fields::without_edit_field;
use support::{
    Setup, Ui, description_case, none, screen_field, seed_field, some, stored_field, story,
};

mod support;

const SAVE: &str = "description-editor-save";
const CRITERIA: &str = "Acceptance criteria";
const BROWSE: &str = "https://acme-labs.atlassian.net/browse/";

fn words(text: &str) -> Value {
    json!({"type": "paragraph", "content": [{"type": "text", "text": text}]})
}

fn doc(content: &Value) -> Value {
    json!({"type": "doc", "version": 1, "content": content})
}

fn table() -> Value {
    doc(
        &json!([{"type": "table", "content": [{"type": "tableRow", "content": [
        {"type": "tableCell", "content": [words("cell")]}]}]}]),
    )
}

fn assert_closed_on(ui: &mut Ui<'_>, prefix: &str) {
    assert!(!ui.has(&format!("{prefix}-editor-write")));
    assert!(!ui.has(&format!("{prefix}-editor-save")));
    assert!(ui.has(&format!("{prefix}-edit")));
}

#[gpui::test]
fn the_buttons_follow_the_content_of_the_description(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    seed_field(&fake, "CASE-1", DESCRIPTION, "supported_only");
    scenario::with_no_description(&fake, "CASE-3");
    seed_field(&fake, OTHER, DESCRIPTION, "empty_document");
    seed_field(&fake, "CASE-5", DESCRIPTION, "blank_paragraph");
    let edit = copy::edit_label(copy::DESCRIPTION);
    let add = copy::add_label(copy::DESCRIPTION);
    let mut ui = Ui::signed_in_with(cx, &fake);
    for (key, label, empty) in [
        ("CASE-1", &edit, false),
        ("CASE-3", &add, true),
        (OTHER, &add, true),
        ("CASE-5", &edit, false),
    ] {
        ui.open_issue(key);
        assert_eq!(ui.label(EDIT), *label, "{key}");
        assert_eq!(ui.node(EDIT).role, Role::Button, "{key}");
        assert_eq!(ui.has("description-empty"), empty, "{key}");
    }
}

#[gpui::test]
fn a_description_off_the_edit_screen_has_no_button(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let rig = Setup::new().jira(&fake).start();
    let mut ui = without_edit_field(rig, DESCRIPTION).open(cx);
    ui.sign_in();
    ui.open_issue(STORY);
    assert!(ui.has("description-block-0"));
    assert!(!ui.has(EDIT));
    assert!(!ui.has("description-lock"));
}

#[gpui::test]
fn a_paragraph_field_draws_rich_content_with_edit_or_add(cx: &mut TestAppContext) {
    let story = story(STORY, "supported_only", "criteria");
    let environment = screen_field(&story.fake, "CASE-5", "Environment");
    let mut ui = opened(cx, &story.fake);
    let prefix = &story.prefix;
    assert_eq!(
        ui.label(&format!("{prefix}-edit")),
        copy::edit_label(CRITERIA)
    );
    assert_eq!(ui.node(&format!("{prefix}-block-0")).role, Role::List);

    ui.open_issue("CASE-5");
    ui.click("empty-fields");
    let environment = format!("paragraph-{environment}");
    assert_eq!(
        ui.label(&format!("{environment}-empty")),
        copy::EMPTY_PARAGRAPH
    );
    assert_eq!(
        ui.label(&format!("{environment}-edit")),
        copy::add_label("Environment")
    );

    ui.open_issue("CASE-3");
    ui.click("empty-fields");
    assert_eq!(
        ui.label(&format!("{environment}-empty")),
        copy::EMPTY_PARAGRAPH
    );
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("paragraph-") && !node.id.starts_with(&environment)),
    );
}

#[gpui::test]
fn a_paragraph_reads_like_the_description_before_edit_and_after_save(cx: &mut TestAppContext) {
    let story = story(STORY, "criteria", "criteria");
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    let before = ui.shown_within(&prefix);
    some(&before);
    assert_eq!(before, ui.shown_within(DESCRIPTION));

    ui.open_editor(&prefix);
    let changed = ui
        .editor_text()
        .replace("Reviewers see cases by age", "Reviewers see cases by owner");
    ui.type_markdown(&changed);
    ui.press("ctrl-enter");

    let stored = stored_field(&story.fake, STORY, &story.criteria);
    scenario::with_rich_description(&story.fake, OTHER, stored);
    let after = ui.shown_within(&prefix);
    assert_ne!(after, before);
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.contains("-line-")),
    );
    ui.open_issue(OTHER);
    assert_eq!(ui.shown_within(DESCRIPTION), after);
}

#[gpui::test]
fn the_heading_line_has_no_button_while_open_and_a_disabled_one_while_saving(
    cx: &mut TestAppContext,
) {
    let fake = seeded("supported_only");
    let mut ui = opened(cx, &fake);
    ui.open_editor(DESCRIPTION);
    assert!(ui.has("description-heading"));
    assert!(!ui.has(EDIT));

    let held = fake.hold(Call::EditIssue);
    ui.type_markdown("New words");
    ui.click(SAVE);

    assert!(ui.node(EDIT).disabled);
    assert_eq!(ui.label("description-saving"), "Saving");
    assert_eq!(ui.node("description-saving").role, Role::Status);
    assert!(!ui.click_without_settling(EDIT));
    ui.focus_node(EDIT);
    ui.activate("enter");
    assert!(!ui.has(FIELD));
    assert_eq!(ui.edit_bodies().len(), 1);

    held.release();
    ui.settle();
    assert!(!ui.has("description-saving"));
    assert!(!ui.node(EDIT).disabled);
}

#[gpui::test]
fn a_locked_paragraph_has_a_note_and_open_in_browser_and_no_editor(cx: &mut TestAppContext) {
    let story = story(STORY, "supported_only", "with_a_panel");
    let tabled = screen_field(&story.fake, OTHER, CRITERIA);
    scenario::with_rich_field(&story.fake, OTHER, &tabled, &table());
    let mut ui = opened(cx, &story.fake);
    let prefix = &story.prefix;
    for (key, note) in [
        (STORY, "Holds a panel. Edit in the browser."),
        (OTHER, "Holds a table. Edit in the browser."),
    ] {
        ui.open_issue(key);
        assert_eq!(ui.label(&format!("{prefix}-lock")), note);
        assert_eq!(ui.labels_of(prefix, Role::Note), [note]);
        let open = format!("{prefix}-lock-open");
        assert_eq!(ui.label(&open), copy::open_field_in_browser(CRITERIA));
        assert!(!ui.has(&format!("{prefix}-edit")));
        ui.click(&open);
        assert_eq!(ui.opened_url(), Some(format!("{BROWSE}{key}")));
    }
}

#[gpui::test]
fn a_locked_paragraph_body_shows_placeholders_like_the_description(cx: &mut TestAppContext) {
    let held = doc(&json!([
        words("Read only words"),
        {"type": "panel", "attrs": {"panelType": "info"}, "content": [words("inside")]},
        {"type": "paragraph", "content": [{"type": "emoji", "attrs": {"shortName": ":smile:"}}]},
    ]));
    let story = story(STORY, "supported_only", "criteria");
    scenario::with_rich_field(&story.fake, STORY, &story.criteria, &held);
    let mut ui = opened(cx, &story.fake);
    let prefix = &story.prefix;
    assert_eq!(ui.label(&format!("{prefix}-block-0")), "Read only words");
    assert_eq!(
        ui.label(&format!("{prefix}-placeholder-0")),
        copy::not_shown("Panel")
    );
    assert!(ui.has(&format!("{prefix}-placeholder-0-open")));
    assert_eq!(
        ui.label(&format!("{prefix}-inline-0")),
        copy::not_shown_label("Emoji")
    );
}

#[gpui::test]
fn edit_opens_a_focused_write_tab_on_the_markdown_and_sends_nothing(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let markdown = to_markdown(Some(&description_case("supported_only"))).unwrap();
    let mut ui = opened(cx, &fake);
    let sent = ui.rig.jira.requests().len();
    for way in ["click", "enter", "space"] {
        if way == "click" {
            ui.open_editor(DESCRIPTION);
        } else {
            ui.tab_to(EDIT);
            ui.activate(way);
        }
        assert_eq!(ui.node(WRITE).role, Role::Tab, "{way}");
        assert!(ui.node(WRITE).selected, "{way}");
        assert!(!ui.node(PREVIEW_TAB).selected, "{way}");
        assert_eq!(ui.label(FIELD), "Description", "{way}");
        assert!(ui.editor_focused(), "{way}");
        assert_eq!(ui.editor_text(), markdown, "{way}");
        assert_eq!(ui.editor_caret(), markdown.len(), "{way}");
        ui.click(CANCEL);
        assert_closed_on(&mut ui, DESCRIPTION);
    }
    assert_eq!(ui.rig.jira.requests().len(), sent);
}

#[gpui::test]
fn letters_type_into_the_field_and_never_run_a_shortcut(cx: &mut TestAppContext) {
    let fake = seeded("blank_paragraph");
    let mut ui = opened(cx, &fake);
    let selected = ui.selected_rows();
    ui.open_editor(DESCRIPTION);
    let before = ui.editor_text();

    ui.type_text("/jkcsapelJKCSAPEL");
    ui.press("enter");
    ui.type_text("x");

    let typed = format!("{before}/jkcsapelJKCSAPEL\nx");
    assert_eq!(ui.editor_text(), typed);
    assert!(ui.editor_focused());
    ui.tab_to(WRITE);
    for key in ["j", "k", "c", "s", "a", "p", "e", "l", "/", "enter"] {
        ui.press(key);
    }
    assert_eq!(ui.editor_text(), typed);
    assert_eq!(ui.selected_rows(), selected);
    assert!(!ui.has("create-summary"));
    assert!(ui.has(FIELD));
    assert_eq!(ui.filter_value(), "");
    assert_eq!(ui.writes(), 0);
}

#[gpui::test]
fn preview_draws_the_converted_text_and_write_keeps_the_caret(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let mut ui = opened(cx, &fake);
    let read_only = ui.shown_within(DESCRIPTION);
    ui.open_editor(DESCRIPTION);
    let text = ui.editor_text();
    assert!(text.contains("@[Ada Lovelace](accountId:"), "{text}");
    let caret = text.find('\n').unwrap() + 3;
    let state = ui.content_editor();
    ui.cx.update(|_, app| {
        state.update(app, |state, cx| state.set_selected_range(caret..caret, cx));
    });
    let sent = ui.rig.jira.requests().len();

    ui.click(PREVIEW_TAB);

    assert!(ui.node(PREVIEW_TAB).selected);
    assert!(!ui.node(WRITE).selected);
    assert_eq!(ui.node(PREVIEW).role, Role::Document);
    assert!(!ui.has(FIELD));
    assert_eq!(ui.shown_within("description-preview"), read_only);

    ui.click(WRITE);

    assert!(ui.editor_focused());
    assert_eq!(ui.editor_text(), text);
    assert_eq!(ui.editor_caret(), caret);
    assert_eq!(ui.rig.jira.requests().len(), sent);
}

#[gpui::test]
fn a_pointer_press_on_preview_moves_focus_to_the_preview(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let mut ui = opened(cx, &fake);
    ui.open_editor(DESCRIPTION);
    assert!(ui.editor_focused());

    ui.pointer_click_id(PREVIEW_TAB);

    assert_eq!(ui.focused_id().as_deref(), Some(PREVIEW));
    ui.press("escape");
    assert!(!ui.has(PREVIEW));
    assert!(ui.has(EDIT));
}

#[gpui::test]
fn a_keyboard_press_on_the_preview_tab_keeps_focus_on_the_tab(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let mut ui = opened(cx, &fake);
    ui.open_editor(DESCRIPTION);
    ui.tab_to(PREVIEW_TAB);

    ui.activate("enter");

    assert!(ui.node(PREVIEW_TAB).selected);
    assert_eq!(ui.focused_id().as_deref(), Some(PREVIEW_TAB));
}

fn assert_the_long_preview_starts_in_view(ui: &mut Ui<'_>) {
    let main = ui.bounds("pane-main");
    let preview = ui.bounds(PREVIEW);
    assert!(preview.size.height > main.size.height, "{preview:?}");
    for id in [PREVIEW_TAB, "description-preview-block-0"] {
        let found = ui.bounds(id);
        assert!(
            found.top() >= main.top() && found.top() < main.bottom(),
            "{id} left the view: {found:?} in {main:?}"
        );
    }
}

fn scroll_the_pane(ui: &mut Ui<'_>, by: f32) {
    let position = ui.bounds("pane-main").center();
    ui.cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..ScrollEvent::default()
    });
    ui.settle();
}

#[gpui::test]
fn a_pointer_press_on_preview_keeps_the_start_of_a_long_text_in_view(cx: &mut TestAppContext) {
    let fake = seeded("twenty_thousand_characters");
    let mut ui = opened(cx, &fake);
    ui.open_editor(DESCRIPTION);

    ui.pointer_click_id(PREVIEW_TAB);

    assert_eq!(ui.focused_id().as_deref(), Some(PREVIEW));
    assert_the_long_preview_starts_in_view(&mut ui);
}

#[gpui::test]
fn tab_onto_a_long_preview_keeps_its_start_in_view(cx: &mut TestAppContext) {
    let fake = seeded("twenty_thousand_characters");
    let mut ui = opened(cx, &fake);
    ui.open_editor(DESCRIPTION);
    ui.tab_to(PREVIEW_TAB);
    ui.activate("enter");

    ui.press("tab");

    assert_eq!(ui.focused_id().as_deref(), Some(PREVIEW));
    assert_the_long_preview_starts_in_view(&mut ui);
}

#[gpui::test]
fn focus_moving_onto_a_long_preview_on_screen_does_not_scroll_it(cx: &mut TestAppContext) {
    let fake = seeded("twenty_thousand_characters");
    let mut ui = opened(cx, &fake);
    ui.open_editor(DESCRIPTION);
    ui.tab_to(PREVIEW_TAB);
    ui.activate("enter");
    scroll_the_pane(&mut ui, -1000.);
    let read = ui.bounds(PREVIEW);
    assert!(read.top() < ui.bounds("pane-main").top(), "{read:?}");

    ui.pointer_click_id("pane-main");

    assert_eq!(ui.focused_id().as_deref(), Some(PREVIEW));
    assert_eq!(ui.bounds(PREVIEW), read);

    ui.tab_to(CANCEL);
    let end = ui.bounds(PREVIEW);
    assert_ne!(end, read);
    ui.press("shift-tab");
    assert_eq!(ui.focused_id().as_deref(), Some(PREVIEW));
    assert_eq!(ui.bounds(PREVIEW), end);
}

#[gpui::test]
fn a_long_preview_below_the_view_shows_its_start_when_focused(cx: &mut TestAppContext) {
    let story = story(STORY, "large", "twenty_thousand_characters");
    let tab = format!("{}-editor-preview-tab", story.prefix);
    let preview = format!("{}-editor-preview", story.prefix);
    let mut ui = opened(cx, &story.fake);
    ui.open_editor(&story.prefix);
    ui.click(&tab);
    ui.focus_node(&tab);
    scroll_the_pane(&mut ui, 1_000_000.);
    let main = ui.bounds("pane-main");
    assert!(ui.bounds(&preview).top() >= main.bottom());

    ui.focus_node(&preview);

    assert_eq!(ui.bounds(&preview).top(), main.top());
}

#[gpui::test]
fn an_empty_preview_reads_the_empty_text_of_its_block(cx: &mut TestAppContext) {
    let story = story(STORY, "empty_document", "criteria");
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    ui.open_editor(DESCRIPTION);
    ui.click(PREVIEW_TAB);
    assert_eq!(ui.label("description-preview-empty"), copy::NO_DESCRIPTION);
    ui.click(CANCEL);

    ui.open_editor(&prefix);
    ui.type_markdown("");
    ui.click(&format!("{prefix}-editor-preview-tab"));
    assert_eq!(
        ui.label(&format!("{prefix}-preview-empty")),
        copy::EMPTY_PARAGRAPH
    );
}

const PLACES: [&str; 6] = [FIELD, WRITE, PREVIEW_TAB, SAVE, CANCEL, PREVIEW];

fn change_and_focus(ui: &mut Ui<'_>, text: &str, place: &str) {
    ui.open_editor(DESCRIPTION);
    ui.type_markdown(text);
    if place == PREVIEW {
        ui.click(PREVIEW_TAB);
    }
    ui.focus_node(place);
}

#[gpui::test]
fn esc_cancels_from_every_place_in_the_editor(cx: &mut TestAppContext) {
    let fake = seeded("blank_paragraph");
    let mut ui = opened(cx, &fake);
    for place in PLACES {
        change_and_focus(&mut ui, "Dropped words", place);
        ui.press("escape");
        assert_closed_on(&mut ui, DESCRIPTION);
        assert!(ui.has("issue-pane"), "{place}");
        assert_eq!(ui.writes(), 0, "{place}");
    }
}

#[gpui::test]
fn ctrl_enter_saves_from_every_place_in_the_editor(cx: &mut TestAppContext) {
    let fake = seeded("blank_paragraph");
    let mut ui = opened(cx, &fake);
    for (sent, place) in (1..).zip(PLACES) {
        let text = format!("Saved from place {sent}");
        change_and_focus(&mut ui, &text, place);
        ui.press("ctrl-enter");
        assert_closed_on(&mut ui, DESCRIPTION);
        assert_eq!(ui.edit_bodies().len(), sent, "{place}");
        assert_eq!(
            stored_field(&fake, STORY, DESCRIPTION),
            from_markdown(&text).unwrap(),
            "{place}"
        );
    }
}

#[gpui::test]
fn cancel_and_esc_drop_the_text_and_a_second_esc_closes_the_pane(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let mut ui = opened(cx, &fake);
    let before = ui.shown_within(DESCRIPTION);
    let message = ui.message();
    ui.open_editor(DESCRIPTION);
    let markdown = ui.editor_text();
    ui.type_markdown("Dropped words");
    ui.click(CANCEL);
    assert_eq!(ui.shown_within(DESCRIPTION), before);

    ui.open_editor(DESCRIPTION);
    assert_eq!(ui.editor_text(), markdown);
    ui.type_markdown("Dropped again");
    ui.press("escape");
    assert_eq!(ui.shown_within(DESCRIPTION), before);
    assert_eq!(ui.message(), message);
    assert_eq!(ui.writes(), 0);

    leave_the_story_and_return(&mut ui);
    ui.press("escape");
    assert!(!ui.has("issue-pane"));
}

#[gpui::test]
fn moving_away_drops_the_text_and_sends_nothing(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let mut ui = opened(cx, &fake);
    let before = ui.shown_within(DESCRIPTION);
    for way in ["row", "close", "project", "sign-out"] {
        ui.open_editor(DESCRIPTION);
        ui.type_markdown("Dropped words");
        match way {
            "row" => ui.open_issue(OTHER),
            "close" => ui.click("pane-close"),
            "project" => {
                ui.click("project-OPS");
                ui.click("project-CASE");
            }
            _ => {
                ui.click("sign-out");
                ui.sign_in();
            }
        }
        ui.open_issue(STORY);
        assert_closed_on(&mut ui, DESCRIPTION);
        assert_eq!(ui.shown_within(DESCRIPTION), before, "{way}");
        assert_eq!(ui.writes(), 0, "{way}");
        assert!(!ui.has("message-dismiss"), "{way}");
    }
}

#[gpui::test]
fn one_editor_is_open_at_a_time(cx: &mut TestAppContext) {
    let story = story(STORY, "supported_only", "criteria");
    let prefix = story.prefix.clone();
    let mut ui = opened(cx, &story.fake);
    ui.open_editor(DESCRIPTION);
    ui.type_markdown("Kept words");

    ui.open_editor(&prefix);

    assert_eq!(ui.editor_text(), "Kept words");
    assert!(ui.has(FIELD));
    assert!(!ui.has(&format!("{prefix}-editor-field")));
    ui.click(CANCEL);
    ui.open_editor(&prefix);
    assert!(ui.has(&format!("{prefix}-editor-field")));
    assert!(ui.editor_focused());
}

#[gpui::test]
fn cancel_and_save_stay_inside_the_pane_column(cx: &mut TestAppContext) {
    let story = story(STORY, "supported_only", "criteria");
    let mut ui = opened(cx, &story.fake);
    for prefix in [DESCRIPTION, &story.prefix] {
        ui.open_editor(prefix);
        for width in [1040., 1100., 1280., 1920.] {
            ui.resize(width, 720.);
            let main = ui.bounds("pane-main");
            for control in ["cancel", "save"] {
                let id = format!("{prefix}-editor-{control}");
                let found = ui.bounds(&id);
                assert!(
                    found.left() >= main.left() && found.right() <= main.right(),
                    "{id} at {width}: {found:?} in {main:?}"
                );
            }
        }
        ui.click(&format!("{prefix}-editor-cancel"));
    }
}

#[gpui::test]
fn the_editor_offers_no_mention_picker(cx: &mut TestAppContext) {
    let fake = seeded("blank_paragraph");
    let mut ui = opened(cx, &fake);
    ui.open_editor(DESCRIPTION);
    let ids =
        |ui: &mut Ui<'_>| -> Vec<String> { ui.nodes().into_iter().map(|node| node.id).collect() };
    let shown = ids(&mut ui);
    let sent = ui.rig.jira.requests().len();
    for typed in ["@", "A", " @["] {
        ui.type_text(typed);
        assert_eq!(ids(&mut ui), shown, "{typed}");
    }
    assert_eq!(ui.rig.jira.requests().len(), sent);
}

#[gpui::test]
fn opening_costs_one_read_and_the_editor_sends_nothing(cx: &mut TestAppContext) {
    let fake = seeded("supported_only");
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.clear_requests();
    ui.open_issue(STORY);
    ui.open_editor(DESCRIPTION);
    ui.click(PREVIEW_TAB);
    ui.click(WRITE);
    ui.click(CANCEL);
    assert_eq!(ui.rig.requests_of(Call::ReadIssue).len(), 1);
    assert_eq!(ui.rig.requests_of(Call::ReadContent).len(), 0);
    assert_eq!(ui.writes(), 0);
}

fn assert_named(ui: &mut Ui<'_>, controls: &[(&str, Role)]) {
    ui.assert_unique_ids();
    for (id, role) in controls {
        let node = ui.node(id);
        assert_eq!(node.role, *role, "{id}");
        assert_ne!(node.label, "", "{id}");
    }
}

fn assert_tab_reaches(ui: &mut Ui<'_>, ids: &[&str]) {
    let stops = ui.tab_stops(80);
    for id in ids {
        assert!(
            stops.iter().any(|stop| stop.as_deref() == Some(*id)),
            "Tab never reached {id}: {stops:?}"
        );
    }
}

#[gpui::test]
fn every_editor_control_is_named_and_reached_with_the_keyboard(cx: &mut TestAppContext) {
    let fake = seeded("blank_paragraph");
    let mut ui = opened(cx, &fake);
    assert_named(&mut ui, &[(EDIT, Role::Button)]);
    assert_tab_reaches(&mut ui, &[EDIT]);
    ui.tab_to(EDIT);
    ui.activate("enter");

    assert_named(
        &mut ui,
        &[
            ("description-editor-tabs", Role::TabList),
            (WRITE, Role::Tab),
            (PREVIEW_TAB, Role::Tab),
            (FIELD, Role::TextInput),
            (CANCEL, Role::Button),
            (SAVE, Role::Button),
        ],
    );
    assert_eq!(
        ui.label("description-editor-tabs"),
        copy::editor_tabs_label("Description")
    );
    assert_tab_reaches(&mut ui, &[WRITE, PREVIEW_TAB, FIELD, CANCEL, SAVE]);

    ui.tab_to(PREVIEW_TAB);
    ui.activate("space");
    assert!(ui.node(PREVIEW_TAB).selected);
    assert_named(&mut ui, &[(PREVIEW, Role::Document)]);
    assert_tab_reaches(&mut ui, &[PREVIEW]);
    ui.tab_to(WRITE);
    ui.activate("enter");
    assert!(ui.node(WRITE).selected);
    ui.tab_to(CANCEL);
    ui.activate("space");
    assert_closed_on(&mut ui, DESCRIPTION);

    ui.open_editor(DESCRIPTION);
    ui.type_markdown("Changed words");
    ui.tab_to(SAVE);
    let held = fake.hold(Call::EditIssue);
    ui.activate("enter");
    assert_named(
        &mut ui,
        &[(EDIT, Role::Button), ("description-saving", Role::Status)],
    );
    assert!(ui.node(EDIT).disabled);
    held.release();
    ui.settle();
}

#[gpui::test]
fn the_reread_line_the_message_and_the_lock_are_named(cx: &mut TestAppContext) {
    let story = story(STORY, "blank_paragraph", "with_a_panel");
    let mut ui = opened(cx, &story.fake);
    let prefix = &story.prefix;
    let lock = format!("{prefix}-lock");
    let lock_open = format!("{prefix}-lock-open");
    assert_named(&mut ui, &[(&lock, Role::Note), (&lock_open, Role::Button)]);
    assert_tab_reaches(&mut ui, &[&lock_open]);

    story.fake.refuse_next(Call::EditIssue, 400);
    ui.save_content(DESCRIPTION, "Refused words");
    assert_named(&mut ui, &[("description-editor-message", Role::Alert)]);
    ui.click(CANCEL);

    story.fake.refuse_next(Call::ReadContent, 503);
    ui.save_content(DESCRIPTION, "Kept words");
    assert_named(&mut ui, &[("description-reread", Role::Status)]);
    assert_eq!(ui.label("description-reread"), copy::REREAD);
}

#[gpui::test]
fn the_required_message_is_named_on_a_required_field(cx: &mut TestAppContext) {
    let mut ui = open_with_a_required_paragraph(cx);
    let prefix = REQUIRED_PREFIX;
    ui.open_editor(prefix);
    ui.press("ctrl-enter");
    let message = format!("{prefix}-editor-message");
    assert_named(&mut ui, &[(&message, Role::Alert)]);
    assert_eq!(ui.label(&message), "customfield_99999 is required.");
}
