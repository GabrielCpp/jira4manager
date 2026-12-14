#![allow(clippy::unwrap_used)]

mod support;

use std::ops::RangeInclusive;

use j4m_core::Intent;
use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::{
    Added, BoardContent, BoardIntent, BoardTab, Indicator, ListEnd, ListId, Screen, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, await_sent, board_card, board_content, board_failure, board_line, board_loaded,
    board_open, board_ready, board_sync, board_view, card_keys, choose_board, column_counts,
    column_keys, drawn_columns, edit_issue_record, empty_line, open_board_card, retry_board,
    sent_calls, show_board, show_tab, tab_strip,
};
use jira_api::local_jira::{BoardDef, Call, FakeJira, FakeSection, Held};
use jira_api::{JiraError, scenario};
use support::board::{board_page_failed as failed, end_of, load_more};
use support::{count, requests_to};

const PAGE: usize = 100;
const RUN: usize = 1_000;

#[derive(Debug, Clone, Copy)]
enum Flavour {
    Kanban,
    Scrum,
}

const FLAVOURS: [Flavour; 2] = [Flavour::Kanban, Flavour::Scrum];

impl Flavour {
    fn project(self) -> &'static str {
        match self {
            Self::Kanban => "CASE1",
            Self::Scrum => "CASE",
        }
    }

    fn list(self) -> &'static str {
        match self {
            Self::Kanban => "Board",
            Self::Scrum => "Sprint 14",
        }
    }

    fn section(self) -> FakeSection {
        match self {
            Self::Kanban => FakeSection::Cards(2),
            Self::Scrum => FakeSection::Sprint(14),
        }
    }

    fn call(self) -> Call {
        match self {
            Self::Kanban => Call::BoardIssues,
            Self::Scrum => Call::SprintIssues,
        }
    }

    fn columns(self) -> &'static [&'static str] {
        match self {
            Self::Kanban => &["To Do", "In Progress", "Done"],
            Self::Scrum => &["To Do", "In Progress", "In Review", "Done"],
        }
    }

    fn summary(self, number: usize) -> String {
        format!("{} issue {number}", self.list())
    }

    fn world(self, count: usize) -> FakeJira {
        let fake = FakeJira::mockup_world();
        scenario::apply(
            &fake,
            &format!("large-section={}:{}:{count}", self.project(), self.list()),
        )
        .unwrap();
        fake
    }

    fn fault(self, fake: &FakeJira, page: usize) {
        scenario::apply(
            fake,
            &format!(
                "section-page-fail={}:{}:{page}",
                self.project(),
                self.list()
            ),
        )
        .unwrap();
    }

    fn held_pages(self, fake: &FakeJira, pages: RangeInclusive<u32>) -> Vec<Held> {
        pages
            .map(|page| fake.hold_section_page(self.section(), page))
            .collect()
    }

    fn pages(self, fake: &FakeJira) -> usize {
        requests_to(fake, self.call()).len()
    }

    fn expected(self, shown: usize) -> Vec<Vec<usize>> {
        let columns = self.columns().len();
        (0..columns)
            .map(|column| {
                (1..=shown)
                    .filter(|at| (at - 1) % columns == column)
                    .collect()
            })
            .collect()
    }

    fn counts(self, shown: usize, cut: bool) -> Vec<String> {
        self.expected(shown)
            .iter()
            .map(|numbers| copy::counted(numbers.len(), cut))
            .collect()
    }

    fn empty(self) -> String {
        match self {
            Self::Kanban => copy::BOARD_EMPTY.to_owned(),
            Self::Scrum => copy::sprint_empty(self.list()),
        }
    }
}

fn more(rows: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(rows),
        name: copy::load_more_in(ListPlace::Board, rows),
        busy: false,
    }
}

fn pressed(rows: usize) -> ListEnd {
    ListEnd::More {
        line: copy::cut_off_line(rows),
        name: copy::LOADING.to_owned(),
        busy: true,
    }
}

fn reach(harness: &CoreHarness, end: Option<ListEnd>) {
    harness.settle_until(move |_| end_of(harness) == end);
    harness.settle();
}

fn updated(harness: &CoreHarness) {
    harness.settle_until(|_| board_sync(harness) == Some(Indicator::Updated));
    harness.settle();
}

fn toolbar(harness: &CoreHarness) -> Option<String> {
    board_view(harness).bar.and_then(|bar| bar.count)
}

fn tally(shown: usize, cut: bool) -> String {
    copy::issues_counted(shown, cut)
}

fn numbers(harness: &CoreHarness) -> Vec<Vec<usize>> {
    let BoardContent::Columns { columns, .. } = board_content(harness) else {
        panic!("expected columns");
    };
    columns
        .iter()
        .map(|column| {
            column
                .cards
                .iter()
                .map(|card| card.summary.rsplit(' ').next().unwrap().parse().unwrap())
                .collect()
        })
        .collect()
}

fn column_names(harness: &CoreHarness) -> Vec<String> {
    drawn_columns(harness)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

fn key_of(fake: &FakeJira, summary: &str) -> String {
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.summary == summary)
            .map(|issue| issue.key.clone())
    })
    .unwrap_or_else(|| panic!("no issue {summary}"))
}

fn opened_first_run(flavour: Flavour, fake: &FakeJira) -> CoreHarness {
    let harness = board_ready(fake, flavour.project());
    show_board(&harness);
    board_loaded(&harness);
    updated(&harness);
    harness
}

fn cut_off(flavour: Flavour, count: usize) -> (FakeJira, CoreHarness) {
    let fake = flavour.world(count);
    let harness = opened_first_run(flavour, &fake);
    assert_eq!(end_of(&harness), Some(more(RUN)));
    (fake, harness)
}

#[test]
fn the_columns_draw_with_dashes_and_a_loading_end_while_the_first_page_is_held() {
    for flavour in FLAVOURS {
        let fake = flavour.world(2_300);
        let harness = board_open(&fake, "OPS");
        fake.clear_requests();
        let page = fake.hold_section_page(flavour.section(), 1);

        support::select_project(&harness, flavour.project());
        await_sent(&harness, flavour.call(), 1);

        assert_eq!(column_names(&harness), flavour.columns(), "{flavour:?}");
        assert_dashes(&harness, flavour);
        assert_eq!(
            tab_strip(&harness).map(|(_, backlog)| backlog),
            Some(Some(None))
        );
        assert_eq!(end_of(&harness), Some(ListEnd::Loading), "{flavour:?}");
        page.release();
        reach(&harness, Some(more(RUN)));
        assert_eq!(numbers(&harness), flavour.expected(RUN), "{flavour:?}");
    }
}

#[test]
fn each_page_adds_its_cards_at_the_end_of_their_column_and_the_line_waits_for_the_thousandth() {
    for flavour in FLAVOURS {
        let fake = flavour.world(2_300);
        let harness = board_ready(&fake, flavour.project());
        let gates = flavour.held_pages(&fake, 2..=10);

        show_board(&harness);
        await_sent(&harness, flavour.call(), 2);

        for (at, gate) in gates.into_iter().enumerate() {
            let landed = PAGE * (at + 1);
            assert_eq!(numbers(&harness), flavour.expected(landed), "{flavour:?}");
            assert_eq!(column_counts(&harness), flavour.counts(landed, true));
            assert_eq!(toolbar(&harness), Some(tally(landed, true)), "{flavour:?}");
            assert_eq!(
                end_of(&harness),
                Some(ListEnd::Loading),
                "{flavour:?} {landed}"
            );
            gate.release();
            if at < 8 {
                await_sent(&harness, flavour.call(), at + 3);
            }
        }
        reach(&harness, Some(more(RUN)));

        assert_eq!(numbers(&harness), flavour.expected(RUN), "{flavour:?}");
        assert_eq!(column_counts(&harness), flavour.counts(RUN, true));
        assert_eq!(toolbar(&harness), Some(tally(RUN, true)));
        assert_eq!(flavour.pages(&fake), 10, "{flavour:?}");
    }
}

#[test]
fn a_board_of_nought_twelve_a_thousand_and_a_thousand_and_one_ends_exactly_where_jira_does() {
    for flavour in FLAVOURS {
        for total in [0, 12, 1_000, 1_001] {
            let fake = flavour.world(total);
            let harness = opened_first_run(flavour, &fake);
            let cut = total > RUN;
            let shown = total.min(RUN);
            let label = format!("{flavour:?} {total}");

            assert_eq!(numbers(&harness), flavour.expected(shown), "{label}");
            assert_eq!(
                column_counts(&harness),
                flavour.counts(shown, cut),
                "{label}"
            );
            assert_eq!(toolbar(&harness), Some(tally(shown, cut)), "{label}");
            assert_eq!(end_of(&harness), cut.then(|| more(RUN)), "{label}");
            assert_eq!(
                empty_line(&harness),
                (total == 0).then(|| flavour.empty()),
                "{label}"
            );
            assert_eq!(flavour.pages(&fake), shown.div_ceil(PAGE).max(1), "{label}");
        }
    }
}

#[test]
fn a_filter_over_a_cut_off_board_counts_what_is_loaded_with_a_plus_and_sends_nothing() {
    for flavour in FLAVOURS {
        let fake = flavour.world(2_300);
        let marked = [1, 2, 3];
        for at in marked {
            let key = key_of(&fake, &flavour.summary(at));
            edit_issue_record(&fake, &key, |issue| {
                issue.summary = format!("Marked {at}");
            });
        }
        let harness = opened_first_run(flavour, &fake);
        let loaded = flavour.expected(RUN);
        let sent = flavour.pages(&fake);
        let total = count(&harness, Call::Boards);

        for (text, matching) in [("marked", marked.len()), ("nothing like it", 0)] {
            support::type_text(&harness, text);
            support::after_pause(&harness);
            harness.settle();

            let matched = |column: usize| {
                marked
                    .iter()
                    .filter(|at| (*at - 1) % flavour.columns().len() == column)
                    .count()
                    * usize::from(matching > 0)
            };
            let expected: Vec<String> = loaded
                .iter()
                .enumerate()
                .map(|(column, numbers)| {
                    format!(
                        "{} of {}",
                        matched(column),
                        copy::counted(numbers.len(), true)
                    )
                })
                .collect();
            assert_eq!(column_counts(&harness), expected, "{flavour:?} {text}");
            assert_eq!(
                toolbar(&harness),
                Some(format!("{matching} of {}", copy::issues_counted(RUN, true))),
                "{flavour:?} {text}"
            );
            assert_eq!(end_of(&harness), Some(more(RUN)), "{flavour:?} {text}");
            assert_eq!(flavour.pages(&fake), sent, "{flavour:?} {text}");
            assert_eq!(count(&harness, Call::Boards), total, "{flavour:?} {text}");
        }
    }
}

#[test]
fn a_press_loads_the_board_alone_keeps_its_end_busy_with_the_old_number_and_ignores_a_second_press()
{
    for flavour in FLAVOURS {
        let (fake, harness) = cut_off(flavour, 2_300);
        let second = flavour.held_pages(&fake, 12..=12).remove(0);

        load_more(&harness);
        await_sent(&harness, flavour.call(), 12);

        assert_eq!(end_of(&harness), Some(pressed(RUN)), "{flavour:?}");
        assert_eq!(
            toolbar(&harness),
            Some(tally(RUN + PAGE, true)),
            "{flavour:?}"
        );
        assert_eq!(
            numbers(&harness),
            flavour.expected(RUN + PAGE),
            "{flavour:?}"
        );
        load_more(&harness);
        harness.settle();
        assert_eq!(flavour.pages(&fake), 12, "{flavour:?}");
        assert_eq!(end_of(&harness), Some(pressed(RUN)), "{flavour:?}");

        second.release();
        reach(&harness, Some(more(2 * RUN)));

        assert_eq!(flavour.pages(&fake), 20, "{flavour:?}");
        assert_eq!(numbers(&harness), flavour.expected(2 * RUN), "{flavour:?}");
    }
}

#[test]
fn a_press_settles_a_thousand_further_and_a_page_is_never_cut_to_make_the_thousand() {
    for flavour in FLAVOURS {
        let (_fake, harness) = cut_off(flavour, 2_300);

        load_more(&harness);
        reach(&harness, Some(more(2 * RUN)));

        assert_eq!(column_counts(&harness), flavour.counts(2 * RUN, true));
        assert_eq!(toolbar(&harness), Some(tally(2 * RUN, true)));
    }
}

#[test]
fn a_press_that_brings_more_than_a_thousand_rows_shows_every_row_of_its_last_page() {
    const EPICS: usize = 10;
    let fake = FakeJira::mockup_world();
    scenario::ops_tasks(&fake, 2_300);
    fake.with_world(|world| {
        for at in 2..2 + EPICS {
            let key = format!("OPS-{at}");
            "Epic".clone_into(&mut world.issue_mut(&key).unwrap().issue_type);
        }
    });
    scenario::set_boards(
        &fake,
        "OPS",
        vec![jira_api::local_jira::BoardDef::new(
            3,
            "Team",
            "simple",
            &[("To Do", &["To Do"])],
        )],
    );
    let harness = board_ready(&fake, "OPS");
    show_board(&harness);
    board_loaded(&harness);
    let first = (RUN + EPICS).next_multiple_of(PAGE) - EPICS;

    reach(&harness, Some(more(first)));

    assert_eq!(column_keys(&harness, "To Do").len(), first);
    load_more(&harness);
    reach(&harness, Some(more(first + RUN)));

    assert_eq!(column_keys(&harness, "To Do").len(), first + RUN);
}

#[test]
fn the_last_page_of_a_press_drops_the_end_the_button_and_the_plus_and_names_the_first_added_card() {
    for flavour in FLAVOURS {
        for total in [2_000, 1_300] {
            let (fake, harness) = cut_off(flavour, total);
            let first_added = key_of(&fake, &flavour.summary(RUN + 1));

            load_more(&harness);
            reach(&harness, None);

            let label = format!("{flavour:?} {total}");
            assert_eq!(numbers(&harness), flavour.expected(total), "{label}");
            assert_eq!(
                column_counts(&harness),
                flavour.counts(total, false),
                "{label}"
            );
            assert_eq!(toolbar(&harness), Some(tally(total, false)), "{label}");
            let BoardContent::Columns { added, .. } = board_content(&harness) else {
                panic!("expected columns");
            };
            assert_eq!(
                added,
                Some(Added {
                    list: ListId::Board,
                    key: first_added.clone(),
                }),
                "{label}"
            );
            assert!(card_keys(&harness).contains(&first_added), "{label}");
        }
    }
}

fn two_thousand(flavour: Flavour) -> (FakeJira, CoreHarness) {
    let (fake, harness) = cut_off(flavour, 2_300);
    load_more(&harness);
    reach(&harness, Some(more(2 * RUN)));
    (fake, harness)
}

fn first_page_failed(flavour: Flavour) -> (FakeJira, CoreHarness) {
    let fake = flavour.world(2_300);
    flavour.fault(&fake, 1);
    let harness = board_ready(&fake, flavour.project());
    show_board(&harness);
    board_loaded(&harness);
    reach(&harness, Some(failed(0)));
    (fake, harness)
}

fn assert_dashes(harness: &CoreHarness, flavour: Flavour) {
    assert_eq!(card_keys(harness), Vec::<String>::new(), "{flavour:?}");
    assert_eq!(
        column_counts(harness),
        vec![copy::NO_COUNT; flavour.columns().len()],
        "{flavour:?}"
    );
    assert_eq!(
        toolbar(harness).as_deref(),
        Some(copy::NO_COUNT),
        "{flavour:?}"
    );
}

fn status(code: u16) -> JiraError {
    JiraError::status(code, Vec::new())
}

fn asked(fake: &FakeJira, page: u32) -> usize {
    ALL_CALLS
        .iter()
        .flat_map(|call| requests_to(fake, *call))
        .filter(|request| {
            fake.with_world(|world| world.page_of(request.token.as_deref())) == Some(page)
        })
        .count()
}

const ALL_CALLS: [Call; 2] = [Call::BoardIssues, Call::SprintIssues];

fn banner(harness: &CoreHarness) -> Option<String> {
    board_view(harness).banner
}

fn pressing_page_twelve(flavour: Flavour) -> (FakeJira, CoreHarness, Held) {
    let (fake, harness) = cut_off(flavour, 2_300);
    let page = flavour.held_pages(&fake, 12..=12).remove(0);
    load_more(&harness);
    await_sent(&harness, flavour.call(), 12);
    assert_eq!(end_of(&harness), Some(pressed(RUN)), "{flavour:?}");
    (fake, harness, page)
}

#[test]
fn a_page_asked_before_a_card_moves_to_in_review_does_not_bring_it_back_to_to_do() {
    let flavour = Flavour::Scrum;
    let fake = flavour.world(2_300);
    let harness = board_ready(&fake, flavour.project());
    let page = flavour.held_pages(&fake, 2..=2).remove(0);
    show_board(&harness);
    await_sent(&harness, flavour.call(), 2);
    let key = key_of(&fake, &flavour.summary(1));
    open_board_card(&harness, &key);
    harness.advance(std::time::Duration::from_secs(3));
    harness.settle();
    let in_review = j4m_core::test_support::column_status_id(&fake, "1", "In Review");

    support::pick_status(&harness, &key, &in_review);
    harness.settle_until(|_| column_keys(&harness, "In Review").contains(&key));
    harness.settle();
    edit_issue_record(&fake, &key, |issue| "To Do".clone_into(&mut issue.status));
    let later = key_of(&fake, &flavour.summary(150));
    fake.with_world(|world| world.rank_before(&key, &later));
    page.release();
    reach(&harness, Some(more(RUN + PAGE - 1)));

    assert!(column_keys(&harness, "In Review").contains(&key));
    assert!(!column_keys(&harness, "To Do").contains(&key));
    let keys = card_keys(&harness);
    assert_eq!(keys.iter().filter(|held| **held == key).count(), 1);
    let unique: std::collections::HashSet<&String> = keys.iter().collect();
    assert_eq!(unique.len(), keys.len());
    assert_eq!(keys.len(), RUN + PAGE - 1);
}

#[test]
fn a_later_page_that_fails_ends_its_own_list_with_the_rows_it_has_and_leaves_the_top_bar_alone() {
    for flavour in FLAVOURS {
        let fake = flavour.world(2_300);
        flavour.fault(&fake, 12);
        let harness = opened_first_run(flavour, &fake);

        load_more(&harness);
        reach(&harness, Some(failed(RUN + PAGE)));

        assert_eq!(
            numbers(&harness),
            flavour.expected(RUN + PAGE),
            "{flavour:?}"
        );
        assert_eq!(
            toolbar(&harness),
            Some(tally(RUN + PAGE, true)),
            "{flavour:?}"
        );
        assert_eq!(banner(&harness), None, "{flavour:?}");
        assert_ne!(
            board_sync(&harness),
            Some(Indicator::RefreshFailed),
            "{flavour:?}"
        );
        let key = card_keys(&harness).remove(0);
        open_board_card(&harness, &key);
        harness.settle();
        assert_eq!(support::pane_view(&harness).key, key, "{flavour:?}");
    }
}

#[test]
fn try_again_asks_the_missing_page_on_its_own_token_and_a_second_failure_reads_the_same() {
    for flavour in FLAVOURS {
        let fake = flavour.world(2_300);
        flavour.fault(&fake, 12);
        let harness = opened_first_run(flavour, &fake);
        load_more(&harness);
        reach(&harness, Some(failed(RUN + PAGE)));
        let token = requests_to(&fake, flavour.call())[11].token.clone();
        assert!(token.is_some());

        fake.fail_next(flavour.call(), status(500));
        load_more(&harness);
        harness.settle();

        assert_eq!(end_of(&harness), Some(failed(RUN + PAGE)), "{flavour:?}");
        assert_eq!(
            toolbar(&harness),
            Some(tally(RUN + PAGE, true)),
            "{flavour:?}"
        );
        assert_eq!(requests_to(&fake, flavour.call())[12].token, token);
        let page = flavour.held_pages(&fake, 12..=12).remove(0);
        load_more(&harness);
        await_sent(&harness, flavour.call(), 14);

        assert_eq!(end_of(&harness), Some(pressed(RUN + PAGE)), "{flavour:?}");
        assert_eq!(requests_to(&fake, flavour.call())[13].token, token);
        page.release();
        reach(&harness, Some(more(2 * RUN)));

        assert_eq!(numbers(&harness), flavour.expected(2 * RUN), "{flavour:?}");
        assert_eq!(flavour.pages(&fake), 14 + 8, "{flavour:?}");
    }
}

#[test]
fn a_failed_first_page_keeps_the_columns_with_dashes_and_one_try_again_and_no_load_failure() {
    for flavour in FLAVOURS {
        let (_fake, harness) = first_page_failed(flavour);

        assert_eq!(column_names(&harness), flavour.columns(), "{flavour:?}");
        assert_dashes(&harness, flavour);
        assert_eq!(end_of(&harness), Some(failed(0)), "{flavour:?}");
        assert_eq!(banner(&harness), None, "{flavour:?}");
    }
}

#[test]
fn try_again_on_a_failed_first_page_keeps_the_dashes_and_a_busy_button_until_the_page_lands() {
    for flavour in FLAVOURS {
        let (fake, harness) = first_page_failed(flavour);
        let page = fake.hold_section_page(flavour.section(), 1);

        load_more(&harness);
        await_sent(&harness, flavour.call(), 2);

        assert_eq!(end_of(&harness), Some(ListEnd::Loading), "{flavour:?}");
        assert_dashes(&harness, flavour);
        page.release();
        reach(&harness, Some(more(RUN)));

        assert_eq!(numbers(&harness), flavour.expected(RUN), "{flavour:?}");
        assert_eq!(column_counts(&harness), flavour.counts(RUN, true));
        assert_eq!(toolbar(&harness), Some(tally(RUN, true)), "{flavour:?}");
    }
}

#[test]
fn a_failed_read_before_the_columns_shows_the_load_failure_with_no_column_and_try_again_reads_on() {
    let cases = [
        (Flavour::Kanban, Call::Boards),
        (Flavour::Kanban, Call::BoardConfiguration),
        (Flavour::Scrum, Call::Boards),
        (Flavour::Scrum, Call::BoardConfiguration),
        (Flavour::Scrum, Call::Sprints),
    ];
    for (flavour, call) in cases {
        let fake = flavour.world(2_300);
        let harness = board_ready(&fake, flavour.project());
        fake.fail_next(call, status(500));

        show_board(&harness);
        board_loaded(&harness);

        let label = format!("{flavour:?} {call:?}");
        assert_eq!(
            board_failure(&harness),
            "Jira answered with 500 Internal Server Error",
            "{label}"
        );
        assert_eq!(card_keys(&harness), Vec::<String>::new(), "{label}");
        assert_eq!(flavour.pages(&fake), 0, "{label}");
        retry_board(&harness);
        reach(&harness, Some(more(RUN)));
        assert_eq!(numbers(&harness), flavour.expected(RUN), "{label}");
    }
}

#[test]
fn a_refresh_keeps_the_rows_counts_filter_and_busy_end_until_the_first_page_lands_and_ignores_a_press()
 {
    for flavour in FLAVOURS {
        let (fake, harness) = two_thousand(flavour);
        support::type_text(&harness, "issue 1");
        support::after_pause(&harness);
        harness.settle();
        let matching = (1..=2 * RUN)
            .filter(|at| flavour.summary(*at).contains("issue 1"))
            .count();
        let before = (
            drawn_columns(&harness),
            column_counts(&harness),
            toolbar(&harness),
        );
        assert_eq!(
            before.2,
            Some(format!(
                "{} of {}",
                copy::counted(matching, false),
                copy::issues_counted(2 * RUN, true)
            ))
        );
        let page = fake.hold_section_page(flavour.section(), 1);

        harness.send(Intent::Refresh);
        await_sent(&harness, flavour.call(), 21);

        assert_eq!(
            (
                drawn_columns(&harness),
                column_counts(&harness),
                toolbar(&harness)
            ),
            before,
            "{flavour:?}"
        );
        assert_eq!(board_view(&harness).bar.unwrap().filters.text, "issue 1");
        assert_eq!(end_of(&harness), Some(pressed(2 * RUN)), "{flavour:?}");
        assert_eq!(
            board_sync(&harness),
            Some(Indicator::Refreshing),
            "{flavour:?}"
        );
        load_more(&harness);
        harness.settle();
        assert_eq!(flavour.pages(&fake), 21, "{flavour:?}");
        page.release();
        reach(&harness, Some(more(RUN)));
    }
}

#[test]
fn a_whole_board_that_refreshes_draws_no_end_while_its_first_page_is_held() {
    for flavour in FLAVOURS {
        let fake = flavour.world(12);
        let harness = opened_first_run(flavour, &fake);
        let before = drawn_columns(&harness);
        let page = fake.hold_section_page(flavour.section(), 1);

        harness.send(Intent::Refresh);
        await_sent(&harness, flavour.call(), 2);

        assert_eq!(end_of(&harness), None, "{flavour:?}");
        assert_eq!(drawn_columns(&harness), before, "{flavour:?}");
        assert_eq!(toolbar(&harness), Some(tally(12, false)), "{flavour:?}");
        page.release();
        updated(&harness);
        assert_eq!(end_of(&harness), None, "{flavour:?}");
    }
}

#[test]
fn the_first_page_of_a_refresh_replaces_the_list_and_ends_at_a_thousand() {
    for flavour in FLAVOURS {
        let fake = flavour.world(2_300);
        let key = key_of(&fake, &flavour.summary(1));
        let (_, harness) = {
            let harness = opened_first_run(flavour, &fake);
            load_more(&harness);
            reach(&harness, Some(more(2 * RUN)));
            (0, harness)
        };
        edit_issue_record(&fake, &key, |issue| {
            "Renamed".clone_into(&mut issue.summary);
        });
        let page = fake.hold_section_page(flavour.section(), 1);
        harness.send(Intent::Refresh);
        await_sent(&harness, flavour.call(), 21);
        assert_eq!(board_card(&harness, &key).summary, flavour.summary(1));

        page.release();
        reach(&harness, Some(more(RUN)));

        assert_eq!(board_card(&harness, &key).summary, "Renamed", "{flavour:?}");
        assert_eq!(card_keys(&harness).len(), RUN, "{flavour:?}");
        assert_eq!(column_counts(&harness), flavour.counts(RUN, true));
        assert_eq!(toolbar(&harness), Some(tally(RUN, true)), "{flavour:?}");
    }
}

#[test]
fn a_page_of_the_chain_a_refresh_replaced_changes_nothing_and_asks_nothing_more() {
    for flavour in FLAVOURS {
        let (fake, harness, old) = pressing_page_twelve(flavour);

        harness.send(Intent::Refresh);
        reach(&harness, Some(more(RUN)));
        let kept = (drawn_columns(&harness), column_counts(&harness));
        let sent = flavour.pages(&fake);
        old.release();
        harness.settle();

        assert_eq!(
            (drawn_columns(&harness), column_counts(&harness)),
            kept,
            "{flavour:?}"
        );
        assert_eq!(end_of(&harness), Some(more(RUN)), "{flavour:?}");
        assert_eq!(toolbar(&harness), Some(tally(RUN, true)), "{flavour:?}");
        assert_eq!(flavour.pages(&fake), sent, "{flavour:?}");
        assert_eq!(asked(&fake, 13), 0, "{flavour:?}");
    }
}

fn refresh_with_a_failed_first_page(flavour: Flavour, total: usize) -> (FakeJira, CoreHarness) {
    let (fake, harness) = if total > RUN {
        two_thousand(flavour)
    } else {
        let fake = flavour.world(total);
        let harness = opened_first_run(flavour, &fake);
        (fake, harness)
    };
    fake.fail_next(flavour.call(), status(500));
    harness.send(Intent::Refresh);
    harness.settle_until(|_| board_sync(&harness) == Some(Indicator::RefreshFailed));
    harness.settle();
    (fake, harness)
}

#[test]
fn a_refresh_whose_first_page_fails_keeps_the_rows_and_counts_and_says_so_in_the_end_and_the_top_bar()
 {
    for flavour in FLAVOURS {
        for (total, shown) in [(2_300, 2 * RUN), (12, 12)] {
            let cut = total > RUN;
            let fake = flavour.world(total);
            let harness = if cut {
                two_thousand_on(flavour, &fake)
            } else {
                opened_first_run(flavour, &fake)
            };
            let before = drawn_columns(&harness);
            fake.fail_next(flavour.call(), status(500));

            harness.send(Intent::Refresh);
            harness.settle_until(|_| board_sync(&harness) == Some(Indicator::RefreshFailed));
            harness.settle();

            let label = format!("{flavour:?} {total}");
            assert_eq!(drawn_columns(&harness), before, "{label}");
            assert_eq!(
                column_counts(&harness),
                flavour.counts(shown, cut),
                "{label}"
            );
            assert_eq!(toolbar(&harness), Some(tally(shown, cut)), "{label}");
            assert_eq!(end_of(&harness), Some(failed(shown)), "{label}");
            assert_eq!(
                board_sync(&harness),
                Some(Indicator::RefreshFailed),
                "{label}"
            );
        }
    }
}

fn two_thousand_on(flavour: Flavour, fake: &FakeJira) -> CoreHarness {
    let harness = opened_first_run(flavour, fake);
    load_more(&harness);
    reach(&harness, Some(more(2 * RUN)));
    harness
}

#[test]
fn try_again_after_a_failed_refresh_asks_the_first_page_alone_and_clears_the_failure_when_it_lands()
{
    for flavour in FLAVOURS {
        let (fake, harness) = refresh_with_a_failed_first_page(flavour, 2_300);
        let before = drawn_columns(&harness);
        fake.clear_requests();
        let page = fake.hold_section_page(flavour.section(), 1);

        load_more(&harness);
        await_sent(&harness, flavour.call(), 1);

        assert_eq!(sent_calls(&fake), [flavour.call()], "{flavour:?}");
        assert_eq!(requests_to(&fake, flavour.call())[0].token, None);
        assert_eq!(drawn_columns(&harness), before, "{flavour:?}");
        assert_eq!(
            end_of(&harness),
            Some(ListEnd::More {
                line: copy::page_failed_line(2 * RUN),
                name: copy::LOADING.to_owned(),
                busy: true,
            }),
            "{flavour:?}"
        );
        page.release();
        reach(&harness, Some(more(RUN)));

        assert_eq!(numbers(&harness), flavour.expected(RUN), "{flavour:?}");
        assert_ne!(
            board_sync(&harness),
            Some(Indicator::RefreshFailed),
            "{flavour:?}"
        );
    }
}

#[test]
fn a_refresh_that_finds_another_active_sprint_keeps_the_old_cards_until_its_first_page_lands() {
    let (fake, _mix) = scenario::sprint_mix_world();
    let harness = board_open(&fake, "CASE");
    let kept = (drawn_columns(&harness), board_line(&harness));
    assert!(kept.1.as_deref().unwrap().contains("Sprint 14"));
    scenario::start_second_sprint(&fake);
    let page = fake.hold_section_page(FakeSection::Sprint(15), 1);
    let sent = count(&harness, Call::SprintIssues);

    harness.send(Intent::Refresh);
    await_sent(&harness, Call::SprintIssues, sent + 2);

    assert_eq!((drawn_columns(&harness), board_line(&harness)), kept);
    assert_eq!(board_sync(&harness), Some(Indicator::Refreshing));
    page.release();
    updated(&harness);
    assert!(board_line(&harness).unwrap().contains("Sprint 15"));
    assert_ne!(drawn_columns(&harness), kept.0);
}

#[test]
fn a_refresh_whose_board_list_fails_keeps_the_cards_under_the_failure_message() {
    for flavour in FLAVOURS {
        let fake = flavour.world(2_300);
        let harness = two_thousand_on(flavour, &fake);
        fake.fail_next(Call::Boards, status(500));

        harness.send(Intent::Refresh);
        harness.settle_until(|_| banner(&harness).is_some());
        harness.settle();

        assert_eq!(
            banner(&harness).as_deref(),
            Some("Jira answered with 500 Internal Server Error"),
            "{flavour:?}"
        );
        assert_eq!(
            board_sync(&harness),
            Some(Indicator::RefreshFailed),
            "{flavour:?}"
        );
        assert!(!card_keys(&harness).is_empty(), "{flavour:?}");
        assert_eq!(column_names(&harness), flavour.columns(), "{flavour:?}");
    }
}

enum Leave {
    Issues,
    Project,
    Board,
}

fn other_board(fake: &FakeJira, flavour: Flavour) -> String {
    let id = match flavour {
        Flavour::Kanban => 2,
        Flavour::Scrum => 1,
    };
    let first = fake.with_world(|world| world.board_def(id)).unwrap();
    let other = BoardDef::new(7, "Other board", "scrum", &[("To Do", &["10001"])]);
    scenario::set_boards(fake, flavour.project(), vec![first, other]);
    format!("{} board", flavour.project())
}

#[test]
fn a_press_left_for_another_view_board_or_project_sends_no_further_page_and_a_return_reads_the_first_again()
 {
    for flavour in FLAVOURS {
        for leave in [Leave::Issues, Leave::Project, Leave::Board] {
            let fake = flavour.world(2_300);
            let name = other_board(&fake, flavour);
            let harness = two_press(flavour, &fake);
            let page = fake.hold_section_page(flavour.section(), 12);
            load_more(&harness);
            await_sent(&harness, flavour.call(), 12);

            match leave {
                Leave::Issues => harness.send(Intent::ShowView {
                    view: ViewKind::Issues,
                }),
                Leave::Project => support::select_project(&harness, "OPS"),
                Leave::Board => {
                    harness.send(Intent::Board(BoardIntent::OpenPicker));
                    choose_board(&harness, "Other board");
                }
            }
            page.release();
            harness.settle();

            let label = format!("{flavour:?} {}", leave_name(&leave));
            assert_eq!(asked(&fake, 13), 0, "{label}");
            let first = fake.hold_section_page(flavour.section(), 1);
            match leave {
                Leave::Issues => show_board(&harness),
                Leave::Project => support::select_project(&harness, flavour.project()),
                Leave::Board => {
                    harness.send(Intent::Board(BoardIntent::OpenPicker));
                    choose_board(&harness, &name);
                }
            }
            harness.settle_until(|_| flavour.pages(&fake) > 12 && board_card_count(&harness) > 0);

            assert_eq!(numbers(&harness), flavour.expected(RUN + PAGE), "{label}");
            first.release();
            reach(&harness, Some(more(RUN)));
            assert_eq!(numbers(&harness), flavour.expected(RUN), "{label}");
            assert_eq!(asked(&fake, 13), 0, "{label}");
        }
    }
}

fn leave_name(leave: &Leave) -> &'static str {
    match leave {
        Leave::Issues => "Issues",
        Leave::Project => "project",
        Leave::Board => "board",
    }
}

fn board_card_count(harness: &CoreHarness) -> usize {
    match board_view(harness).content {
        BoardContent::Columns { columns, .. } => {
            columns.iter().map(|column| column.cards.len()).sum()
        }
        _ => 0,
    }
}

fn two_press(flavour: Flavour, fake: &FakeJira) -> CoreHarness {
    let harness = opened_first_run(flavour, fake);
    assert_eq!(end_of(&harness), Some(more(RUN)));
    harness
}

#[test]
fn a_press_left_by_signing_out_sends_no_further_page_and_draws_none() {
    for flavour in FLAVOURS {
        let (fake, harness, page) = pressing_page_twelve(flavour);

        harness.send(Intent::SignOut);
        page.release();
        harness.settle();

        assert!(
            matches!(harness.snapshot().screen, Screen::SignIn(_)),
            "{flavour:?}"
        );
        assert_eq!(asked(&fake, 13), 0, "{flavour:?}");
    }
}

#[test]
fn a_press_goes_on_while_the_manager_reads_the_backlog_tab() {
    for flavour in FLAVOURS {
        let (fake, harness, page) = pressing_page_twelve(flavour);

        harness.send(show_tab(BoardTab::Backlog));
        page.release();
        harness.settle_until(|_| asked(&fake, 20) == 1);
        harness.settle();

        assert_eq!(asked(&fake, 20), 1, "{flavour:?}");
        assert_eq!(asked(&fake, 21), 0, "{flavour:?}");
    }
}

#[test]
fn a_rate_limited_page_of_a_press_waits_and_asks_again_with_no_failed_end() {
    for flavour in FLAVOURS {
        let (fake, harness) = cut_off(flavour, 2_300);
        fake.fail_next(flavour.call(), support::rate_limited(Some(1)));

        load_more(&harness);
        harness.settle();

        assert_eq!(end_of(&harness), Some(pressed(RUN)), "{flavour:?}");
        assert_eq!(asked(&fake, 11), 1, "{flavour:?}");
        harness.advance(support::just_under(std::time::Duration::from_secs(1)));
        assert_eq!(asked(&fake, 11), 1, "{flavour:?}");
        harness.advance(support::MILLI * 2);
        reach(&harness, Some(more(2 * RUN)));

        assert_eq!(asked(&fake, 11), 2, "{flavour:?}");
        assert_eq!(numbers(&harness), flavour.expected(2 * RUN), "{flavour:?}");
    }
}

#[test]
fn a_revoked_session_inside_a_press_signs_out_with_no_failed_end() {
    for flavour in FLAVOURS {
        let (fake, harness) = cut_off(flavour, 2_300);
        fake.refuse_next(flavour.call(), 401);

        load_more(&harness);

        support::signed_out_quietly(&harness);
        assert_eq!(asked(&fake, 12), 0, "{flavour:?}");
    }
}

#[test]
fn a_later_400_on_the_board_list_is_a_failed_page_and_reads_no_filter() {
    for flavour in FLAVOURS {
        let (fake, harness) = cut_off(flavour, 2_300);
        fake.clear_requests();
        fake.fail_next(flavour.call(), status(400));

        load_more(&harness);
        reach(&harness, Some(failed(RUN)));

        assert_eq!(sent_calls(&fake), [flavour.call()], "{flavour:?}");
        assert_eq!(numbers(&harness), flavour.expected(RUN), "{flavour:?}");
    }
}
