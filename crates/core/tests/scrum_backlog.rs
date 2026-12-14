#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::{
    BacklogContent, BoardIntent, BoardTab, Indicator, ListEnd, ListId, Screen, SectionKey,
    SectionView, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, backlog_failure, backlog_loaded, backlog_of, backlog_open, backlog_sections,
    backlog_view, board_line, board_loaded, board_of, board_open, board_sync, choice_of,
    drawn_section, picker_of, section_keys, sections_of, sent_calls, sent_details, show_backlog,
    show_board, show_tab, tab_label, tabs_of, toggle_of,
};
use jira_api::local_jira::{BoardDef, Call, FakeJira, FakeSection};
use jira_api::scenario::{
    BacklogShape, add_issue, apply, backlog_cap, backlog_shape, label_issue, set_boards,
    swap_sprints,
};
use serde_json::json;
use support::backlog::{counts, drawn, mix_sections, mix_world};
use support::property::{done, pick};
use support::{
    assert_backlog_failure_hides_the_token, assert_token_stays_out, captured_log, count, open_row,
    pane_view, pick_status, rate_limited, refresh_done, requests_to,
    retry_a_backlog_that_shows_nothing, select_project, token_echoes,
};

const BACKLOG_HEADS: [Call; 2] = [Call::Boards, Call::Sprints];
const BACKLOG_LISTS: [(Call, usize); 2] = [(Call::SprintIssues, 3), (Call::BoardBacklog, 1)];
const DONE: &str = "20003";
const LINE: &str = "Jira board CASE board \u{b7} Scrum \u{b7} Sprint 14, ends Nov 28";
const CAP_LINE_ROWS: usize = 1000;

fn section_end(section: &SectionView) -> Option<ListEnd> {
    section.end.as_ref().map(|view| view.end.clone())
}

fn sprint_more(name: &str, rows: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(rows),
        name: copy::load_more_in(ListPlace::Sprint(name), rows),
        busy: false,
    }
}

fn backlog_more(rows: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(rows),
        name: copy::load_more_in(ListPlace::Backlog, rows),
        busy: false,
    }
}

fn load_more(harness: &CoreHarness, key: SectionKey) {
    harness.send(Intent::LoadMore {
        list: ListId::Section(key),
    });
}

fn assert_reads_after_the_heads(harness: &CoreHarness, times: usize) {
    for (call, each) in BACKLOG_LISTS {
        assert_eq!(count(harness, call), each * times, "{call:?}");
    }
    for call in BACKLOG_HEADS {
        assert_eq!(count(harness, call), times, "{call:?}");
    }
    assert_eq!(harness.jira.requests().len(), 6 * times);
}

fn expanded(harness: &CoreHarness) -> Vec<(String, bool)> {
    backlog_sections(harness)
        .into_iter()
        .map(|section| (section.name, section.expanded))
        .collect()
}

#[test]
fn the_backlog_draws_each_sprint_then_the_backlog_with_its_rows_and_counts() {
    let (fake, mix) = mix_world();

    let harness = backlog_open(&fake, "CASE");

    assert_eq!(drawn(&harness), mix_sections(&mix));
    let headers: Vec<_> = backlog_sections(&harness)
        .iter()
        .map(|section| {
            (
                section.id.clone(),
                section.state.clone(),
                section.dates.clone(),
                section.goal.clone(),
                counts(section).join(" "),
                section.count_text.clone(),
            )
        })
        .collect();
    let held = |text: &str| Some(text.to_owned());
    assert_eq!(
        headers,
        [
            (
                "backlog-sprint-14".to_owned(),
                held("Active"),
                held("Nov 14 to Nov 28"),
                held("Intake v2 on staging"),
                "3 1 1".to_owned(),
                "5 issues".to_owned(),
            ),
            (
                "backlog-sprint-15".to_owned(),
                held("Future"),
                held("Nov 30 to Dec 12"),
                held("Audit trail, first slice"),
                "1 1 0".to_owned(),
                "2 issues".to_owned(),
            ),
            (
                "backlog-sprint-16".to_owned(),
                held("Future"),
                None,
                None,
                "0 0 0".to_owned(),
                "0 issues".to_owned(),
            ),
            (
                "backlog-section".to_owned(),
                None,
                None,
                None,
                "1 0 0".to_owned(),
                "1 issue".to_owned(),
            ),
        ]
    );
    let sections = backlog_sections(&harness);
    assert_eq!(
        sections[0].label,
        "Sprint 14, Active, Nov 14 to Nov 28, Intake v2 on staging, To do 3, In progress 1, \
         Done 1, 5 issues"
    );
    assert_eq!(
        sections[3].label,
        "Backlog, Open issues in no sprint, To do 1, In progress 0, Done 0, 1 issue"
    );
    assert_eq!(
        sections[3].subtitle.as_deref(),
        Some("Open issues in no sprint")
    );
    assert_eq!(
        sections[2].empty.as_deref(),
        Some("No issues in the sprint yet")
    );
    assert!(sections[0].empty.is_none() && sections[3].empty.is_none());
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));
    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_backlog_row_shows_its_chip_two_labels_age_and_an_absent_part_as_nothing() {
    let (fake, mix) = mix_world();
    label_issue(&fake, &mix.keys[2], &["a", "b", "c"]);

    let harness = backlog_open(&fake, "CASE");

    let rows = drawn_section(&harness, "Sprint 14").rows;
    let first = &rows[0];
    assert_eq!(first.labels, ["intake", "audit"]);
    assert_eq!(first.more_labels, None);
    assert_eq!(first.priority.as_deref(), Some("Low"));
    assert_eq!(first.issue_type.as_deref(), Some("Story"));
    assert_eq!(first.age, "3d");
    let chip = first.epic.clone().unwrap();
    assert_eq!(
        (chip.key, chip.summary.as_str(), chip.opens),
        (mix.epic.clone(), "Intake v2", true)
    );
    let second = &rows[1];
    assert_eq!(
        (
            second.assignee.clone(),
            second.epic.clone(),
            second.age.as_str()
        ),
        (None, None, "now")
    );
    assert_eq!(second.labels, Vec::<String>::new());
    assert_eq!(rows[2].labels, ["a", "b"]);
    assert_eq!(rows[2].more_labels.as_deref(), Some("+1"));
}

#[test]
fn drawing_the_board_sends_no_backlog_read_and_labels_the_tab_without_a_count() {
    let (fake, _) = mix_world();

    let harness = board_open(&fake, "CASE");

    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog"));
    assert_eq!(
        tabs_of(&harness.snapshot()).map(|tabs| (
            tabs.selected,
            tabs.backlog.as_ref().and_then(|tab| tab.count.clone())
        )),
        Some((BoardTab::Board, None))
    );
    assert!(backlog_of(&harness.snapshot()).is_none());
    assert_eq!(count(&harness, Call::BoardBacklog), 0);
}

#[test]
fn a_board_without_a_backlog_column_ignores_the_backlog_tab_intent() {
    let fake = FakeJira::mockup_world();
    let harness = board_open(&fake, "OPS");
    fake.clear_requests();

    show_backlog(&harness);
    harness.settle();

    assert!(tabs_of(&harness.snapshot()).is_some_and(|tabs| tabs.backlog.is_none()));
    assert!(backlog_of(&harness.snapshot()).is_none());
    assert!(board_of(&harness.snapshot()).is_some());
    assert_eq!(sent_calls(&fake), []);
}

#[test]
fn opening_refreshing_and_retrying_the_backlog_sends_only_its_reads() {
    let (fake, _) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    let sent = sent_calls(&fake);
    assert_eq!(sent[..2], BACKLOG_HEADS);
    assert_reads_after_the_heads(&harness, 1);
    assert_eq!(
        sent_details(&fake, Call::Sprints),
        ["state=active,future&startAt=0"]
    );
    assert_eq!(
        sent_details(&fake, Call::SprintIssues),
        ["project = CASE"; 3]
    );
    let mut targets: Vec<String> = requests_to(&fake, Call::SprintIssues)
        .into_iter()
        .map(|request| request.target)
        .collect();
    targets.sort();
    assert_eq!(targets, ["14", "15", "16"]);
    assert_eq!(sent_details(&fake, Call::BoardBacklog), ["project = CASE"]);
    assert_eq!(requests_to(&fake, Call::BoardBacklog)[0].target, "1");
    fake.clear_requests();

    refresh_done(&harness);
    fake.refuse_next(Call::Sprints, 500);
    refresh_done(&harness);
    assert!(backlog_view(&harness).banner.is_some());
    harness.send(Intent::Board(BoardIntent::Retry));
    harness.settle_until(|_| board_sync(&harness) == Some(Indicator::Updated));
    harness.advance(Duration::from_secs(60));

    let sent = sent_calls(&fake);
    let known = [
        Call::Boards,
        Call::Sprints,
        Call::SprintIssues,
        Call::BoardBacklog,
    ];
    assert!(sent.iter().all(|call| known.contains(call)), "{sent:?}");
    for call in BACKLOG_HEADS {
        assert_eq!(count(&harness, call), 3, "{call:?}");
    }
    assert_eq!(count(&harness, Call::BoardBacklog), 3);
}

#[test]
fn every_page_of_the_sprint_list_gets_a_section() {
    let (fake, mix) = mix_world();
    fake.with_world(|world| world.page_sprints(1));

    let harness = backlog_open(&fake, "CASE");

    assert_eq!(drawn(&harness), mix_sections(&mix));
    assert_eq!(
        sent_details(&fake, Call::Sprints),
        [0, 1, 2].map(|at| format!("state=active,future&startAt={at}"))
    );
}

#[test]
fn each_section_draws_when_its_own_first_page_answers() {
    let (fake, mix) = mix_world();
    let harness = board_open(&fake, "CASE");
    let held = fake.hold_section_page(FakeSection::Backlog(1), 1);
    show_backlog(&harness);
    harness.settle_until(|_| {
        drawn_section(&harness, "Sprint 14").end.is_none()
            && drawn_section(&harness, "Sprint 15").end.is_none()
    });

    let backlog = drawn_section(&harness, "Backlog");
    assert_eq!(section_end(&backlog), Some(ListEnd::Loading));
    assert_eq!(
        (backlog.rows.len(), backlog.count_text.as_str()),
        (0, "\u{2014}")
    );
    assert_eq!(counts(&backlog), ["\u{2014}"; 3]);
    assert_eq!(drawn(&harness)[..3], mix_sections(&mix)[..3]);
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, \u{2014}"));

    held.release();
    backlog_loaded(&harness);

    assert_eq!(drawn(&harness), mix_sections(&mix));
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));
}

#[test]
fn an_issue_that_moves_between_two_section_reads_stays_one_row() {
    let (fake, mix) = mix_world();
    let harness = board_open(&fake, "CASE");
    let held = fake.hold(Call::BoardBacklog);
    show_backlog(&harness);
    harness.settle();
    let moved = mix.keys[5].clone();
    fake.with_world(|world| world.move_to_backlog(&json!({ "issues": [moved] })))
        .unwrap();

    held.release();
    backlog_loaded(&harness);

    assert_eq!(drawn(&harness), mix_sections(&mix));
    assert_eq!(drawn_section(&harness, "Backlog").count_text, "1 issue");
}

#[test]
fn a_cap_counts_the_kept_rows_of_a_section() {
    for (seeded, count_text, rows, capped) in [
        (1_250, "1,000+ issues", CAP_LINE_ROWS, true),
        (1_000, "1,000 issues", CAP_LINE_ROWS, false),
        (150, "150 issues", 150, false),
    ] {
        let fake = FakeJira::mockup_world();
        let keys = backlog_cap(&fake, seeded);

        let harness = backlog_open(&fake, "CASE");

        let section = drawn_section(&harness, "Sprint 15");
        assert_eq!(section.count_text, count_text, "{seeded}");
        let (end, others) = if capped {
            (Some(sprint_more("Sprint 15", CAP_LINE_ROWS)), "0+")
        } else {
            (None, "0")
        };
        assert_eq!(section_end(&section), end, "{seeded}");
        assert_eq!(counts(&section)[1..], [others; 2], "{seeded}");
        let held: Vec<String> = section.rows.into_iter().map(|row| row.key).collect();
        assert_eq!(held, keys[..rows], "{seeded}");
        assert_eq!(held[0], "CASE-1001", "{seeded}");
    }
}

#[test]
fn a_backlog_of_thousands_keeps_its_first_thousand_and_the_tab_says_more() {
    let fake = FakeJira::mockup_world();
    apply(&fake, "large-section=CASE:Backlog:2100").unwrap();

    let harness = backlog_open(&fake, "CASE");

    let section = drawn_section(&harness, "Backlog");
    assert_eq!(section.rows.len(), CAP_LINE_ROWS);
    assert_eq!(section.count_text, "1,000+ issues");
    assert_eq!(section_end(&section), Some(backlog_more(CAP_LINE_ROWS)));
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1,000+"));
    assert_eq!(count(&harness, Call::BoardBacklog), 10);
}

#[test]
fn load_more_in_a_section_reads_its_next_thousand_and_the_last_press_ends_it() {
    let fake = FakeJira::mockup_world();
    apply(&fake, "large-section=CASE:Backlog:2100").unwrap();
    let harness = backlog_open(&fake, "CASE");
    let first: Vec<String> = drawn_section(&harness, "Backlog")
        .rows
        .into_iter()
        .map(|row| row.key)
        .collect();
    fake.clear_requests();

    load_more(&harness, SectionKey::Backlog);
    harness.settle_until(|_| {
        section_end(&drawn_section(&harness, "Backlog")) == Some(backlog_more(2_000))
    });
    harness.settle();

    let section = drawn_section(&harness, "Backlog");
    assert_eq!(section.count_text, "2,000+ issues");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 2,000+"));
    let second: Vec<String> = section.rows.into_iter().map(|row| row.key).collect();
    assert_eq!(second[..CAP_LINE_ROWS], first[..]);
    assert_eq!(count(&harness, Call::BoardBacklog), 10);
    assert_eq!(sent_calls(&fake), [Call::BoardBacklog; 10]);
    fake.clear_requests();

    load_more(&harness, SectionKey::Backlog);
    harness.settle_until(|_| section_end(&drawn_section(&harness, "Backlog")).is_none());
    harness.settle();

    let section = drawn_section(&harness, "Backlog");
    assert_eq!(section.rows.len(), 2_100);
    assert_eq!(section.count_text, "2,100 issues");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 2,100"));
    assert_eq!(sent_calls(&fake), [Call::BoardBacklog]);
}

#[test]
fn a_collapsed_capped_or_empty_section_hides_its_lines_and_keeps_its_count() {
    let fake = FakeJira::mockup_world();
    let _ = backlog_cap(&fake, 1_001);
    let harness = backlog_open(&fake, "CASE");

    harness.send(toggle_of(SectionKey::Sprint(15)));
    harness.send(toggle_of(SectionKey::Sprint(16)));

    let capped = drawn_section(&harness, "Sprint 15");
    assert!(!capped.expanded && capped.end.is_none() && capped.rows.is_empty());
    assert_eq!(capped.count_text, "1,000+ issues");
    let empty = drawn_section(&harness, "Sprint 16");
    assert_eq!((empty.expanded, empty.empty), (false, None));
    assert_eq!(empty.count_text, "0 issues");
}

#[test]
fn any_failed_read_is_one_message_with_no_section_and_both_tabs() {
    let cases = [
        (Call::Boards, 500),
        (Call::Sprints, 500),
        (Call::Sprints, 400),
    ];
    for (call, status) in cases {
        let (fake, _) = mix_world();
        let harness = board_open(&fake, "CASE");
        fake.refuse_next(call, status);

        show_backlog(&harness);
        backlog_loaded(&harness);

        let line = backlog_failure(&harness);
        assert!(line.contains(&status.to_string()), "{call:?} {line}");
        assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
        assert_eq!(tab_label(&harness).as_deref(), Some("Backlog"));
        assert_eq!(board_line(&harness).as_deref(), Some(LINE), "{call:?}");
        harness.send(show_tab(BoardTab::Board));
        board_loaded(&harness);
        assert_eq!(board_sync(&harness), Some(Indicator::Updated), "{call:?}");
    }
}

#[test]
fn try_again_with_nothing_kept_reads_every_list_anew() {
    let (fake, mix) = mix_world();
    let harness = board_open(&fake, "CASE");
    fake.refuse_next(Call::Sprints, 500);
    show_backlog(&harness);
    backlog_loaded(&harness);
    fake.clear_requests();
    let held = fake.hold(Call::Boards);

    retry_a_backlog_that_shows_nothing(&harness, held);

    assert_eq!(drawn(&harness), mix_sections(&mix));
    assert_eq!(sent_calls(&fake)[..2], BACKLOG_HEADS);
    assert_reads_after_the_heads(&harness, 1);
}

#[test]
fn a_failed_first_section_page_keeps_every_section_and_try_again_reads_that_section_alone() {
    for (section, key, board_page) in [
        ("Sprint 15", SectionKey::Sprint(15), false),
        ("Backlog", SectionKey::Backlog, true),
    ] {
        let (fake, mix) = mix_world();
        apply(&fake, &format!("section-page-fail=CASE:{section}:1")).unwrap();
        let harness = board_open(&fake, "CASE");
        fake.clear_requests();

        show_backlog(&harness);
        backlog_loaded(&harness);

        let failed = drawn_section(&harness, section);
        let failure = ListEnd::PageFailed {
            line: copy::page_failed_line(0),
            name: copy::try_again_in(
                if board_page {
                    ListPlace::Backlog
                } else {
                    ListPlace::Sprint(section)
                },
                0,
            ),
        };
        assert_eq!(section_end(&failed), Some(failure), "{section}");
        assert_eq!(counts(&failed), ["\u{2014}"; 3], "{section}");
        assert_eq!(failed.count_text, "\u{2014}", "{section}");
        assert_eq!(failed.rows.len(), 0, "{section}");
        let others: Vec<_> = drawn(&harness)
            .into_iter()
            .zip(mix_sections(&mix))
            .filter(|(drawn, _)| drawn.0 != section)
            .collect();
        assert_eq!(others.len(), 3, "{section}");
        assert!(others.iter().all(|(drawn, mix)| drawn == mix), "{section}");
        assert_eq!(backlog_view(&harness).banner, None, "{section}");
        assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
        assert_eq!(board_line(&harness).as_deref(), Some(LINE), "{section}");
        assert_reads_after_the_heads(&harness, 1);
        fake.clear_requests();

        load_more(&harness, key);
        harness.settle_until(|_| section_end(&drawn_section(&harness, section)).is_none());
        harness.settle();

        assert_eq!(drawn(&harness), mix_sections(&mix), "{section}");
        let call = if board_page {
            Call::BoardBacklog
        } else {
            Call::SprintIssues
        };
        assert_eq!(sent_calls(&fake), [call], "{section}");
        assert_eq!(requests_to(&fake, call)[0].token, None, "{section}");
    }
}

#[test]
fn a_revisit_shows_the_kept_sections_until_the_new_ones_replace_them() {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));
    swap_sprints(&fake, &mix);
    let heads = fake.hold(Call::Sprints);
    let pages = [
        FakeSection::Sprint(14),
        FakeSection::Sprint(15),
        FakeSection::Sprint(16),
        FakeSection::Backlog(1),
    ]
    .map(|section| fake.hold_section_page(section, 1));

    show_backlog(&harness);

    assert_eq!(drawn(&harness), mix_sections(&mix));
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
    heads.release();
    for page in pages {
        page.release();
    }
    backlog_loaded(&harness);
    let names: Vec<String> = drawn(&harness).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["Sprint 15", "Sprint 16", "Backlog"]);
    assert_eq!(drawn_section(&harness, "Backlog").count_text, "5 issues");
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 5"));
    assert_eq!(
        board_line(&harness).as_deref(),
        Some("Jira board CASE board \u{b7} Scrum \u{b7} Sprint 15, ends Dec 12")
    );
}

#[test]
fn a_refresh_with_no_active_sprint_names_the_board_alone() {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    backlog_shape(&fake, &mix, BacklogShape::Neither);

    refresh_done(&harness);

    assert_eq!(
        board_line(&harness).as_deref(),
        Some("Jira board CASE board \u{b7} Scrum")
    );
    assert_eq!(
        drawn(&harness)
            .into_iter()
            .map(|(name, keys)| (name, keys.len()))
            .collect::<Vec<_>>(),
        [("Backlog".to_owned(), 7)]
    );
}

#[test]
fn a_failed_refresh_keeps_the_sections_the_count_and_the_line() {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    fake.refuse_next(Call::Sprints, 500);

    refresh_done(&harness);

    assert_eq!(drawn(&harness), mix_sections(&mix));
    assert!(backlog_view(&harness).banner.is_some());
    assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));
    assert_eq!(board_line(&harness).as_deref(), Some(LINE));
}

#[test]
fn the_collapse_state_is_kept_per_project_and_board_until_sign_out() {
    let (fake, _) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    harness.send(toggle_of(SectionKey::Sprint(15)));
    let collapsed = [true, false, true, true];
    let open = |harness: &CoreHarness| -> Vec<bool> {
        expanded(harness)
            .into_iter()
            .map(|(_, open)| open)
            .collect()
    };
    assert_eq!(open(&harness), collapsed);

    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(open(&harness), collapsed);
    refresh_done(&harness);
    assert_eq!(open(&harness), collapsed);

    select_project(&harness, "MULTI");
    harness.settle();
    show_board(&harness);
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert!(open(&harness).iter().all(|open| *open));

    select_project(&harness, "CASE");
    harness.settle();
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(open(&harness), collapsed);
    harness.send(toggle_of(SectionKey::Sprint(15)));
    assert_eq!(open(&harness), [true; 4]);
    harness.send(toggle_of(SectionKey::Backlog));

    harness.send(Intent::SignOut);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness.settle();
    harness.sign_in();
    select_project(&harness, "CASE");
    harness.settle();
    show_board(&harness);
    board_loaded(&harness);
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog"));
    show_backlog(&harness);
    backlog_loaded(&harness);
    assert_eq!(open(&harness), [true; 4]);
}

#[test]
fn another_projects_sections_never_show_and_its_late_answer_changes_nothing() {
    let (fake, _) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    let held = fake.hold_on(Call::BoardBacklog, "1");
    harness.send(Intent::Refresh);
    harness.settle();
    let _ = harness.published();

    select_project(&harness, "MULTI");
    harness.settle();
    board_loaded(&harness);
    assert!(backlog_of(&harness.snapshot()).is_none());
    show_backlog(&harness);
    backlog_loaded(&harness);
    held.release();
    harness.settle();

    for snapshot in harness.published() {
        if let Some(view) = backlog_of(&snapshot) {
            assert_eq!(view.project_key, "MULTI");
            for (_, keys) in section_keys(sections_of(&view.content)) {
                assert!(keys.iter().all(|key| key.starts_with("MULTI-")), "{keys:?}");
            }
        }
    }
}

fn two_scrum_boards() -> FakeJira {
    let fake = FakeJira::mockup_world();
    let columns: &[(&str, &[&str])] = &[("To Do", &["To Do"]), ("Done", &["Done"])];
    set_boards(
        &fake,
        "CASE",
        vec![
            BoardDef::new(1, "CASE board", "scrum", columns),
            BoardDef::new(41, "CASE second", "scrum", columns),
            BoardDef::new(42, "CASE flow", "kanban", columns),
        ],
    );
    let _ = add_issue(&fake, "CASE", "Task", "Loose work", "To Do");
    fake
}

#[test]
fn a_pick_of_another_scrum_board_on_backlog_reads_its_lists_alone() {
    let fake = two_scrum_boards();
    let harness = backlog_open(&fake, "CASE");
    harness.send(toggle_of(SectionKey::Backlog));
    fake.clear_requests();
    let held = fake.hold(Call::Sprints);

    harness.send_without_settling(choice_of(&harness.snapshot(), "CASE second"));
    harness.settle();

    assert_eq!(backlog_view(&harness).board, Some(41));
    assert_eq!(backlog_view(&harness).content, BacklogContent::Loading);
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog"));
    held.release();
    backlog_loaded(&harness);
    assert_eq!(
        sent_calls(&fake),
        [Call::Sprints, Call::BoardBacklog],
        "board 41 has no sprint"
    );
    let sections = backlog_sections(&harness);
    assert_eq!(sections.len(), 1);
    assert!(sections[0].expanded);

    let held = fake.hold(Call::Sprints);
    harness.send_without_settling(choice_of(&harness.snapshot(), "CASE board"));
    harness.settle();
    assert_eq!(backlog_view(&harness).board, Some(1));
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    assert!(!backlog_sections(&harness)[3].expanded);
    held.release();
    backlog_loaded(&harness);
}

#[test]
fn a_pick_of_a_kanban_board_with_no_backlog_column_lands_on_board_with_no_backlog_read() {
    let fake = two_scrum_boards();
    let harness = backlog_open(&fake, "CASE");
    fake.clear_requests();
    let held = fake.hold(Call::BoardConfiguration);

    harness.send_without_settling(choice_of(&harness.snapshot(), "CASE flow"));
    harness.settle();
    assert_eq!(backlog_view(&harness).content, BacklogContent::Loading);

    held.release();
    harness.settle_until(|snapshot| backlog_of(snapshot).is_none());
    board_loaded(&harness);

    assert!(tabs_of(&harness.snapshot()).is_some_and(|tabs| tabs.backlog.is_none()));
    assert_eq!(board_of(&harness.snapshot()).unwrap().board, Some(42));
    assert_eq!(
        sent_calls(&fake),
        [
            Call::BoardConfiguration,
            Call::BoardConfiguration,
            Call::BoardIssues
        ]
    );
    assert!(picker_of(&harness.snapshot()).is_some());
}

#[test]
fn the_sidebar_board_entry_returns_from_backlog_to_the_board_tab() {
    let (fake, _) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    fake.clear_requests();

    show_board(&harness);
    board_loaded(&harness);

    assert!(backlog_of(&harness.snapshot()).is_none());
    assert!(board_of(&harness.snapshot()).is_some());
    assert_eq!(
        tabs_of(&harness.snapshot()).map(|tabs| tabs.selected),
        Some(BoardTab::Board)
    );
    assert_eq!(count(&harness, Call::BoardBacklog), 0);
}

#[test]
fn leaving_for_issues_and_returning_to_board_opens_the_board_tab() {
    let (fake, _) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    harness.send(Intent::ShowView {
        view: ViewKind::Issues,
    });
    harness.settle();

    show_board(&harness);
    board_loaded(&harness);

    assert!(backlog_of(&harness.snapshot()).is_none());
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 1"));
}

#[test]
fn a_row_opens_in_the_pane_and_its_chip_opens_the_epic() {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");

    open_row(&harness, &mix.keys[1]);
    assert_eq!(pane_view(&harness).key, mix.keys[1]);
    let nav = support::main_view(&harness).nav.unwrap();
    assert_eq!(nav.origin_id, format!("backlog-row-{}", mix.keys[1]));
    assert_eq!(nav.back, copy::BACK_TO_BACKLOG);
    harness.send(Intent::ClosePane);

    harness.send(Intent::Board(BoardIntent::OpenRowEpic {
        row: mix.keys[0].clone(),
        epic: mix.epic.clone(),
    }));
    harness.settle();
    assert_eq!(pane_view(&harness).key, mix.epic);
    let nav = support::main_view(&harness).nav.unwrap();
    assert_eq!(nav.origin_id, format!("backlog-row-{}-epic", mix.keys[0]));
    assert_eq!(nav.back, copy::BACK_TO_BACKLOG);
}

#[test]
fn a_row_of_a_collapsed_section_and_a_chip_no_row_offers_open_nothing() {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    harness.send(toggle_of(SectionKey::Sprint(14)));

    open_row(&harness, &mix.keys[0]);
    open_row(&harness, &mix.epic);
    harness.send(Intent::Board(BoardIntent::OpenRowEpic {
        row: mix.keys[5].clone(),
        epic: mix.epic.clone(),
    }));
    harness.settle();

    assert!(support::main_view(&harness).pane.is_none());
}

#[test]
fn a_pane_move_to_done_empties_the_backlog_section_and_drops_the_tab_count() {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    open_row(&harness, &mix.keys[6]);

    pick_status(&harness, &mix.keys[6], DONE);
    harness.settle();

    let section = drawn_section(&harness, "Backlog");
    assert_eq!(section.count_text, "0 issues");
    assert_eq!(section.empty.as_deref(), Some(copy::BACKLOG_EMPTY));
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 0"));
}

#[test]
fn a_pane_sprint_move_moves_the_row_into_its_new_section() {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    open_row(&harness, &mix.keys[2]);

    pick(&harness, "Sprint", "Sprint 15");
    done(&harness, "Sprint");
    harness.settle();

    assert_eq!(drawn_section(&harness, "Sprint 14").count_text, "4 issues");
    assert_eq!(drawn_section(&harness, "Sprint 15").count_text, "3 issues");
}

#[test]
fn a_backlog_page_that_stays_rate_limited_fails_that_section_after_four_tries() {
    let (fake, mix) = mix_world();
    let harness = board_open(&fake, "CASE");
    fake.clear_requests();
    for _ in 0..4 {
        fake.fail_next(Call::BoardBacklog, rate_limited(Some(1)));
    }
    show_backlog(&harness);

    for sent in 1..4 {
        harness.settle_until(|_| count(&harness, Call::BoardBacklog) >= sent);
        harness.settle();
        assert_eq!(
            section_end(&drawn_section(&harness, "Backlog")),
            Some(ListEnd::Loading)
        );
        harness.advance(Duration::from_secs(10));
    }
    harness.settle_until(|_| {
        section_end(&drawn_section(&harness, "Backlog"))
            == Some(ListEnd::PageFailed {
                line: copy::page_failed_line(0),
                name: copy::try_again_in(ListPlace::Backlog, 0),
            })
    });
    harness.advance(Duration::from_secs(60));

    assert_eq!(count(&harness, Call::BoardBacklog), 4);
    assert_eq!(drawn(&harness)[..3], mix_sections(&mix)[..3]);
    load_more(&harness, SectionKey::Backlog);
    backlog_loaded(&harness);
    assert_eq!(drawn(&harness), mix_sections(&mix));
    assert_eq!(count(&harness, Call::BoardBacklog), 5);
}

#[test]
fn a_revoked_session_on_a_backlog_read_signs_out_and_keeps_no_count() {
    for call in [
        Call::Boards,
        Call::Sprints,
        Call::SprintIssues,
        Call::BoardBacklog,
    ] {
        let (fake, _) = mix_world();
        let harness = backlog_open(&fake, "CASE");
        fake.refuse_next(call, 401);

        harness.send(Intent::Refresh);
        harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
        harness.settle();

        harness.sign_in();
        select_project(&harness, "CASE");
        harness.settle();
        show_board(&harness);
        board_loaded(&harness);
        assert_eq!(tab_label(&harness).as_deref(), Some("Backlog"), "{call:?}");
    }
}

#[test]
fn the_token_is_in_no_backlog_failure_line_snapshot_or_log() {
    let log = captured_log();
    let (fake, _) = mix_world();
    let harness = board_open(&fake, "CASE");
    let _ = harness.published();
    for call in [Call::Sprints, Call::SprintIssues, Call::BoardBacklog] {
        for error in token_echoes() {
            fake.fail_next(call, error);
            assert_backlog_failure_hides_the_token(&harness, call);
        }
    }

    assert_token_stays_out(&harness, log.path());
}
