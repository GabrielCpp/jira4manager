#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext};
use j4m_core::copy;
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario;
use support::board::signed_in_to_board;
use support::epics::{case_world, open_epic};
use support::{Ui, ids_in, requests_of_call};

mod support;

const KEY: &str = "CASE-1";
const OTHER: &str = "CASE-2";
const URL: &str = "https://acme-labs.atlassian.net/browse/CASE-1";

fn opened<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, key: &str) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.open_issue(key);
    ui
}

fn rows(ui: &mut Ui<'_>) -> Vec<String> {
    let mut found = ids_in(ui, "comment-row-");
    found.sort();
    found
}

fn body_parts(ui: &mut Ui<'_>, row: usize) -> Vec<(Role, String)> {
    let prefix = format!("comment-body-{row}-");
    ui.nodes()
        .into_iter()
        .filter(|node| {
            node.id
                .strip_prefix(&prefix)
                .is_some_and(|rest| rest.starts_with("block-") || rest.starts_with("placeholder-"))
        })
        .map(|node| (node.role, node.label))
        .collect()
}

#[gpui::test]
fn the_seeded_issue_lists_three_comments_oldest_first_with_one_edited_mark(
    cx: &mut TestAppContext,
) {
    let mut ui = opened(cx, &FakeJira::mockup_world(), KEY);

    assert_eq!(ui.label("comments-header"), "Comments \u{b7} 3");
    assert_eq!(ui.node("comments-header").role, Role::Heading);
    assert_eq!(
        rows(&mut ui),
        ["comment-row-1", "comment-row-2", "comment-row-3"]
    );
    assert_eq!(ui.label("comment-author-1"), "Riley Quinn");
    assert_eq!(ui.label("comment-author-3"), "Ana Ruiz");
    assert!(ui.has("comment-edited-1"));
    assert_eq!(ui.label("comment-edited-1"), copy::EDITED);
    assert!(!ui.has("comment-edited-2") && !ui.has("comment-edited-3"));
    assert!(ui.has("comment-age-1") && ui.has("comment-avatar-1"));
    assert!(ui.label("comment-row-1").ends_with(", edited"));
    assert!(!ui.label("comment-row-2").contains("edited"));
    assert!(!ui.has("comments-skeleton") && !ui.has("comments-empty") && !ui.has("comments-error"));
}

#[gpui::test]
fn a_table_in_a_comment_is_the_descriptions_placeholder_between_its_paragraphs(
    cx: &mut TestAppContext,
) {
    let mut ui = opened(cx, &FakeJira::mockup_world(), KEY);

    assert_eq!(
        body_parts(&mut ui, 2),
        [
            (Role::Paragraph, "Who owns what.".to_owned()),
            (Role::Group, copy::not_shown("Table")),
            (Role::Button, "Open in browser".to_owned()),
            (Role::Paragraph, "Ask Ana first.".to_owned()),
        ]
    );
    let mention = body_parts(&mut ui, 3);
    assert_eq!(mention.len(), 1);
    assert!(mention[0].1.contains("Thanks @Riley Quinn"), "{mention:?}");
}

#[gpui::test]
fn every_class_of_row_draws_its_author_mark_and_placeholders(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::comment_mix(&fake, OTHER);
    let mut ui = opened(cx, &fake, OTHER);

    assert_eq!(rows(&mut ui).len(), 8);
    assert_eq!(ui.label("comments-header"), "Comments \u{b7} 8");
    assert_eq!(ui.label("comment-author-6"), copy::UNKNOWN_USER);
    assert_eq!(ui.label("comment-author-7"), copy::UNKNOWN_USER);
    assert!(ui.has("comment-edited-2"));
    for row in [1, 3, 4, 5, 6, 7, 8] {
        assert!(!ui.has(&format!("comment-edited-{row}")), "row {row}");
    }
    assert_eq!(
        body_parts(&mut ui, 4)[1],
        (Role::Group, copy::not_shown("Panel"))
    );
    assert_eq!(
        body_parts(&mut ui, 5)[1],
        (Role::Group, copy::not_shown("Image"))
    );
    assert_eq!(body_parts(&mut ui, 8), Vec::new());
    assert!(ui.has("comment-row-8") && ui.has("comment-author-8") && ui.has("comment-age-8"));
    ui.assert_unique_ids();
}

#[gpui::test]
fn every_new_element_has_its_role_and_a_label(cx: &mut TestAppContext) {
    let mut ui = opened(cx, &FakeJira::mockup_world(), KEY);

    for (id, role) in [
        ("comments-section", Role::Group),
        ("comments-header", Role::Heading),
        ("comments-add-in-browser", Role::Button),
        ("comments-list", Role::List),
        ("comment-row-1", Role::ListItem),
        ("comment-avatar-1", Role::Image),
        ("comment-author-1", Role::Label),
        ("comment-age-1", Role::Label),
        ("comment-edited-1", Role::Label),
        ("comment-body-1", Role::Group),
    ] {
        let node = ui.node(id);
        assert_eq!(node.role, role, "{id}");
        assert!(!node.label.is_empty(), "{id}");
    }
    ui.assert_unique_ids();
}

#[gpui::test]
fn an_issue_with_no_comment_says_so_and_offers_the_browser(cx: &mut TestAppContext) {
    let mut ui = opened(cx, &FakeJira::mockup_world(), OTHER);

    assert_eq!(ui.label("comments-empty"), copy::NO_COMMENTS);
    assert_eq!(ui.label("comments-header"), copy::COMMENTS);
    assert_eq!(
        ui.label("comments-add-in-browser"),
        copy::ADD_COMMENT_IN_BROWSER
    );
    assert!(!ui.has("comments-list") && !ui.has("comments-skeleton"));
}

#[gpui::test]
fn the_fields_draw_and_take_keys_while_the_comments_load_and_the_skeleton_clears(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::IssueComments, KEY);
    let mut ui = opened(cx, &fake, KEY);

    assert!(ui.has("comments-skeleton"));
    assert_eq!(ui.node("comments-skeleton").role, Role::Group);
    assert_eq!(ui.label("comments-skeleton"), copy::COMMENTS_LOADING);
    assert!(ui.has("pane-title") && ui.has("description"));
    let before = ui.focused_id();
    ui.press("tab");
    assert_ne!(ui.focused_id(), before);
    held.release();
    ui.settle();

    assert!(!ui.has("comments-skeleton"));
    assert!(ui.has("comment-row-3"));
}

#[gpui::test]
fn a_failed_read_names_its_status_keeps_the_fields_and_try_again_lists_the_comments(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next_on(Call::IssueComments, KEY, 503);
    let mut ui = opened(cx, &fake, KEY);

    assert_eq!(ui.node("comments-error").role, Role::Alert);
    assert_eq!(ui.label("comments-error"), copy::COMMENTS_FAILED);
    assert_eq!(ui.label("comments-error-status"), "HTTP 503");
    assert_eq!(ui.node("comments-retry").role, Role::Button);
    assert_eq!(ui.label("comments-retry"), "Try again");
    assert!(ui.has("pane-title") && ui.has("description"));
    let held = fake.hold_on(Call::IssueComments, KEY);
    ui.click("comments-retry");
    assert!(!ui.has("comments-error") && !ui.has("comments-retry"));
    assert!(ui.has("comments-skeleton"));
    held.release();
    ui.settle();

    assert_eq!(ui.label("comments-header"), "Comments \u{b7} 3");
    assert_eq!(requests_of_call(&fake, Call::IssueComments).len(), 2);
}

#[gpui::test]
fn try_again_answers_the_keyboard(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.fail_next_on(Call::IssueComments, KEY, JiraError::Unreachable);
    let mut ui = opened(cx, &fake, KEY);
    assert_eq!(
        ui.label("comments-error-status"),
        "Jira could not be reached"
    );

    ui.tab_to("comments-retry");
    ui.activate("enter");
    ui.settle();

    assert!(ui.has("comment-row-1"));
}

#[gpui::test]
fn add_a_comment_in_the_browser_opens_the_issue_page_in_every_state_and_asks_nothing(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next_on(Call::IssueComments, KEY, 500);
    let mut ui = opened(cx, &fake, KEY);
    let sent = fake.requests().len();

    ui.click("comments-add-in-browser");
    assert_eq!(ui.opened_url().as_deref(), Some(URL));
    ui.click("comments-retry");
    ui.click("comments-add-in-browser");
    assert_eq!(ui.opened_urls(), [URL, URL]);
    assert_eq!(fake.requests().len(), sent + 1);
    assert!(ui.has("comment-row-1"));
}

#[gpui::test]
fn the_add_action_shows_while_loading_and_when_empty(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::IssueComments, OTHER);
    let mut ui = opened(cx, &fake, OTHER);
    assert!(ui.has("comments-add-in-browser"));
    held.release();
    ui.settle();

    ui.click("comments-add-in-browser");

    assert_eq!(
        ui.opened_url().as_deref(),
        Some("https://acme-labs.atlassian.net/browse/CASE-2")
    );
}

#[gpui::test]
fn switching_issues_with_the_first_read_held_never_shows_the_first_issues_comments(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let held = fake.hold_on(Call::IssueComments, KEY);
    let mut ui = opened(cx, &fake, KEY);

    ui.open_issue(OTHER);
    held.release();
    ui.settle();

    assert_eq!(ui.pane_key().as_deref(), Some(OTHER));
    assert!(ui.has("comments-empty"));
    assert!(!ui.has("comment-row-1"));
}

#[gpui::test]
fn opening_a_pane_and_using_the_section_sends_no_write(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next_on(Call::IssueComments, KEY, 500);
    let mut ui = opened(cx, &fake, KEY);
    ui.click("comments-retry");
    ui.click("comments-add-in-browser");

    assert_eq!(ui.writes(), 0);
    assert!(
        fake.requests().iter().all(|request| matches!(
            request.call,
            Call::ReadIssue
                | Call::Transitions
                | Call::IssueComments
                | Call::Search
                | Call::SearchToDo
                | Call::Projects
                | Call::Myself
                | Call::CreatableTypes
                | Call::ProjectStatuses
                | Call::ListProjectIssueTypes
                | Call::SearchEpics
        )),
        "{:?}",
        fake.requests()
    );
}

#[gpui::test]
fn an_epics_pane_shows_the_section_after_its_child_issues(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let epic = epics.with_children.clone();
    scenario::with_comments(&fake, &epic, 2);
    let mut ui = open_epic(cx, &fake, &epic);

    assert_eq!(ui.label("comments-header"), "Comments \u{b7} 2");
    assert!(ui.has("comment-row-2"));
    assert!(ui.bounds("comments-section").origin.y > ui.bounds("epic-children").origin.y);
}

#[gpui::test]
fn a_boards_pane_shows_the_section(cx: &mut TestAppContext) {
    let fake = FakeJira::mockup_world();
    scenario::set_status(&fake, "CASE1-1", "To Do");
    scenario::with_comments(&fake, "CASE1-1", 3);
    let mut ui = signed_in_to_board(cx, &fake, "CASE1");

    ui.pointer_click_id("card-CASE1-1");

    assert_eq!(ui.label("comments-header"), "Comments \u{b7} 3");
}

#[gpui::test]
fn a_pane_opened_from_the_epics_children_shows_its_own_comments(cx: &mut TestAppContext) {
    let (fake, epics) = case_world();
    let epic = epics.with_children.clone();
    let child = epics.children[0].clone();
    scenario::with_comments(&fake, &child, 1);
    let mut ui = open_epic(cx, &fake, &epic);

    ui.click(&format!("epic-child-{child}"));

    assert_eq!(ui.label("comments-header"), "Comments \u{b7} 1");
}

#[gpui::test]
fn the_add_action_stays_inside_the_section_at_a_narrow_pane(cx: &mut TestAppContext) {
    let mut ui = opened(cx, &FakeJira::mockup_world(), KEY);

    for width in [1100., 900., 760.] {
        ui.resize(width, 900.);
        let section = ui.bounds("comments-section");
        let add = ui.bounds("comments-add-in-browser");
        assert!(
            add.left() >= section.left() && add.right() <= section.right(),
            "{width}: {add:?} outside {section:?}"
        );
    }
}
