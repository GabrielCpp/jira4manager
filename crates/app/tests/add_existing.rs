#![allow(clippy::unwrap_used)]

use gpui::{AppContext as _, Role, TestAppContext, px};
use j4m_app::strings;
use j4m_app::views::SUMMARY_MIN_WIDTH;
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::fake::scenarios::{self, AttachProject, AttachRecords, parent_of};
use jira_api::fake::{Call, FakeJira};
use support::epics::{
    assert_role, await_gone, child_keys, counted, epics_of, focus_is, open_epic, open_project_epic,
    progress, row, row_mark,
};
use support::{
    TOKEN, Ui, assert_named, assert_no_token, assert_toast_clears_at_four_seconds, none, open_as,
    open_list, open_property, retype_line, some, tick_epic,
};

mod support;

const ADD: &str = "epic-add-existing";
const SEARCH: &str = "epic-add-existing-search";
const OPTIONS: &str = "epic-add-existing-options";
const NOTHING: &str = "epic-add-existing-nothing";
const LOADING: &str = "epic-add-existing-loading";
const OPTION: &str = "epic-add-existing-option-";

fn attach_world() -> (FakeJira, AttachRecords) {
    let fake = FakeJira::mockup_world();
    let records = scenarios::attach_records(&fake);
    (fake, records)
}

fn open_first(cx: &mut TestAppContext) -> (FakeJira, AttachProject, Ui<'_>) {
    let (fake, records) = attach_world();
    let ui = open_epic(cx, &fake, &records.case.first);
    (fake, records.case, ui)
}

fn option(key: &str) -> String {
    format!("{OPTION}{key}")
}

fn child_mark(key: &str) -> String {
    format!("epic-child-{key}-saving")
}

fn number(key: &str) -> u32 {
    key.rsplit_once('-').unwrap().1.parse().unwrap()
}

fn by_key(mut keys: Vec<String>) -> Vec<String> {
    keys.sort_by_key(|key| number(key));
    keys
}

fn loose_group(records: &AttachProject) -> Vec<String> {
    let mut keys = records.loose.to_vec();
    keys.push(records.unknown_category.clone());
    keys.push(records.missing_category.clone());
    by_key(keys)
}

fn other_group(records: &AttachProject) -> Vec<String> {
    by_key(records.second_children.to_vec())
}

fn listed(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::ListBoxOption)
        .filter_map(|node| node.id.strip_prefix(OPTION).map(str::to_owned))
        .collect()
}

fn picker_ids(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .map(|node| node.id)
        .filter(|id| id.starts_with("epic-add-existing-group-") || id.starts_with(OPTION))
        .filter(|id| !id.ends_with("-from"))
        .collect()
}

fn groups(ui: &mut Ui<'_>) -> Vec<String> {
    picker_ids(ui)
        .into_iter()
        .filter_map(|id| {
            id.strip_prefix("epic-add-existing-group-")
                .map(str::to_owned)
        })
        .collect()
}

fn highlighted(ui: &mut Ui<'_>) -> Option<String> {
    ui.node(OPTIONS)
        .active_descendant
        .and_then(|id| id.strip_prefix(OPTION).map(str::to_owned))
}

fn open_unanswered_picker(ui: &mut Ui<'_>) {
    ui.click(ADD);
    ui.await_has(SEARCH);
    ui.settle();
}

fn open_picker(ui: &mut Ui<'_>) {
    open_unanswered_picker(ui);
    await_gone(ui, LOADING);
}

fn pick(ui: &mut Ui<'_>, key: &str) {
    open_picker(ui);
    ui.click(&option(key));
}

fn leave_one_child(fake: &FakeJira, records: &AttachProject) -> String {
    let [kept, first, second] = records.second_children.clone();
    fake.with_world(|world| {
        for key in [first, second] {
            world.issue_mut(&key).unwrap().parent = None;
        }
    });
    kept
}

fn shown_epic(ui: &mut Ui<'_>) -> Option<String> {
    ui.find("epic-pane")
        .and_then(|node| node.label.split(' ').next_back().map(str::to_owned))
}

fn closed(ui: &mut Ui<'_>) {
    none(ui.find(SEARCH));
    none(listed(ui));
}

#[derive(Debug, Clone, Copy)]
enum PaneFrom {
    EpicsRow,
    IssuesChip,
}

#[derive(Debug, Clone, Copy)]
enum Control {
    Search,
    Retry,
    Row,
}

fn pane_from<'c>(
    cx: &'c mut TestAppContext,
    fake: &FakeJira,
    case: &AttachProject,
    from: PaneFrom,
) -> Ui<'c> {
    match from {
        PaneFrom::EpicsRow => {
            let mut ui = open_epic(cx, fake, &case.first);
            ui.resize(1280., 800.);
            ui
        }
        PaneFrom::IssuesChip => {
            let mut ui = Ui::signed_in_with(cx, fake);
            ui.resize(1600., 800.);
            ui.click(&format!("issue-{}-epic", case.first_children[0]));
            ui.await_has(ADD);
            ui
        }
    }
}

fn open_on(ui: &mut Ui<'_>, fake: &FakeJira, case: &AttachProject, control: Control) -> String {
    if matches!(control, Control::Retry) {
        fake.refuse_next(Call::SearchCandidates, 500);
    }
    open_picker(ui);
    let id = match control {
        Control::Search => SEARCH.to_owned(),
        Control::Retry => "epic-add-existing-retry".to_owned(),
        Control::Row => option(&case.loose[0]),
    };
    match control {
        Control::Search => {}
        Control::Retry => ui.tab_to(&id),
        Control::Row => ui.focus_node(&id),
    }
    focus_is(ui, &id);
    id
}

fn assert_escape_closes_only_the_picker(cx: &mut TestAppContext, from: PaneFrom) {
    let (fake, records) = attach_world();
    let case = records.case;
    let mut ui = pane_from(cx, &fake, &case, from);

    for control in [Control::Search, Control::Retry, Control::Row] {
        open_on(&mut ui, &fake, &case, control);

        ui.press("escape");

        assert_eq!(shown_epic(&mut ui), Some(case.first.clone()), "{control:?}");
        closed(&mut ui);
        focus_is(&mut ui, ADD);
    }
    assert_eq!(ui.rig.requests_of(Call::EditIssue), []);
    ui.press("escape");
    none(ui.find("epic-pane"));
}

#[gpui::test]
fn escape_closes_only_the_picker_from_each_control_in_the_epics_view(cx: &mut TestAppContext) {
    assert_escape_closes_only_the_picker(cx, PaneFrom::EpicsRow);
}

#[gpui::test]
fn escape_closes_only_the_picker_from_each_control_beside_the_issues(cx: &mut TestAppContext) {
    assert_escape_closes_only_the_picker(cx, PaneFrom::IssuesChip);
}

#[gpui::test]
fn escape_closes_only_the_picker_while_the_epic_itself_is_unread(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    fake.refuse_next(Call::ReadIssue, 500);
    let mut ui = open_epic(cx, &fake, &case.first);
    none(ui.find("status-options"));

    for control in [Control::Retry, Control::Row] {
        open_on(&mut ui, &fake, &case, control);

        ui.press("c");

        none(ui.find("create-dialog"));
        ui.press("escape");
        assert_eq!(shown_epic(&mut ui), Some(case.first.clone()), "{control:?}");
        closed(&mut ui);
    }
}

fn assert_shortcuts_that_leave_the_picker_open(
    ui: &mut Ui<'_>,
    case: &AttachProject,
    focused: &str,
    keys: &[&str],
) {
    for key in keys {
        ui.press(key);

        assert!(ui.has(SEARCH), "{key} from {focused}");
        assert_eq!(
            shown_epic(ui),
            Some(case.first.clone()),
            "{key} from {focused}"
        );
        none(ui.find("create-dialog"));
        none(ui.find("prop-list-search"));
        assert_eq!(
            ui.focused_id().as_deref(),
            Some(focused),
            "{key} from {focused}"
        );
    }
}

const SCROLL_KEYS: [&str; 5] = ["e", "up", "down", "pageup", "pagedown"];

fn assert_pane_shortcuts_replace_the_picker(
    ui: &mut Ui<'_>,
    fake: &FakeJira,
    case: &AttachProject,
    control: Control,
) {
    for (key, lands) in [
        ("s", "status-options"),
        ("a", "prop-list-search"),
        ("p", "prop-list-search"),
        ("l", "prop-list-search"),
    ] {
        open_on(ui, fake, case, control);

        ui.press(key);

        closed(ui);
        assert_eq!(shown_epic(ui), Some(case.first.clone()), "{key}");
        assert_eq!(ui.focused_id().as_deref(), Some(lands), "{key}");
        if lands == "prop-list-search" {
            ui.press("escape");
            none(ui.find("prop-list-search"));
        }
    }
}

#[gpui::test]
fn the_search_box_takes_each_shortcut_letter_as_text(cx: &mut TestAppContext) {
    for from in [PaneFrom::EpicsRow, PaneFrom::IssuesChip] {
        let (fake, records) = attach_world();
        let case = records.case;
        let mut ui = pane_from(cx, &fake, &case, from);
        open_on(&mut ui, &fake, &case, Control::Search);

        assert_shortcuts_that_leave_the_picker_open(
            &mut ui,
            &case,
            SEARCH,
            &["c", "s", "a", "p", "e", "l", "/", "j", "k"],
        );

        let state = ui
            .cx
            .read_entity(&ui.shell, |shell, _| shell.attach_search().clone());
        let typed = ui
            .cx
            .read_entity(&state, |state, _| state.value().to_string());
        assert_eq!(typed, "csapel/jk", "{from:?}");
        ui.relaunch();
    }
}

#[gpui::test]
fn the_epics_view_opens_no_new_epic_over_the_picker(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    let mut ui = pane_from(cx, &fake, &case, PaneFrom::EpicsRow);

    for control in [Control::Retry, Control::Row] {
        let focused = open_on(&mut ui, &fake, &case, control);

        assert_shortcuts_that_leave_the_picker_open(&mut ui, &case, &focused, &["c", "/", "j"]);
        assert_shortcuts_that_leave_the_picker_open(&mut ui, &case, &focused, &SCROLL_KEYS);
        ui.press("k");
        closed(&mut ui);
        assert_ne!(shown_epic(&mut ui), Some(case.first.clone()), "{control:?}");
        ui.click(&row(&case.first));

        assert_pane_shortcuts_replace_the_picker(&mut ui, &fake, &case, control);
    }
    assert_eq!(ui.rig.requests_of(Call::EditIssue), []);
}

#[gpui::test]
fn the_issues_shortcuts_take_the_keyboard_from_the_picker(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    let mut ui = pane_from(cx, &fake, &case, PaneFrom::IssuesChip);

    for control in [Control::Retry, Control::Row] {
        let focused = open_on(&mut ui, &fake, &case, control);

        assert_shortcuts_that_leave_the_picker_open(&mut ui, &case, &focused, &SCROLL_KEYS);
        ui.press("/");
        closed(&mut ui);
        focus_is(&mut ui, "issues-filter-text");
        ui.press("escape");

        open_on(&mut ui, &fake, &case, control);
        ui.press("c");
        some(ui.find("create-dialog"));
        closed(&mut ui);
        ui.press("escape");
        none(ui.find("create-dialog"));

        assert_pane_shortcuts_replace_the_picker(&mut ui, &fake, &case, control);

        for key in ["j", "k"] {
            open_on(&mut ui, &fake, &case, control);

            ui.press(key);

            closed(&mut ui);
            none(ui.find("epic-pane"));
            some(ui.find("issue-pane"));
            ui.click(&format!("issue-{}-epic", case.first_children[0]));
            ui.await_has(ADD);
        }
    }
    assert_eq!(ui.rig.requests_of(Call::EditIssue), []);
}

#[gpui::test]
fn enter_and_space_on_try_again_read_the_candidates_again(cx: &mut TestAppContext) {
    for from in [PaneFrom::EpicsRow, PaneFrom::IssuesChip] {
        let (fake, records) = attach_world();
        let case = records.case;
        let mut ui = pane_from(cx, &fake, &case, from);

        for key in ["enter", "space"] {
            open_on(&mut ui, &fake, &case, Control::Retry);

            ui.activate(key);

            some(ui.find(&option(&case.loose[0])));
            focus_is(&mut ui, SEARCH);
            ui.press("escape");
        }
        assert_eq!(ui.rig.requests_of(Call::EditIssue), []);
        ui.relaunch();
    }
}

#[gpui::test]
fn add_existing_sits_before_new_child_issue_only_where_the_section_shows(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let mut ui = epics_of(cx, &fake);
    let held = fake.hold(Call::SearchChildren);

    ui.click(&row(&records.case.first));

    some(ui.find("epic-children-loading"));
    none(ui.find(ADD));
    held.release();
    ui.settle();
    assert_role(&mut ui, ADD, Role::Button, "Add existing");
    assert!(ui.bounds(ADD).right() <= ui.bounds("epic-new-child").left());

    ui.click(&row(&records.case.empty));
    some(ui.find("epic-children-empty"));
    assert_role(&mut ui, ADD, Role::Button, "Add existing");

    fake.refuse_next(Call::SearchChildren, 500);
    ui.click(&row(&records.case.second));
    some(ui.find("epic-children-error"));
    none(ui.find(ADD));
    ui.click("epic-children-retry");
    assert_role(&mut ui, ADD, Role::Button, "Add existing");
}

#[gpui::test]
fn enter_and_space_open_a_titled_picker_with_the_search_focused(cx: &mut TestAppContext) {
    let (_, records, mut ui) = open_first(cx);
    let title = format!("Add an open CASE issue to {}", records.first);

    for key in ["enter", "space"] {
        ui.tab_to(ADD);
        ui.activate(key);
        ui.await_has(OPTIONS);

        assert_role(&mut ui, "epic-add-existing-title", Role::Heading, &title);
        let search = ui.node(SEARCH);
        assert_eq!(search.role, Role::TextInput);
        assert_eq!(search.label, "Find an issue by key or text");
        assert_eq!(
            search.placeholder.as_deref(),
            Some("Find an issue by key or text")
        );
        focus_is(&mut ui, SEARCH);

        ui.press("escape");
        closed(&mut ui);
        focus_is(&mut ui, ADD);
    }
}

#[gpui::test]
fn escape_and_a_press_outside_close_the_picker_and_change_nothing(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    let children = child_keys(&mut ui);
    let section = progress(&mut ui, "epic-children");

    open_picker(&mut ui);
    ui.press("escape");

    closed(&mut ui);
    focus_is(&mut ui, ADD);

    open_picker(&mut ui);
    ui.pointer_click_id("epic-children-heading");

    closed(&mut ui);
    focus_is(&mut ui, ADD);
    assert_eq!(ui.rig.requests_of(Call::EditIssue), []);
    assert_eq!(child_keys(&mut ui), children);
    assert_eq!(progress(&mut ui, "epic-children"), section);
    assert_eq!(parent_of(&fake, &records.loose[0]), None);
}

#[gpui::test]
fn tabbing_away_closes_the_picker_and_focus_stays_where_it_went(cx: &mut TestAppContext) {
    let (_, _, mut ui) = open_first(cx);
    open_picker(&mut ui);

    ui.press("shift-tab");

    closed(&mut ui);
    focus_is(&mut ui, "epic-new-child");
}

#[gpui::test]
fn a_picker_opened_again_before_a_draw_keeps_the_keyboard_in_its_search(cx: &mut TestAppContext) {
    let (_, _, mut ui) = open_first(cx);
    open_picker(&mut ui);

    ui.apply_before_a_draw([Intent::CloseAttachPicker, Intent::OpenAttachPicker]);

    some(ui.find(OPTIONS));
    focus_is(&mut ui, SEARCH);
}

#[gpui::test]
fn the_picker_draws_both_groups_and_names_each_row(cx: &mut TestAppContext) {
    let (_, records, mut ui) = open_first(cx);

    open_picker(&mut ui);

    let loose = loose_group(&records);
    let elsewhere = other_group(&records);
    let mut expected = vec!["epic-add-existing-group-loose".to_owned()];
    expected.extend(loose.iter().map(|key| option(key)));
    expected.push("epic-add-existing-group-elsewhere".to_owned());
    expected.extend(elsewhere.iter().map(|key| option(key)));
    assert_eq!(picker_ids(&mut ui), expected);
    assert_role(
        &mut ui,
        "epic-add-existing-group-loose",
        Role::Heading,
        "In no epic",
    );
    assert_role(
        &mut ui,
        "epic-add-existing-group-elsewhere",
        Role::Heading,
        "In another epic",
    );
    let bug = &records.loose[0];
    assert_role(
        &mut ui,
        &option(bug),
        Role::ListBoxOption,
        &format!("Bug {bug} Login times out"),
    );
    none(ui.find(&format!("{}-from", option(bug))));
    let story = &records.second_children[1];
    let from = format!("from {}", records.second);
    assert_role(
        &mut ui,
        &option(story),
        Role::ListBoxOption,
        &format!("Story {story} Show the audit trail, {from}"),
    );
    assert_eq!(ui.label(&format!("{}-from", option(story))), from);
    assert_named(&mut ui);
}

#[gpui::test]
fn typing_narrows_the_groups_and_the_arrows_follow_the_screen(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    fake.with_world(|world| {
        world
            .issue_mut(&case.loose[0])
            .unwrap()
            .labels
            .push("vendor-hold".to_owned());
    });
    let mut ui = open_epic(cx, &fake, &case.first);
    open_picker(&mut ui);
    let safari = case.second_children[0].clone();

    retype_line(&mut ui, &case.loose[2].to_lowercase());
    assert_eq!(listed(&mut ui), [case.loose[2].clone()]);
    retype_line(&mut ui, "CHECKLIST");
    assert_eq!(listed(&mut ui), [case.loose[2].clone()]);
    retype_line(&mut ui, "dor-ho");
    assert_eq!(listed(&mut ui), [case.loose[0].clone()]);
    retype_line(&mut ui, "safari");
    assert_eq!(listed(&mut ui), [safari]);
    assert_eq!(groups(&mut ui), ["elsewhere"]);
    retype_line(&mut ui, "zzzz");
    none(listed(&mut ui));
    none(groups(&mut ui));
    assert_eq!(ui.label(NOTHING), "No matching issues");

    retype_line(&mut ui, "");
    let loose = loose_group(&case);
    let elsewhere = other_group(&case);
    assert_eq!(highlighted(&mut ui).as_ref(), loose.first());
    for _ in &loose {
        ui.press("down");
    }
    assert_eq!(highlighted(&mut ui).as_ref(), elsewhere.first());
    for _ in 0..12 {
        ui.press("up");
    }
    assert_eq!(highlighted(&mut ui).as_ref(), loose.first());
    for _ in 0..12 {
        ui.press("down");
    }
    let last = elsewhere.last().unwrap().clone();
    assert_eq!(highlighted(&mut ui), Some(last.clone()));
    let viewport = ui.bounds(OPTIONS);
    let row = ui.bounds(&option(&last));
    assert!(
        row.top() >= viewport.top() && row.bottom() <= viewport.bottom(),
        "{row:?} {viewport:?}"
    );
    ui.press("enter");

    closed(&mut ui);
    assert_eq!(parent_of(&fake, &last), Some(case.first.clone()));
    focus_is(&mut ui, ADD);
}

#[gpui::test]
fn a_project_with_nothing_outside_its_epic_says_so_whatever_is_typed(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let mut ui = open_project_epic(cx, &fake, "ATN", &records.nothing_epic);

    open_picker(&mut ui);

    for text in ["", "only", "zzzz"] {
        retype_line(&mut ui, text);
        assert_eq!(ui.label(NOTHING), "No open issue to add", "{text}");
        none(listed(&mut ui));
        none(groups(&mut ui));
    }
}

#[gpui::test]
fn the_picker_loads_fails_and_reads_again_keeping_what_was_typed(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    fake.refuse_next(Call::SearchCandidates, 500);
    let held = fake.hold(Call::SearchCandidates);

    open_unanswered_picker(&mut ui);
    ui.type_text("safari");

    assert_role(&mut ui, LOADING, Role::Status, "Loading issues…");
    some(ui.find("epic-add-existing-title"));
    none(listed(&mut ui));
    none(ui.find(NOTHING));
    held.release();
    ui.settle();
    let error = ui.node("epic-add-existing-error");
    assert_eq!(error.role, Role::Alert);
    assert!(error.label.starts_with("HTTP 500: "), "{}", error.label);
    none(ui.find(LOADING));
    none(listed(&mut ui));

    let held = fake.hold(Call::SearchCandidates);
    ui.tab_to("epic-add-existing-retry");
    assert_role(
        &mut ui,
        "epic-add-existing-retry",
        Role::Button,
        strings::TRY_AGAIN,
    );
    ui.activate("enter");
    some(ui.find(LOADING));
    held.release();
    ui.settle();

    assert_eq!(listed(&mut ui), [records.second_children[0].clone()]);
    assert_eq!(ui.rig.requests_of(Call::SearchCandidates).len(), 2);
    focus_is(&mut ui, SEARCH);
    ui.type_text("x");
    assert_eq!(ui.label(NOTHING), "No matching issues");
}

#[gpui::test]
fn a_loose_task_joins_at_once_and_the_toast_waits_for_the_read_back(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    let task = records.loose[2].clone();
    let held = fake.hold(Call::EditIssue);

    pick(&mut ui, &task);

    closed(&mut ui);
    focus_is(&mut ui, ADD);
    some(child_keys(&mut ui).into_iter().filter(|key| *key == task));
    let mark = ui.node(&child_mark(&task));
    assert_eq!(
        (mark.role, mark.label.as_str()),
        (Role::Status, strings::SAVING)
    );
    some(ui.find(&row_mark(&records.first)));
    assert_eq!(progress(&mut ui, "epic-children"), counted(1, 1, 4));
    assert_eq!(progress(&mut ui, &row(&records.first)), counted(1, 1, 4));
    assert_eq!(ui.message(), None);
    held.release();
    await_gone(&mut ui, &child_mark(&task));

    none(ui.find(&row_mark(&records.first)));
    assert_eq!(
        ui.message(),
        Some(format!("{task} added to {}", records.first))
    );
    assert_eq!(parent_of(&fake, &task), Some(records.first.clone()));
    let second = records.loose[0].clone();
    pick(&mut ui, &second);
    assert_eq!(
        ui.message(),
        Some(format!("{second} added to {}", records.first))
    );
    assert_toast_clears_at_four_seconds(&mut ui, "epic-pane");
}

#[gpui::test]
fn a_move_updates_both_epics_and_a_done_epic_shows_its_count_later(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    let moved = case.second_children[1].clone();
    fake.with_world(|world| {
        "In Progress".clone_into(&mut world.issue_mut(&moved).unwrap().status);
        "Done".clone_into(&mut world.issue_mut(&case.second).unwrap().status);
    });
    let mut ui = open_epic(cx, &fake, &case.first);
    none(ui.find(&row(&case.second)));

    pick(&mut ui, &moved);

    assert_eq!(progress(&mut ui, "epic-children"), counted(1, 2, 4));
    assert_eq!(progress(&mut ui, &row(&case.first)), counted(1, 2, 4));
    ui.click("epics-show-done");
    ui.await_has(&row(&case.second));
    assert_eq!(progress(&mut ui, &row(&case.second)), counted(0, 0, 2));
}

#[gpui::test]
fn the_only_child_leaves_its_epic_with_the_empty_text_and_add_existing(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let only = leave_one_child(&fake, &records.case);
    let mut ui = open_epic(cx, &fake, &records.case.second);
    ui.click(&row(&records.case.first));

    pick(&mut ui, &only);
    ui.click(&row(&records.case.second));

    assert_eq!(ui.label("epic-children-empty"), copy::NO_CHILDREN);
    none(ui.find("epic-children-progress"));
    assert_eq!(
        ui.label(&format!("{}-progress", row(&records.case.second))),
        copy::NO_ISSUES
    );
    some(ui.find(ADD));
}

#[gpui::test]
fn a_refused_attach_restores_both_epics_and_leaves_in_four_seconds(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    let only = leave_one_child(&fake, &case);
    let mut ui = open_epic(cx, &fake, &case.second);
    let before = progress(&mut ui, "epic-children");
    ui.click(&row(&case.empty));
    fake.refuse_next_on(Call::EditIssue, &only, 403);

    pick(&mut ui, &only);

    assert_eq!(
        ui.message(),
        Some(format!(
            "Couldn't add {only} to {}: Jira answered 403. Your change was undone.",
            case.empty
        ))
    );
    assert_eq!(ui.label("epic-children-empty"), copy::NO_CHILDREN);
    assert_eq!(
        ui.label(&format!("{}-progress", row(&case.empty))),
        copy::NO_ISSUES
    );
    none(ui.find(&row_mark(&case.empty)));
    none(ui.find(&row_mark(&case.second)));
    assert_role(&mut ui, "message-dismiss", Role::Button, strings::DISMISS);
    assert_toast_clears_at_four_seconds(&mut ui, "epic-pane");
    ui.click(&row(&case.second));
    assert_eq!(child_keys(&mut ui), [only]);
    assert_eq!(progress(&mut ui, "epic-children"), before);
}

#[gpui::test]
fn a_dismissed_refusal_leaves_the_issue_pickable_again(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    let task = records.loose[2].clone();
    fake.refuse_next_on(Call::EditIssue, &task, 500);

    pick(&mut ui, &task);
    some(ui.message());
    ui.click("message-dismiss");

    assert_eq!(ui.message(), None);
    open_picker(&mut ui);
    some(ui.find(&option(&task)));
    ui.click(&option(&task));
    assert_eq!(parent_of(&fake, &task), Some(records.first.clone()));
    assert_eq!(
        ui.message(),
        Some(format!("{task} added to {}", records.first))
    );
    assert_eq!(ui.rig.requests_of(Call::EditIssue).len(), 2);
}

#[gpui::test]
fn the_whole_path_runs_from_the_keyboard(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    let story = records.loose[1].clone();
    fake.refuse_next_on(Call::EditIssue, &story, 500);

    ui.tab_to(ADD);
    ui.activate("enter");
    ui.await_has(OPTIONS);
    ui.type_text("o");
    while highlighted(&mut ui).as_deref() != Some(story.as_str()) {
        ui.press("down");
    }
    assert_named(&mut ui);
    ui.press("enter");
    ui.await_has("message-dismiss");
    ui.tab_to("message-dismiss");
    ui.activate("enter");

    assert_eq!(ui.message(), None);
    assert_eq!(ui.rig.requests_of(Call::EditIssue).len(), 1);
}

#[gpui::test]
fn the_epic_journey_survives_a_relaunch(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    let moved = case.second_children[0].clone();
    let mut ui = open_epic(cx, &fake, &case.first);

    pick(&mut ui, &moved);
    ui.click("project-CASE-issues");

    assert_eq!(parent_of(&fake, &moved), Some(case.first.clone()));
    let chip = ui.label(&format!("issue-{moved}-epic"));
    assert!(chip.contains(&case.first), "{chip}");
    assert!(!chip.contains(&case.second), "{chip}");
    tick_epic(&mut ui, "Claims intake");
    assert!(ui.rows().contains(&moved));
    tick_epic(&mut ui, "Claims intake");
    tick_epic(&mut ui, "Audit trail");
    some(ui.rows());
    assert!(!ui.rows().contains(&moved));

    let mut ui = ui.relaunch().open(cx);
    ui.show_epics("CASE");
    ui.click(&row(&case.first));

    assert!(child_keys(&mut ui).contains(&moved));
    assert_eq!(progress(&mut ui, &row(&case.first)), counted(1, 1, 4));
    assert_eq!(progress(&mut ui, &row(&case.second)), counted(0, 0, 2));
}

#[gpui::test]
fn the_window_keeps_drawing_while_jira_has_not_answered(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    let task = records.loose[2].clone();
    let search = fake.hold(Call::SearchCandidates);

    open_unanswered_picker(&mut ui);
    ui.type_text("checklist");
    some(ui.find(LOADING));
    search.release();
    ui.settle();
    assert_eq!(listed(&mut ui), std::slice::from_ref(&task));

    let edit = fake.hold(Call::EditIssue);
    let read = fake.hold(Call::ReadRow);
    ui.press("enter");
    ui.press("tab");
    focus_is(&mut ui, "epic-new-child");
    ui.click(&row(&records.second));
    assert_eq!(shown_epic(&mut ui), Some(records.second.clone()));
    edit.release();
    ui.click(&row(&records.first));
    some(ui.find(&child_mark(&task)));
    read.release();
    await_gone(&mut ui, &child_mark(&task));

    let search = fake.hold(Call::SearchCandidates);
    open_unanswered_picker(&mut ui);
    ui.click(&row(&records.second));
    search.release();
    ui.settle();
    closed(&mut ui);
    assert_eq!(shown_epic(&mut ui), Some(records.second));
}

#[gpui::test]
fn a_failure_never_shows_the_token(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    let words = || JiraError::status(500, vec![format!("upstream echoed {TOKEN}")]);
    fake.fail_next(Call::SearchCandidates, words());

    open_picker(&mut ui);

    some(ui.find("epic-add-existing-error"));
    assert_no_token(&mut ui);
    ui.click("epic-add-existing-retry");
    fake.fail_next(Call::EditIssue, words());
    ui.click(&option(&records.loose[0]));
    some(ui.message());
    assert_no_token(&mut ui);
}

#[gpui::test]
fn the_cap_note_and_the_saving_mark_stay_inside_the_pane(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    scenarios::with_loose_tasks(&fake, "CASE", 1001);
    let mut ui = open_epic(cx, &fake, &records.case.first);
    ui.resize(1100., 720.);
    open_picker(&mut ui);

    assert_eq!(
        ui.label("epic-add-existing-footer"),
        copy::CANDIDATE_CAP_NOTE
    );
    let note = ui.bounds("epic-add-existing-footer");
    let search = ui.bounds(SEARCH);
    assert!(note.right() <= search.right(), "{note:?} {search:?}");

    let held = fake.hold(Call::EditIssue);
    let task = records.case.loose[2].clone();
    retype_line(&mut ui, &task);
    ui.press("enter");
    let mark = ui.bounds(&child_mark(&task));
    let main = ui.bounds("epic-pane-main");
    assert!(mark.right() <= main.right(), "{mark:?} {main:?}");
    held.release();
}

#[gpui::test]
fn the_other_pickers_draw_no_title_group_or_issue_row(cx: &mut TestAppContext) {
    let (fake, _) = attach_world();
    let mut ui = Ui::signed_in_with(cx, &fake);
    let first = ui.rows().remove(0);
    ui.open_issue(&first);
    open_property(&mut ui, "parent");

    some(ui.find("prop-list-search"));
    none(ui.find("prop-list-title"));
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("prop-list-group-") || node.id.ends_with("-from")),
    );
    ui.press("escape");

    open_as(&mut ui, "Story");
    open_list(&mut ui, "Parent");
    some(ui.find("create-list-search"));
    none(ui.find("create-list-title"));
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("create-list-group-") || node.id.ends_with("-from")),
    );
}

#[gpui::test]
fn a_narrow_window_wraps_the_from_note_only_when_it_does_not_fit(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    let long = case.second_children[1].clone();
    fake.with_world(|world| {
        world.issue_mut(&long).unwrap().summary = "Trail ".repeat(34);
    });
    let mut ui = open_epic(cx, &fake, &case.first);
    ui.resize(799., 700.);
    let button = ui.bounds(ADD);
    open_picker(&mut ui);
    retype_line(&mut ui, &long);

    let window = ui.cx.update(|window, _| window.viewport_size().width);
    let search = ui.bounds(SEARCH);
    assert!(button.right() <= window && search.right() <= window);
    let id = option(&long);
    let part = |ui: &mut Ui<'_>, name: &str| ui.bounds(&format!("{id}-{name}"));
    let row = ui.bounds(&id);
    let [kind, key, summary, from] =
        ["type", "key", "summary", "from"].map(|name| part(&mut ui, name));
    assert!(row.right() <= window);
    assert!(kind.left() >= row.left() && key.right() <= row.right());
    assert!(summary.size.height < from.size.height * 2.);
    assert!(summary.right() <= from.left(), "{from:?} {summary:?}");
    assert!(from.top() < summary.bottom(), "{from:?} {summary:?}");
    assert!(from.right() <= row.right());

    let parts = kind.size.width + key.size.width + from.size.width;
    let too_narrow = row.left() + parts + px(SUMMARY_MIN_WIDTH);
    ui.resize(f32::from(too_narrow), 700.);

    let window = ui.cx.update(|window, _| window.viewport_size().width);
    let row = ui.bounds(&id);
    let [narrow_kind, narrow_key, summary, from] =
        ["type", "key", "summary", "from"].map(|name| part(&mut ui, name));
    assert!(row.right() <= window, "{row:?} {window:?}");
    assert_eq!(narrow_kind.size.width, kind.size.width);
    assert_eq!(narrow_key.size.width, key.size.width);
    assert!(summary.right() <= row.right());
    assert!(from.top() >= summary.bottom(), "{from:?} {summary:?}");
}
