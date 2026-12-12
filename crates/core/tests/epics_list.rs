#![allow(clippy::unwrap_used)]

use j4m_core::snapshot::{
    Category, ChildrenView, DoneLine, EpicsContent, Indicator, PaneBody, ProgressView, Screen,
    ViewKind,
};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN, epics_open};
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::fake::world::MANAGER_ID;
use jira_api::fake::{Call, FakeJira, scenarios};
use support::epics::{
    await_listed, await_progress_queries, content, count_text, counted, done_line, epic_keys,
    epic_pane, epic_parts, epic_row, groups, opened_epic, progress, progress_failure, refresh,
    show, sorted_epic_keys, sync, toggle_done,
};
use support::{
    issues_view, main_view, requests_to, row_keys, select_project, sign_in_view, toolbar_view,
};

mod support;

fn case_epics() -> (FakeJira, scenarios::CaseEpics) {
    let fake = FakeJira::mockup_world();
    let epics = scenarios::epics_in_case(&fake);
    (fake, epics)
}

fn sorted(keys: &[&String]) -> Vec<String> {
    let mut keys: Vec<String> = keys.iter().map(|key| (*key).clone()).collect();
    keys.sort();
    keys
}

fn open_keys(epics: &scenarios::CaseEpics) -> Vec<String> {
    sorted(&[
        &epics.to_do,
        &epics.in_progress,
        &epics.in_review,
        &epics.childless,
        &epics.with_children,
    ])
}

fn all_keys(epics: &scenarios::CaseEpics) -> Vec<String> {
    let mut keys = open_keys(epics);
    keys.extend(epics.done.clone());
    keys.sort();
    keys
}

fn searches(fake: &FakeJira) -> usize {
    [
        Call::SearchEpicRows,
        Call::SearchDoneEpics,
        Call::SearchProgress,
        Call::SearchChildren,
    ]
    .into_iter()
    .map(|call| requests_to(fake, call).len())
    .sum()
}

fn published_contents(harness: &CoreHarness) -> Vec<(String, EpicsContent)> {
    harness
        .published()
        .into_iter()
        .filter_map(|snapshot| match snapshot.screen {
            Screen::Main(main) => main.epics.map(|epics| (epics.project_key, epics.content)),
            _ => None,
        })
        .collect()
}

#[test]
fn epics_lists_only_the_projects_open_level_one_issues() {
    let (fake, epics) = case_epics();

    let harness = epics_open(&fake, "CASE");

    assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
    assert_eq!(count_text(&harness).as_deref(), Some("5 epics"));
    assert_eq!(main_view(&harness).view, ViewKind::Epics);
    assert!(main_view(&harness).issues.is_none());
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

#[test]
fn every_epic_search_names_the_selected_project() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    toggle_done(&harness);
    harness.send(Intent::SelectEpic {
        key: epics.with_children.clone(),
    });
    let calls = [
        Call::SearchEpicRows,
        Call::SearchDoneEpics,
        Call::SearchProgress,
        Call::SearchChildren,
    ];

    for call in calls {
        let sent = requests_to(&fake, call);
        assert!(!sent.is_empty(), "{call:?} was not sent");
        for request in sent {
            assert!(
                request.detail.starts_with("project = CASE AND "),
                "{}",
                request.detail
            );
            assert!(!request.detail.contains("OPS"), "{}", request.detail);
        }
    }
}

#[test]
fn a_level_one_type_with_another_name_is_listed_by_its_id() {
    let fake = FakeJira::mockup_world();
    let sagas = scenarios::saga_project(&fake);

    let harness = epics_open(&fake, "CASE1");

    assert_eq!(
        sorted_epic_keys(&harness),
        sorted(&[&sagas.open, &sagas.with_children])
    );
    let search = &requests_to(&fake, Call::SearchEpicRows)[0].detail;
    assert!(search.contains("issuetype in ("), "{search}");
    assert!(!search.contains("Saga"), "{search}");
}

#[test]
fn no_level_one_type_says_so_and_searches_nothing() {
    let (fake, _) = case_epics();
    scenarios::no_epic_type(&fake, "CASE");

    let harness = epics_open(&fake, "CASE");

    assert_eq!(content(&harness), EpicsContent::NoType);
    assert_eq!(count_text(&harness), None);
    assert!(!support::epics::epics_view(&harness).show_done.enabled);
    assert_eq!(searches(&fake), 0);
    toggle_done(&harness);
    assert_eq!(searches(&fake), 0);
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_type_withheld_before_a_refresh_clears_the_rows_and_the_pane() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    harness.send(Intent::SelectEpic {
        key: epics.to_do.clone(),
    });
    scenarios::no_epic_type(&fake, "CASE");

    refresh(&harness);

    assert_eq!(content(&harness), EpicsContent::NoType);
    assert!(opened_epic(&main_view(&harness)).is_none());
}

#[test]
fn a_failed_type_read_is_the_epics_error_and_try_again_loads_the_list() {
    let (fake, epics) = case_epics();
    let harness = CoreHarness::builder().jira(fake.clone()).start();
    harness.sign_in();
    fake.fail_next(Call::CreatableTypes, JiraError::status(503, Vec::new()));
    let held_issues = fake.hold(Call::Search);

    show(&harness, ViewKind::Epics);

    let failed = content(&harness);
    assert_eq!(
        failed,
        EpicsContent::Failed(copy::issues_failure_line(&JiraError::status(
            503,
            Vec::new()
        )))
    );
    assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
    assert_eq!(count_text(&harness), None);
    held_issues.release();
    let held = fake.hold(Call::SearchEpicRows);
    harness.send(Intent::RetryEpics);
    assert_eq!(content(&harness), EpicsContent::Loading);
    held.release();
    harness.settle();
    assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
}

#[test]
fn types_without_a_level_are_levelled_by_the_projects_type_read() {
    let (fake, epics) = case_epics();
    scenarios::unlevelled_types(&fake, "CASE");

    let harness = epics_open(&fake, "CASE");

    let levels = requests_to(&fake, Call::ListProjectIssueTypes);
    assert_eq!(levels.len(), 1);
    assert_eq!(levels[0].target, "10000");
    assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
}

#[test]
fn types_that_carry_their_level_need_no_second_type_read() {
    let (fake, _) = case_epics();

    let _harness = epics_open(&fake, "CASE");

    assert_eq!(requests_to(&fake, Call::ListProjectIssueTypes).len(), 0);
}

#[test]
fn a_failed_level_read_is_the_epics_error_with_no_search() {
    let (fake, _) = case_epics();
    scenarios::unlevelled_types(&fake, "CASE");
    fake.fail_next(
        Call::ListProjectIssueTypes,
        JiraError::status(500, Vec::new()),
    );

    let harness = epics_open(&fake, "CASE");

    assert!(matches!(content(&harness), EpicsContent::Failed(_)));
    assert_eq!(searches(&fake), 0);
}

#[test]
fn groups_are_headed_by_jiras_status_names_in_category_order() {
    let (fake, _) = case_epics();

    let harness = epics_open(&fake, "CASE");

    let heads: Vec<(String, Category, String)> = groups(&harness)
        .into_iter()
        .map(|group| (group.head.name, group.head.category, group.head.count_label))
        .collect();
    let head = |name: &str, category, count: &str| (name.to_string(), category, count.to_string());
    assert_eq!(
        heads,
        [
            head("In Progress", Category::InProgress, "2 epics"),
            head("In Review", Category::InProgress, "1 epic"),
            head("To Do", Category::ToDo, "2 epics"),
        ]
    );
}

#[test]
fn a_collapsed_group_hides_its_rows_and_keeps_its_count() {
    let (fake, _) = case_epics();
    let harness = epics_open(&fake, "CASE");
    let id = groups(&harness)[0].head.id.clone();

    harness.send(Intent::ToggleGroup { id: id.clone() });

    let first = groups(&harness).remove(0);
    assert!(!first.head.expanded);
    assert_eq!(first.head.count_text, "2");
    assert_eq!(first.rows, vec![]);
    assert_eq!(count_text(&harness).as_deref(), Some("5 epics"));
    harness.send(Intent::ToggleGroup { id });
    assert_eq!(groups(&harness)[0].rows.len(), 2);
}

#[test]
fn a_row_carries_the_status_progress_assignee_and_age() {
    let (fake, epics) = case_epics();
    fake.with_world(|world| {
        world.issue_mut(&epics.with_children).unwrap().assignee = Some(MANAGER_ID.to_owned());
    });

    let harness = epics_open(&fake, "CASE");

    let row = epic_row(&harness, &epics.with_children);
    assert_eq!(row.summary, "Intake form v3");
    assert_eq!(row.status, "In Progress");
    assert_eq!(row.progress, counted(1, 1, 3));
    assert_eq!(row.assignee.as_deref(), Some("Ana Ruiz"));
    assert_ne!(row.age, "");
}

#[test]
fn show_done_adds_the_done_epics_and_later_toggles_ask_nothing() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    assert_eq!(requests_to(&fake, Call::SearchDoneEpics).len(), 0);

    toggle_done(&harness);

    assert_eq!(sorted_epic_keys(&harness), all_keys(&epics));
    assert_eq!(
        groups(&harness).last().unwrap().head.category,
        Category::Done
    );
    assert_eq!(count_text(&harness).as_deref(), Some("7 epics"));
    assert_eq!(progress(&harness, &epics.done[0]), ProgressView::NoIssues);
    let sent = fake.requests().len();
    toggle_done(&harness);
    assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
    assert_eq!(count_text(&harness).as_deref(), Some("5 epics"));
    toggle_done(&harness);
    assert_eq!(sorted_epic_keys(&harness), all_keys(&epics));
    assert_eq!(fake.requests().len(), sent);
}

#[test]
fn the_first_done_read_keeps_the_open_epics_drawn() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    let held = fake.hold(Call::SearchDoneEpics);

    toggle_done(&harness);

    let toggle = support::epics::epics_view(&harness).show_done;
    assert!(toggle.pending && !toggle.on);
    assert_eq!(done_line(&harness), DoneLine::Loading);
    assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    let progress_held = fake.hold(Call::SearchProgress);
    held.release();
    harness.settle();
    assert_eq!(done_line(&harness), DoneLine::None);
    assert_eq!(progress(&harness, &epics.done[0]), ProgressView::Loading);
    let asked = requests_to(&fake, Call::SearchProgress);
    let last = &asked.last().unwrap().detail;
    assert!(last.contains(&epics.done[0]), "{last}");
    assert!(!last.contains(&epics.to_do), "{last}");
    progress_held.release();
    harness.settle();
    assert_eq!(progress(&harness, &epics.done[0]), ProgressView::NoIssues);
}

#[test]
fn show_done_turned_off_during_its_first_read_drops_the_answer() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    let held = fake.hold(Call::SearchDoneEpics);
    toggle_done(&harness);

    toggle_done(&harness);
    held.release();
    harness.settle();

    assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
    assert!(!support::epics::epics_view(&harness).show_done.on);
    assert_eq!(done_line(&harness), DoneLine::None);
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

#[test]
fn show_done_turned_on_during_the_first_open_of_a_refresh_waits_for_the_list() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    let held = fake.hold(Call::SearchEpicRows);
    refresh(&harness);

    toggle_done(&harness);

    assert_eq!(requests_to(&fake, Call::SearchDoneEpics).len(), 0);
    assert_eq!(done_line(&harness), DoneLine::Loading);
    held.release();
    harness.settle();
    assert_eq!(requests_to(&fake, Call::SearchDoneEpics).len(), 1);
    assert_eq!(sorted_epic_keys(&harness), all_keys(&epics));
    assert_eq!(progress(&harness, &epics.with_children), counted(1, 1, 3));
}

#[test]
fn a_failed_done_read_keeps_the_toggle_on_and_try_again_adds_the_done_epics() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    fake.refuse_next(Call::SearchDoneEpics, 503);

    toggle_done(&harness);

    assert!(support::epics::epics_view(&harness).show_done.on);
    assert!(matches!(done_line(&harness), DoneLine::Failed(line) if line.contains("503")));
    assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
    assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
    harness.send(Intent::RetryDoneEpics);
    assert_eq!(done_line(&harness), DoneLine::None);
    assert_eq!(sorted_epic_keys(&harness), all_keys(&epics));
}

#[test]
fn a_refresh_after_a_failed_done_read_reads_the_done_epics_again() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    fake.refuse_next(Call::SearchDoneEpics, 503);
    toggle_done(&harness);

    refresh(&harness);

    assert_eq!(sorted_epic_keys(&harness), all_keys(&epics));
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_project_with_no_epics_says_so_for_each_toggle_position() {
    let fake = FakeJira::mockup_world();
    fake.with_world(|world| world.remove_project_issues("CASE"));
    let harness = epics_open(&fake, "CASE");
    assert_eq!(
        content(&harness),
        EpicsContent::Empty {
            heading: copy::no_open_epics("Case Platform"),
            done: DoneLine::None,
        }
    );
    assert_eq!(count_text(&harness).as_deref(), Some("0 epics"));

    toggle_done(&harness);

    assert_eq!(
        content(&harness),
        EpicsContent::Empty {
            heading: copy::no_epics("Case Platform"),
            done: DoneLine::None,
        }
    );
}

#[test]
fn a_project_with_only_done_epics_is_empty_until_show_done_lists_them() {
    let (fake, epics) = case_epics();
    fake.with_world(|world| {
        for key in open_keys(&epics) {
            world.issue_mut(&key).unwrap().status = "Done".to_string();
        }
    });
    let harness = epics_open(&fake, "CASE");
    assert!(matches!(
        content(&harness),
        EpicsContent::Empty { heading, .. } if heading == copy::no_open_epics("Case Platform")
    ));

    toggle_done(&harness);

    assert_eq!(sorted_epic_keys(&harness), all_keys(&epics));
}

#[test]
fn a_failed_first_read_shows_the_error_and_try_again_loads() {
    let (fake, epics) = case_epics();
    fake.refuse_next(Call::SearchEpicRows, 500);
    let harness = epics_open(&fake, "CASE");
    assert!(matches!(
        content(&harness),
        EpicsContent::Failed(line) if line.starts_with("Jira answered with 500")
    ));
    let held = fake.hold(Call::SearchEpicRows);

    harness.send(Intent::RetryEpics);

    assert_eq!(content(&harness), EpicsContent::Loading);
    assert_eq!(count_text(&harness), None);
    held.release();
    harness.settle();
    assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
}

#[test]
fn more_than_a_thousand_epics_stop_at_the_cap() {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::open_epics(&fake, "CASE", 1100);

    let harness = epics_open(&fake, "CASE");
    await_listed(&harness, 1000);

    assert_eq!(epic_keys(&harness).len(), 1000);
    await_progress_queries(&harness, 10);
    assert!(matches!(
        content(&harness),
        EpicsContent::Groups {
            cap_notice: true,
            ..
        }
    ));
    assert_eq!(count_text(&harness).as_deref(), Some("1,000+ epics"));
    assert_eq!(requests_to(&fake, Call::SearchProgress).len(), 10);
}

#[test]
fn exactly_a_thousand_epics_are_not_capped() {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::open_epics(&fake, "CASE", 1000);

    let harness = epics_open(&fake, "CASE");
    await_listed(&harness, 1000);

    assert!(matches!(
        content(&harness),
        EpicsContent::Groups {
            cap_notice: false,
            ..
        }
    ));
    assert_eq!(count_text(&harness).as_deref(), Some("1,000 epics"));
}

#[test]
fn open_and_done_epics_share_the_cap_with_open_first() {
    let fake = FakeJira::mockup_world();
    let _ = scenarios::open_epics(&fake, "CASE", 999);
    fake.with_world(|world| {
        for at in 1..=3 {
            world.add_issue("CASE", "Epic", &format!("Old {at}"), "Done", "Medium");
        }
    });
    let harness = epics_open(&fake, "CASE");
    await_listed(&harness, 999);

    toggle_done(&harness);
    await_listed(&harness, 1000);

    assert_eq!(epic_keys(&harness).len(), 1000);
    assert_eq!(count_text(&harness).as_deref(), Some("1,000+ epics"));
}

#[test]
fn a_revisit_draws_the_cached_rows_while_it_reads_again() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    for away in [None, Some("OPS")] {
        match away {
            None => show(&harness, ViewKind::Issues),
            Some(project) => select_project(&harness, project),
        }
        let held = fake.hold(Call::SearchEpicRows);
        let _ = harness.published();

        match away {
            None => show(&harness, ViewKind::Epics),
            Some(_) => select_project(&harness, "CASE"),
        }

        assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
        assert_eq!(sync(&harness), Some(Indicator::Refreshing));
        assert!(
            published_contents(&harness)
                .iter()
                .all(|(_, content)| *content != EpicsContent::Loading)
        );
        held.release();
        harness.settle();
        assert_eq!(sync(&harness), Some(Indicator::Updated));
    }
}

#[test]
fn a_failed_refresh_keeps_the_rows_and_the_next_one_clears_the_mark() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    let sent = requests_to(&fake, Call::SearchProgress).len();
    fake.refuse_next(Call::SearchEpicRows, 503);

    refresh(&harness);

    assert_eq!(sorted_epic_keys(&harness), open_keys(&epics));
    assert_eq!(progress(&harness, &epics.with_children), counted(1, 1, 3));
    assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
    assert_eq!(requests_to(&fake, Call::SearchProgress).len(), sent);
    let held = fake.hold(Call::SearchEpicRows);
    refresh(&harness);
    assert_eq!(sync(&harness), Some(Indicator::Refreshing));
    held.release();
    harness.settle();
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_refresh_during_the_first_load_sends_nothing() {
    let (fake, _) = case_epics();
    let held = fake.hold(Call::SearchEpicRows);
    let harness = epics_open(&fake, "CASE");
    let sent = fake.requests().len();

    refresh(&harness);

    assert_eq!(fake.requests().len(), sent);
    held.release();
}

#[test]
fn opening_epics_saves_the_project_and_keeps_issues_as_the_saved_view() {
    let (fake, _) = case_epics();
    let harness = epics_open(&fake, "CASE");

    select_project(&harness, "OPS");

    let saved = harness.config.current().unwrap();
    assert_eq!(saved.last_project.as_deref(), Some("OPS"));
    assert_eq!(saved.last_view, Some(j4m_core::config_store::View::Issues));
    assert_eq!(main_view(&harness).view, ViewKind::Epics);
}

#[test]
fn a_project_switch_during_a_load_shows_no_foreign_epics() {
    let (fake, epics) = case_epics();
    let held = fake.hold_where(
        Call::SearchEpicRows,
        &jira_api::IssueQuery::new(
            "CASE",
            &["10103".to_string()],
            jira_api::PortScope::OpenEpicRows,
        )
        .jql(),
    );
    let harness = epics_open(&fake, "CASE");
    assert_eq!(content(&harness), EpicsContent::Loading);

    select_project(&harness, "OPS");
    held.release();
    harness.settle();

    assert_eq!(epic_keys(&harness), vec![epics.other_project_epic.clone()]);
    for (project, content) in published_contents(&harness) {
        if let (true, EpicsContent::Groups { groups, .. }) = (project == "OPS", content) {
            assert!(
                groups
                    .iter()
                    .flat_map(|group| &group.rows)
                    .all(|row| row.key.starts_with("OPS-"))
            );
        }
    }
}

#[test]
fn the_issues_view_returns_with_its_filters_after_a_visit_to_epics() {
    let harness = support::signed_in();
    harness.send(Intent::SetFilterText {
        text: "audit".to_string(),
    });
    let filtered = row_keys(&harness);

    show(&harness, ViewKind::Epics);
    assert!(main_view(&harness).issues.is_none());
    show(&harness, ViewKind::Issues);

    assert_eq!(toolbar_view(&harness).filters.text, "audit");
    assert_eq!(row_keys(&harness), filtered);
    assert!(main_view(&harness).epics.is_none());
    assert_eq!(issues_view(&harness).project_key, "CASE");
    select_project(&harness, "OPS");
    assert_eq!(toolbar_view(&harness).filters.text, "");
}

#[test]
fn the_create_shortcut_does_nothing_in_epics() {
    let (fake, _) = case_epics();
    let harness = epics_open(&fake, "CASE");

    harness.send(Intent::OpenCreate);

    assert!(main_view(&harness).create.is_none());
}

#[test]
fn leaving_epics_clears_the_selection_and_the_pane() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    harness.send(Intent::SelectEpic {
        key: epics.to_do.clone(),
    });
    assert_eq!(epic_pane(&harness).key, epics.to_do);

    show(&harness, ViewKind::Issues);
    show(&harness, ViewKind::Epics);

    assert!(opened_epic(&main_view(&harness)).is_none());
    assert_eq!(support::epics::selected_epic(&harness), None);
}

fn epics_error(harness: &CoreHarness) -> String {
    match content(harness) {
        EpicsContent::Failed(line) => line,
        other => panic!("expected the epics error, got {other:?}"),
    }
}

#[test]
fn every_epics_error_shows_jiras_status_and_message_without_the_token() {
    let refused = || JiraError::status(400, vec![format!("No access for {TEST_TOKEN}.")]);
    let line = "Jira answered with 400 Bad Request: No access for [token hidden].";
    for call in [
        Call::CreatableTypes,
        Call::ListProjectIssueTypes,
        Call::SearchEpicRows,
    ] {
        let (fake, _) = case_epics();
        scenarios::unlevelled_types(&fake, "CASE");
        let harness = CoreHarness::builder().jira(fake.clone()).start();
        harness.sign_in();
        fake.fail_next(call, refused());
        show(&harness, ViewKind::Epics);
        assert_eq!(epics_error(&harness), line, "{call:?}");
    }
    let (fake, epics) = case_epics();
    fake.fail_next(Call::SearchProgress, refused());
    let harness = epics_open(&fake, "CASE");
    assert_eq!(progress_failure(&harness).as_deref(), Some(line));

    fake.fail_next(Call::SearchDoneEpics, refused());
    toggle_done(&harness);
    assert_eq!(done_line(&harness), DoneLine::Failed(line.to_string()));

    fake.fail_next(Call::SearchChildren, refused());
    fake.fail_next(Call::ReadIssue, refused());
    harness.send(Intent::SelectEpic { key: epics.to_do });
    assert_eq!(
        epic_parts(&harness).children,
        Some(ChildrenView::Failed(line.to_string()))
    );
    assert_eq!(
        epic_pane(&harness).body,
        PaneBody::Failed("HTTP 400: No access for [token hidden].".to_string())
    );

    fake.fail_next(
        Call::ReadIssue,
        JiraError::RateLimited {
            retry_after: None,
            messages: vec![format!("Slow down, {TEST_TOKEN}.")],
            fields: Vec::new(),
        },
    );
    harness.send(Intent::RetryIssue);
    harness.settle();
    assert_eq!(
        epic_pane(&harness).body,
        PaneBody::Failed("HTTP 429: Slow down, [token hidden].".to_string())
    );
}

#[test]
fn an_error_that_echoes_the_token_never_shows_it() {
    let echo = || JiraError::status(400, vec![format!("bad token {TEST_TOKEN}")]);
    let (fake, epics) = case_epics();
    fake.fail_next(Call::SearchEpicRows, echo());
    let harness = epics_open(&fake, "CASE");
    assert!(!format!("{:?}", harness.snapshot()).contains(TEST_TOKEN));
    fake.fail_next(Call::SearchProgress, echo());
    harness.send(Intent::RetryEpics);
    fake.fail_next(Call::SearchDoneEpics, echo());
    toggle_done(&harness);
    fake.fail_next(Call::SearchChildren, echo());
    fake.fail_next(Call::ReadIssue, echo());
    harness.send(Intent::SelectEpic {
        key: epics.to_do.clone(),
    });

    let shown = format!("{:?}", harness.snapshot());

    assert!(matches!(done_line(&harness), DoneLine::Failed(_)));
    assert!(progress_failure(&harness).is_some());
    assert!(matches!(
        epic_parts(&harness).children,
        Some(ChildrenView::Failed(_))
    ));
    assert!(!shown.contains(TEST_TOKEN), "{shown}");
}

#[test]
fn a_refused_token_on_any_epics_read_returns_to_sign_in() {
    let moves: [fn(&CoreHarness, &str); 3] = [
        |harness, _| refresh(harness),
        |harness, _| toggle_done(harness),
        |harness, key| {
            harness.send(Intent::SelectEpic {
                key: key.to_string(),
            });
        },
    ];
    for act in moves {
        let (fake, epics) = case_epics();
        let harness = epics_open(&fake, "CASE");
        fake.revoke();

        act(&harness, &epics.to_do);

        assert_eq!(
            sign_in_view(&harness).error.as_deref(),
            Some(copy::TOKEN_STOPPED)
        );
    }
}

#[test]
fn a_refused_token_on_any_single_epics_read_returns_to_sign_in() {
    let calls = [
        Call::SearchEpicRows,
        Call::SearchProgress,
        Call::SearchDoneEpics,
        Call::ReadIssue,
        Call::SearchChildren,
    ];
    for call in calls {
        let (fake, epics) = case_epics();
        fake.fail_next(call, JiraError::status(401, Vec::new()));
        let harness = epics_open(&fake, "CASE");
        if main_view_shown(&harness) {
            toggle_done(&harness);
        }
        if main_view_shown(&harness) {
            harness.send(Intent::SelectEpic {
                key: epics.to_do.clone(),
            });
        }

        assert!(!main_view_shown(&harness), "{call:?}");
    }
}

fn main_view_shown(harness: &CoreHarness) -> bool {
    matches!(harness.snapshot().screen, Screen::Main(_))
}

#[test]
fn a_status_keeps_the_name_jira_gives_it() {
    let fake = FakeJira::mockup_world();
    let sagas = scenarios::saga_project(&fake);
    fake.with_world(|world| {
        world.issue_mut(&sagas.open).unwrap().status = "Backlog".to_string();
    });

    let harness = epics_open(&fake, "CASE1");

    let row = epic_row(&harness, &sagas.open);
    assert_eq!(row.status, "Backlog");
}

#[test]
fn a_replaced_refresh_cannot_mark_the_next_one_as_failed() {
    let (fake, _) = case_epics();
    let harness = epics_open(&fake, "CASE");
    fake.fail_next(Call::SearchEpicRows, JiraError::status(503, Vec::new()));
    let held = fake.hold(Call::SearchEpicRows);
    refresh(&harness);
    refresh(&harness);

    held.release();
    harness.settle();

    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_failed_refresh_still_reads_the_done_epics_that_were_asked_for() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    fake.fail_next(Call::SearchEpicRows, JiraError::status(503, Vec::new()));
    let held = fake.hold(Call::SearchEpicRows);
    refresh(&harness);
    toggle_done(&harness);

    held.release();
    harness.settle();

    assert_eq!(sorted_epic_keys(&harness), all_keys(&epics));
    assert_eq!(sync(&harness), Some(Indicator::RefreshFailed));
}

#[test]
fn show_done_turned_off_and_on_waits_for_the_second_read_only() {
    let (fake, epics) = case_epics();
    let harness = epics_open(&fake, "CASE");
    fake.fail_next(Call::SearchDoneEpics, JiraError::status(503, Vec::new()));
    let first = fake.hold(Call::SearchDoneEpics);
    toggle_done(&harness);
    harness.settle();
    toggle_done(&harness);
    let second = fake.hold(Call::SearchDoneEpics);
    toggle_done(&harness);
    harness.settle();

    first.release();
    harness.settle();

    assert_eq!(done_line(&harness), DoneLine::Loading);
    second.release();
    harness.settle();
    assert_eq!(done_line(&harness), DoneLine::None);
    assert_eq!(sorted_epic_keys(&harness), all_keys(&epics));
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_refresh_that_finds_no_epic_type_stops_waiting_for_the_done_epics() {
    let (fake, _) = case_epics();
    let harness = epics_open(&fake, "CASE");
    scenarios::no_epic_type(&fake, "CASE");
    let held = fake.hold(Call::CreatableTypes);
    refresh(&harness);
    toggle_done(&harness);

    held.release();
    harness.settle();

    assert_eq!(content(&harness), EpicsContent::NoType);
    assert_eq!(sync(&harness), Some(Indicator::Updated));
}
