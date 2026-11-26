#![allow(clippy::unwrap_used)]

use j4m_core::snapshot::{
    ChildrenView, EpicBody, NavView, PaneBody, PickerView, ProgressView, TitleControl, ViewKind,
};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN, navigation_open};
use j4m_core::{Intent, copy};
use jira_api::JiraError;
use jira_api::fake::scenarios::{NavigationKeys, NavigationProject};
use jira_api::fake::{Call, FakeJira, scenarios};
use support::epics::{child_rows, children, choose_epic, epic_pane, progress, selected_epic, show};
use support::property::{choose, done, list_labels, named, open_field, text};
use support::{
    IN_PROGRESS, current_projects, issues_view, main_view, message_text, pane_view, pick_status,
    picker, requests_to, row_view, select, select_project,
};

mod support;

const REFUSED: &str = "The fake refused this call with 400.";
const MISSING: &str = "Issue does not exist or you do not have permission to see it.";
const NEW_TITLE: &str = "Look up a claimant by number";

struct Walk {
    fake: FakeJira,
    keys: NavigationKeys,
    harness: CoreHarness,
}

impl Walk {
    fn case(&self) -> &NavigationProject {
        &self.keys.case
    }

    fn epic(&self) -> String {
        self.case().with_children.clone()
    }

    fn child(&self) -> String {
        self.case().children[0].clone()
    }

    fn chip(&self) {
        row_chip(&self.harness, &self.child(), &self.epic());
    }

    fn to_child(&self) {
        self.chip();
        open_child(&self.harness, &self.child());
    }
}

fn walk_in(project: &str) -> Walk {
    let (fake, keys, harness) = navigation_open(project);
    Walk {
        fake,
        keys,
        harness,
    }
}

fn walk() -> Walk {
    walk_in("CASE")
}

fn row_chip(harness: &CoreHarness, row: &str, epic: &str) {
    harness.send(Intent::OpenRowEpic {
        row: row.to_owned(),
        epic: epic.to_owned(),
    });
}

fn header_chip(harness: &CoreHarness) {
    let epic = pane_view(harness).epic.unwrap().key;
    harness.send(Intent::OpenPaneEpic { epic });
}

fn open_child(harness: &CoreHarness, key: &str) {
    harness.send(Intent::OpenChild {
        key: key.to_owned(),
    });
}

fn nav(harness: &CoreHarness) -> NavView {
    main_view(harness).nav.unwrap()
}

fn assert_closed(harness: &CoreHarness) {
    let main = main_view(harness);
    assert_eq!((main.pane, main.epic_pane, main.nav), (None, None, None));
}

fn read_targets(fake: &FakeJira, call: Call) -> Vec<String> {
    requests_to(fake, call)
        .into_iter()
        .map(|request| request.target)
        .collect()
}

fn child_titles(harness: &CoreHarness) -> Vec<String> {
    child_rows(harness)
        .into_iter()
        .map(|row| row.summary)
        .collect()
}

fn child_keys(harness: &CoreHarness) -> Vec<String> {
    let mut keys: Vec<String> = child_rows(harness).into_iter().map(|row| row.key).collect();
    keys.sort();
    keys
}

fn await_toast(harness: &CoreHarness, start: &str) -> String {
    let shows = || message_text(harness).filter(|text| text.starts_with(start));
    harness.settle_until(|_| shows().is_some());
    shows().unwrap_or_else(|| panic!("no toast begins {start}: {:?}", message_text(harness)))
}

fn submit_title(harness: &CoreHarness, key: &str, title: &str) {
    harness.send(Intent::StartTitleEdit {
        key: key.to_owned(),
    });
    harness.send(Intent::SubmitTitle {
        key: key.to_owned(),
        text: title.to_owned(),
    });
}

fn submit_description(harness: &CoreHarness, key: &str) {
    harness.send(Intent::StartContentEdit {
        key: key.to_owned(),
        field: "description".to_owned(),
    });
    harness.send(Intent::SubmitContent {
        key: key.to_owned(),
        field: "description".to_owned(),
        text: "New words".to_owned(),
    });
}

#[test]
fn a_row_chip_opens_its_epic_and_reads_no_row() {
    let walk = walk();
    let harness = &walk.harness;
    let chip = row_view(harness, &walk.child()).epic.unwrap();
    assert_eq!((chip.key, chip.opens), (walk.epic(), true));
    assert_eq!(row_view(harness, &walk.case().no_epic).epic, None);
    walk.fake.clear_requests();

    walk.chip();

    let pane = epic_pane(harness);
    assert_eq!(pane.crumb.key, walk.epic());
    assert_eq!(pane.crumb.project, "Case Platform");
    assert_eq!(pane.summary.as_deref(), Some("Intake form v3"));
    assert!(matches!(pane.body, EpicBody::Shown(_)));
    let mut expected = walk.case().children.clone();
    expected.sort();
    assert_eq!(child_keys(harness), expected);
    assert_eq!(read_targets(&walk.fake, Call::ReadIssue), [walk.epic()]);
    let searches = requests_to(&walk.fake, Call::SearchChildren);
    assert!(
        searches[0]
            .detail
            .contains(&format!("parent = {}", walk.epic())),
        "{searches:?}"
    );
    let nav = nav(harness);
    assert!(nav.navigated);
    assert_eq!(nav.origin_id, format!("issue-{}-epic", walk.child()));
    assert_eq!(nav.back, copy::BACK_TO_ISSUES);
    assert_eq!(main_view(harness).view, ViewKind::Issues);
}

#[test]
fn the_issues_list_is_the_same_behind_an_epic_and_after_it() {
    let walk = walk();
    let harness = &walk.harness;
    select(harness, &walk.case().no_epic);
    harness.send(Intent::ClosePane);
    let before = issues_view(harness);

    walk.to_child();
    header_chip(harness);
    assert_eq!(issues_view(harness), before);
    harness.send(Intent::ClosePane);

    assert_eq!(issues_view(harness), before);
    assert_eq!(current_projects(harness), ["CASE"]);
    assert_closed(harness);
    show(harness, ViewKind::Epics);
    assert_eq!(selected_epic(harness), None);
}

#[test]
fn a_done_epic_and_a_saga_open_from_their_chips() {
    for project in ["CASE", "CASE1"] {
        let walk = walk_in(project);
        let keys = match project {
            "CASE" => &walk.keys.case,
            _ => &walk.keys.case1,
        };
        for (row, epic, child) in [
            (
                &keys.done_epic_child,
                &keys.done_epic,
                &keys.done_epic_child,
            ),
            (&keys.children[0], &keys.with_children, &keys.children[0]),
        ] {
            row_chip(&walk.harness, row, epic);

            assert_eq!(&epic_pane(&walk.harness).crumb.key, epic, "{project}");
            assert!(child_keys(&walk.harness).contains(child), "{project}");
        }
    }
}

#[test]
fn a_foreign_epic_chip_opens_nothing() {
    let walk = walk_in("OPS");
    let row = walk.keys.foreign_child.clone();
    let chip = row_view(&walk.harness, &row).epic.unwrap();
    assert_eq!((chip.key.clone(), chip.opens), (walk.epic(), false));
    walk.fake.clear_requests();

    row_chip(&walk.harness, &row, &chip.key);

    assert_closed(&walk.harness);
    assert_eq!(walk.fake.requests(), vec![]);

    select(&walk.harness, &row);
    assert!(!pane_view(&walk.harness).epic.unwrap().opens);
    walk.fake.clear_requests();
    header_chip(&walk.harness);
    assert_eq!(pane_view(&walk.harness).key, row);
    assert_eq!(walk.fake.requests(), vec![]);
}

#[test]
fn a_child_row_opens_the_child_whose_chip_leads_back() {
    let walk = walk();
    let harness = &walk.harness;
    walk.chip();
    walk.fake.clear_requests();
    let second = walk.case().children[1].clone();

    open_child(harness, &second);

    let pane = pane_view(harness);
    assert_eq!(pane.key, second);
    assert_eq!(pane.title.as_deref(), Some("Write the checklist"));
    assert_eq!(pane.crumb.project, "Case Platform");
    assert_eq!(pane.crumb.issue_type.as_deref(), Some("Task"));
    assert_eq!(pane.status, "In Progress");
    assert!(matches!(pane.body, PaneBody::Shown { .. }));
    let chip = pane.epic.unwrap();
    assert_eq!(
        (chip.key, chip.summary.as_str(), chip.opens),
        (walk.epic(), "Intake form v3", true)
    );
    assert_eq!(main_view(harness).epic_pane, None);
    assert_eq!(walk.fake.requests().len(), 2);
    for call in [Call::ReadIssue, Call::Transitions] {
        assert_eq!(
            read_targets(&walk.fake, call),
            std::slice::from_ref(&second)
        );
    }

    header_chip(harness);

    assert_eq!(epic_pane(harness).crumb.key, walk.epic());
    assert!(child_keys(harness).contains(&second));
    assert_eq!(
        nav(harness).origin_id,
        format!("issue-{}-epic", walk.child())
    );
    harness.send(Intent::ClosePane);
    assert_closed(harness);
}

#[test]
fn a_key_that_is_no_listed_child_opens_nothing() {
    let walk = walk();
    walk.chip();
    walk.fake.clear_requests();

    open_child(&walk.harness, &walk.case().no_epic);

    assert_eq!(epic_pane(&walk.harness).crumb.key, walk.epic());
    assert_eq!(walk.fake.requests(), vec![]);
}

#[test]
fn the_epics_view_keeps_its_selected_row_through_a_child() {
    for project in ["CASE", "CASE1"] {
        let walk = walk_in(project);
        let keys = match project {
            "CASE" => &walk.keys.case,
            _ => &walk.keys.case1,
        };
        let harness = &walk.harness;
        show(harness, ViewKind::Epics);
        choose_epic(harness, &keys.with_children);

        open_child(harness, &keys.children[0]);
        assert_eq!(selected_epic(harness), Some(keys.with_children.clone()));
        header_chip(harness);

        assert_eq!(main_view(harness).view, ViewKind::Epics);
        assert_eq!(current_projects(harness), [project]);
        assert_eq!(selected_epic(harness), Some(keys.with_children.clone()));
        let nav = nav(harness);
        assert_eq!(nav.origin_id, format!("epic-{}", keys.with_children));
        assert_eq!(nav.back, copy::BACK_TO_EPICS);
        harness.send(Intent::ClosePane);
        assert_closed(harness);
        assert_eq!(selected_epic(harness), Some(keys.with_children.clone()));
    }
}

#[test]
fn a_row_opened_issue_shows_the_chip_and_keeps_its_row_as_origin() {
    let walk = walk();
    let harness = &walk.harness;
    select(harness, &walk.child());
    assert!(!nav(harness).navigated);

    header_chip(harness);

    assert_eq!(epic_pane(harness).crumb.key, walk.epic());
    let nav = nav(harness);
    assert!(nav.navigated);
    assert_eq!(nav.origin_id, format!("issue-{}", walk.child()));
}

#[test]
fn an_issue_in_no_epic_has_no_header_chip() {
    let walk = walk();

    select(&walk.harness, &walk.case().no_epic);

    assert_eq!(pane_view(&walk.harness).epic, None);
}

#[test]
fn the_shown_epic_chosen_again_reads_nothing_and_moves_the_serial() {
    let walk = walk();
    walk.chip();
    let first = nav(&walk.harness).serial;
    walk.fake.clear_requests();

    row_chip(&walk.harness, &walk.case().children[1], &walk.epic());

    assert!(nav(&walk.harness).serial > first);
    assert_eq!(
        nav(&walk.harness).origin_id,
        format!("issue-{}-epic", walk.case().children[1])
    );
    assert_eq!(walk.fake.requests(), vec![]);
}

#[test]
fn a_row_opened_pane_has_not_navigated_and_a_row_ends_a_navigation() {
    let walk = walk();
    walk.chip();

    select(&walk.harness, &walk.case().no_epic);

    let nav = nav(&walk.harness);
    assert_eq!((nav.navigated, nav.serial), (false, 0));
    assert_eq!(nav.origin_id, format!("issue-{}", walk.case().no_epic));
    assert_eq!(main_view(&walk.harness).epic_pane, None);
}

#[test]
fn in_issues_the_highlight_keys_open_the_next_row_over_an_epic() {
    let walk = walk();
    walk.chip();

    walk.harness.send(Intent::HighlightNext);

    let shown = pane_view(&walk.harness).key;
    assert_eq!(nav(&walk.harness).origin_id, format!("issue-{shown}"));
    assert_eq!(main_view(&walk.harness).epic_pane, None);
}

#[test]
fn in_epics_the_selected_row_opens_its_epic_over_a_child() {
    let walk = walk();
    show(&walk.harness, ViewKind::Epics);
    choose_epic(&walk.harness, &walk.epic());
    open_child(&walk.harness, &walk.child());

    choose_epic(&walk.harness, &walk.epic());

    assert_eq!(epic_pane(&walk.harness).crumb.key, walk.epic());
    assert_eq!(main_view(&walk.harness).pane, None);
    assert!(!nav(&walk.harness).navigated);

    open_child(&walk.harness, &walk.child());
    walk.harness.send(Intent::HighlightNext);

    let next = selected_epic(&walk.harness).unwrap();
    assert_ne!(next, walk.epic());
    assert_eq!(epic_pane(&walk.harness).crumb.key, next);
}

#[test]
fn a_header_chip_follows_a_pending_epic_change() {
    for refused in [false, true] {
        let walk = walk();
        let harness = &walk.harness;
        walk.to_child();
        let long = walk.case().long_epic.clone();
        if refused {
            walk.fake
                .refuse_next_on(Call::EditIssue, &walk.child(), 400);
        }
        let held = walk.fake.hold_on(Call::EditIssue, &walk.child());
        open_field(harness, "Epic");
        let label = list_labels(harness)
            .into_iter()
            .find(|label| label.starts_with(&format!("{long} ")))
            .unwrap();
        choose(harness, &label);

        assert_eq!(pane_view(harness).epic.unwrap().key, long);

        held.release();
        done(harness, "Epic");

        let kept = if refused { walk.epic() } else { long };
        assert_eq!(pane_view(harness).epic.unwrap().key, kept);
        header_chip(harness);
        assert_eq!(epic_pane(harness).crumb.key, kept);
    }
}

#[test]
fn a_pending_no_epic_draws_no_chip() {
    let walk = walk();
    walk.to_child();
    let held = walk.fake.hold_on(Call::EditIssue, &walk.child());
    open_field(&walk.harness, "Epic");

    choose(&walk.harness, "No epic");

    assert_eq!(pane_view(&walk.harness).epic, None);
    held.release();
    done(&walk.harness, "Epic");
    assert_eq!(pane_view(&walk.harness).epic, None);
    assert_eq!(named(&walk.harness, "Epic").value, text(copy::NONE));
}

#[test]
fn a_navigated_load_shows_nothing_of_the_issue_before_it() {
    let walk = walk();
    let harness = &walk.harness;
    walk.to_child();
    let held = walk.fake.hold_on(Call::ReadIssue, &walk.epic());

    header_chip(harness);

    let pane = epic_pane(harness);
    assert_eq!(pane.crumb.key, walk.epic());
    assert_eq!(pane.body, EpicBody::Loading);
    assert_eq!((pane.summary, pane.children), (None, None));
    assert_eq!(main_view(harness).pane, None);

    held.release();
    harness.settle_until(|_| matches!(epic_pane(harness).body, EpicBody::Shown(_)));
    assert_eq!(
        epic_pane(harness).summary.as_deref(),
        Some("Intake form v3")
    );
    assert!(matches!(children(harness), ChildrenView::Listed { .. }));

    let held = walk.fake.hold_on(Call::ReadIssue, &walk.child());
    open_child(harness, &walk.child());

    let pane = pane_view(harness);
    assert_eq!(pane.key, walk.child());
    assert_eq!(pane.body, PaneBody::Loading);
    assert_eq!((pane.title, pane.epic), (None, None));
    assert_eq!(pane.title_control, TitleControl::Absent);
    held.release();
}

#[test]
fn a_refused_or_forgotten_epic_shows_jiras_line_until_a_retry() {
    let walk = walk();
    let harness = &walk.harness;
    scenarios::refuse_epic_read(&walk.fake, &walk.epic(), 403, 3);
    let line = "HTTP 403: The fake refused this call with 403.".to_owned();

    walk.chip();
    let mut serial = nav(harness).serial;
    for attempt in 0..3 {
        let pane = epic_pane(harness);
        assert_eq!(pane.body, EpicBody::Failed(line.clone()), "{attempt}");
        assert_eq!((pane.summary, pane.children), (None, None));
        harness.send(Intent::RetryEpic);
        assert!(nav(harness).serial > serial);
        serial = nav(harness).serial;
    }
    assert!(matches!(epic_pane(harness).body, EpicBody::Shown(_)));

    let done = walk.case().done_epic.clone();
    let listed = issues_view(harness);
    scenarios::forget_epic(&walk.fake, &done);
    row_chip(harness, &walk.case().done_epic_child, &done);
    for _ in 0..2 {
        assert_eq!(
            epic_pane(harness).body,
            EpicBody::Failed(format!("HTTP 404: {MISSING}"))
        );
        harness.send(Intent::RetryEpic);
    }
    assert_eq!(issues_view(harness), listed);
}

#[test]
fn a_child_read_recovers_after_as_many_retries_as_jira_refused() {
    for refusals in [1, 2] {
        let walk = walk();
        let harness = &walk.harness;
        walk.chip();
        scenarios::refuse_child_read(&walk.fake, &walk.child(), refusals);

        open_child(harness, &walk.child());

        for _ in 0..refusals {
            assert_eq!(
                pane_view(harness).body,
                PaneBody::Failed("HTTP 500: The fake refused this call with 500.".to_owned())
            );
            assert_eq!(pane_view(harness).epic, None);
            harness.send(Intent::RetryIssue);
        }
        assert!(matches!(pane_view(harness).body, PaneBody::Shown { .. }));
        assert!(pane_view(harness).title.is_some());
    }
}

#[test]
fn a_failed_child_read_never_shows_the_token() {
    let walk = walk();
    walk.chip();
    walk.fake.fail_next(
        Call::ReadIssue,
        JiraError::status(500, vec![format!("No access for {TEST_TOKEN}.")]),
    );

    open_child(&walk.harness, &walk.child());

    assert_eq!(
        pane_view(&walk.harness).body,
        PaneBody::Failed("HTTP 500: No access for [token hidden].".to_owned())
    );
}

#[test]
fn the_second_choice_wins_whichever_answer_comes_first() {
    for first_answers_last in [true, false] {
        let walk = walk();
        let harness = &walk.harness;
        let other = walk.case().done_epic.clone();
        let first = walk.fake.hold_on(Call::ReadIssue, &walk.epic());
        let second = walk.fake.hold_on(Call::ReadIssue, &other);

        walk.chip();
        row_chip(harness, &walk.case().done_epic_child, &other);
        let serial = nav(harness).serial;
        let order = if first_answers_last {
            [second, first]
        } else {
            [first, second]
        };
        for held in order {
            held.release();
            harness.settle();
        }
        harness.settle_until(|_| matches!(epic_pane(harness).body, EpicBody::Shown(_)));

        let pane = epic_pane(harness);
        assert_eq!(pane.crumb.key, other);
        assert_eq!(pane.summary.as_deref(), Some("Fax retirement"));
        assert_eq!(child_keys(harness), [walk.case().done_epic_child.clone()]);
        assert_eq!(nav(harness).serial, serial);
    }
}

#[test]
fn a_save_left_behind_finishes_with_its_own_issue() {
    let walk = walk();
    let harness = &walk.harness;
    walk.to_child();
    let held = walk.fake.hold_on(Call::EditIssue, &walk.child());
    submit_title(harness, &walk.child(), NEW_TITLE);

    header_chip(harness);
    assert!(!child_titles(harness).contains(&NEW_TITLE.to_owned()));
    held.release();
    harness.settle_until(|_| child_titles(harness).contains(&NEW_TITLE.to_owned()));

    assert!(child_titles(harness).contains(&NEW_TITLE.to_owned()));
    assert_eq!(read_targets(&walk.fake, Call::EditIssue), [walk.child()]);
    assert_eq!(row_view(harness, &walk.child()).summary, NEW_TITLE);
    open_child(harness, &walk.child());
    let pane = pane_view(harness);
    assert_eq!(pane.title.as_deref(), Some(NEW_TITLE));
    assert_eq!(pane.failures, Vec::<String>::new());
}

#[test]
fn a_refused_save_left_behind_waits_for_the_issues_next_showing() {
    let walk = walk();
    let harness = &walk.harness;
    walk.to_child();
    walk.fake
        .refuse_next_on(Call::EditIssue, &walk.child(), 400);
    let held = walk.fake.hold_on(Call::EditIssue, &walk.child());
    submit_title(harness, &walk.child(), NEW_TITLE);
    header_chip(harness);

    held.release();
    let toast = await_toast(harness, &walk.child());

    assert_eq!(
        toast,
        format!("{} Summary not saved: {REFUSED} (HTTP 400)", walk.child())
    );
    assert_eq!(epic_pane(harness).crumb.key, walk.epic());
    open_child(harness, &walk.child());
    assert_eq!(
        pane_view(harness).failures,
        [format!("Title not saved: HTTP 400: {REFUSED}")]
    );
    assert_eq!(
        pane_view(harness).title.as_deref(),
        Some("Look up a claimant")
    );

    header_chip(harness);
    open_child(harness, &walk.child());

    assert_eq!(pane_view(harness).failures, Vec::<String>::new());
}

#[test]
fn every_kind_of_save_left_behind_gives_its_own_line() {
    let walk = walk();
    let harness = &walk.harness;
    let child = walk.child();
    walk.to_child();
    for _ in 0..3 {
        walk.fake.refuse_next_on(Call::EditIssue, &child, 400);
    }
    walk.fake.refuse_next_on(Call::RunTransition, &child, 400);
    let edits = walk.fake.hold_on(Call::EditIssue, &child);
    let status = walk.fake.hold_on(Call::RunTransition, &child);
    submit_title(harness, &child, NEW_TITLE);
    submit_description(harness, &child);
    open_field(harness, "Priority");
    choose(harness, "High");
    pick_status(harness, &child, IN_PROGRESS);
    header_chip(harness);

    status.release();
    await_toast(harness, &format!("Could not change {child}"));
    edits.release();
    harness.settle();
    open_child(harness, &child);

    let mut lines = pane_view(harness).failures;
    assert_eq!(lines[0], format!("Status not saved: HTTP 400: {REFUSED}"));
    lines.sort();
    assert_eq!(
        lines,
        ["Description", "Priority", "Status", "Title"]
            .map(|field| format!("{field} not saved: HTTP 400: {REFUSED}"))
    );

    submit_title(harness, &child, NEW_TITLE);

    assert_eq!(pane_view(harness).failures.len(), 3);
}

#[test]
fn a_refusal_that_arrives_after_the_return_shows_in_the_pane() {
    let walk = walk();
    let harness = &walk.harness;
    walk.to_child();
    walk.fake
        .refuse_next_on(Call::EditIssue, &walk.child(), 400);
    let held = walk.fake.hold_on(Call::EditIssue, &walk.child());
    submit_title(harness, &walk.child(), NEW_TITLE);
    header_chip(harness);
    open_child(harness, &walk.child());
    assert_eq!(pane_view(harness).failures, Vec::<String>::new());

    held.release();
    harness.settle_until(|_| !pane_view(harness).failures.is_empty());

    assert_eq!(
        pane_view(harness).failures,
        [format!("Title not saved: HTTP 400: {REFUSED}")]
    );
}

#[test]
fn a_manager_who_never_left_sees_only_the_delivered_refusal() {
    let walk = walk();
    let harness = &walk.harness;
    walk.to_child();
    walk.fake
        .refuse_next_on(Call::EditIssue, &walk.child(), 400);

    submit_title(harness, &walk.child(), NEW_TITLE);
    await_toast(harness, &walk.child());

    let pane = pane_view(harness);
    assert_eq!(pane.title.as_deref(), Some("Look up a claimant"));
    assert_eq!(pane.failures, Vec::<String>::new());
}

#[test]
fn a_confirmed_status_change_reads_the_children_again_and_keeps_the_rows() {
    let walk = walk();
    let harness = &walk.harness;
    walk.to_child();
    let held = walk.fake.hold_on(Call::RunTransition, &walk.child());
    pick_status(harness, &walk.child(), IN_PROGRESS);
    header_chip(harness);
    let before = children(harness);
    assert!(matches!(before, ChildrenView::Listed { .. }));
    let searches = requests_to(&walk.fake, Call::SearchChildren).len();
    let reread = walk.fake.hold_on(Call::SearchChildren, "CASE");

    held.release();
    harness.settle_until(|_| requests_to(&walk.fake, Call::SearchChildren).len() > searches);

    assert_eq!(children(harness), before);
    reread.release();
    harness.settle_until(|_| children(harness) != before);
    let row = child_rows(harness)
        .into_iter()
        .find(|row| row.key == walk.child())
        .unwrap();
    assert_eq!(row.status, "In Progress");
}

fn pick_done(harness: &CoreHarness, key: &str) {
    harness.settle_until(|_| matches!(picker(harness), PickerView::Ready { .. }));
    let PickerView::Ready { options, .. } = picker(harness) else {
        panic!("no status options");
    };
    let done = options
        .into_iter()
        .find(|option| option.name == "Done")
        .unwrap();
    pick_status(harness, key, &done.status_id);
}

fn choose_parent(harness: &CoreHarness, epic: &str) {
    open_field(harness, "Epic");
    let label = list_labels(harness)
        .into_iter()
        .find(|label| label.starts_with(&format!("{epic} ")))
        .unwrap();
    choose(harness, &label);
}

fn tally(harness: &CoreHarness, epic: &str) -> (usize, usize) {
    match progress(harness, epic) {
        ProgressView::Counted { done, total, .. } => (done, total),
        other => panic!("{epic} is not counted: {other:?}"),
    }
}

fn on_the_child_in_epics(walk: &Walk) {
    show(&walk.harness, ViewKind::Epics);
    walk.harness.settle();
    choose_epic(&walk.harness, &walk.epic());
    open_child(&walk.harness, &walk.child());
}

#[test]
fn a_status_saved_from_a_childs_pane_recounts_its_epics_row() {
    for leave_before_the_answer in [false, true] {
        let walk = walk();
        let harness = &walk.harness;
        on_the_child_in_epics(&walk);
        let (done, total) = tally(harness, &walk.epic());
        let held = walk.fake.hold_on(Call::RunTransition, &walk.child());
        pick_done(harness, &walk.child());
        if leave_before_the_answer {
            harness.send(Intent::ClosePane);
            held.release();
        } else {
            held.release();
            harness.settle();
            harness.send(Intent::ClosePane);
        }

        harness.settle_until(|_| tally(harness, &walk.epic()) == (done + 1, total));
        assert_eq!(tally(harness, &walk.epic()), (done + 1, total));
    }
}

#[test]
fn an_epic_change_saved_from_a_childs_pane_recounts_both_epic_rows() {
    for leave_through_the_chip in [false, true] {
        let walk = walk();
        let harness = &walk.harness;
        let long = walk.case().long_epic.clone();
        on_the_child_in_epics(&walk);
        let old = tally(harness, &walk.epic());
        let new = tally(harness, &long);

        choose_parent(harness, &long);
        done(harness, "Epic");
        if leave_through_the_chip {
            header_chip(harness);
        }
        harness.send(Intent::ClosePane);

        let totals = || (tally(harness, &walk.epic()).1, tally(harness, &long).1);
        harness.settle_until(|_| totals() == (old.1 - 1, new.1 + 1));
        assert_eq!(totals(), (old.1 - 1, new.1 + 1));
    }
}

#[test]
fn an_epic_change_confirmed_while_either_epic_shows_reads_its_children_again() {
    for shows_the_new_epic in [true, false] {
        let walk = walk();
        let harness = &walk.harness;
        let long = walk.case().long_epic.clone();
        on_the_child_in_epics(&walk);
        let held = walk.fake.hold_on(Call::EditIssue, &walk.child());
        choose_parent(harness, &long);
        let shown = if shows_the_new_epic {
            long
        } else {
            walk.epic()
        };
        choose_epic(harness, &shown);
        harness.settle_until(|_| matches!(children(harness), ChildrenView::Listed { .. }));
        assert_eq!(
            child_keys(harness).contains(&walk.child()),
            !shows_the_new_epic
        );

        held.release();

        let lists_it = || child_keys(harness).contains(&walk.child());
        harness.settle_until(|_| lists_it() == shows_the_new_epic);
        assert_eq!(lists_it(), shows_the_new_epic);
    }
}

#[test]
fn a_listed_childs_property_save_reads_the_children_again() {
    let walk = walk();
    let harness = &walk.harness;
    walk.to_child();
    let held = walk.fake.hold_on(Call::EditIssue, &walk.child());
    open_field(harness, "Priority");
    choose(harness, "High");
    header_chip(harness);
    assert!(child_keys(harness).contains(&walk.child()));
    let searches = requests_to(&walk.fake, Call::SearchChildren).len();

    held.release();

    harness.settle_until(|_| requests_to(&walk.fake, Call::SearchChildren).len() > searches);
    assert_eq!(
        requests_to(&walk.fake, Call::SearchChildren).len(),
        searches + 1
    );
}

#[test]
fn a_save_that_ended_while_away_leaves_the_next_refusal_where_it_was_delivered() {
    let walk = walk();
    let harness = &walk.harness;
    walk.to_child();
    let held = walk.fake.hold_on(Call::EditIssue, &walk.child());
    submit_title(harness, &walk.child(), NEW_TITLE);
    header_chip(harness);
    held.release();
    harness.settle_until(|_| child_titles(harness).contains(&NEW_TITLE.to_owned()));
    assert!(child_titles(harness).contains(&NEW_TITLE.to_owned()));
    open_child(harness, &walk.child());
    walk.fake
        .refuse_next_on(Call::EditIssue, &walk.child(), 400);

    submit_title(harness, &walk.child(), "Look up a claimant by name");
    await_toast(harness, &walk.child());

    assert_eq!(pane_view(harness).failures, Vec::<String>::new());
}

#[test]
fn a_walk_through_navigation_sends_reads_of_the_selected_project_alone() {
    for project in ["CASE", "CASE1"] {
        let walk = walk_in(project);
        let keys = match project {
            "CASE" => &walk.keys.case,
            _ => &walk.keys.case1,
        };
        let harness = &walk.harness;
        walk.fake.clear_requests();
        scenarios::refuse_epic_read(&walk.fake, &keys.with_children, 500, 1);

        row_chip(harness, &keys.children[0], &keys.with_children);
        harness.send(Intent::RetryEpic);
        open_child(harness, &keys.children[0]);
        header_chip(harness);
        harness.send(Intent::ClosePane);
        show(harness, ViewKind::Epics);
        choose_epic(harness, &keys.with_children);
        open_child(harness, &keys.children[1]);
        header_chip(harness);
        harness.send(Intent::ClosePane);

        for request in walk.fake.requests() {
            match request.call {
                Call::ReadIssue | Call::Transitions => assert!(
                    request.target.starts_with(&format!("{project}-")),
                    "{request:?}"
                ),
                Call::SearchChildren | Call::SearchEpicRows | Call::SearchProgress => {
                    assert!(
                        request.detail.starts_with(&format!("project = {project} ")),
                        "{request:?}"
                    );
                }
                Call::ListProjectIssueTypes | Call::CreatableTypes => {}
                _ => panic!("navigation sent {request:?}"),
            }
        }
    }
}

#[test]
fn a_late_answer_after_a_view_and_project_switch_changes_nothing() {
    let walk = walk();
    let harness = &walk.harness;
    walk.to_child();
    walk.fake
        .refuse_next_on(Call::EditIssue, &walk.child(), 400);
    let save = walk.fake.hold_on(Call::EditIssue, &walk.child());
    submit_title(harness, &walk.child(), NEW_TITLE);
    let read = walk.fake.hold_on(Call::ReadIssue, &walk.epic());
    header_chip(harness);

    show(harness, ViewKind::Epics);
    assert_closed(harness);
    select_project(harness, "OPS");
    read.release();
    save.release();
    await_toast(harness, &walk.child());

    assert_eq!(main_view(harness).view, ViewKind::Epics);
    assert_eq!(current_projects(harness), ["OPS"]);
    assert_closed(harness);
}
