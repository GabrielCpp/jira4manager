#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::snapshot::{EpicGroup, GroupFoot, GroupKind, IssuesState, Pill, ViewKind};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, PAUSE, copy};
use jira_api::local_jira::{Call, FakeJira};
use jira_api::world::{MANAGER_NAME, Profile};
use support::large::{
    LARGE, WIDE, answered, close_pills, fake_count, fake_keys, first_pages_of, listed, load_more,
    picked_large, picked_wide, tick, todo_rows, view_count,
};
use support::{
    captured_log, choose_type, group_views, pill_list, select_project, shown_group, signed_in_to,
    todo_group, toolbar_view, type_text,
};

const RILEY: &str = "Riley Quinn";

fn keys_of(harness: &CoreHarness, kind: GroupKind) -> Vec<String> {
    shown_group(harness, kind)
        .map(|group| group.rows.into_iter().map(|row| row.key).collect())
        .unwrap_or_default()
}

fn last_first_page(fake: &FakeJira, project: &str, text: &str) -> String {
    first_pages_of(fake, project)
        .into_iter()
        .rev()
        .map(|request| request.detail)
        .find(|jql| jql.contains(text))
        .unwrap_or_else(|| panic!("no first page holds {text}"))
}

fn jqls_since(fake: &FakeJira, project: &str, before: usize) -> Vec<String> {
    first_pages_of(fake, project)
        .into_iter()
        .skip(before)
        .map(|request| request.detail)
        .collect()
}

fn untick_all(harness: &CoreHarness) {
    close_pills(harness);
    harness.send(Intent::ClearFilters);
    answered(harness);
}

fn assert_the_to_do_group_is_jiras_answer(fake: &FakeJira, harness: &CoreHarness, jql: &str) {
    let want = fake_keys(fake, jql);
    let shown = keys_of(harness, GroupKind::ToDo);
    let take = want.len().min(1_000);
    assert_eq!(shown, want[..take], "{jql}");
    let head = todo_group(harness).head.count_text;
    if want.len() > 1_000 {
        let count = fake_count(fake, jql.split(" ORDER BY").next().unwrap());
        assert_eq!(head, copy::about(count), "{jql}");
    } else {
        assert_eq!(head, copy::grouped(want.len()), "{jql}");
    }
}

#[test]
fn each_picker_alone_lists_exactly_jiras_matches_in_jiras_order() {
    let (fake, harness) = picked_large();

    for (pill, text, clause) in [
        (Pill::Epic, "Intake form v3", "parent in ("),
        (Pill::Assignee, MANAGER_NAME, "assignee in ("),
        (Pill::Label, "ui", "labels in (\"ui\")"),
        (Pill::Priority, "High", "priority in (\"High\")"),
    ] {
        let before = first_pages_of(&fake, LARGE).len();
        tick(&harness, pill, text);
        assert!(todo_group(&harness).dimmed, "{text}");
        assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));
        answered(&harness);

        let sent = jqls_since(&fake, LARGE, before);
        assert!(
            sent.iter().any(|jql| jql.contains(clause)),
            "{text}: {sent:?}"
        );
        let jql = last_first_page(&fake, LARGE, clause);
        assert_the_to_do_group_is_jiras_answer(&fake, &harness, &jql);
        untick_all(&harness);
    }
}

#[test]
fn a_pick_answer_reaches_the_issues_past_the_first_thousand_by_load_more() {
    let (fake, harness) = picked_large();

    tick(&harness, Pill::Label, "ui");
    answered(&harness);

    let jql = last_first_page(&fake, LARGE, "labels in (\"ui\")");
    let total = fake_keys(&fake, &jql).len();
    assert!(total > 1_000);
    assert_eq!(todo_rows(&harness), 1_000);
    while matches!(
        todo_group(&harness).foot,
        Some(GroupFoot::More { ref button, .. }) if button.enabled
    ) {
        load_more(&harness);
        harness.settle();
    }
    assert_eq!(keys_of(&harness, GroupKind::ToDo), fake_keys(&fake, &jql));
}

#[test]
fn several_values_of_one_picker_widen_and_two_pickers_narrow() {
    let (fake, harness) = picked_large();

    tick(&harness, Pill::Priority, "High");
    tick(&harness, Pill::Priority, "Highest");
    answered(&harness);
    let widened = last_first_page(&fake, LARGE, "priority in (\"Highest\", \"High\")");
    assert_the_to_do_group_is_jiras_answer(&fake, &harness, &widened);
    let wide_total = fake_keys(&fake, &widened).len();

    tick(&harness, Pill::Assignee, RILEY);
    answered(&harness);
    let narrowed = last_first_page(&fake, LARGE, "assignee in (");
    assert!(narrowed.contains("priority in (\"Highest\", \"High\")"));
    assert!(fake_keys(&fake, &narrowed).len() < wide_total);
    assert_the_to_do_group_is_jiras_answer(&fake, &harness, &narrowed);
}

#[test]
fn bug_and_one_person_list_every_bug_of_theirs_and_count_exactly() {
    let (fake, harness) = picked_large();

    choose_type(&harness, "Bug");
    tick(&harness, Pill::Assignee, MANAGER_NAME);
    answered(&harness);

    let jql = last_first_page(&fake, LARGE, "assignee in (");
    let bugs = fake_keys(&fake, &jql).len();
    assert!(bugs > 0 && bugs <= 1_000);
    assert_eq!(todo_group(&harness).head.count_text, copy::grouped(bugs));
    assert_eq!(todo_group(&harness).foot, None);
    let every = group_views(&harness)
        .iter()
        .map(|group| group.rows.len())
        .sum::<usize>();
    assert_eq!(
        view_count(&harness),
        Some(copy::exact_issues(every)),
        "{:?}",
        toolbar_view(&harness).count
    );
}

#[test]
fn the_none_values_list_the_issues_whose_field_is_empty_and_join_a_named_value_by_or() {
    let (fake, harness) = picked_large();

    for (pill, none, clause) in [
        (Pill::Epic, copy::NO_EPIC, "parent is EMPTY"),
        (Pill::Assignee, copy::UNASSIGNED, "assignee is EMPTY"),
        (Pill::Label, copy::NO_LABEL, "labels is EMPTY"),
    ] {
        tick(&harness, pill, none);
        answered(&harness);
        let jql = last_first_page(&fake, LARGE, clause);
        assert_the_to_do_group_is_jiras_answer(&fake, &harness, &jql);
        untick_all(&harness);
    }

    tick(&harness, Pill::Assignee, MANAGER_NAME);
    tick(&harness, Pill::Assignee, copy::UNASSIGNED);
    answered(&harness);
    let both = last_first_page(&fake, LARGE, "assignee is EMPTY");
    assert!(both.contains("(assignee in ("), "{both}");
    assert_the_to_do_group_is_jiras_answer(&fake, &harness, &both);
    untick_all(&harness);

    tick(&harness, Pill::Label, "ui");
    tick(&harness, Pill::Label, copy::NO_LABEL);
    answered(&harness);
    let labels = last_first_page(&fake, LARGE, "labels is EMPTY");
    assert!(labels.contains("(labels in (\"ui\") OR labels is EMPTY)"));
    assert_the_to_do_group_is_jiras_answer(&fake, &harness, &labels);
}

#[test]
fn has_all_of_asks_for_every_label_and_refuses_no_label() {
    let (fake, harness) = picked_large();
    tick(&harness, Pill::Label, "ui");
    tick(&harness, Pill::Label, "urgent");
    answered(&harness);
    let any = last_first_page(&fake, LARGE, "labels in (\"ui\", \"urgent\")");
    assert_the_to_do_group_is_jiras_answer(&fake, &harness, &any);
    let before = first_pages_of(&fake, LARGE).len();

    harness.send(Intent::SetLabelMode {
        mode: j4m_core::snapshot::LabelMode::All,
    });
    harness.settle();
    assert!(todo_group(&harness).dimmed);
    answered(&harness);
    let all = last_first_page(&fake, LARGE, "labels = \"ui\" AND labels = \"urgent\"");
    assert!(!all.contains("labels in"));
    assert_the_to_do_group_is_jiras_answer(&fake, &harness, &all);
    let sent = first_pages_of(&fake, LARGE).len();
    assert_eq!(sent, before + 1);

    assert!(!listed(&harness, Pill::Label).contains(&copy::NO_LABEL.to_owned()));
    answered(&harness);

    assert_eq!(first_pages_of(&fake, LARGE).len(), sent);
    assert!(
        first_pages_of(&fake, LARGE)
            .iter()
            .all(|request| !(request.detail.contains("labels is EMPTY")
                && request.detail.contains("labels = ")))
    );
}

#[test]
fn a_mode_switch_with_no_label_ticked_sends_nothing() {
    let (fake, harness) = picked_large();
    let before = first_pages_of(&fake, LARGE).len();

    harness.send(Intent::SetLabelMode {
        mode: j4m_core::snapshot::LabelMode::All,
    });
    harness.settle();
    harness.advance(PAUSE);

    assert!(!todo_group(&harness).dimmed);
    assert_eq!(first_pages_of(&fake, LARGE).len(), before);
}

#[test]
fn a_pick_and_the_text_are_one_query_in_every_group() {
    let (fake, harness) = picked_wide();
    let before_wide = first_pages_of(&fake, WIDE).len();

    type_text(&harness, "Large issue 1");
    tick(&harness, Pill::Assignee, MANAGER_NAME);
    answered(&harness);

    let sent = jqls_since(&fake, WIDE, before_wide);
    assert_eq!(sent.len(), 2, "{sent:?}");
    for jql in &sent {
        assert!(jql.contains("assignee in ("), "{jql}");
        assert!(jql.contains("text ~ \"Large issue 1\""), "{jql}");
    }
    let wanted: Vec<String> = sent.iter().flat_map(|jql| fake_keys(&fake, jql)).collect();
    assert_ne!(wanted.len(), 0);
    for group in group_views(&harness) {
        assert!(!group.dimmed);
        assert!(group.rows.iter().all(|row| wanted.contains(&row.key)));
        assert!(
            group
                .rows
                .iter()
                .all(|row| row.summary.contains("Large issue 1"))
        );
    }
}

#[test]
fn the_same_picks_send_no_search() {
    let (fake, harness) = picked_large();
    let before = first_pages_of(&fake, LARGE).len();

    tick(&harness, Pill::Label, "ui");
    tick(&harness, Pill::Label, "ui");
    answered(&harness);
    assert_eq!(first_pages_of(&fake, LARGE).len(), before);
    assert!(!todo_group(&harness).dimmed);

    tick(&harness, Pill::Label, "ui");
    answered(&harness);
    let shown = first_pages_of(&fake, LARGE).len();
    assert_eq!(shown, before + 1);
    tick(&harness, Pill::Label, "urgent");
    tick(&harness, Pill::Label, "urgent");
    answered(&harness);
    assert_eq!(first_pages_of(&fake, LARGE).len(), shown);
}

#[test]
fn a_filter_that_matches_nothing_shows_the_to_do_empty_state_and_clear_filters_restores() {
    let (_fake, harness) = picked_wide();

    tick(&harness, Pill::Status, "In Review");
    answered(&harness);

    let views = group_views(&harness);
    assert!(views.iter().any(|group| !group.rows.is_empty()));
    let todo = todo_group(&harness);
    assert_eq!(todo.rows.len(), 0);
    assert!(matches!(todo.foot, Some(GroupFoot::NoMatch { .. })));

    harness.send(Intent::ClearFilters);
    answered(&harness);
    assert!(todo_group(&harness).rows.len() > 100);
}

#[test]
fn every_request_of_a_pick_search_is_in_the_closed_grammar() {
    let (fake, harness) = picked_large();

    tick(&harness, Pill::Epic, "Intake form v3");
    tick(&harness, Pill::Label, "ui");
    tick(&harness, Pill::Label, copy::NO_LABEL);
    tick(&harness, Pill::Priority, "High");
    answered(&harness);

    assert!(
        fake.requests()
            .iter()
            .filter(|request| matches!(
                request.call,
                Call::SearchToDo | Call::Search | Call::CountIssues
            ))
            .all(|request| jira_api::local_jira::jql::parse(&request.detail).is_ok()),
        "a request left the closed grammar"
    );
}

#[test]
fn a_failed_pick_search_keeps_the_rows_and_returns_the_to_do_count() {
    let (fake, harness) = picked_large();
    let header = todo_group(&harness).head.count_text;
    let rows = keys_of(&harness, GroupKind::ToDo);
    fake.fail_next(
        Call::SearchToDo,
        jira_api::JiraError::status(500, Vec::new()),
    );

    tick(&harness, Pill::Label, "ui");
    answered(&harness);

    assert_eq!(keys_of(&harness, GroupKind::ToDo), rows);
    assert_eq!(todo_group(&harness).head.count_text, header);
    assert!(!todo_group(&harness).dimmed);
    assert_ne!(view_count(&harness).as_deref(), Some(copy::FILTERING));
}

#[test]
fn a_held_pick_search_keeps_the_old_rows_dimmed_and_filtering_until_it_lands() {
    let (fake, harness) = picked_large();
    let rows = keys_of(&harness, GroupKind::ToDo);
    let held = fake.hold(Call::SearchToDo);

    tick(&harness, Pill::Label, "ui");
    harness.settle();
    harness.advance(PAUSE);
    harness.settle();

    assert!(todo_group(&harness).dimmed);
    assert_eq!(keys_of(&harness, GroupKind::ToDo), rows);
    assert_eq!(view_count(&harness).as_deref(), Some(copy::FILTERING));

    held.release();
    answered(&harness);
    let jql = last_first_page(&fake, LARGE, "labels in (\"ui\")");
    assert_the_to_do_group_is_jiras_answer(&fake, &harness, &jql);
    assert_ne!(view_count(&harness).as_deref(), Some(copy::FILTERING));
}

#[test]
fn show_done_carries_the_picks_and_the_done_window_and_keeps_them_across_toggles() {
    let (fake, harness) = picked_large();
    tick(&harness, Pill::Assignee, MANAGER_NAME);
    answered(&harness);
    close_pills(&harness);

    harness.send(Intent::ToggleShowDone);
    answered(&harness);
    let done = last_first_page(&fake, LARGE, "updated >= -30d");
    assert!(done.contains("assignee in ("), "{done}");
    assert!(done.contains("issuetype in ("), "{done}");

    harness.send(Intent::ToggleShowDone);
    answered(&harness);
    harness.send(Intent::ToggleShowDone);
    answered(&harness);
    let again = last_first_page(&fake, LARGE, "updated >= -30d");
    assert!(again.contains("assignee in ("), "{again}");
    assert!(listed(&harness, Pill::Assignee).contains(&MANAGER_NAME.to_owned()));
}

#[test]
fn an_older_pick_answer_never_shows_when_a_second_tick_follows_it() {
    let (fake, harness) = picked_large();
    tick(&harness, Pill::Label, "ui");
    answered(&harness);
    let older = last_first_page(&fake, LARGE, "labels in (\"ui\")");
    untick_all(&harness);

    let held = fake.hold_where(Call::SearchToDo, &older);
    tick(&harness, Pill::Label, "ui");
    harness.settle();
    harness.advance(PAUSE);
    tick(&harness, Pill::Label, "urgent");
    answered(&harness);
    held.release();
    answered(&harness);

    let newer = last_first_page(&fake, LARGE, "labels in (\"ui\", \"urgent\")");
    assert_the_to_do_group_is_jiras_answer(&fake, &harness, &newer);
    assert!(!todo_group(&harness).dimmed);
}

#[test]
fn no_token_and_no_picked_value_reaches_the_log() {
    let log = captured_log();
    let (_fake, harness) = picked_large();

    tick(&harness, Pill::Assignee, MANAGER_NAME);
    tick(&harness, Pill::Label, "ui");
    answered(&harness);

    let written = std::fs::read_to_string(log.path()).unwrap();
    assert!(!written.contains(j4m_core::test_support::TEST_TOKEN));
    assert!(!written.contains(MANAGER_NAME));
    assert!(!written.contains("labels in"));
}

const PILLS: [Pill; 5] = [
    Pill::Epic,
    Pill::Label,
    Pill::Assignee,
    Pill::Priority,
    Pill::Status,
];

fn offered(harness: &CoreHarness) -> Vec<Vec<String>> {
    PILLS
        .iter()
        .map(|&pill| {
            let values = listed(harness, pill);
            close_pills(harness);
            values
        })
        .collect()
}

#[test]
fn a_pick_answer_takes_no_value_away_from_any_picker() {
    let (_fake, harness) = picked_wide();
    let before = offered(&harness);

    for (pill, text) in [
        (Pill::Priority, "High"),
        (Pill::Assignee, MANAGER_NAME),
        (Pill::Label, "ui"),
        (Pill::Epic, "Intake form v3"),
        (Pill::Status, "In Review"),
    ] {
        tick(&harness, pill, text);
        close_pills(&harness);
        answered(&harness);
        for (values, had) in offered(&harness).iter().zip(&before) {
            assert!(
                had.iter().all(|value| values.contains(value)),
                "{text}: {values:?} lost one of {had:?}"
            );
        }

        untick_all(&harness);
    }
}

#[test]
fn a_second_value_is_ticked_after_the_first_answer_and_the_highlight_stays() {
    let (fake, harness) = picked_wide();
    tick(&harness, Pill::Priority, "High");
    harness.send(Intent::MoveValueHighlight { down: false });
    harness.settle();
    let resting = pill_list(toolbar_view(&harness).filters, Pill::Priority).highlight;

    answered(&harness);
    assert_eq!(
        pill_list(toolbar_view(&harness).filters, Pill::Priority).highlight,
        resting
    );
    harness.send(Intent::ToggleHighlightedValue);
    answered(&harness);

    let both = first_pages_of(&fake, WIDE)
        .into_iter()
        .rev()
        .map(|request| request.detail)
        .find(|jql| {
            jql.contains("statusCategory = \"To Do\"")
                && jql.contains("priority in (\"Highest\", \"High\")")
        })
        .unwrap();
    assert_the_to_do_group_is_jiras_answer(&fake, &harness, &both);
}

#[test]
fn clearing_the_picks_offers_only_what_the_unfiltered_answer_carries() {
    let (fake, harness) = picked_wide();
    tick(&harness, Pill::Priority, "High");
    close_pills(&harness);
    answered(&harness);
    fake.with_world(|world| {
        for issue in &mut world.issues {
            issue.labels.retain(|label| label != "urgent");
        }
    });

    untick_all(&harness);

    assert!(!listed(&harness, Pill::Label).contains(&"urgent".to_owned()));
}

#[test]
fn a_text_answer_with_no_pick_offers_only_its_own_values() {
    let (_fake, harness) = picked_wide();

    type_text(&harness, "Large issue 6999");
    answered(&harness);

    assert_eq!(listed(&harness, Pill::Priority).len(), 1);
}

fn read_again(fake: &FakeJira, harness: &CoreHarness, project: &str) {
    close_pills(harness);
    let sent = first_pages_of(fake, project).len();
    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness.settle();
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle_until(|_| first_pages_of(fake, project).len() > sent);
    answered(harness);
}

#[test]
fn an_epic_renamed_under_a_pick_reads_its_new_title_and_group_in_the_picker() {
    let (fake, harness) = picked_wide();
    tick(&harness, Pill::Priority, "High");
    close_pills(&harness);
    answered(&harness);
    fake.with_world(|world| {
        let epic = world
            .issues
            .iter_mut()
            .find(|issue| issue.summary == "Intake form v3")
            .unwrap();
        epic.summary = "Intake form v4".to_owned();
        epic.status = "Done".to_owned();
    });

    read_again(&fake, &harness, WIDE);

    listed(&harness, Pill::Epic);
    let values = pill_list(toolbar_view(&harness).filters, Pill::Epic).values;
    let intake: Vec<_> = values
        .iter()
        .filter(|value| value.text.contains("Intake form"))
        .map(|value| (value.text.ends_with("Intake form v4"), value.group))
        .collect();
    assert_eq!(intake, [(true, Some(EpicGroup::Done))]);
}

#[test]
fn a_label_a_listed_issue_lost_in_jira_leaves_the_picker_at_the_next_read() {
    let (fake, harness) = picked_wide();
    tick(&harness, Pill::Priority, "High");
    close_pills(&harness);
    answered(&harness);
    let key = keys_of(&harness, GroupKind::ToDo).remove(0);
    untick_all(&harness);
    let label = |labels: &[&str]| {
        fake.with_world(|world| {
            let issue = world
                .issues
                .iter_mut()
                .find(|issue| issue.key == key)
                .unwrap();
            issue.labels = labels.iter().map(|&label| label.to_owned()).collect();
        });
    };
    label(&["short-lived"]);
    read_again(&fake, &harness, WIDE);
    tick(&harness, Pill::Priority, "High");
    close_pills(&harness);
    answered(&harness);
    assert!(listed(&harness, Pill::Label).contains(&"short-lived".to_owned()));

    label(&[]);
    read_again(&fake, &harness, WIDE);

    assert!(!listed(&harness, Pill::Label).contains(&"short-lived".to_owned()));
}

#[test]
fn a_second_value_is_still_offered_after_the_search_or_the_type_is_cleared() {
    for by_type in [false, true] {
        let (_fake, harness) = picked_wide();
        let before = offered(&harness);
        if by_type {
            choose_type(&harness, "Bug");
        } else {
            type_text(&harness, "Large issue 6999");
        }
        answered(&harness);
        let priority = listed(&harness, Pill::Priority).remove(0);
        tick(&harness, Pill::Priority, &priority);
        close_pills(&harness);
        answered(&harness);

        if by_type {
            harness.send(Intent::ChooseType { id: None });
        } else {
            type_text(&harness, "");
        }
        answered(&harness);

        for (values, had) in offered(&harness).iter().zip(&before) {
            assert!(
                had.iter().all(|value| values.contains(value)),
                "by type {by_type}: {values:?} lost one of {had:?}"
            );
        }
    }
}

#[test]
fn the_hidden_values_stay_until_the_answer_to_the_last_untick_lands() {
    let (_fake, harness) = picked_wide();
    type_text(&harness, "Large issue 6999");
    answered(&harness);
    let own = listed(&harness, Pill::Priority);
    tick(&harness, Pill::Priority, &own[0]);
    answered(&harness);

    tick(&harness, Pill::Priority, &own[0]);
    assert!(listed(&harness, Pill::Priority).len() > own.len());
    answered(&harness);

    assert_eq!(listed(&harness, Pill::Priority), own);
}

fn ship_one(fake: &FakeJira, project: &str) -> String {
    let key = fake.with_world(|world| {
        world.put_issue(project, "Task", "Shipped long ago", "Done", "Low", -60)
    });
    relabel(fake, &key, &["shipped-only"]);
    key
}

fn relabel(fake: &FakeJira, key: &str, labels: &[&str]) {
    fake.with_world(|world| {
        let issue = world
            .issues
            .iter_mut()
            .find(|issue| issue.key == key)
            .unwrap();
        issue.labels = labels.iter().map(|&label| label.to_owned()).collect();
    });
}

fn toggle_done(harness: &CoreHarness) {
    let shown = !keys_of(harness, GroupKind::Done).is_empty();
    close_pills(harness);
    harness.send(Intent::ToggleShowDone);
    if shown {
        harness.settle_until(|_| keys_of(harness, GroupKind::Done).is_empty());
    }
    answered(harness);
}

fn offers_shipped(harness: &CoreHarness) -> bool {
    listed(harness, Pill::Label).contains(&"shipped-only".to_owned())
}

fn tick_high(harness: &CoreHarness) {
    tick(harness, Pill::Priority, "High");
    close_pills(harness);
    answered(harness);
}

fn done_listed_once_then_hidden(harness: &CoreHarness) {
    toggle_done(harness);
    harness.settle_until(|_| !keys_of(harness, GroupKind::Done).is_empty());
    assert!(offers_shipped(harness));
    toggle_done(harness);
}

#[test]
fn clearing_every_filter_forgets_what_a_hidden_done_group_listed() {
    for cut_off in [true, false] {
        let (fake, harness, project) = if cut_off {
            let (fake, harness) = picked_wide();
            (fake, harness, WIDE)
        } else {
            let fake = FakeJira::mockup_world();
            let harness = signed_in_to(&fake);
            select_project(&harness, "CASE");
            answered(&harness);
            (fake, harness, "CASE")
        };
        let key = ship_one(&fake, project);
        done_listed_once_then_hidden(&harness);
        tick_high(&harness);
        untick_all(&harness);
        relabel(&fake, &key, &[]);
        tick_high(&harness);

        toggle_done(&harness);

        assert!(!offers_shipped(&harness), "cut off {cut_off}");
    }
}

#[test]
fn an_unfiltered_read_forgets_what_a_hidden_done_group_listed() {
    let (fake, harness) = picked_wide();
    let key = ship_one(&fake, WIDE);
    done_listed_once_then_hidden(&harness);
    relabel(&fake, &key, &[]);
    read_again(&fake, &harness, WIDE);
    tick_high(&harness);

    toggle_done(&harness);

    assert!(!offers_shipped(&harness));
}

#[test]
fn a_whole_groups_refresh_under_a_filter_keeps_what_a_hidden_done_group_listed() {
    for held in ["pick", "text", "type"] {
        let (fake, harness) = picked_large();
        ship_one(&fake, LARGE);
        done_listed_once_then_hidden(&harness);
        match held {
            "text" => type_text(&harness, "Large issue 12"),
            "type" => choose_type(&harness, "Bug"),
            _ => tick(&harness, Pill::Priority, "High"),
        }
        close_pills(&harness);
        answered(&harness);

        read_again(&fake, &harness, LARGE);
        if held != "pick" {
            let priority = listed(&harness, Pill::Priority).remove(0);
            tick(&harness, Pill::Priority, &priority);
            close_pills(&harness);
            answered(&harness);
        }
        toggle_done(&harness);

        assert!(offers_shipped(&harness), "held {held}");
    }
}

#[test]
fn switching_projects_forgets_what_a_hidden_done_group_listed() {
    for ticked_before in [true, false] {
        let (fake, harness) = picked_wide();
        let key = ship_one(&fake, WIDE);
        done_listed_once_then_hidden(&harness);
        if ticked_before {
            tick_high(&harness);
        }
        select_project(&harness, "CASE");
        answered(&harness);
        relabel(&fake, &key, &[]);
        let to_do = fake.hold(Call::SearchToDo);
        let others = fake.hold(Call::Search);
        select_project(&harness, WIDE);
        tick(&harness, Pill::Priority, "High");
        close_pills(&harness);

        harness.send(Intent::ToggleShowDone);
        to_do.release();
        others.release();
        answered(&harness);

        assert!(!offers_shipped(&harness), "ticked before {ticked_before}");
    }
}

#[test]
fn a_chosen_type_jira_stops_offering_forgets_what_a_hidden_done_group_listed() {
    let (fake, harness) = picked_wide();
    let key = ship_one(&fake, WIDE);
    done_listed_once_then_hidden(&harness);
    choose_type(&harness, "Bug");
    answered(&harness);
    relabel(&fake, &key, &[]);
    fake.with_world(|world| {
        let project = world
            .projects
            .iter_mut()
            .find(|project| project.key == WIDE)
            .unwrap();
        project.profile = Profile::Squad;
    });
    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness.settle();
    let to_do = fake.hold(Call::SearchToDo);
    let others = fake.hold(Call::Search);
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle_until(|_| {
        toolbar_view(&harness)
            .filters
            .types
            .iter()
            .all(|chip| chip.name != "Bug")
    });
    tick(&harness, Pill::Priority, "High");
    close_pills(&harness);

    harness.send(Intent::ToggleShowDone);
    to_do.release();
    others.release();
    answered(&harness);

    assert!(!offers_shipped(&harness));
}

#[test]
fn leaving_before_done_answers_under_a_pick_keeps_what_it_listed_before() {
    let (fake, harness) = picked_wide();
    ship_one(&fake, WIDE);
    done_listed_once_then_hidden(&harness);
    tick_high(&harness);
    let held = fake.hold(Call::Search);
    harness.send(Intent::ToggleShowDone);
    harness.settle();

    harness.send(Intent::ShowView {
        view: ViewKind::Epics,
    });
    harness.settle();
    held.release();
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    answered(&harness);

    assert!(offers_shipped(&harness));
}

#[test]
fn done_turned_on_again_under_a_pick_offers_what_it_offered_before() {
    let (fake, harness) = picked_wide();
    fake.with_world(|world| {
        let key = world.put_issue(WIDE, "Task", "Shipped long ago", "Done", "Low", -60);
        let issue = world
            .issues
            .iter_mut()
            .find(|issue| issue.key == key)
            .unwrap();
        issue.labels = vec!["shipped-only".to_owned()];
    });
    let show_done = |on: bool| {
        close_pills(&harness);
        harness.send(Intent::ToggleShowDone);
        harness.settle_until(|_| keys_of(&harness, GroupKind::Done).is_empty() != on);
        answered(&harness);
    };
    show_done(true);
    assert!(listed(&harness, Pill::Label).contains(&"shipped-only".to_owned()));
    show_done(false);
    tick(&harness, Pill::Priority, "High");
    close_pills(&harness);
    answered(&harness);

    harness.send(Intent::ToggleShowDone);
    answered(&harness);

    assert!(listed(&harness, Pill::Label).contains(&"shipped-only".to_owned()));
}

fn asked(harness: &CoreHarness) {
    harness.settle();
    harness.advance(PAUSE);
    harness.settle();
}

fn fail_the_searches(fake: &FakeJira) {
    for call in [Call::SearchToDo, Call::Search] {
        fake.fail_next(call, jira_api::JiraError::status(500, Vec::new()));
    }
}

fn to_do_says_no_match(harness: &CoreHarness) -> bool {
    matches!(todo_group(harness).foot, Some(GroupFoot::NoMatch { .. }))
}

#[test]
fn a_cleared_filter_keeps_the_to_do_no_match_until_jira_answers_it() {
    for fails in [false, true] {
        let (fake, harness) = picked_large();
        type_text(&harness, "gateway");
        answered(&harness);
        assert!(to_do_says_no_match(&harness));
        if fails {
            fail_the_searches(&fake);
        }
        let held = fake.hold(Call::SearchToDo);

        harness.send(Intent::ClearFilters);
        asked(&harness);

        assert!(to_do_says_no_match(&harness), "fails {fails}");
        assert!(todo_group(&harness).dimmed, "fails {fails}");
        held.release();
        answered(&harness);
        assert_eq!(to_do_says_no_match(&harness), fails, "fails {fails}");
        assert!(!todo_group(&harness).dimmed, "fails {fails}");
    }
}

#[test]
fn a_view_with_no_match_keeps_it_while_jira_answers_the_next_change() {
    for cleared in [false, true] {
        let (fake, harness) = picked_large();
        type_text(&harness, "zzzznothing");
        asked(&harness);
        let to_do = fake.hold(Call::SearchToDo);
        let others = fake.hold(Call::Search);

        if cleared {
            harness.send(Intent::ClearFilters);
        } else {
            type_text(&harness, "zzzzother");
        }
        asked(&harness);

        assert!(to_do_says_no_match(&harness), "cleared {cleared}");
        assert!(todo_group(&harness).dimmed, "cleared {cleared}");
        to_do.release();
        others.release();
    }
}

#[test]
fn a_failed_clear_of_a_view_with_no_match_never_claims_an_empty_project() {
    let (fake, harness) = picked_wide();
    type_text(&harness, "zzzznothing");
    asked(&harness);
    fail_the_searches(&fake);

    harness.send(Intent::ClearFilters);
    asked(&harness);

    let state = support::issues_view(&harness).state;
    assert!(matches!(state, IssuesState::NoMatch { .. }), "{state:?}");
}

#[test]
fn clear_filters_asks_again_for_a_list_a_failed_clear_left_filtered() {
    for wide in [false, true] {
        let (fake, harness) = if wide { picked_wide() } else { picked_large() };
        type_text(&harness, "zzzznothing");
        asked(&harness);
        fail_the_searches(&fake);
        harness.send(Intent::ClearFilters);
        asked(&harness);
        assert_eq!(todo_rows(&harness), 0, "wide {wide}");

        harness.send(Intent::ClearFilters);
        answered(&harness);

        assert!(todo_rows(&harness) > 0, "wide {wide}");
    }
}

#[test]
fn clear_filters_sends_nothing_more_while_the_clear_is_in_flight() {
    let (fake, harness) = picked_large();
    type_text(&harness, "gateway");
    answered(&harness);
    let held = fake.hold(Call::SearchToDo);
    harness.send(Intent::ClearFilters);
    asked(&harness);
    let before = fake.requests().len();

    harness.send(Intent::ClearFilters);
    asked(&harness);

    assert_eq!(fake.requests().len(), before);
    held.release();
    answered(&harness);
    assert!(!to_do_says_no_match(&harness));
}

#[test]
fn clear_filters_on_a_return_to_a_project_left_with_no_match_asks_again() {
    let (fake, harness) = picked_large();
    type_text(&harness, "gateway");
    answered(&harness);
    select_project(&harness, "CASE");
    answered(&harness);
    fail_the_searches(&fake);
    select_project(&harness, LARGE);
    answered(&harness);
    assert!(to_do_says_no_match(&harness));

    harness.send(Intent::ClearFilters);
    answered(&harness);

    assert!(todo_rows(&harness) > 0);
}

#[test]
fn an_empty_to_do_never_reads_no_match_when_the_project_changes_its_types() {
    for (status, fails) in [
        ("In Progress", false),
        ("In Progress", true),
        ("Done", false),
        ("Done", true),
    ] {
        let fake = FakeJira::mockup_world();
        fake.with_world(|world| {
            for issue in &mut world.issues {
                status.clone_into(&mut issue.status);
            }
        });
        let harness = signed_in_to(&fake);
        select_project(&harness, "CASE");
        harness.settle();
        fake.with_world(|world| {
            let project = world
                .projects
                .iter_mut()
                .find(|project| project.key == "CASE")
                .unwrap();
            project.profile = Profile::Squad;
        });
        if fails {
            fail_the_searches(&fake);
        }
        harness.send(Intent::ShowView {
            view: ViewKind::Epics,
        });
        harness.settle();
        let held = fake.hold(Call::SearchToDo);

        harness.send(Intent::ShowView {
            view: ViewKind::Issues,
        });
        harness.settle();

        assert!(!says_no_match(&harness), "held {status} {fails}");
        held.release();
        harness.settle();
        assert!(!says_no_match(&harness), "answered {status} {fails}");
        let state = support::issues_view(&harness).state;
        assert_eq!(
            matches!(state, IssuesState::Empty { .. }),
            status == "Done",
            "{state:?}"
        );
    }
}

fn says_no_match(harness: &CoreHarness) -> bool {
    match support::issues_view(harness).state {
        IssuesState::NoMatch { .. } => true,
        IssuesState::Groups { groups, .. } => groups
            .iter()
            .any(|group| matches!(group.foot, Some(GroupFoot::NoMatch { .. }))),
        _ => false,
    }
}

fn to_do_no_match_line(harness: &CoreHarness) -> Option<String> {
    match shown_group(harness, GroupKind::ToDo)?.foot {
        Some(GroupFoot::NoMatch { line }) => Some(line),
        _ => None,
    }
}

#[test]
fn a_to_do_with_no_match_claims_none_while_done_is_still_searched() {
    let (fake, harness) = picked_wide();
    type_text(&harness, "zzzznothing");
    asked(&harness);
    harness.send(Intent::ToggleShowDone);
    asked(&harness);
    let done = fake.hold(Call::Search);

    type_text(&harness, "zzzzother");
    asked(&harness);

    assert_eq!(
        to_do_no_match_line(&harness).as_deref(),
        Some(copy::NO_MATCH_YET)
    );
    done.release();
    asked(&harness);
    let state = support::issues_view(&harness).state;
    assert!(
        matches!(&state, IssuesState::NoMatch { line, .. } if line == copy::NO_MATCH),
        "{state:?}"
    );
}

#[test]
fn a_type_filtered_list_reads_as_unfiltered_once_that_type_is_the_whole_scope() {
    for cleared in [false, true] {
        let (fake, harness) = picked_large();
        fake.with_world(|world| {
            for issue in &mut world.issues {
                if issue.status == "To Do" && issue.issue_type == "Task" {
                    "Bug".clone_into(&mut issue.issue_type);
                }
            }
        });
        choose_type(&harness, "Task");
        answered(&harness);
        assert!(to_do_says_no_match(&harness));
        harness.send(Intent::ShowView {
            view: ViewKind::Epics,
        });
        harness.settle();
        fake.with_world(|world| {
            let project = world
                .projects
                .iter_mut()
                .find(|project| project.key == LARGE)
                .unwrap();
            project.profile = Profile::Squad;
        });
        fail_the_searches(&fake);
        harness.send(Intent::ShowView {
            view: ViewKind::Issues,
        });
        answered(&harness);

        if cleared {
            harness.send(Intent::ClearFilters);
        } else {
            harness.send(Intent::ChooseType { id: None });
        }
        answered(&harness);

        assert!(!says_no_match(&harness), "cleared {cleared}");
    }
}

#[test]
fn clear_filters_during_try_again_leaves_the_read_to_refresh_every_group() {
    let (fake, harness) = picked_large();
    type_text(&harness, "gateway");
    answered(&harness);
    select_project(&harness, "CASE");
    answered(&harness);
    fake.fail_next(
        Call::ProjectStatuses,
        jira_api::JiraError::status(500, Vec::new()),
    );
    fail_the_searches(&fake);
    select_project(&harness, LARGE);
    answered(&harness);
    assert!(to_do_says_no_match(&harness));
    let read = fake.hold(Call::ProjectStatuses);
    harness.send(Intent::RetryIssues);
    harness.settle();
    harness.send(Intent::ClearFilters);
    harness.settle();
    let before = first_pages_of(&fake, LARGE).len();

    read.release();
    answered(&harness);

    let searched = jqls_since(&fake, LARGE, before);
    assert!(
        searched.iter().any(|jql| jql.contains("In Progress")),
        "{searched:?}"
    );
    assert!(todo_rows(&harness) > 0);
}
