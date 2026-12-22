#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::snapshot::{
    Category, IssuesState, LabelMode, ListKind, PeopleView, Pill, PillFooter, PillRead,
    RefusedFilterView, ViewKind,
};
use j4m_core::test_support::CoreHarness;
use j4m_core::{Intent, LineSource, PAUSE};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira, Held};
use support::create::{dialog, dialog_open, made_once, open_dialog_labels, submit, type_summary};
use support::epics::{choose_epic, show};
use support::large::{answered, assert_filtering, line, open_end, refused, summaries, view_count};
use support::search::{done_jqls, open_jqls};
use support::values::{
    PHANTOM, PICKERS, add_epics, close_pill, done_sent, epic_count, failure_of, filter_by, is_open,
    list_of, open_pill, open_sent, pill_view, read_of, reads_of, site, texts, tick_value,
    ticked_texts,
};
use support::{
    MILLI, after_pause, group_views, issues_view, just_under, requests_to, retitle, row_keys,
    row_view, select_project, shown_group, toolbar_view,
};

const INTAKE: &str = "CASE-9001 Intake form v3";
const ABANDONED: &str = "CASE-9004 Abandoned import";
const DEAD_END: &str = "CASE-9099 Dead end";
const PHANTOM_REFUSAL: &str = "An issue with key 'CASE-9099' does not exist for field 'parent'.";
const TIMEOUT: &str = "Jira did not answer in time.";

fn tick_reads(harness: &CoreHarness, pill: Pill, text: &str, expected: &str) {
    tick_value(harness, pill, text);
    assert_eq!(pill_view(harness, pill).label, expected);
}

fn mode(harness: &CoreHarness, mode: LabelMode) {
    harness.send(Intent::SetLabelMode { mode });
}

#[test]
fn the_bar_offers_epic_label_priority_status_in_that_order_and_each_pill_names_its_ticks() {
    let (_fake, harness) = site(&[]);

    let order: Vec<Pill> = toolbar_view(&harness)
        .filters
        .pills
        .iter()
        .map(|view| view.pill)
        .collect();
    assert_eq!(order, PICKERS);
    assert_eq!(pill_view(&harness, Pill::Epic).label, "Epic");
    tick_reads(&harness, Pill::Epic, INTAKE, "Epic: Intake form v3");
    tick_reads(&harness, Pill::Epic, INTAKE, "Epic");
    tick_reads(&harness, Pill::Epic, "No epic", "Epic: No epic");
    tick_reads(&harness, Pill::Epic, INTAKE, "Epic: 2 epics");
    tick_reads(
        &harness,
        Pill::Label,
        "customer-facing",
        "Label: customer-facing",
    );
    tick_reads(&harness, Pill::Label, "urgent", "Label: 2 labels");
    mode(&harness, LabelMode::All);
    assert_eq!(
        pill_view(&harness, Pill::Label).label,
        "Label: 2 labels, all"
    );
    tick_reads(&harness, Pill::Label, "customer-facing", "Label: urgent");
    tick_reads(&harness, Pill::Label, "No label", "Label: 2 labels, all");
    tick_reads(
        &harness,
        Pill::Label,
        "customer-facing",
        "Label: 3 labels, all",
    );
    tick_reads(&harness, Pill::Priority, "High", "Priority: High");
    tick_reads(&harness, Pill::Status, "Blocked", "Status: Blocked");
    tick_reads(&harness, Pill::Status, "To Do", "Status: 2 statuses");
}

#[test]
fn each_picker_offers_the_sites_values_in_order_under_its_heading_and_key_hint() {
    let (_fake, harness) = site(&[]);
    let cases = [
        (Pill::Epic, Some("Epics of Case Platform")),
        (Pill::Label, Some("Labels of acme-labs")),
        (Pill::Priority, None),
        (Pill::Status, None),
    ];
    let offered: [&[&str]; 4] = [
        &[
            "No epic",
            "CASE-9005 Archive cleanup",
            "CASE-9003 Billing export",
            "CASE-9002 Claims ledger cleanup",
            INTAKE,
            ABANDONED,
        ],
        &["No label", "customer-facing", "legacy", "urgent"],
        &["Highest", "High", "Medium", "Low", "Lowest", "Trivial"],
        &[
            "To Do",
            "Blocked",
            "In Progress",
            "In Review",
            "Done",
            "Won't do",
        ],
    ];

    for ((pill, heading), values) in cases.into_iter().zip(offered) {
        open_pill(&harness, pill);

        let list = list_of(&harness, pill);
        assert_eq!(list.heading.as_deref(), heading, "{pill:?}");
        assert_eq!(list.hint, "↑↓ move · Enter tick · Esc close");
        assert_eq!(texts(&harness, pill), values, "{pill:?}");
        assert_eq!(list.footer, PillFooter::Pick);
        close_pill(&harness);
    }
    open_pill(&harness, Pill::Status);
    let categories: Vec<Option<Category>> = list_of(&harness, Pill::Status)
        .values
        .iter()
        .map(|value| value.category)
        .collect();
    let (todo, doing, done) = (Category::ToDo, Category::InProgress, Category::Done);
    let expected = [todo, doing, doing, doing, done, done].map(Some);
    assert_eq!(categories, expected);
}

#[test]
fn the_cross_clears_a_pill_at_once_restores_has_any_of_and_keeps_the_other_pills() {
    let (fake, harness) = site(&[]);
    harness.send(Intent::ToggleShowDone);
    harness.settle();
    tick_value(&harness, Pill::Label, "customer-facing");
    tick_value(&harness, Pill::Label, "urgent");
    mode(&harness, LabelMode::All);
    tick_value(&harness, Pill::Priority, "Lowest");
    after_pause(&harness);
    answered(&harness);
    let (open, done) = (open_sent(&fake), done_sent(&fake));

    harness.send(Intent::RemovePill { pill: Pill::Label });
    harness.settle();

    assert_eq!(open_sent(&fake), open + 1);
    assert_eq!(done_sent(&fake), done + 1);
    for sent in [
        open_jqls(&fake).pop().unwrap(),
        done_jqls(&fake).pop().unwrap(),
    ] {
        assert!(!sent.contains("labels"), "{sent}");
        assert!(sent.contains("priority in (\"Lowest\")"), "{sent}");
    }
    assert!(!pill_view(&harness, Pill::Label).applied);
    assert!(pill_view(&harness, Pill::Priority).applied);
    open_pill(&harness, Pill::Label);
    assert_eq!(list_of(&harness, Pill::Label).mode, Some(LabelMode::Any));
    answered(&harness);
    assert_eq!(open_sent(&fake), open + 1);
}

#[test]
fn clear_in_an_open_list_keeps_it_open_with_its_text_and_filters_after_the_pause() {
    let (fake, harness) = site(&[]);
    tick_value(&harness, Pill::Label, "customer-facing");
    tick_value(&harness, Pill::Label, "urgent");
    mode(&harness, LabelMode::All);
    harness.send(Intent::SetPillSearch {
        text: "ur".to_owned(),
    });
    after_pause(&harness);
    answered(&harness);
    let sent = open_sent(&fake);

    harness.send(Intent::ClearPill { pill: Pill::Label });
    harness.advance(just_under(PAUSE));

    assert_eq!(open_sent(&fake), sent);
    let list = list_of(&harness, Pill::Label);
    assert_eq!(list.search.text, "ur");
    assert_eq!(list.mode, Some(LabelMode::Any));
    assert_eq!(list.footer, PillFooter::Pick);
    answered(&harness);
    assert_eq!(open_sent(&fake), sent + 1);
    assert!(!open_jqls(&fake).pop().unwrap().contains("labels"));
}

#[test]
fn the_first_epic_open_reads_every_page_open_before_done_and_shows_none_of_them_early() {
    let (fake, harness) = site(&[]);
    add_epics(&fake, 120, 3);
    let count = view_count(&harness);
    let held = fake.hold(Call::SearchDoneEpics);
    fake.clear_requests();

    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();

    let list = list_of(&harness, Pill::Epic);
    assert_eq!(
        list.read,
        PillRead::Loading {
            line: "Reading the epics from Jira…".to_owned()
        }
    );
    assert_eq!(list.values, vec![]);
    assert!(!issues_view(&harness).dimmed);
    assert_eq!(view_count(&harness), count);
    assert_eq!(open_sent(&fake), 0);
    let asked: Vec<(Call, bool)> = fake
        .requests()
        .iter()
        .map(|request| (request.call, request.token.is_some()))
        .collect();
    assert_eq!(
        asked,
        [
            (Call::SearchOpenEpics, false),
            (Call::SearchOpenEpics, true),
            (Call::SearchDoneEpics, false)
        ]
    );

    held.release();
    harness.settle();

    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    assert_eq!(texts(&harness, Pill::Epic).len(), 1 + epic_count(&fake));
}

#[test]
fn the_other_pickers_read_their_own_line_and_show_no_value_until_the_whole_list_came() {
    let (fake, harness) = site(&[]);
    let searches = open_sent(&fake);
    let cases = [
        (
            Pill::Label,
            Call::Labels,
            "Reading the labels from Jira…",
            "No label",
        ),
        (
            Pill::Priority,
            Call::Priorities,
            "Reading the priorities from Jira…",
            "Highest",
        ),
        (
            Pill::Status,
            Call::ProjectStatuses,
            "Reading the statuses from Jira…",
            "To Do",
        ),
    ];

    for (pill, call, loading, first) in cases {
        let held = fake.hold(call);
        harness.send(Intent::TogglePill { pill });
        harness.settle();

        let list = list_of(&harness, pill);
        assert_eq!(
            list.read,
            PillRead::Loading {
                line: loading.to_owned()
            }
        );
        assert_eq!(list.values, vec![]);
        assert!(!issues_view(&harness).dimmed);
        held.release();
        harness.settle();
        assert_eq!(read_of(&harness, pill), PillRead::Ready);
        assert_eq!(texts(&harness, pill)[0], first);
        close_pill(&harness);
    }
    assert_eq!(open_sent(&fake), searches);
}

#[test]
fn a_label_list_of_two_pages_shows_no_label_before_its_last_page_arrived() {
    let (fake, harness) = site(&[]);
    let labels: Vec<String> = (0..1001).map(|n| format!("tag-{n:04}")).collect();
    fake.with_world(|world| {
        world
            .issue_mut("CASE-9011")
            .unwrap()
            .labels
            .clone_from(&labels);
    });
    let held = fake.hold_where(Call::Labels, "startAt=1000");

    harness.send(Intent::TogglePill { pill: Pill::Label });
    harness.settle();

    assert_eq!(reads_of(&fake, Call::Labels), ["startAt=0", "startAt=1000"]);
    assert_eq!(list_of(&harness, Pill::Label).values, vec![]);
    held.release();
    harness.settle();
    let known = fake.with_world(|world| {
        let held: std::collections::BTreeSet<&String> = world
            .issues
            .iter()
            .flat_map(|issue| &issue.labels)
            .collect();
        held.len()
    });
    assert_eq!(texts(&harness, Pill::Label).len(), 1 + known);
}

#[test]
fn a_later_open_shows_the_values_at_once_with_no_request_and_a_view_switch_keeps_them() {
    let (fake, harness) = site(&[]);
    for pill in PICKERS {
        open_pill(&harness, pill);
        close_pill(&harness);
    }
    fake.clear_requests();

    for pill in PICKERS {
        harness.send(Intent::TogglePill { pill });
        harness.settle();
        assert_eq!(read_of(&harness, pill), PillRead::Ready);
        assert!(texts(&harness, pill).len() > 3, "{pill:?}");
        close_pill(&harness);
    }
    assert_eq!(fake.requests().len(), 0);

    show(&harness, ViewKind::Epics);
    harness.settle();
    show(&harness, ViewKind::Issues);
    harness.settle();
    open_pill(&harness, Pill::Epic);
    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    for call in [
        Call::SearchOpenEpics,
        Call::SearchDoneEpics,
        Call::Labels,
        Call::Priorities,
    ] {
        assert_eq!(reads_of(&fake, call), Vec::<String>::new(), "{call:?}");
    }
}

fn dialog_labels(harness: &CoreHarness) -> Vec<String> {
    let rows = dialog(harness).list.unwrap().rows;
    rows.iter().map(|row| row.label.clone()).collect()
}

#[test]
fn a_refresh_keeps_an_open_list_and_the_next_open_reads_again_while_the_dialog_keeps_its_labels() {
    let (fake, harness) = site(&[]);
    open_dialog_labels(&harness);
    let session = dialog_labels(&harness);
    assert_eq!(session, ["customer-facing", "legacy", "urgent"]);
    harness.send(Intent::CloseCreate);
    open_pill(&harness, Pill::Label);
    close_pill(&harness);
    fake.with_world(|world| {
        world
            .issue_mut("CASE-9011")
            .unwrap()
            .labels
            .push("zeta".to_owned());
    });
    fake.clear_requests();

    harness.send(Intent::Refresh);
    answered(&harness);

    assert_eq!(reads_of(&fake, Call::Labels), Vec::<String>::new());
    let held = fake.hold(Call::Labels);
    harness.send(Intent::TogglePill { pill: Pill::Label });
    harness.settle();
    assert!(matches!(
        read_of(&harness, Pill::Label),
        PillRead::Loading { .. }
    ));
    held.release();
    harness.settle();
    assert!(texts(&harness, Pill::Label).contains(&"zeta".to_owned()));

    fake.with_world(|world| {
        world
            .issue_mut("CASE-9011")
            .unwrap()
            .labels
            .push("yotta".to_owned());
    });
    let reads = reads_of(&fake, Call::Labels).len();
    harness.send(Intent::Refresh);
    answered(&harness);
    assert_eq!(read_of(&harness, Pill::Label), PillRead::Ready);
    assert!(!texts(&harness, Pill::Label).contains(&"yotta".to_owned()));
    assert_eq!(reads_of(&fake, Call::Labels).len(), reads);
    close_pill(&harness);
    open_pill(&harness, Pill::Label);
    assert!(texts(&harness, Pill::Label).contains(&"yotta".to_owned()));

    open_dialog_labels(&harness);
    assert_eq!(dialog_labels(&harness), session);
}

#[test]
fn a_held_epic_read_is_not_started_twice_a_refresh_starts_it_over_and_the_labels_go_on() {
    let (fake, harness) = site(&[]);
    let held = fake.hold(Call::SearchDoneEpics);
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();
    let reads = |call| reads_of(&fake, call).len();
    assert_eq!(
        (reads(Call::SearchOpenEpics), reads(Call::SearchDoneEpics)),
        (1, 1)
    );

    close_pill(&harness);
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();
    assert_eq!(
        (reads(Call::SearchOpenEpics), reads(Call::SearchDoneEpics)),
        (1, 1)
    );
    assert!(matches!(
        read_of(&harness, Pill::Epic),
        PillRead::Loading { .. }
    ));

    open_pill(&harness, Pill::Label);
    assert_eq!(read_of(&harness, Pill::Label), PillRead::Ready);
    fake.with_world(|world| {
        world.put_issue("CASE", "Epic", "Latecomer", "To Do", "Medium", -60);
    });
    harness.send(Intent::Refresh);
    harness.settle();
    assert_eq!(
        (reads(Call::SearchOpenEpics), reads(Call::SearchDoneEpics)),
        (2, 2)
    );
    held.release();
    harness.settle();

    open_pill(&harness, Pill::Epic);
    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    assert!(
        texts(&harness, Pill::Epic)
            .iter()
            .any(|text| text.ends_with("Latecomer"))
    );
    assert_eq!(
        (reads(Call::SearchOpenEpics), reads(Call::SearchDoneEpics)),
        (2, 2)
    );
}

#[test]
fn epics_list_no_epic_then_the_open_ones_by_summary_then_the_done_ones_tagged_done() {
    let (fake, harness) = site(&[]);
    let (blank, twin, other_twin, zulu) = fake.with_world(|world| {
        (
            world.put_issue("CASE", "Epic", "", "To Do", "Medium", -60),
            world.put_issue("CASE", "Epic", "Twin", "To Do", "Medium", -60),
            world.put_issue("CASE", "Epic", "Twin", "To Do", "Medium", -60),
            world.put_issue("CASE", "Epic", "Zulu retired", "Done", "Medium", -60),
        )
    });

    open_pill(&harness, Pill::Epic);

    let expected = [
        "No epic".to_owned(),
        blank,
        "CASE-9005 Archive cleanup".to_owned(),
        "CASE-9003 Billing export".to_owned(),
        "CASE-9002 Claims ledger cleanup".to_owned(),
        INTAKE.to_owned(),
        format!("{twin} Twin"),
        format!("{other_twin} Twin"),
        ABANDONED.to_owned(),
        format!("{zulu} Zulu retired"),
    ];
    assert_eq!(texts(&harness, Pill::Epic), expected);
    let tagged: Vec<String> = list_of(&harness, Pill::Epic)
        .values
        .into_iter()
        .filter(|value| value.tag.is_some())
        .map(|value| value.text)
        .collect();
    assert_eq!(tagged, [ABANDONED.to_owned(), expected[9].clone()]);
    for value in list_of(&harness, Pill::Epic).values {
        let done = tagged.contains(&value.text);
        assert_eq!(
            value.tag.as_deref(),
            done.then_some("Done"),
            "{}",
            value.text
        );
    }
}

#[test]
fn a_project_with_no_epic_reads_its_line_alone_and_offers_nothing() {
    let (fake, harness) = site(&[]);
    fake.with_world(|world| world.remove_type("CASE1", "Epic"));
    select_project(&harness, "CASE1");
    harness.settle();

    open_pill(&harness, Pill::Epic);

    let list = list_of(&harness, Pill::Epic);
    assert_eq!(list.read, PillRead::Ready);
    assert_eq!(list.values, vec![]);
    assert_eq!(list.empty.as_deref(), Some("Case Portal has no epics yet."));
    assert_eq!(list.nothing, None);
}

#[test]
fn a_project_with_no_level_one_type_reads_the_same_line_and_sends_no_epic_search() {
    let fake = FakeJira::mockup_world();
    for setting in [support::search::SITE, support::values::VALUES] {
        jira_api::scenario::apply(&fake, setting).unwrap();
    }
    fake.offer_only("CASE", &["Bug", "Story", "Task"]);
    let harness = support::signed_in_to(&fake);
    harness.settle();
    fake.clear_requests();

    open_pill(&harness, Pill::Epic);

    let list = list_of(&harness, Pill::Epic);
    assert_eq!(list.read, PillRead::Ready);
    assert_eq!(list.values, vec![]);
    assert_eq!(
        list.empty.as_deref(),
        Some("Case Platform has no epics yet.")
    );
    for call in [Call::SearchOpenEpics, Call::SearchDoneEpics] {
        assert_eq!(requests_to(&fake, call).len(), 0, "{call:?}");
    }
}

#[test]
fn the_search_box_narrows_the_values_by_key_or_summary_and_sends_nothing() {
    let (fake, harness) = site(&[]);
    fake.with_world(|world| {
        world.put_issue("CASE", "Epic", "Zulu retired", "Done", "Medium", -60);
    });
    open_pill(&harness, Pill::Epic);
    fake.clear_requests();
    let cases = [
        ("intake", vec![INTAKE]),
        ("INTAKE", vec![INTAKE]),
        ("intake form", vec![INTAKE]),
        ("9001", vec![INTAKE]),
        ("no ep", vec!["No epic"]),
        (
            "cleanup",
            vec![
                "CASE-9005 Archive cleanup",
                "CASE-9002 Claims ledger cleanup",
            ],
        ),
        ("done", vec![ABANDONED]),
        ("zzq", vec![]),
    ];

    for (typed, expected) in cases {
        harness.send(Intent::SetPillSearch {
            text: typed.to_owned(),
        });
        assert_eq!(texts(&harness, Pill::Epic), expected, "{typed}");
        let nothing = list_of(&harness, Pill::Epic).nothing;
        let line = format!("No epic matches \"{typed}\".");
        assert_eq!(nothing, expected.is_empty().then_some(line), "{typed}");
    }
    assert_eq!(fake.requests().len(), 0);
    for (pill, noun) in [
        (Pill::Label, "label"),
        (Pill::Priority, "priority"),
        (Pill::Status, "status"),
    ] {
        open_pill(&harness, pill);
        let sent = fake.requests().len();
        harness.send(Intent::SetPillSearch {
            text: "zzq".to_owned(),
        });
        let nothing = list_of(&harness, pill).nothing;
        assert_eq!(nothing, Some(format!("No {noun} matches \"zzq\".")));
        assert_eq!(fake.requests().len(), sent);
    }
    close_pill(&harness);
    open_pill(&harness, Pill::Epic);
    assert_eq!(list_of(&harness, Pill::Epic).search.text, "");
}

#[test]
fn a_tick_sends_nothing_for_the_pause_then_one_search_and_a_second_tick_restarts_it() {
    let (fake, harness) = site(&[]);
    open_pill(&harness, Pill::Status);
    let sent = open_sent(&fake);

    tick_value(&harness, Pill::Status, "Blocked");
    harness.advance(just_under(PAUSE));
    assert_eq!(open_sent(&fake), sent);
    let held = fake.hold(Call::SearchOpen);
    harness.advance(MILLI * 2);
    harness.settle();

    assert_eq!(open_sent(&fake), sent + 1);
    assert!(
        open_jqls(&fake)
            .pop()
            .unwrap()
            .contains("status in (\"Blocked\")")
    );
    assert_filtering(&harness);
    held.release();
    answered(&harness);
    assert!(is_open(&harness, Pill::Status));
    assert_eq!(view_count(&harness).as_deref(), Some("1 issue"));
    let rows: Vec<String> = group_views(&harness).iter().flat_map(summaries).collect();
    assert_eq!(rows, ["Fix the ledger rounding"]);

    tick_value(&harness, Pill::Status, "To Do");
    harness.advance(Duration::from_millis(200));
    tick_value(&harness, Pill::Status, "In Progress");
    harness.advance(Duration::from_millis(200));
    assert_eq!(open_sent(&fake), sent + 1);
    answered(&harness);
    assert_eq!(open_sent(&fake), sent + 2);
    let last = open_jqls(&fake).pop().unwrap();
    assert!(
        last.contains("status in (\"Blocked\", \"In Progress\", \"To Do\")"),
        "{last}"
    );
}

#[test]
fn a_change_of_match_filters_only_with_a_label_ticked_and_the_same_match_sends_nothing() {
    let (fake, harness) = site(&[]);
    let sent = || open_sent(&fake);
    open_pill(&harness, Pill::Label);
    let start = sent();

    mode(&harness, LabelMode::All);
    answered(&harness);
    assert_eq!(sent(), start);

    tick_value(&harness, Pill::Label, "urgent");
    answered(&harness);
    assert_eq!(sent(), start + 1);
    mode(&harness, LabelMode::Any);
    answered(&harness);
    assert_eq!(sent(), start + 2);
    mode(&harness, LabelMode::Any);
    answered(&harness);
    assert_eq!(sent(), start + 2);
    assert!(
        open_jqls(&fake)
            .pop()
            .unwrap()
            .contains("labels in (\"urgent\")")
    );

    tick_value(&harness, Pill::Label, "urgent");
    tick_value(&harness, Pill::Label, "No label");
    answered(&harness);
    assert_eq!(sent(), start + 3);
    mode(&harness, LabelMode::All);
    answered(&harness);
    assert_eq!(sent(), start + 4);
    assert!(open_jqls(&fake).pop().unwrap().contains("labels is EMPTY"));
}

fn tick_ana(harness: &CoreHarness) {
    harness.send(Intent::ToggleAssigneeList);
    let PeopleView::Listed { people, .. } = toolbar_view(harness).filters.assignee.list else {
        panic!("the people did not list");
    };
    let id = people
        .into_iter()
        .find(|person| person.name == "Ana Ruiz")
        .unwrap()
        .id;
    harness.send(Intent::TickPerson { id });
}

#[test]
fn ticks_of_one_pill_join_with_or_and_the_pills_join_with_and_in_one_search_per_shown_list() {
    let (fake, harness) = site(&[]);
    harness.send(Intent::ToggleShowDone);
    harness.settle();
    let (open, done) = (open_sent(&fake), done_sent(&fake));

    tick_value(&harness, Pill::Epic, INTAKE);
    tick_value(&harness, Pill::Epic, "CASE-9002 Claims ledger cleanup");
    tick_value(&harness, Pill::Status, "Blocked");
    support::tick_type(&harness, "Bug");
    support::type_text(&harness, "export");
    tick_ana(&harness);
    after_pause(&harness);
    answered(&harness);

    assert_eq!(open_sent(&fake), open + 1);
    assert_eq!(done_sent(&fake), done + 1);
    let in_order = [
        "issuetype in (",
        "parent in (",
        "assignee in (",
        "status in (\"Blocked\")",
        "text ~ \"export*\"",
    ];
    for sent in [
        open_jqls(&fake).pop().unwrap(),
        done_jqls(&fake).pop().unwrap(),
    ] {
        let at: Vec<usize> = in_order
            .iter()
            .map(|clause| {
                sent.find(clause)
                    .unwrap_or_else(|| panic!("{clause} in {sent}"))
            })
            .collect();
        assert!(at.windows(2).all(|pair| pair[0] < pair[1]), "{sent}");
        for clause in in_order {
            assert!(sent.contains(&format!(" AND {clause}")), "{sent}");
        }
        assert!(!sent.contains(" OR "), "{sent}");
        assert!(
            sent.contains("CASE-9001") && sent.contains("CASE-9002"),
            "{sent}"
        );
    }
    let tooltip = toolbar_view(&harness).jql.unwrap();
    assert!(tooltip.contains("parent in ("), "{tooltip}");
    for key in ["CASE-9001", "CASE-9002"] {
        assert!(tooltip.contains(key), "{tooltip}");
    }
    assert!(tooltip.contains("status in (\"Blocked\")"), "{tooltip}");
}

#[test]
fn no_epic_ends_at_a_thousand_with_load_more_and_a_done_epic_lists_in_the_done_list_alone() {
    let (fake, harness) = site(&[]);
    harness.send(Intent::ToggleShowDone);
    harness.settle();

    filter_by(&harness, Pill::Epic, "No epic");

    assert_eq!(
        open_end(&harness),
        Some(support::more_end(ListKind::Open, 1_000))
    );
    assert!(view_count(&harness).unwrap().ends_with("+ issues"));
    assert!(open_jqls(&fake).pop().unwrap().contains("parent is EMPTY"));

    tick_value(&harness, Pill::Epic, "No epic");
    filter_by(&harness, Pill::Epic, ABANDONED);

    let retired = fake.with_world(|world| world.issue("CASE-9013").unwrap().summary.clone());
    let done = shown_group(&harness, ListKind::Done).unwrap();
    assert_eq!(summaries(&done), [retired]);
    assert!(shown_group(&harness, ListKind::Open).is_none());
}

#[test]
fn a_filter_nothing_matches_reads_no_match_and_clear_filters_empties_the_pills_with_one_search() {
    let (fake, harness) = site(&[]);
    tick_value(&harness, Pill::Label, "customer-facing");
    tick_value(&harness, Pill::Label, "urgent");
    mode(&harness, LabelMode::All);
    tick_value(&harness, Pill::Status, "Blocked");
    tick_value(&harness, Pill::Epic, INTAKE);
    tick_value(&harness, Pill::Priority, "Trivial");
    after_pause(&harness);
    answered(&harness);

    let IssuesState::NoMatch { line, .. } = issues_view(&harness).state else {
        panic!("expected no match");
    };
    assert_eq!(line, "No issue matches these filters.");
    let sent = open_sent(&fake);

    harness.send(Intent::ClearFilters);
    answered(&harness);

    assert_eq!(open_sent(&fake), sent + 1);
    let last = open_jqls(&fake).pop().unwrap();
    for clause in ["parent", "labels", "priority in", "status in"] {
        assert!(!last.contains(clause), "{last}");
    }
    for pill in PICKERS {
        assert!(!pill_view(&harness, pill).applied, "{pill:?}");
    }
    open_pill(&harness, Pill::Label);
    assert_eq!(list_of(&harness, Pill::Label).mode, Some(LabelMode::Any));
}

fn busy() -> JiraError {
    JiraError::status(503, vec![TIMEOUT.to_owned()])
}

fn assert_failed_epics_with_no_value(harness: &CoreHarness) {
    assert!(is_open(harness, Pill::Epic));
    assert_eq!(
        failure_of(harness, Pill::Epic),
        format!("Jira could not list the epics of Case Platform: {TIMEOUT}")
    );
    assert_eq!(list_of(harness, Pill::Epic).values, vec![]);
}

#[test]
fn a_first_page_that_fails_keeps_the_picker_open_and_names_what_failed() {
    let cases = [
        (
            "epics-read-fail=CASE:1",
            Pill::Epic,
            "the epics of Case Platform",
        ),
        (
            "labels-read-fail=CASE:1",
            Pill::Label,
            "the labels of acme-labs",
        ),
        (
            "priorities-read-fail=CASE:1",
            Pill::Priority,
            "the priorities",
        ),
        (
            "statuses-read-fail=CASE:1",
            Pill::Status,
            "the statuses of Case Platform",
        ),
    ];

    for (setting, pill, what) in cases {
        let (_fake, harness) = site(&[setting]);

        harness.send(Intent::TogglePill { pill });
        harness.settle();

        assert!(is_open(&harness, pill), "{pill:?}");
        let sentence = format!("Jira could not list {what}: {TIMEOUT}");
        assert_eq!(failure_of(&harness, pill), sentence);
        assert_eq!(list_of(&harness, pill).values, vec![]);
    }
}

#[test]
fn a_later_epic_page_that_fails_shows_no_epic_of_the_pages_that_came() {
    let (fake, harness) = site(&[]);
    add_epics(&fake, 120, 0);
    let held = fake.hold(Call::SearchOpenEpics);
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();
    fake.fail_next(Call::SearchOpenEpics, busy());

    held.release();
    harness.settle();

    assert_eq!(reads_of(&fake, Call::SearchOpenEpics).len(), 2);
    assert_failed_epics_with_no_value(&harness);
}

#[test]
fn a_done_epic_page_that_fails_shows_no_open_epic_either() {
    let (fake, harness) = site(&[]);
    fake.fail_next(Call::SearchDoneEpics, busy());

    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();

    assert_eq!(reads_of(&fake, Call::SearchOpenEpics).len(), 1);
    assert_failed_epics_with_no_value(&harness);
}

#[test]
fn a_later_label_page_that_fails_shows_no_label_of_the_first_page() {
    let (fake, harness) = site(&[]);
    fake.with_world(|world| {
        let many: Vec<String> = (0..1001).map(|n| format!("tag-{n:04}")).collect();
        world.issue_mut("CASE-9011").unwrap().labels = many;
    });
    fake.fail_where(Call::Labels, "startAt=1000", busy());

    harness.send(Intent::TogglePill { pill: Pill::Label });
    harness.settle();

    assert_eq!(
        failure_of(&harness, Pill::Label),
        format!("Jira could not list the labels of acme-labs: {TIMEOUT}")
    );
    assert_eq!(list_of(&harness, Pill::Label).values, vec![]);
}

#[derive(Debug, PartialEq)]
struct Standing {
    rows: Vec<String>,
    count: Option<String>,
    dimmed: bool,
    refused: Option<RefusedFilterView>,
    ticks: Vec<(Pill, Option<String>)>,
    sent: usize,
}

fn standing(fake: &FakeJira, harness: &CoreHarness) -> Standing {
    let toolbar = toolbar_view(harness);
    Standing {
        rows: row_keys(harness),
        count: toolbar.count,
        dimmed: issues_view(harness).dimmed,
        refused: refused(harness),
        ticks: toolbar
            .filters
            .pills
            .into_iter()
            .map(|view| (view.pill, view.value_text))
            .collect(),
        sent: open_sent(fake),
    }
}

#[derive(Debug, Clone, Copy)]
enum Phase {
    Idle,
    Waiting,
    Filtering,
    Refused,
}

fn enter(fake: &FakeJira, harness: &CoreHarness, phase: Phase) -> Option<Held> {
    match phase {
        Phase::Idle => None,
        Phase::Waiting => {
            tick_value(harness, Pill::Label, "urgent");
            None
        }
        Phase::Filtering => {
            let held = fake.hold(Call::SearchOpen);
            tick_value(harness, Pill::Label, "urgent");
            after_pause(harness);
            harness.settle();
            assert_filtering(harness);
            Some(held)
        }
        Phase::Refused => {
            filter_by(harness, Pill::Epic, DEAD_END);
            assert_eq!(refused(harness).unwrap().message, PHANTOM_REFUSAL);
            None
        }
    }
}

#[test]
fn a_priority_read_that_fails_or_arrives_leaves_the_filter_exactly_as_it_was() {
    for phase in [
        Phase::Idle,
        Phase::Waiting,
        Phase::Filtering,
        Phase::Refused,
    ] {
        for fails in [true, false] {
            let fault = if fails {
                "priorities-read-fail=CASE:1"
            } else {
                PHANTOM
            };
            let (fake, harness) = site(&[PHANTOM, fault]);
            let search = enter(&fake, &harness, phase);
            let read = fake.hold(Call::Priorities);
            harness.send(Intent::TogglePill {
                pill: Pill::Priority,
            });
            let before = standing(&fake, &harness);

            read.release();
            harness.settle();

            let case = format!("{phase:?} fails={fails}");
            assert_eq!(standing(&fake, &harness), before, "{case}");
            assert_eq!(
                matches!(read_of(&harness, Pill::Priority), PillRead::Failed { .. }),
                fails,
                "{case}"
            );
            if let Some(held) = search {
                held.release();
            }
            answered(&harness);
            let expected = before.sent + usize::from(matches!(phase, Phase::Waiting));
            assert_eq!(open_sent(&fake), expected, "{case}");
        }
    }
}

fn epic_searches_only(fake: &FakeJira) -> bool {
    let sent = fake.requests();
    !sent.is_empty()
        && sent
            .iter()
            .all(|request| matches!(request.call, Call::SearchOpenEpics | Call::SearchDoneEpics))
}

#[test]
fn try_again_reads_that_picker_alone_and_does_nothing_on_a_list_that_has_not_failed() {
    let (fake, harness) = site(&["epics-read-fail=CASE:2"]);
    filter_by(&harness, Pill::Label, "urgent");
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();
    assert_failed_epics_with_no_value(&harness);
    fake.clear_requests();
    let held = fake.hold(Call::SearchOpenEpics);

    harness.send(Intent::TryPillAgain { pill: Pill::Epic });
    harness.settle();

    assert_eq!(
        read_of(&harness, Pill::Epic),
        PillRead::Loading {
            line: "Reading the epics from Jira…".to_owned()
        }
    );
    held.release();
    harness.settle();
    assert_eq!(
        failure_of(&harness, Pill::Epic),
        "Jira could not list the epics of Case Platform: Jira is still busy."
    );

    harness.send(Intent::TryPillAgain { pill: Pill::Epic });
    harness.settle();

    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    assert!(texts(&harness, Pill::Epic).contains(&INTAKE.to_owned()));
    assert!(epic_searches_only(&fake));
    assert!(pill_view(&harness, Pill::Label).applied);

    fake.clear_requests();
    for pill in [Pill::Epic, Pill::Priority] {
        harness.send(Intent::TryPillAgain { pill });
        harness.settle();
    }
    assert_eq!(fake.requests().len(), 0);
    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    assert_eq!(pill_view(&harness, Pill::Priority).list, None);
}

#[test]
fn reopening_a_failed_picker_reads_again_from_the_first_page() {
    let (fake, harness) = site(&["epics-read-fail=CASE:1"]);
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();
    assert_failed_epics_with_no_value(&harness);
    close_pill(&harness);

    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();

    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    let reads = requests_to(&fake, Call::SearchOpenEpics);
    assert_eq!(reads.len(), 2);
    assert!(reads.iter().all(|read| read.token.is_none()));
}

#[test]
fn a_picker_closed_while_it_loads_shows_nothing_when_the_read_fails_and_the_next_open_reads() {
    let (fake, harness) = site(&["epics-read-fail=CASE:1"]);
    let held = fake.hold(Call::SearchOpenEpics);
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();
    close_pill(&harness);

    held.release();
    harness.settle();

    assert_eq!(pill_view(&harness, Pill::Epic).list, None);
    assert_eq!(refused(&harness), None);
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();
    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    assert_eq!(reads_of(&fake, Call::SearchOpenEpics).len(), 2);
}

#[test]
fn each_way_a_read_can_end_gives_its_own_reason_and_the_fourth_429_gives_its_status() {
    let (fake, harness) = site(&[]);
    let sentence = |reason: &str| format!("Jira could not list the priorities: {reason}");
    let cases = [
        (JiraError::status(503, vec![]), "it answered 503."),
        (JiraError::Unreachable, "no response from Jira."),
        (
            JiraError::Decode("x".to_owned()),
            "its answer could not be read.",
        ),
    ];

    for (at, (error, reason)) in cases.into_iter().enumerate() {
        fake.fail_next(Call::Priorities, error);
        let intent = if at == 0 {
            Intent::TogglePill {
                pill: Pill::Priority,
            }
        } else {
            Intent::TryPillAgain {
                pill: Pill::Priority,
            }
        };
        harness.send(intent);
        harness.settle();
        assert_eq!(failure_of(&harness, Pill::Priority), sentence(reason));
    }

    for _ in 0..4 {
        fake.fail_where(
            Call::Priorities,
            "startAt=0",
            JiraError::rate_limited(Some(1)),
        );
    }
    let before = reads_of(&fake, Call::Priorities).len();
    harness.send(Intent::TryPillAgain {
        pill: Pill::Priority,
    });
    for _ in 0..8 {
        harness.settle();
        harness.advance(Duration::from_secs(60));
    }
    harness.settle();
    assert_eq!(
        failure_of(&harness, Pill::Priority),
        sentence("Jira answered 429.")
    );
    assert_eq!(reads_of(&fake, Call::Priorities).len() - before, 4);
}

#[test]
fn a_phantom_epic_ticked_raises_jiras_message_under_the_bar_and_keeps_rows_tick_and_picker() {
    let (_fake, harness) = site(&[PHANTOM]);
    let rows = row_keys(&harness);

    filter_by(&harness, Pill::Epic, DEAD_END);

    assert_eq!(refused(&harness), Some(line(PHANTOM_REFUSAL, true, 1)));
    assert_eq!(refused(&harness).unwrap().source, LineSource::Filters);
    assert_eq!(row_keys(&harness), rows);
    assert!(is_open(&harness, Pill::Epic));
    assert_eq!(ticked_texts(&harness, Pill::Epic), [DEAD_END]);
    assert_eq!(pill_view(&harness, Pill::Epic).label, "Epic: Dead end");

    filter_by(&harness, Pill::Epic, DEAD_END);
    assert_eq!(refused(&harness), None);
}

#[test]
fn a_ticked_label_the_new_list_lacks_stays_offered_after_the_others_until_unticked() {
    let (fake, harness) = site(&[]);
    filter_by(&harness, Pill::Label, "customer-facing");
    fake.with_world(|world| {
        for issue in &mut world.issues {
            issue.labels.retain(|label| label != "customer-facing");
        }
    });
    close_pill(&harness);

    harness.send(Intent::Refresh);
    answered(&harness);
    open_pill(&harness, Pill::Label);

    assert_eq!(
        texts(&harness, Pill::Label),
        ["No label", "legacy", "urgent", "customer-facing"]
    );
    assert_eq!(ticked_texts(&harness, Pill::Label), ["customer-facing"]);

    filter_by(&harness, Pill::Label, "customer-facing");

    assert_eq!(
        texts(&harness, Pill::Label),
        ["No label", "legacy", "urgent"]
    );
}

fn tick_two_labels_under_all(harness: &CoreHarness) {
    tick_value(harness, Pill::Label, "customer-facing");
    tick_value(harness, Pill::Label, "urgent");
    mode(harness, LabelMode::All);
}

fn assert_pills_empty(harness: &CoreHarness) {
    for pill in PICKERS {
        let view = pill_view(harness, pill);
        assert!(!view.applied && !view.open, "{pill:?}");
    }
}

#[test]
fn a_project_switch_empties_the_pills_drops_the_late_read_and_reads_the_new_projects_values() {
    let (fake, harness) = site(&[]);
    tick_two_labels_under_all(&harness);
    let held = fake.hold(Call::SearchOpenEpics);
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();

    select_project(&harness, "CASE1");
    harness.settle();
    held.release();
    harness.settle();

    assert_pills_empty(&harness);
    fake.clear_requests();
    open_pill(&harness, Pill::Epic);
    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    let reads = requests_to(&fake, Call::SearchOpenEpics);
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].target, "CASE1");
    assert!(
        texts(&harness, Pill::Epic)
            .iter()
            .all(|text| !text.starts_with("CASE-"))
    );
    open_pill(&harness, Pill::Label);
    assert_eq!(list_of(&harness, Pill::Label).mode, Some(LabelMode::Any));
}

#[test]
fn signing_out_and_in_empties_the_pills_drops_the_late_read_and_reads_again_on_the_first_open() {
    let (fake, harness) = site(&[]);
    tick_two_labels_under_all(&harness);
    let held = fake.hold(Call::SearchOpenEpics);
    harness.send(Intent::TogglePill { pill: Pill::Epic });
    harness.settle();

    harness.send(Intent::SignOut);
    harness.sign_in();
    harness.settle();
    held.release();
    harness.settle();

    assert_pills_empty(&harness);
    let before = reads_of(&fake, Call::SearchOpenEpics).len();
    open_pill(&harness, Pill::Epic);
    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    assert_eq!(reads_of(&fake, Call::SearchOpenEpics).len(), before + 1);
}

#[test]
fn a_label_chip_on_a_row_ticks_that_label_and_filters_after_the_pause() {
    let (fake, harness) = site(&[]);
    filter_by(&harness, Pill::Epic, INTAKE);
    assert!(
        row_view(&harness, "CASE-9011")
            .labels
            .contains(&"urgent".to_owned())
    );
    let sent = open_sent(&fake);

    harness.send(Intent::TickLabel {
        label: "urgent".to_owned(),
    });
    harness.advance(just_under(PAUSE));
    assert_eq!(open_sent(&fake), sent);
    answered(&harness);

    assert_eq!(open_sent(&fake), sent + 1);
    let last = open_jqls(&fake).pop().unwrap();
    assert!(last.contains("labels in (\"urgent\")"), "{last}");
    assert!(last.contains("parent in (CASE-9001)"), "{last}");
    assert_eq!(pill_view(&harness, Pill::Label).label, "Label: urgent");
}

#[test]
fn one_ticked_epic_is_the_starting_parent_of_a_new_issue_and_two_are_not() {
    for (ticks, parent) in [
        (vec![INTAKE], Some("CASE-9001")),
        (vec![INTAKE, "CASE-9003 Billing export"], None),
    ] {
        let (fake, harness) = site(&[]);
        for text in ticks {
            tick_value(&harness, Pill::Epic, text);
        }
        after_pause(&harness);
        answered(&harness);

        harness.send(Intent::OpenCreate);
        harness.settle_until(|_| dialog(&harness).can_create());
        support::create::choose_create_type(&harness, "Task");
        harness.settle_until(|_| dialog(&harness).can_create());
        type_summary(&harness, "Child of a filtered epic");
        submit(&harness);
        harness.settle_until(|_| !dialog_open(&harness));

        let made = made_once(&fake, "CASE", "Child of a filtered epic");
        assert_eq!(made.parent.as_deref(), parent);
    }
}

fn leave_and_return(harness: &CoreHarness) {
    show(harness, ViewKind::Epics);
    harness.settle();
    show(harness, ViewKind::Issues);
    harness.settle();
}

fn epic_reads(fake: &FakeJira) -> usize {
    reads_of(fake, Call::SearchOpenEpics).len() + reads_of(fake, Call::SearchDoneEpics).len()
}

#[test]
fn a_renamed_epic_shows_its_new_summary_in_the_picker_and_on_the_ticked_pill() {
    let (fake, harness) = site(&[]);
    open_pill(&harness, Pill::Epic);
    close_pill(&harness);
    tick_value(&harness, Pill::Epic, INTAKE);
    after_pause(&harness);
    answered(&harness);
    close_pill(&harness);
    assert_eq!(
        pill_view(&harness, Pill::Epic).label,
        "Epic: Intake form v3"
    );

    show(&harness, ViewKind::Epics);
    harness.settle();
    choose_epic(&harness, "CASE-9001");
    harness.settle();
    retitle(&harness, "CASE-9001", "Intake revamp");
    harness.settle();
    show(&harness, ViewKind::Issues);
    harness.settle();
    fake.clear_requests();

    assert_eq!(pill_view(&harness, Pill::Epic).label, "Epic: Intake revamp");
    open_pill(&harness, Pill::Epic);
    harness.settle();
    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    let offered = texts(&harness, Pill::Epic);
    assert!(
        offered.contains(&"CASE-9001 Intake revamp".to_owned()),
        "{offered:?}"
    );
    assert!(!offered.contains(&INTAKE.to_owned()), "{offered:?}");
    assert_eq!(
        ticked_texts(&harness, Pill::Epic),
        ["CASE-9001 Intake revamp"]
    );
    assert_eq!(epic_reads(&fake), 2);
}

#[test]
fn an_epic_created_in_the_session_is_offered_the_next_time_the_picker_opens() {
    let (fake, harness) = site(&[]);
    open_pill(&harness, Pill::Epic);
    close_pill(&harness);

    leave_and_return(&harness);
    show(&harness, ViewKind::Epics);
    harness.settle();
    harness.send(Intent::OpenEpicCreate {
        opener: Some("epics-new-epic".to_owned()),
    });
    harness.settle_until(|_| dialog(&harness).can_create());
    type_summary(&harness, "Checkout in one step");
    submit(&harness);
    harness.settle_until(|_| !dialog_open(&harness));
    harness.settle();
    show(&harness, ViewKind::Issues);
    harness.settle();
    fake.clear_requests();

    open_pill(&harness, Pill::Epic);
    harness.settle();
    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    let offered = texts(&harness, Pill::Epic);
    assert!(
        offered
            .iter()
            .any(|text| text.ends_with("Checkout in one step")),
        "{offered:?}"
    );
    assert_eq!(epic_reads(&fake), 2);
}

#[test]
fn a_rename_of_an_issue_that_is_no_epic_leaves_the_epic_list_unread_again() {
    let (fake, harness) = site(&[]);
    open_pill(&harness, Pill::Epic);
    let offered = texts(&harness, Pill::Epic);
    close_pill(&harness);
    let key = row_keys(&harness)
        .into_iter()
        .find(|key| !offered.iter().any(|text| text.starts_with(key.as_str())))
        .unwrap();
    support::select(&harness, &key);
    harness.settle();

    retitle(&harness, &key, "Renamed by the test");
    harness.settle();
    assert_eq!(row_view(&harness, &key).summary, "Renamed by the test");
    fake.clear_requests();
    open_pill(&harness, Pill::Epic);

    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    assert_eq!(epic_reads(&fake), 0);
}

#[test]
fn an_epic_created_in_another_project_leaves_this_projects_epic_list_kept() {
    let (fake, harness) = site(&[]);
    show(&harness, ViewKind::Epics);
    harness.settle();
    harness.send(Intent::OpenEpicCreate {
        opener: Some("epics-new-epic".to_owned()),
    });
    harness.settle_until(|_| dialog(&harness).can_create());
    type_summary(&harness, "Made while away");
    let held = fake.hold(Call::CreateIssue);
    submit(&harness);
    select_project(&harness, "CASE1");
    harness.settle();
    show(&harness, ViewKind::Issues);
    harness.settle();
    open_pill(&harness, Pill::Epic);
    close_pill(&harness);

    held.release();
    harness.settle();
    made_once(&fake, "CASE", "Made while away");
    fake.clear_requests();
    open_pill(&harness, Pill::Epic);

    assert_eq!(read_of(&harness, Pill::Epic), PillRead::Ready);
    assert_eq!(epic_reads(&fake), 0);
}
