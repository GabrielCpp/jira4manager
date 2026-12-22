#![allow(dead_code)]

pub mod backlog;
pub mod board;
pub mod create;
pub mod epics;
pub mod large;
pub mod property;
pub mod search;
pub mod settings;
pub mod values;

use std::fs::File;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use j4m_core::Intent;
use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::{
    BacklogContent, BoardContent, BoardIntent, BoardTab, FilterBarView, GroupView, Indicator,
    IssuesState, IssuesView, ListEnd, ListEndView, ListId, ListKind, MainView, PaneBody, PaneView,
    PickerView, Pill, PillList, ProjectsView, PropertiesView, RowView, Screen, SignInView,
    ToolbarView, TypePickerView,
};
use j4m_core::test_support::{
    CoreHarness, TEST_TOKEN, await_sent, backlog_loaded, backlog_view, board_content,
    board_failure, board_line, board_loaded, board_ready, board_sync, card_keys, project_open,
    show_backlog, show_board, show_tab,
};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira, FakeSection, Held, Recorded};

pub const MILLI: Duration = Duration::from_millis(1);

pub fn offered(fake: &FakeJira, key: &str, status: &str) -> serde_json::Value {
    let body = fake
        .with_world(|world| world.transitions(key))
        .map_or_else(|refusal| panic!("{}", refusal.status), |answer| answer.body);
    body["transitions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|held| held["to"]["name"] == status)
        .cloned()
        .unwrap_or_else(|| panic!("no transition to {status}"))
}

pub fn offered_id(fake: &FakeJira, key: &str, status: &str) -> String {
    offered(fake, key, status)["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[allow(clippy::unwrap_used)]
pub fn captured_log() -> tempfile::NamedTempFile {
    let log = tempfile::NamedTempFile::new().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(Mutex::new(File::create(log.path()).unwrap()))
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    log
}

pub fn just_under(time: Duration) -> Duration {
    time.checked_sub(MILLI).unwrap_or_default()
}

pub fn retitle(harness: &CoreHarness, key: &str, text: &str) {
    harness.send(Intent::StartTitleEdit {
        key: key.to_owned(),
    });
    harness.send(Intent::SubmitTitle {
        key: key.to_owned(),
        text: text.to_owned(),
    });
}

pub fn describe(harness: &CoreHarness, key: &str, field: &str, text: &str) {
    harness.send(Intent::StartContentEdit {
        key: key.to_owned(),
        field: field.to_owned(),
    });
    harness.send(Intent::SubmitContent {
        key: key.to_owned(),
        field: field.to_owned(),
        text: text.to_owned(),
    });
}

pub fn count(harness: &CoreHarness, call: Call) -> usize {
    requests_of(harness, call).len()
}

pub fn assert_waits(
    harness: &CoreHarness,
    call: Call,
    seconds: u64,
    sent: usize,
    still_saving: impl Fn(&CoreHarness),
) {
    harness.advance(just_under(Duration::from_secs(seconds)));
    assert_eq!(count(harness, call), sent);
    still_saving(harness);
    harness.advance(Duration::from_secs(1) + MILLI);
    harness.settle_until(|_| count(harness, call) > sent);
    harness.settle();
}

pub fn assert_toast_clears_at_four_seconds(harness: &CoreHarness) {
    assert_toast_clears_after(harness, Duration::from_secs(4));
}

pub fn assert_toast_clears_after(harness: &CoreHarness, time: Duration) {
    harness.advance(time.saturating_sub(Duration::from_millis(100)));
    assert!(message_text(harness).is_some());
    harness.advance(Duration::from_millis(100));
    assert_eq!(message_text(harness), None);
}

pub fn sign_in_view(harness: &CoreHarness) -> SignInView {
    match harness.snapshot().screen {
        Screen::SignIn(view) => view,
        other => panic!("expected the sign-in screen, got {other:?}"),
    }
}

pub fn main_view(harness: &CoreHarness) -> MainView {
    match harness.snapshot().screen {
        Screen::Main(view) => *view,
        other => panic!("expected the main screen, got {other:?}"),
    }
}

pub fn issues_view(harness: &CoreHarness) -> IssuesView {
    main_view(harness)
        .issues
        .unwrap_or_else(|| panic!("expected an issues view"))
}

pub fn properties(harness: &CoreHarness) -> PropertiesView {
    match pane_view(harness).body {
        PaneBody::Shown { properties, .. } => properties,
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

pub fn pane_view(harness: &CoreHarness) -> PaneView {
    main_view(harness)
        .pane
        .unwrap_or_else(|| panic!("expected an open pane"))
}

pub fn group_views(harness: &CoreHarness) -> Vec<GroupView> {
    match issues_view(harness).state {
        IssuesState::Groups { groups, .. } => groups,
        other => panic!("expected groups, got {other:?}"),
    }
}

pub const TODO_GROUP: &str = "To Do";

pub fn todo_group(harness: &CoreHarness) -> GroupView {
    group_views(harness)
        .into_iter()
        .find(|group| group.head.name == TODO_GROUP)
        .unwrap_or_else(|| panic!("expected the {TODO_GROUP} group"))
}

pub fn shown_group(harness: &CoreHarness, kind: ListKind) -> Option<GroupView> {
    match main_view(harness).issues.map(|issues| issues.state) {
        Some(IssuesState::Groups { groups, .. }) => groups
            .into_iter()
            .find(|group| group.list == ListId::Issues(kind)),
        _ => None,
    }
}

pub fn list_ends(harness: &CoreHarness) -> Vec<ListEndView> {
    match issues_view(harness).state {
        IssuesState::Groups { ends, .. } => ends,
        _ => Vec::new(),
    }
}

pub fn list_end(harness: &CoreHarness, kind: ListKind) -> Option<ListEnd> {
    list_ends(harness)
        .into_iter()
        .find(|end| end.list == ListId::Issues(kind))
        .map(|end| end.end)
}

pub fn more_end(kind: ListKind, rows: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(rows),
        name: copy::load_more_in(ListPlace::Issues(kind), rows),
        busy: false,
    }
}

pub fn loading_end(rows: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(rows),
        name: copy::LOADING.to_owned(),
        busy: true,
    }
}

pub fn page_failed_end(kind: ListKind, rows: usize) -> ListEnd {
    ListEnd::PageFailed {
        line: copy::page_failed_line(rows),
        name: copy::try_again_in(ListPlace::Issues(kind), rows),
    }
}

pub fn retry_list(harness: &CoreHarness, kind: ListKind) {
    harness.send(Intent::RetryList {
        list: ListId::Issues(kind),
    });
}

pub fn load_more_of(harness: &CoreHarness, kind: ListKind) {
    harness.send(Intent::LoadMore {
        list: ListId::Issues(kind),
    });
}

pub fn other_row_keys(harness: &CoreHarness) -> Vec<String> {
    let mut keys: Vec<String> = group_views(harness)
        .into_iter()
        .filter(|group| group.head.name != TODO_GROUP)
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect();
    keys.sort();
    keys
}

pub fn toolbar_view(harness: &CoreHarness) -> ToolbarView {
    issues_view(harness).toolbar
}

pub fn ticked_types(harness: &CoreHarness) -> Vec<String> {
    toolbar_view(harness)
        .filters
        .types
        .options
        .into_iter()
        .filter(|option| option.ticked)
        .map(|option| option.name)
        .collect()
}

pub fn picker_type_id(picker: &TypePickerView, name: &str) -> String {
    picker
        .options
        .iter()
        .find(|option| option.name == name)
        .unwrap_or_else(|| panic!("expected a type named {name}"))
        .id
        .clone()
}

pub fn tick_bar_type(harness: &CoreHarness, filters: &FilterBarView, name: &str) {
    let id = picker_type_id(&filters.types, name);
    harness.send(Intent::TickType { id });
    after_pause(harness);
    harness.settle();
}

pub fn pill_list(filters: FilterBarView, pill: Pill) -> PillList {
    filters
        .pills
        .into_iter()
        .find(|view| view.pill == pill)
        .and_then(|view| view.list)
        .unwrap_or_else(|| panic!("the {pill:?} list is not open"))
}

pub fn value_token(list: PillList, text: &str) -> String {
    list.values
        .into_iter()
        .find(|value| value.text == text)
        .unwrap_or_else(|| panic!("no value {text:?} in the list"))
        .token
}

pub fn type_text(harness: &CoreHarness, text: &str) {
    harness.send(Intent::SetFilterText {
        text: text.to_owned(),
    });
}

pub fn after_pause(harness: &CoreHarness) {
    harness.settle();
    harness.advance(j4m_core::PAUSE);
}

pub fn filter_by_text(harness: &CoreHarness, text: &str) {
    type_text(harness, text);
    after_pause(harness);
    harness.settle();
}

pub fn tick_type(harness: &CoreHarness, name: &str) {
    if !toolbar_view(harness).filters.types.open {
        harness.send(Intent::ToggleTypeList);
    }
    let id = picker_type_id(&toolbar_view(harness).filters.types, name);
    harness.send(Intent::TickType { id });
}

pub fn filter_type(harness: &CoreHarness, name: &str) {
    tick_type(harness, name);
    after_pause(harness);
    harness.settle();
}

pub fn core_budget() -> Duration {
    if cfg!(debug_assertions) {
        Duration::from_millis(400)
    } else {
        Duration::from_millis(100)
    }
}

pub fn group_names(harness: &CoreHarness) -> Vec<String> {
    group_views(harness)
        .into_iter()
        .map(|group| group.head.name)
        .collect()
}

pub fn row_keys(harness: &CoreHarness) -> Vec<String> {
    group_views(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect()
}

pub fn shown_rows(harness: &CoreHarness) -> usize {
    match issues_view(harness).state {
        IssuesState::Groups { groups, .. } => groups.iter().map(|group| group.rows.len()).sum(),
        _ => 0,
    }
}

pub fn sorted_row_keys(harness: &CoreHarness) -> Vec<String> {
    let mut keys = row_keys(harness);
    keys.sort();
    keys
}

pub fn project_keys(harness: &CoreHarness) -> Vec<String> {
    match main_view(harness).projects {
        ProjectsView::Loaded(entries) => entries.into_iter().map(|entry| entry.key).collect(),
        other => panic!("expected loaded projects, got {other:?}"),
    }
}

pub fn message_text(harness: &CoreHarness) -> Option<String> {
    harness.snapshot().message.map(|message| message.text)
}

pub fn signed_out_quietly(harness: &CoreHarness) {
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    let Screen::SignIn(sign_in) = harness.snapshot().screen else {
        panic!("the session did not end");
    };
    assert_eq!(sign_in.error.as_deref(), Some(copy::TOKEN_STOPPED));
    assert_eq!(message_text(harness), None);
    property::assert_no_token(harness);
}

pub fn signed_in() -> CoreHarness {
    let harness = CoreHarness::builder().start();
    harness.sign_in();
    harness
}

pub fn open_first_issue(harness: &CoreHarness) -> String {
    let key = row_keys(harness)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("expected at least one row"));
    harness.send(Intent::SelectIssue { key: key.clone() });
    key
}

pub fn signed_in_to_a_thousand(fake: &FakeJira) -> CoreHarness {
    let harness = signed_in_to(fake);
    let deadline = Instant::now() + Duration::from_secs(10);
    while shown_rows(&harness) < 1000 && Instant::now() < deadline {
        harness.settle();
    }
    assert_eq!(row_keys(&harness).len(), 1000);
    harness
}

pub fn issues_open(project: &str) -> (FakeJira, CoreHarness) {
    let fake = FakeJira::mockup_world();
    let harness = project_open(&fake, project);
    harness.settle();
    (fake, harness)
}

pub fn current_projects(harness: &CoreHarness) -> Vec<String> {
    match main_view(harness).projects {
        ProjectsView::Loaded(entries) => entries
            .into_iter()
            .filter(|entry| entry.current)
            .map(|entry| entry.key)
            .collect(),
        other => panic!("expected loaded projects, got {other:?}"),
    }
}

pub fn issue_states(harness: &CoreHarness) -> Vec<IssuesState> {
    harness
        .published()
        .into_iter()
        .filter_map(|snapshot| match snapshot.screen {
            Screen::Main(main) => main.issues.map(|issues| issues.state),
            _ => None,
        })
        .collect()
}

pub fn state_kinds(states: &[IssuesState]) -> Vec<&'static str> {
    let mut kinds: Vec<&'static str> = Vec::new();
    for state in states {
        let kind = match state {
            IssuesState::Loading => "Loading",
            IssuesState::Groups { .. } => "Rows",
            IssuesState::Empty { .. } => "Empty",
            IssuesState::NoMatch { .. } => "NoMatch",
            IssuesState::Failed(_) => "Failed",
        };
        if kinds.last() != Some(&kind) {
            kinds.push(kind);
        }
    }
    kinds
}

pub fn showed_loading_more(states: &[IssuesState]) -> bool {
    states.iter().any(|state| match state {
        IssuesState::Groups { ends, .. } => ends
            .iter()
            .any(|end| matches!(end.end, ListEnd::More { busy: true, .. })),
        _ => false,
    })
}

pub const IN_PROGRESS: &str = "20001";

pub fn select(harness: &CoreHarness, key: &str) {
    harness.send(Intent::SelectIssue {
        key: key.to_string(),
    });
}

pub fn pick(harness: &CoreHarness, key: &str) {
    harness.send(Intent::PickStatus {
        key: key.to_string(),
        status_id: IN_PROGRESS.to_string(),
    });
}

pub fn rate_limited(seconds: Option<u64>) -> JiraError {
    JiraError::rate_limited(seconds)
}

pub fn assert_board_read_tried_four_times_at_most(
    fake: &FakeJira,
    project: &str,
    call: Call,
    refusals: usize,
    cards: &[String],
) {
    let harness = board_ready(fake, project);
    for _ in 0..refusals {
        fake.fail_next(call, rate_limited(Some(1)));
    }
    show_board(&harness);
    await_sent(&harness, call, 1);

    for sent in 2..5 {
        assert_eq!(board_content(&harness), BoardContent::Loading);
        assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
        harness.advance(Duration::from_secs(10));
        await_sent(&harness, call, sent);
    }
    board_loaded(&harness);
    harness.advance(Duration::from_secs(60));

    assert_eq!(count(&harness, call), 4, "{call:?} {refusals}");
    if refusals < 4 {
        assert_eq!(card_keys(&harness), cards, "{call:?}");
    } else {
        assert_eq!(
            board_failure(&harness),
            "Jira answered with 429 Too Many Requests"
        );
    }
}

pub fn select_project(harness: &CoreHarness, key: &str) {
    harness.send(Intent::SelectProject {
        key: key.to_string(),
    });
}

pub fn row_view(harness: &CoreHarness, key: &str) -> RowView {
    group_views(harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("expected a row for {key}"))
}

pub fn ready_with(jira: FakeJira) -> CoreHarness {
    let harness = CoreHarness::builder().jira(jira).start();
    harness.sign_in();
    harness.advance(Duration::from_secs(3));
    harness
}

pub fn pick_status(harness: &CoreHarness, key: &str, status_id: &str) {
    harness.send(Intent::PickStatus {
        key: key.to_string(),
        status_id: status_id.to_string(),
    });
}

pub fn assert_only_pane_reads(harness: &CoreHarness) {
    let sent = harness.jira.requests();
    assert!(
        sent.iter().all(|request| matches!(
            request.call,
            Call::ReadIssue | Call::Transitions | Call::IssueComments
        )),
        "{sent:?}"
    );
}

pub fn requests_of(harness: &CoreHarness, call: Call) -> Vec<Recorded> {
    harness
        .jira
        .requests()
        .into_iter()
        .filter(|request| request.call == call)
        .collect()
}

pub fn picker(harness: &CoreHarness) -> PickerView {
    match pane_view(harness).body {
        PaneBody::Shown { picker, .. } => picker,
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

pub fn option_names(harness: &CoreHarness) -> Vec<String> {
    match picker(harness) {
        PickerView::Ready { options, .. } => {
            options.into_iter().map(|option| option.name).collect()
        }
        other => panic!("expected a ready picker, got {other:?}"),
    }
}

pub fn option_id(harness: &CoreHarness, name: &str) -> String {
    match picker(harness) {
        PickerView::Ready { options, .. } => options
            .into_iter()
            .find(|option| option.name == name)
            .map(|option| option.status_id)
            .unwrap(),
        other => panic!("expected a ready picker, got {other:?}"),
    }
}

pub fn picker_disabled(harness: &CoreHarness) -> bool {
    match picker(harness) {
        PickerView::Ready { disabled, .. } => disabled,
        other => panic!("expected a ready picker, got {other:?}"),
    }
}

pub fn signed_in_to(fake: &FakeJira) -> CoreHarness {
    let harness = CoreHarness::builder().jira(fake.clone()).start();
    harness.sign_in();
    harness
}

pub fn signed_in_to_case1_with_a_triage_task(fake: &FakeJira) -> CoreHarness {
    fake.with_world(|world| {
        world.add_issue("CASE1", "Task", "Triage the portal inbox", "To Do", "Low");
    });
    let harness = signed_in_to(fake);
    select_project(&harness, "CASE1");
    harness.settle();
    harness
}

pub fn requests_to(fake: &FakeJira, call: Call) -> Vec<Recorded> {
    fake.requests()
        .into_iter()
        .filter(|request| request.call == call)
        .collect()
}

pub fn assert_revoked_session_keeps_no_board(
    harness: &CoreHarness,
    fake: &FakeJira,
    project: &str,
    refreshing: bool,
    case: &str,
) {
    if refreshing {
        harness.send(Intent::Refresh);
    } else {
        show_board(harness);
    }
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));
    harness.settle();

    assert_eq!(
        sign_in_view(harness).error.as_deref(),
        Some(copy::TOKEN_STOPPED),
        "{case}"
    );
    harness.sign_in();
    select_project(harness, project);
    let held = fake.hold(Call::Boards);
    show_board(harness);
    assert_eq!(board_content(harness), BoardContent::Loading, "{case}");
    assert_eq!(board_line(harness), None);
    held.release();
}

pub fn token_echoes() -> [JiraError; 3] {
    let echo = || format!("Rejected {TEST_TOKEN}");
    [
        JiraError::status(500, vec![echo()]),
        JiraError::Plain {
            code: 500,
            line: echo(),
        },
        JiraError::Decode(echo()),
    ]
}

#[allow(clippy::unwrap_used)]
pub fn settle_refresh(harness: &CoreHarness) {
    harness.settle_until(|_| board_sync(harness) != Some(Indicator::Refreshing));
    harness.settle();
}

pub fn refresh_over_a_held_backlog_page(fake: &FakeJira, harness: &CoreHarness) {
    let stale = fake.hold_section_page(FakeSection::Backlog(1), 1);
    harness.send(Intent::Refresh);
    harness.settle();
    stale.release();
    settle_refresh(harness);
}

pub fn refresh_done(harness: &CoreHarness) {
    harness.send(Intent::Refresh);
    settle_refresh(harness);
}

pub fn open_row(harness: &CoreHarness, key: &str) {
    harness.send(Intent::Board(BoardIntent::OpenRow {
        key: key.to_owned(),
    }));
    harness.settle();
}

pub fn retry_a_backlog_that_shows_nothing(harness: &CoreHarness, held: Held) {
    harness.send(Intent::Board(BoardIntent::Retry));
    assert_eq!(backlog_view(harness).content, BacklogContent::Loading);
    assert_eq!(board_sync(harness), Some(Indicator::Refreshing));
    held.release();
    backlog_loaded(harness);
}

pub fn assert_backlog_failure_hides_the_token(harness: &CoreHarness, call: Call) {
    show_backlog(harness);
    backlog_loaded(harness);

    let view = backlog_view(harness);
    let shown = format!("{view:?}");

    assert!(!shown.contains(TEST_TOKEN), "{call:?} {shown}");
    harness.send(show_tab(BoardTab::Board));
    board_loaded(harness);
}

pub fn assert_token_stays_out(harness: &CoreHarness, log: &Path) {
    property::assert_no_token(harness);
    tracing::info!("board log probe");
    let logged = std::fs::read_to_string(log).unwrap();
    assert!(logged.contains("board log probe"), "{logged}");
    assert!(!logged.contains(TEST_TOKEN), "{logged}");
}
