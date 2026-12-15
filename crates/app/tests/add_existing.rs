#![allow(clippy::unwrap_used)]

use gpui::{Role, TestAppContext, px};
use j4m_app::strings;
use j4m_app::views::SUMMARY_MIN_WIDTH;
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};
use jira_api::scenario::{self, AttachProject, AttachRecords, parent_of};
use support::epics::{
    assert_role, await_gone, child_keys, counted, epics_of, focus_is, open_epic, pane_counted,
    pane_progress, progress, row, row_mark,
};
use support::picker::{
    ADD, END, LOADING, MORE, OPTIONS, PICKER, count, end, highlighted, listed, open_read,
    open_unanswered, option,
};
use support::{
    TOKEN, Ui, assert_named, assert_no_token, assert_toast_clears_at_four_seconds, none, open_as,
    open_list, open_property, some,
};

mod support;

fn attach_world() -> (FakeJira, AttachRecords) {
    let fake = FakeJira::mockup_world();
    let records = scenario::attach_records(&fake);
    (fake, records)
}

fn open_first(cx: &mut TestAppContext) -> (FakeJira, AttachProject, Ui<'_>) {
    let (fake, records) = attach_world();
    let ui = open_epic(cx, &fake, &records.case.first);
    (fake, records.case, ui)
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

fn offered(records: &AttachProject) -> Vec<String> {
    let mut keys = records.loose.to_vec();
    keys.push(records.unknown_category.clone());
    keys.push(records.missing_category.clone());
    keys.extend(records.second_children.clone());
    by_key(keys)
}

fn pick(ui: &mut Ui<'_>, key: &str) {
    open_read(ui);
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
    none(ui.find(PICKER));
    none(listed(ui));
}

#[derive(Debug, Clone, Copy)]
enum PaneFrom {
    EpicsRow,
    IssuesChip,
}

#[derive(Debug, Clone, Copy)]
enum Control {
    Listbox,
    TryAgain,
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

fn open_on(ui: &mut Ui<'_>, fake: &FakeJira, control: Control) -> String {
    if matches!(control, Control::TryAgain) {
        fake.refuse_next(Call::SearchCandidates, 500);
    }
    open_read(ui);
    let id = match control {
        Control::Listbox => OPTIONS,
        Control::TryAgain => MORE,
    };
    if matches!(control, Control::TryAgain) {
        ui.tab_to(id);
    }
    focus_is(ui, id);
    id.to_owned()
}

fn assert_escape_closes_only_the_picker(cx: &mut TestAppContext, from: PaneFrom) {
    let (fake, records) = attach_world();
    let case = records.case;
    let mut ui = pane_from(cx, &fake, &case, from);

    for control in [Control::Listbox, Control::TryAgain] {
        open_on(&mut ui, &fake, control);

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

    for control in [Control::TryAgain, Control::Listbox] {
        open_on(&mut ui, &fake, control);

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

        assert!(ui.has(PICKER), "{key} from {focused}");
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

const SCROLL_KEYS: [&str; 3] = ["e", "pageup", "pagedown"];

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
        open_on(ui, fake, control);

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
fn the_epics_view_opens_no_new_epic_over_the_picker(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    let mut ui = pane_from(cx, &fake, &case, PaneFrom::EpicsRow);

    for control in [Control::TryAgain, Control::Listbox] {
        let focused = open_on(&mut ui, &fake, control);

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

    for control in [Control::TryAgain, Control::Listbox] {
        let focused = open_on(&mut ui, &fake, control);

        assert_shortcuts_that_leave_the_picker_open(&mut ui, &case, &focused, &SCROLL_KEYS);
        ui.press("/");
        closed(&mut ui);
        focus_is(&mut ui, "issues-filter-text");
        ui.focus_node("issue-list");

        open_on(&mut ui, &fake, control);
        ui.press("c");
        some(ui.find("create-dialog"));
        closed(&mut ui);
        ui.press("escape");
        none(ui.find("create-dialog"));

        assert_pane_shortcuts_replace_the_picker(&mut ui, &fake, &case, control);

        for key in ["j", "k"] {
            open_on(&mut ui, &fake, control);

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
            open_on(&mut ui, &fake, Control::TryAgain);

            ui.activate(key);
            ui.settle();

            some(ui.find(&option(&case.loose[0])));
            focus_is(&mut ui, OPTIONS);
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
    some(ui.find("epic-children-end"));
    none(ui.find(ADD));
    ui.click("epic-children-more");
    assert_role(&mut ui, ADD, Role::Button, "Add existing");
}

#[gpui::test]
fn enter_and_space_open_a_titled_picker_with_the_listbox_focused(cx: &mut TestAppContext) {
    let (_, records, mut ui) = open_first(cx);
    let dialog = format!("Add existing issues to {}", ui.label("pane-title"));

    for key in ["enter", "space"] {
        ui.tab_to(ADD);
        ui.activate(key);
        ui.await_has(OPTIONS);

        assert_role(&mut ui, PICKER, Role::Dialog, &dialog);
        assert_role(
            &mut ui,
            "epic-add-existing-title",
            Role::Heading,
            copy::ADD_EXISTING_HEADING,
        );
        let listbox = ui.node(OPTIONS);
        assert_eq!(listbox.role, Role::ListBox);
        assert_eq!(listbox.label, copy::ADD_EXISTING_OPTIONS);
        none(ui.find("epic-add-existing-search"));
        focus_is(&mut ui, OPTIONS);
        assert_eq!(highlighted(&mut ui), Some(offered(&records)[0].clone()));

        ui.press("escape");
        closed(&mut ui);
        focus_is(&mut ui, ADD);
    }
}

#[gpui::test]
fn escape_and_a_press_outside_close_the_picker_and_change_nothing(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    let children = child_keys(&mut ui);
    let section = pane_progress(&mut ui);

    open_read(&mut ui);
    ui.press("escape");

    closed(&mut ui);
    focus_is(&mut ui, ADD);

    open_read(&mut ui);
    ui.pointer_click_id("epic-children-heading");

    closed(&mut ui);
    focus_is(&mut ui, ADD);
    assert_eq!(ui.rig.requests_of(Call::EditIssue), []);
    assert_eq!(child_keys(&mut ui), children);
    assert_eq!(pane_progress(&mut ui), section);
    assert_eq!(parent_of(&fake, &records.loose[0]), None);
}

#[gpui::test]
fn tabbing_away_closes_the_picker_and_focus_stays_where_it_went(cx: &mut TestAppContext) {
    let (_, _, mut ui) = open_first(cx);
    open_read(&mut ui);

    ui.press("shift-tab");

    closed(&mut ui);
    focus_is(&mut ui, "epic-new-child");
}

#[gpui::test]
fn a_picker_opened_again_before_a_draw_keeps_the_keyboard_in_its_listbox(cx: &mut TestAppContext) {
    let (_, _, mut ui) = open_first(cx);
    open_read(&mut ui);

    ui.apply_before_a_draw([Intent::CloseAttachPicker, Intent::OpenAttachPicker]);

    some(ui.find(PICKER));
    focus_is(&mut ui, OPTIONS);
}

#[gpui::test]
fn the_picker_lists_every_open_issue_outside_the_epic_in_key_order(cx: &mut TestAppContext) {
    let (_, records, mut ui) = open_first(cx);

    open_read(&mut ui);

    let keys = offered(&records);
    assert_eq!(listed(&mut ui), keys[..7]);
    assert_eq!(
        count(&mut ui),
        format!("{} issues", offered(&records).len())
    );
    none(ui.find(END));
    none(ui.find(MORE));
    none(ui.find("epic-add-existing-group-loose"));
    let bug = &records.loose[0];
    assert_role(
        &mut ui,
        &option(bug),
        Role::ListBoxOption,
        &format!("{bug} Login times out"),
    );
    let story = &records.second_children[1];
    let node = ui.node(&option(story));
    assert!(
        node.label
            .starts_with(&format!("{story} Show the audit trail, in ")),
        "{}",
        node.label
    );
    assert_named(&mut ui);
}

#[gpui::test]
fn a_loose_task_joins_at_once_and_the_picker_stays_open_without_it(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    let task = records.loose[2].clone();
    let held = fake.hold(Call::EditIssue);
    let before = offered(&records);

    pick(&mut ui, &task);

    some(ui.find(PICKER));
    focus_is(&mut ui, OPTIONS);
    none(ui.find(&option(&task)));
    let rest: Vec<String> = before.into_iter().filter(|key| *key != task).collect();
    assert_eq!(listed(&mut ui), rest[..7]);
    assert_eq!(count(&mut ui), format!("{} issues", rest.len()));
    some(child_keys(&mut ui).into_iter().filter(|key| *key == task));
    let mark = ui.node(&child_mark(&task));
    assert_eq!(
        (mark.role, mark.label.as_str()),
        (Role::Status, strings::SAVING)
    );
    some(ui.find(&row_mark(&records.first)));
    assert_eq!(pane_progress(&mut ui), pane_counted(1, 1, 4));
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
    ui.click(&option(&second));
    assert_eq!(
        ui.message(),
        Some(format!("{second} added to {}", records.first))
    );
    assert_toast_clears_at_four_seconds(&mut ui, "epic-pane");
}

#[gpui::test]
fn the_highlight_goes_to_the_row_that_took_the_picked_place(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    let keys = offered(&records);
    open_read(&mut ui);

    ui.press("down");
    assert_eq!(highlighted(&mut ui), Some(keys[1].clone()));
    ui.press("enter");
    ui.settle();

    assert_eq!(highlighted(&mut ui), Some(keys[2].clone()));
    assert_eq!(parent_of(&fake, &keys[1]), Some(records.first.clone()));
    focus_is(&mut ui, OPTIONS);
    for _ in 0..keys.len() {
        ui.press("down");
    }
    let last = keys.last().unwrap().clone();
    assert_eq!(highlighted(&mut ui), Some(last.clone()));
    ui.press("enter");
    ui.settle();
    assert_eq!(highlighted(&mut ui), Some(keys[keys.len() - 2].clone()));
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

    assert_eq!(pane_progress(&mut ui), pane_counted(1, 2, 4));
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
    ui.press("escape");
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
fn a_refused_attach_restores_both_epics_and_offers_the_row_again(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    let only = leave_one_child(&fake, &case);
    let mut ui = open_epic(cx, &fake, &case.second);
    let before = pane_progress(&mut ui);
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
    assert!(listed(&mut ui).contains(&only));
    assert_eq!(ui.label("epic-children-empty"), copy::NO_CHILDREN);
    assert_eq!(
        ui.label(&format!("{}-progress", row(&case.empty))),
        copy::NO_ISSUES
    );
    none(ui.find(&row_mark(&case.empty)));
    none(ui.find(&row_mark(&case.second)));
    assert_role(&mut ui, "message-dismiss", Role::Button, strings::DISMISS);
    assert_toast_clears_at_four_seconds(&mut ui, "epic-pane");
    ui.press("escape");
    ui.click(&row(&case.second));
    assert_eq!(child_keys(&mut ui), [only]);
    assert_eq!(pane_progress(&mut ui), before);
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
    ui.settle();
    while highlighted(&mut ui).as_deref() != Some(story.as_str()) {
        ui.press("down");
    }
    assert_named(&mut ui);
    ui.press("enter");
    ui.await_has("message-dismiss");
    ui.press("escape");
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
    assert!(ui.rows().contains(&moved));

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

    open_unanswered(&mut ui);
    some(ui.find(LOADING));
    none(listed(&mut ui));
    search.release();
    ui.settle();
    some(listed(&mut ui));

    let edit = fake.hold(Call::EditIssue);
    let read = fake.hold(Call::ReadRow);
    ui.click(&option(&task));
    ui.press("tab");
    ui.click(&row(&records.second));
    assert_eq!(shown_epic(&mut ui), Some(records.second.clone()));
    edit.release();
    ui.click(&row(&records.first));
    some(ui.find(&child_mark(&task)));
    read.release();
    await_gone(&mut ui, &child_mark(&task));

    let search = fake.hold(Call::SearchCandidates);
    open_unanswered(&mut ui);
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

    open_read(&mut ui);

    assert_eq!(
        end(&mut ui).as_deref(),
        Some("0 shown. A page did not load.")
    );
    assert_no_token(&mut ui);
    ui.click(MORE);
    fake.fail_next(Call::EditIssue, words());
    ui.click(&option(&records.loose[0]));
    some(ui.message());
    assert_no_token(&mut ui);
}

#[gpui::test]
fn the_saving_mark_stays_inside_the_pane(cx: &mut TestAppContext) {
    let (fake, records, mut ui) = open_first(cx);
    ui.resize(1100., 720.);
    open_read(&mut ui);

    let held = fake.hold(Call::EditIssue);
    let task = records.loose[2].clone();
    ui.click(&option(&task));
    let mark = ui.bounds(&child_mark(&task));
    let main = ui.bounds("epic-pane-main");
    assert!(mark.right() <= main.right(), "{mark:?} {main:?}");
    let picker = ui.bounds(PICKER);
    assert!(picker.right() <= main.right(), "{picker:?} {main:?}");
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
            .filter(|node| node.id.starts_with("prop-list-group-")),
    );
    ui.press("escape");

    open_as(&mut ui, "Story");
    open_list(&mut ui, "Parent");
    some(ui.find("create-list-search"));
    none(ui.find("create-list-title"));
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("create-list-group-")),
    );
}

#[gpui::test]
fn a_narrow_window_clips_the_epic_name_and_keeps_the_row_inside(cx: &mut TestAppContext) {
    let (fake, records) = attach_world();
    let case = records.case;
    let long = case.second_children[1].clone();
    fake.with_world(|world| {
        world.issue_mut(&long).unwrap().summary = "Trail ".repeat(34);
        world.issue_mut(&case.second).unwrap().summary = "Audit ".repeat(30);
    });
    let mut ui = open_epic(cx, &fake, &case.first);
    ui.resize(799., 700.);
    let button = ui.bounds(ADD);
    open_read(&mut ui);

    let window = ui.cx.update(|window, _| window.viewport_size().width);
    let picker = ui.bounds(PICKER);
    assert!(button.right() <= window && picker.right() <= window);
    let id = option(&long);
    ui.focus_node(OPTIONS);
    while !ui.has(&id) {
        ui.press("down");
    }
    let part = |ui: &mut Ui<'_>, name: &str| ui.bounds(&format!("{id}-{name}"));
    let row = ui.bounds(&id);
    let [kind, key, summary, from] =
        ["type", "key", "summary", "from"].map(|name| part(&mut ui, name));
    assert!(row.right() <= window);
    assert!(kind.left() >= row.left() && key.right() <= row.right());
    assert!(summary.right() <= from.left(), "{from:?} {summary:?}");
    assert!(from.right() <= row.right());
    assert!(from.size.width <= px(128.) + px(1.), "{from:?}");
    assert!(summary.size.width >= px(SUMMARY_MIN_WIDTH) || summary.size.width > px(0.));
    assert!(row.size.height <= px(36.));
}
