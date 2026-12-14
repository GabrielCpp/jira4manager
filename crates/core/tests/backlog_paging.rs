#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use j4m_core::Intent;
use j4m_core::copy::{self, ListPlace};
use j4m_core::snapshot::{
    Added, BoardIntent, BoardTab, Indicator, ListEnd, ListId, RowView, Screen, SectionKey,
    SectionView, ViewKind,
};
use j4m_core::test_support::{
    CoreHarness, Extent, backlog_loaded, backlog_open, backlog_sections, backlog_view,
    board_loaded, board_open, board_sync, choose_board, kanban_backlog, show_backlog, show_tab,
    tab_label, toggle_of,
};
use jira_api::JiraError;
use jira_api::local_jira::{BacklogFault, Call, FakeJira, FakeSection, Held, Recorded};
use jira_api::scenario::{apply, fault_backlog, sprint_state};
use serde_json::json;
use support::backlog::{intent, mix_sections, mix_world, move_to, toggle, two_board_world};
use support::{count, rate_limited, requests_to, select_project, sign_in_view, type_id};

const PRESS: usize = 1_000;
const PAGE: usize = 100;
const SPRINT_14: Target = Target::Sprint(14);
const SPRINT_15: Target = Target::Sprint(15);
const SPRINT_16: Target = Target::Sprint(16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Sprint(u64),
    Backlog,
    Kanban,
}

impl Target {
    fn project(self) -> &'static str {
        if self == Self::Kanban {
            "CASE1"
        } else {
            "CASE"
        }
    }

    fn name(self) -> String {
        match self {
            Self::Sprint(id) => format!("Sprint {id}"),
            Self::Backlog | Self::Kanban => "Backlog".to_owned(),
        }
    }

    fn fill(self, count: usize) -> String {
        format!("large-section={}:{}:{count}", self.project(), self.name())
    }

    fn fault(self, page: usize) -> String {
        format!(
            "section-page-fail={}:{}:{page}",
            self.project(),
            self.name()
        )
    }

    fn section(self) -> FakeSection {
        match self {
            Self::Sprint(id) => FakeSection::Sprint(u32::try_from(id).unwrap()),
            Self::Backlog => FakeSection::Backlog(1),
            Self::Kanban => FakeSection::Backlog(2),
        }
    }

    fn call(self) -> Call {
        match self {
            Self::Sprint(_) => Call::SprintIssues,
            Self::Backlog | Self::Kanban => Call::BoardBacklog,
        }
    }

    fn id(self) -> String {
        match self.section() {
            FakeSection::Sprint(id) | FakeSection::Backlog(id) | FakeSection::Cards(id) => {
                id.to_string()
            }
        }
    }

    fn key(self) -> SectionKey {
        match self {
            Self::Sprint(id) => SectionKey::Sprint(id),
            Self::Backlog | Self::Kanban => SectionKey::Backlog,
        }
    }

    fn list(self) -> ListId {
        match self {
            Self::Kanban => ListId::KanbanBacklog,
            other => ListId::Section(other.key()),
        }
    }

    fn place(self) -> ListPlace<'static> {
        match self {
            Self::Sprint(14) => ListPlace::Sprint("Sprint 14"),
            Self::Sprint(15) => ListPlace::Sprint("Sprint 15"),
            Self::Sprint(16) => ListPlace::Sprint("Sprint 16"),
            Self::Sprint(_) => panic!("no place for this sprint"),
            Self::Backlog | Self::Kanban => ListPlace::Backlog,
        }
    }

    fn summary(self, number: usize) -> String {
        format!("{} issue {number}", self.name())
    }

    fn view(self, harness: &CoreHarness) -> SectionView {
        let name = self.name();
        backlog_sections(harness)
            .into_iter()
            .find(|section| section.name == name)
            .unwrap_or_else(|| panic!("no section {name}"))
    }

    fn rows(self, harness: &CoreHarness) -> Vec<RowView> {
        match self {
            Self::Kanban => kanban_backlog(harness).rows,
            other => other.view(harness).rows,
        }
    }

    fn end(self, harness: &CoreHarness) -> Option<ListEnd> {
        let end = match self {
            Self::Kanban => kanban_backlog(harness).end,
            other => other.view(harness).end,
        };
        end.map(|held| {
            assert_eq!(held.list, self.list());
            held.end
        })
    }

    fn added(self, harness: &CoreHarness) -> Option<Added> {
        match self {
            Self::Kanban => kanban_backlog(harness).added,
            other => other.view(harness).added,
        }
    }

    fn view_exists(self, harness: &CoreHarness) -> bool {
        let name = self.name();
        backlog_sections(harness)
            .iter()
            .any(|section| section.name == name)
    }

    fn head(self, harness: &CoreHarness) -> String {
        self.view(harness).count_text
    }

    fn press(self, harness: &CoreHarness) {
        harness.send(Intent::LoadMore { list: self.list() });
    }

    fn more(self, rows: usize) -> ListEnd {
        ListEnd::More {
            line: copy::cut_off_line(rows),
            name: copy::load_more_in(self.place(), rows),
            busy: false,
        }
    }

    fn failed(self, rows: usize) -> ListEnd {
        ListEnd::PageFailed {
            line: copy::page_failed_line(rows),
            name: copy::try_again_in(self.place(), rows),
        }
    }

    fn hold(self, fake: &FakeJira, page: u32) -> Held {
        fake.hold_section_page(self.section(), page)
    }

    fn asked(self, fake: &FakeJira) -> Vec<Recorded> {
        requests_to(fake, self.call())
            .into_iter()
            .filter(|request| request.target == self.id())
            .collect()
    }

    fn key_of(self, harness: &CoreHarness, number: usize) -> String {
        let summary = self.summary(number);
        self.rows(harness)
            .into_iter()
            .find(|row| row.summary == summary)
            .unwrap_or_else(|| panic!("no row {summary}"))
            .key
    }

    fn await_end(self, harness: &CoreHarness, end: impl Into<Option<ListEnd>>) {
        let end = end.into();
        harness.settle_until(|_| self.end(harness) == end);
        harness.settle();
        assert_eq!(self.end(harness), end, "{self:?}");
    }

    fn await_head(self, harness: &CoreHarness, head: &str) {
        harness.settle_until(|_| self.head(harness) == head);
        harness.settle();
        assert_eq!(self.head(harness), head, "{self:?}");
    }
}

fn busy(line: String) -> ListEnd {
    ListEnd::More {
        line,
        name: copy::LOADING.to_owned(),
        busy: true,
    }
}

fn plus(rows: usize) -> String {
    copy::issues_counted(rows, true)
}

fn world(settings: &[String]) -> FakeJira {
    let fake = FakeJira::mockup_world();
    for setting in settings {
        apply(&fake, setting).unwrap();
    }
    fake
}

fn opened(project: Target, settings: &[String]) -> (FakeJira, CoreHarness) {
    let fake = world(settings);
    let harness = backlog_open(&fake, project.project());
    fake.clear_requests();
    (fake, harness)
}

fn toolbar(harness: &CoreHarness) -> Option<String> {
    backlog_view(harness).bar.and_then(|bar| bar.count)
}

fn tab_of(count: usize, extent: Extent) -> String {
    copy::backlog_tab_label(Some(&copy::tab_tally(count, extent)))
}

fn category_sum(section: &SectionView, cut: bool) -> usize {
    section
        .counts
        .iter()
        .map(|held| {
            let text = held.count.replace(',', "");
            let number = if cut {
                text.strip_suffix('+')
                    .unwrap_or_else(|| panic!("{} reads {} with no plus", section.name, text))
            } else {
                text.as_str()
            };
            number.parse::<usize>().unwrap()
        })
        .sum()
}

fn summaries_of(rows: &[RowView]) -> Vec<String> {
    rows.iter().map(|row| row.summary.clone()).collect()
}

fn numbered(target: Target, numbers: impl IntoIterator<Item = usize>) -> Vec<String> {
    numbers
        .into_iter()
        .map(|number| target.summary(number))
        .collect()
}

fn epics_among(fake: &FakeJira, summaries: &[String]) {
    fake.with_world(|world| {
        for issue in &mut world.issues {
            if summaries.contains(&issue.summary) {
                "Epic".clone_into(&mut issue.issue_type);
            }
        }
    });
}

fn release(held: impl IntoIterator<Item = Held>) {
    for page in held {
        page.release();
    }
}

#[test]
fn only_the_cut_off_section_ends_and_carries_a_plus() {
    let settings = [
        SPRINT_14.fill(2300),
        SPRINT_16.fill(12),
        Target::Backlog.fill(30),
    ];

    let (_, harness) = opened(SPRINT_14, &settings);

    let cut = SPRINT_14.view(&harness);
    assert_eq!(cut.rows.len(), PRESS);
    assert_eq!(cut.count_text, plus(PRESS));
    assert_eq!(category_sum(&cut, true), PRESS);
    assert_eq!(SPRINT_14.end(&harness), Some(SPRINT_14.more(PRESS)));
    for (target, rows) in [(SPRINT_16, 12), (Target::Backlog, 30)] {
        let whole = target.view(&harness);
        assert_eq!(whole.rows.len(), rows, "{target:?}");
        assert_eq!(whole.count_text, copy::exact_issues(rows), "{target:?}");
        assert_eq!(category_sum(&whole, false), rows, "{target:?}");
        assert_eq!(target.end(&harness), None, "{target:?}");
    }
    assert_eq!(SPRINT_15.end(&harness), None);
    assert_eq!(tab_label(&harness), Some(tab_of(30, Extent::Whole)));
    assert_eq!(tab_label(&harness).as_deref(), Some("Backlog, 30"));
}

#[test]
fn the_toolbar_adds_every_section_and_reads_a_dash_until_one_has_a_row() {
    let settings = [
        SPRINT_14.fill(2300),
        SPRINT_15.fill(0),
        SPRINT_16.fill(12),
        Target::Backlog.fill(30),
    ];
    let fake = world(&settings);
    let harness = board_open(&fake, "CASE");
    let pages = [
        SPRINT_14.hold(&fake, 1),
        SPRINT_15.hold(&fake, 1),
        SPRINT_16.hold(&fake, 1),
    ];
    let backlog = Target::Backlog.hold(&fake, 1);

    show_backlog(&harness);
    harness.settle();

    assert_eq!(toolbar(&harness).as_deref(), Some(copy::NO_COUNT));
    release(pages);
    harness.settle_until(|_| SPRINT_16.rows(&harness).len() == 12);
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(PRESS)));
    harness.send(toggle_of(SPRINT_16.key()));
    assert_eq!(toolbar(&harness), Some(plus(PRESS + 12)));
    backlog.release();
    backlog_loaded(&harness);
    assert_eq!(toolbar(&harness), Some(plus(PRESS + 12 + 30)));
}

#[test]
fn the_toolbar_of_whole_sections_is_the_exact_sum() {
    let (fake, mix, harness) = support::backlog::opened();
    let rows: usize = mix_sections(&mix).iter().map(|(_, keys)| keys.len()).sum();

    assert_eq!(toolbar(&harness), Some(copy::exact_issues(rows)));
    assert_eq!(fake.requests(), vec![]);
}

#[test]
fn a_fold_hides_the_end_and_stops_nothing() {
    let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300)]);
    let page = SPRINT_14.hold(&fake, 12);
    SPRINT_14.press(&harness);
    SPRINT_14.await_head(&harness, &plus(PRESS + PAGE));

    harness.send(toggle_of(SPRINT_14.key()));

    let folded = SPRINT_14.view(&harness);
    assert_eq!(
        (folded.expanded, folded.rows.len(), folded.end),
        (false, 0, None)
    );
    assert_eq!(folded.count_text, plus(PRESS + PAGE));
    page.release();
    SPRINT_14.await_head(&harness, &plus(2 * PRESS));
    let folded = SPRINT_14.view(&harness);
    assert_eq!(category_sum(&folded, true), 2 * PRESS);
    assert_eq!((folded.rows.len(), folded.end), (0, None));

    harness.send(toggle_of(SPRINT_14.key()));

    assert_eq!(SPRINT_14.rows(&harness).len(), 2 * PRESS);
    assert_eq!(SPRINT_14.end(&harness), Some(SPRINT_14.more(2 * PRESS)));
}

#[test]
fn a_kanban_list_reads_to_its_end_by_the_list_or_by_the_fallback_search() {
    for (total, refused) in [(2_100, false), (1_300, true)] {
        let mut settings = vec![Target::Kanban.fill(total)];
        if refused {
            settings.push("backlog-400=CASE1 board".to_owned());
        }
        let fake = world(&settings);
        let harness = backlog_open(&fake, "CASE1");
        let mut ends = vec![Target::Kanban.end(&harness)];

        while ends.last().unwrap().is_some() {
            Target::Kanban.press(&harness);
            harness.settle_until(|_| Target::Kanban.end(&harness) != *ends.last().unwrap());
            harness.settle();
            ends.push(Target::Kanban.end(&harness));
        }

        let expected: Vec<_> = (1..total.div_ceil(PRESS))
            .map(|press| press * PRESS)
            .map(|rows| Some(Target::Kanban.more(rows)))
            .chain([None])
            .collect();
        assert_eq!(ends, expected, "{total}");
        assert_eq!(Target::Kanban.rows(&harness).len(), total, "{total}");
        assert_eq!(
            tab_label(&harness),
            Some(tab_of(total, Extent::Whole)),
            "{total}"
        );
        assert_eq!(
            count(&harness, Call::Filter),
            usize::from(refused),
            "{total}"
        );
        let search = requests_to(&fake, Call::Search);
        assert_eq!(search.is_empty(), !refused, "{total}");
        if refused {
            assert_eq!(search[0].token, None);
            assert_eq!(search.len(), total.div_ceil(PAGE));
            assert_eq!(count(&harness, Call::BoardBacklog), 1);
        }
    }
}

#[test]
fn a_dropped_epic_takes_no_place_in_the_thousand_a_run_reads() {
    let fake = world(&[SPRINT_14.fill(2300)]);
    let epics = numbered(SPRINT_14, (0..17).map(|at| 10 + 50 * at));
    epics_among(&fake, &epics);

    let harness = backlog_open(&fake, "CASE");

    let shown = summaries_of(&SPRINT_14.rows(&harness));
    let kept = PRESS + PAGE - epics.len();
    assert_eq!(shown.len(), kept);
    assert_eq!(SPRINT_14.end(&harness), Some(SPRINT_14.more(kept)));
    assert!(shown.iter().all(|summary| !epics.contains(summary)));
    assert_eq!(shown.last(), Some(&SPRINT_14.summary(PRESS + PAGE)));
    assert_eq!(SPRINT_14.asked(&fake).len(), PRESS / PAGE + 1);
}

fn selected(harness: &CoreHarness) -> Vec<String> {
    let mut keys = backlog_view(harness)
        .selection
        .map(|held| held.keys)
        .unwrap_or_default();
    keys.sort();
    keys
}

fn sorted(mut keys: Vec<String>) -> Vec<String> {
    keys.sort();
    keys
}

fn choose_destination(harness: &CoreHarness, to: SectionKey) {
    intent(harness, BoardIntent::OpenSelectionMenu { by_key: true });
    while !backlog_view(harness)
        .menu
        .unwrap()
        .items
        .iter()
        .any(|item| item.highlighted && item.to == to)
    {
        intent(harness, BoardIntent::StepMoveMenu { down: true });
    }
    intent(harness, BoardIntent::ChooseMoveHighlight);
}

#[test]
fn sections_load_side_by_side_and_a_key_two_sections_answer_stays_in_the_first() {
    let (fake, mix) = mix_world();
    let harness = board_open(&fake, "CASE");
    let sprint = SPRINT_14.hold(&fake, 1);
    let backlog = Target::Backlog.hold(&fake, 1);

    show_backlog(&harness);
    harness.settle_until(|_| SPRINT_15.rows(&harness).len() == 2);

    assert_eq!(SPRINT_14.end(&harness), Some(ListEnd::Loading));
    assert_eq!(Target::Backlog.end(&harness), Some(ListEnd::Loading));
    let moved = mix.keys[5].clone();
    fake.with_world(|world| world.move_to_backlog(&json!({ "issues": [moved] })))
        .unwrap();
    backlog.release();
    harness.settle_until(|_| Target::Backlog.end(&harness).is_none());
    harness.settle();
    assert_eq!(SPRINT_14.end(&harness), Some(ListEnd::Loading));
    sprint.release();
    backlog_loaded(&harness);

    let drawn: Vec<_> = backlog_sections(&harness)
        .into_iter()
        .map(|section| (section.name, summaries_of(&section.rows).len()))
        .collect();
    assert_eq!(
        drawn,
        mix_sections(&mix)
            .into_iter()
            .map(|(name, keys)| (name, keys.len()))
            .collect::<Vec<_>>()
    );
    let keys: Vec<_> = backlog_sections(&harness)
        .into_iter()
        .flat_map(|section| section.rows)
        .map(|row| row.key)
        .collect();
    assert_eq!(keys.iter().filter(|key| **key == moved).count(), 1);
    assert!(SPRINT_15.rows(&harness).iter().any(|row| row.key == moved));
    assert_eq!(Target::Backlog.head(&harness), copy::exact_issues(1));
}

#[test]
fn a_sprint_keeps_a_key_the_backlog_landed_first() {
    let (fake, mix) = mix_world();
    let harness = board_open(&fake, "CASE");
    let sprint = SPRINT_14.hold(&fake, 1);
    let key = mix.keys[6].clone();

    show_backlog(&harness);
    harness.settle_until(|_| Target::Backlog.rows(&harness).len() == 1);
    assert_eq!(SPRINT_14.end(&harness), Some(ListEnd::Loading));
    fake.with_world(|world| world.move_to_sprint("14", &json!({ "issues": [key] })))
        .unwrap();
    sprint.release();
    backlog_loaded(&harness);

    let drawn = support::backlog::drawn(&harness);
    let held: Vec<_> = drawn
        .iter()
        .filter(|(_, keys)| keys.contains(&key))
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(held, ["Sprint 14"]);
    assert_eq!(Target::Backlog.rows(&harness), Vec::new());
    assert_eq!(SPRINT_14.head(&harness), copy::exact_issues(6));
    assert_eq!(Target::Backlog.head(&harness), copy::exact_issues(0));
}

#[test]
fn a_reread_leaves_a_key_jira_moved_to_a_later_section_in_that_section() {
    let (fake, harness, moved) = cut_off_pair();
    let key = SPRINT_14.key_of(&harness, 2);
    fake.with_world(|world| world.move_to_sprint("15", &json!({ "issues": [key] })))
        .unwrap();
    let first = SPRINT_14.hold(&fake, 1);

    move_to(&harness, &moved, SectionKey::Sprint(15));
    harness.settle_until(|_| SPRINT_15.rows(&harness).iter().any(|row| row.key == key));
    first.release();
    harness.settle();

    assert!(SPRINT_15.rows(&harness).iter().any(|row| row.key == key));
    assert!(SPRINT_14.rows(&harness).iter().all(|row| row.key != key));
    assert_eq!(SPRINT_15.rows(&harness).len(), PRESS + 1);
}

fn two_cut_off() -> (FakeJira, CoreHarness) {
    opened(
        SPRINT_14,
        &[SPRINT_14.fill(2300), Target::Backlog.fill(2100)],
    )
}

#[test]
fn a_press_loads_its_own_list_ignores_a_second_press_and_leaves_the_other_list_free() {
    let (fake, harness) = two_cut_off();
    let page = SPRINT_14.hold(&fake, 12);

    SPRINT_14.press(&harness);
    SPRINT_14.await_head(&harness, &plus(PRESS + PAGE));

    assert_eq!(
        SPRINT_14.end(&harness),
        Some(busy(copy::cut_off_line(PRESS)))
    );
    let asked = SPRINT_14.asked(&fake).len();
    SPRINT_14.press(&harness);
    assert_eq!(SPRINT_14.asked(&fake).len(), asked);
    Target::Backlog.press(&harness);
    Target::Backlog.await_end(&harness, Some(Target::Backlog.more(2 * PRESS)));
    assert_eq!(
        SPRINT_14.end(&harness),
        Some(busy(copy::cut_off_line(PRESS)))
    );
    page.release();
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(2 * PRESS)));
    assert_eq!(SPRINT_14.asked(&fake).len(), PRESS / PAGE);
}

#[test]
fn a_press_settles_a_thousand_kept_rows_further_with_the_dropped_ones_left_out() {
    let fake = world(&[SPRINT_14.fill(2300)]);
    let epics = numbered(SPRINT_14, (0..17).map(|at| 1_010 + 50 * at));
    epics_among(&fake, &epics);
    let harness = backlog_open(&fake, "CASE");
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(PRESS)));

    SPRINT_14.press(&harness);

    let kept = 2 * PRESS + PAGE - epics.len();
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(kept)));
    let shown = summaries_of(&SPRINT_14.rows(&harness));
    assert_eq!(shown.len(), kept);
    assert!(shown.iter().all(|summary| !epics.contains(summary)));
    assert_eq!(shown.last(), Some(&SPRINT_14.summary(2 * PRESS + PAGE)));
    assert_eq!(SPRINT_14.head(&harness), plus(kept));
}

#[test]
fn the_last_page_ends_the_list_and_names_the_first_row_the_press_added() {
    for (target, total) in [
        (Target::Backlog, 2_000),
        (Target::Backlog, 1_300),
        (Target::Kanban, 2_000),
        (Target::Kanban, 1_300),
    ] {
        let (_, harness) = opened(target, &[target.fill(total)]);
        assert_eq!(target.added(&harness), None, "{target:?} {total}");

        target.press(&harness);
        target.await_end(&harness, None);

        let rows = target.rows(&harness);
        assert_eq!(rows.len(), total, "{target:?} {total}");
        assert_eq!(
            target.added(&harness),
            Some(Added {
                list: target.list(),
                key: rows[PRESS].key.clone()
            }),
            "{target:?} {total}"
        );
        assert_eq!(rows[PRESS].summary, target.summary(PRESS + 1));
        assert_eq!(tab_label(&harness), Some(tab_of(total, Extent::Whole)));
        if target == Target::Backlog {
            assert_eq!(target.head(&harness), copy::exact_issues(total));
            assert_eq!(category_sum(&target.view(&harness), false), total);
        }
    }
}

#[test]
fn a_selection_survives_the_pages_of_its_section_and_still_moves() {
    for route in ["bar", "menu", "drag"] {
        let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300)]);
        let keys = [SPRINT_14.key_of(&harness, 1), SPRINT_14.key_of(&harness, 5)];
        let page = SPRINT_14.hold(&fake, 12);
        toggle(&harness, &keys[0]);
        toggle(&harness, &keys[1]);
        SPRINT_14.press(&harness);
        SPRINT_14.await_head(&harness, &plus(PRESS + PAGE));

        page.release();
        SPRINT_14.await_end(&harness, Some(SPRINT_14.more(2 * PRESS)));

        assert_eq!(selected(&harness), sorted(keys.to_vec()), "{route}");
        let held = backlog_view(&harness).selection.unwrap();
        assert_eq!(held.text, copy::selected_count(2), "{route}");
        let to = SectionKey::Sprint(15);
        match route {
            "bar" => intent(&harness, BoardIntent::MoveSelection { to }),
            "menu" => choose_destination(&harness, to),
            _ => move_to(&harness, &keys[0], to),
        }
        harness.settle();

        assert_eq!(count(&harness, Call::MoveToSprint), 1, "{route}");
        let landed: Vec<_> = SPRINT_15
            .rows(&harness)
            .into_iter()
            .map(|row| row.key)
            .collect();
        assert!(keys.iter().all(|key| landed.contains(key)), "{route}");
        let left: Vec<_> = SPRINT_14
            .rows(&harness)
            .into_iter()
            .map(|row| row.key)
            .collect();
        assert!(keys.iter().all(|key| !left.contains(key)), "{route}");
    }
}

fn cut_off_pair() -> (FakeJira, CoreHarness, String) {
    let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300), SPRINT_15.fill(1300)]);
    let key = SPRINT_14.key_of(&harness, 1);
    (fake, harness, key)
}

fn assert_pair(harness: &CoreHarness, from: usize, to: usize, rereading: bool) {
    let end = |target: Target, rows: usize| {
        if rereading {
            busy(copy::cut_off_line(rows))
        } else {
            target.more(rows)
        }
    };
    assert_eq!(SPRINT_14.end(harness), Some(end(SPRINT_14, from)));
    assert_eq!(SPRINT_15.end(harness), Some(end(SPRINT_15, to)));
    assert_eq!(SPRINT_14.head(harness), plus(from));
    assert_eq!(SPRINT_15.head(harness), plus(to));
    assert_eq!(SPRINT_14.rows(harness).len(), from);
    assert_eq!(SPRINT_15.rows(harness).len(), to);
}

fn moved_and_reread() -> (FakeJira, CoreHarness, String) {
    let (fake, harness, key) = cut_off_pair();
    let rereads = [SPRINT_14.hold(&fake, 1), SPRINT_15.hold(&fake, 1)];
    move_to(&harness, &key, SectionKey::Sprint(15));
    harness.settle();
    fake.clear_requests();
    release(rereads);
    harness.settle();
    (fake, harness, key)
}

#[test]
fn a_moved_row_changes_each_count_by_one_at_once_after_the_answer_and_after_the_rereads() {
    let (fake, harness, key) = cut_off_pair();
    assert_pair(&harness, PRESS, PRESS, false);
    let answer = fake.hold(Call::MoveToSprint);
    let rereads = [SPRINT_14.hold(&fake, 1), SPRINT_15.hold(&fake, 1)];

    move_to(&harness, &key, SectionKey::Sprint(15));
    harness.settle();

    assert_pair(&harness, PRESS - 1, PRESS + 1, false);
    fake.clear_requests();
    answer.release();
    harness.settle();
    assert_pair(&harness, PRESS - 1, PRESS + 1, true);
    release(rereads);
    harness.settle();

    assert_pair(&harness, PRESS - 1, PRESS + 1, false);
    assert_eq!(SPRINT_14.asked(&fake).len(), PRESS / PAGE);
    assert_eq!(SPRINT_15.asked(&fake).len(), PRESS / PAGE + 1);
}

#[test]
fn a_refused_move_gives_both_counts_back_one_thousand() {
    let (fake, harness, key) = cut_off_pair();
    fake.refuse_next(Call::MoveToSprint, 404);

    move_to(&harness, &key, SectionKey::Sprint(15));
    harness.settle();

    assert_pair(&harness, PRESS, PRESS, false);
    assert_eq!(SPRINT_14.rows(&harness)[0].key, key);
}

#[test]
fn a_press_after_a_reread_shows_the_waiting_rows_and_the_rest_each_once_in_rank_order() {
    let (fake, harness, key) = moved_and_reread();
    assert_pair(&harness, PRESS - 1, PRESS + 1, false);
    fake.clear_requests();

    SPRINT_15.press(&harness);
    SPRINT_15.await_end(&harness, None);

    let rows = SPRINT_15.rows(&harness);
    let mut expected = vec![SPRINT_14.summary(1)];
    expected.extend(numbered(SPRINT_15, 1..=1_300));
    assert_eq!(summaries_of(&rows), expected);
    assert_eq!(rows[0].key, key);
    assert_eq!(SPRINT_15.head(&harness), copy::exact_issues(1_301));
    assert_eq!(
        SPRINT_15.asked(&fake).len(),
        1_301usize.div_ceil(PAGE) - (PRESS + 1).div_ceil(PAGE)
    );
    assert!(
        SPRINT_15
            .asked(&fake)
            .iter()
            .all(|request| request.token.is_some())
    );
}

#[test]
fn a_reread_waits_for_a_press_and_a_failed_page_of_it_leaves_everything_as_it_was() {
    let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300)]);
    let idle = board_sync(&harness);
    let page = SPRINT_14.hold(&fake, 12);
    SPRINT_14.press(&harness);
    SPRINT_14.await_head(&harness, &plus(PRESS + PAGE));
    let key = SPRINT_14.key_of(&harness, 1);

    move_to(&harness, &key, SectionKey::Sprint(15));
    harness.settle();

    assert!(
        SPRINT_14
            .asked(&fake)
            .iter()
            .all(|request| request.token.is_some())
    );
    apply(&fake, &SPRINT_14.fault(2)).unwrap();
    let reread = SPRINT_14.hold(&fake, 1);
    page.release();
    harness.settle_until(|_| {
        SPRINT_14
            .asked(&fake)
            .iter()
            .any(|request| request.token.is_none())
    });
    harness.settle();
    let before = SPRINT_14.rows(&harness);
    assert_eq!(
        SPRINT_14.end(&harness),
        Some(busy(copy::cut_off_line(2 * PRESS - 1)))
    );

    reread.release();
    harness.settle();

    assert_eq!(SPRINT_14.rows(&harness), before);
    assert_eq!(SPRINT_14.head(&harness), plus(2 * PRESS - 1));
    assert_eq!(SPRINT_14.end(&harness), Some(SPRINT_14.more(2 * PRESS - 1)));
    assert_eq!(board_sync(&harness), idle);
    assert_ne!(idle, Some(Indicator::RefreshFailed));
    assert_eq!(backlog_view(&harness).banner, None);
    let firsts = SPRINT_14
        .asked(&fake)
        .iter()
        .filter(|request| request.token.is_none())
        .count();
    assert_eq!(firsts, 1);
}

#[test]
fn a_row_moved_into_a_list_with_no_page_shows_at_once_and_says_why_it_has_no_more() {
    for failed in [false, true] {
        let (fake, mix) = mix_world();
        if failed {
            apply(&fake, &SPRINT_15.fault(1)).unwrap();
        }
        let harness = board_open(&fake, "CASE");
        let page = (!failed).then(|| SPRINT_15.hold(&fake, 1));
        show_backlog(&harness);
        harness.settle_until(|_| Target::Backlog.end(&harness).is_none());
        harness.settle();
        let key = mix.keys[6].clone();

        move_to(&harness, &key, SectionKey::Sprint(15));
        harness.settle();

        let landed = SPRINT_15.rows(&harness);
        assert_eq!(landed.len(), 1, "{failed}");
        assert_eq!(landed[0].key, key, "{failed}");
        assert_eq!(SPRINT_15.head(&harness), plus(1), "{failed}");
        let end = if failed {
            SPRINT_15.failed(1)
        } else {
            ListEnd::Loading
        };
        assert_eq!(SPRINT_15.end(&harness), Some(end), "{failed}");
        release(page);
    }
}

#[test]
fn a_later_page_fails_in_its_own_list_and_the_others_and_the_moves_keep_working() {
    let settings = [
        Target::Backlog.fill(2100),
        SPRINT_15.fill(1300),
        SPRINT_15.fault(12),
    ];
    let (_, harness) = opened(SPRINT_14, &settings);

    SPRINT_15.press(&harness);

    SPRINT_15.await_end(&harness, Some(SPRINT_15.failed(PRESS + PAGE)));
    assert_eq!(SPRINT_15.head(&harness), plus(PRESS + PAGE));
    assert_eq!(SPRINT_15.rows(&harness).len(), PRESS + PAGE);
    Target::Backlog.press(&harness);
    Target::Backlog.await_end(&harness, Some(Target::Backlog.more(2 * PRESS)));
    let key = Target::Backlog.key_of(&harness, 1);
    move_to(&harness, &key, SectionKey::Sprint(15));
    harness.settle();
    assert_eq!(count(&harness, Call::MoveToSprint), 1);
    assert!(SPRINT_15.rows(&harness).iter().any(|row| row.key == key));
    assert!(SPRINT_15.head(&harness).ends_with("+ issues"));
}

fn fails_at_page_twelve(target: Target) -> (FakeJira, CoreHarness) {
    let (fake, harness) = opened(target, &[target.fill(1300), target.fault(12)]);
    target.press(&harness);
    target.await_end(&harness, Some(target.failed(PRESS + PAGE)));
    (fake, harness)
}

#[test]
fn try_again_asks_the_missing_page_with_the_same_token_and_a_second_failure_reads_the_same() {
    for target in [SPRINT_15, Target::Kanban] {
        let (fake, harness) = fails_at_page_twelve(target);
        apply(&fake, &target.fault(12)).unwrap();

        target.press(&harness);
        harness.settle();

        assert_eq!(
            target.end(&harness),
            Some(target.failed(PRESS + PAGE)),
            "{target:?}"
        );
        assert_eq!(target.rows(&harness).len(), PRESS + PAGE, "{target:?}");
        let page = target.hold(&fake, 12);

        target.press(&harness);
        harness.settle();

        assert_eq!(
            target.end(&harness),
            Some(busy(copy::cut_off_line(PRESS + PAGE))),
            "{target:?}"
        );
        page.release();
        target.await_end(&harness, None);
        assert_eq!(target.rows(&harness).len(), 1_300, "{target:?}");
        let tokens: Vec<_> = target
            .asked(&fake)
            .into_iter()
            .map(|request| request.token)
            .collect();
        assert_eq!(tokens.len(), 5, "{target:?}");
        assert!(tokens[1].is_some());
        assert_eq!(tokens[1], tokens[2], "{target:?}");
        assert_eq!(tokens[1], tokens[3], "{target:?}");
    }
}

#[test]
fn a_failed_first_page_of_one_section_reads_a_dash_and_leaves_the_others_and_the_toolbar() {
    let settings = [
        SPRINT_14.fill(2300),
        SPRINT_15.fill(48),
        Target::Backlog.fault(1),
    ];

    let (_, harness) = opened(SPRINT_14, &settings);

    let failed = Target::Backlog.view(&harness);
    assert_eq!(
        Target::Backlog.end(&harness),
        Some(Target::Backlog.failed(0))
    );
    assert_eq!(failed.count_text, copy::NO_COUNT);
    assert_eq!(
        failed
            .counts
            .iter()
            .map(|held| held.count.as_str())
            .collect::<Vec<_>>(),
        [copy::NO_COUNT; 3]
    );
    assert_eq!(failed.rows.len(), 0);
    assert_eq!(
        tab_label(&harness),
        Some(copy::backlog_tab_label(Some(copy::NO_COUNT)))
    );
    assert_eq!(SPRINT_14.end(&harness), Some(SPRINT_14.more(PRESS)));
    assert_eq!(SPRINT_15.rows(&harness).len(), 48);
    assert_eq!(SPRINT_15.end(&harness), None);
    assert_eq!(toolbar(&harness), Some(plus(PRESS + 48)));
}

#[test]
fn try_again_on_a_first_page_keeps_the_dashes_busy_with_no_line_and_then_shows_the_rows() {
    for target in [Target::Backlog, Target::Kanban] {
        let (fake, harness) = opened(target, &[target.fill(30), target.fault(1)]);
        assert_eq!(target.end(&harness), Some(target.failed(0)), "{target:?}");
        let page = target.hold(&fake, 1);

        target.press(&harness);
        harness.settle();

        assert_eq!(target.end(&harness), Some(ListEnd::Loading), "{target:?}");
        assert_eq!(target.rows(&harness).len(), 0, "{target:?}");
        assert_eq!(
            tab_label(&harness),
            Some(copy::backlog_tab_label(Some(copy::NO_COUNT)))
        );
        page.release();
        target.await_end(&harness, None);
        assert_eq!(target.rows(&harness).len(), 30, "{target:?}");
        assert_eq!(tab_label(&harness), Some(tab_of(30, Extent::Whole)));
    }
}

fn failure() -> JiraError {
    JiraError::status(500, Vec::new())
}

fn first_pages(fake: &FakeJira) -> Vec<Held> {
    [SPRINT_14, SPRINT_15, SPRINT_16, Target::Backlog]
        .map(|target| target.hold(fake, 1))
        .into()
}

fn pressed_to_two_thousand() -> (FakeJira, CoreHarness) {
    let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300), Target::Backlog.fill(30)]);
    SPRINT_14.press(&harness);
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(2 * PRESS)));
    (fake, harness)
}

fn filter_bugs_and_select(harness: &CoreHarness) -> [String; 3] {
    let id = type_id(backlog_view(harness).bar.unwrap().filters, "Bug");
    harness.send(Intent::ChooseType { id });
    let keys = [
        SPRINT_14.key_of(harness, 1),
        SPRINT_14.key_of(harness, 2 * PRESS / 2 + 501),
        Target::Backlog.key_of(harness, 1),
    ];
    for key in &keys {
        toggle(harness, key);
    }
    keys
}

fn bugs_up_to(fake: &FakeJira, target: Target, last: usize) -> Vec<String> {
    let prefix = format!("{} issue ", target.name());
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .filter(|issue| issue.issue_type == "Bug")
            .filter_map(|issue| {
                let number: usize = issue.summary.strip_prefix(&prefix)?.parse().ok()?;
                (number <= last).then(|| issue.summary.clone())
            })
            .collect()
    })
}

#[test]
fn a_refresh_keeps_rows_counts_filter_and_selection_until_each_first_page_lands() {
    let (fake, harness) = pressed_to_two_thousand();
    let keys = filter_bugs_and_select(&harness);
    let rows = SPRINT_14.rows(&harness);
    let head = SPRINT_14.head(&harness);
    let bar = backlog_view(&harness).bar.unwrap();
    let backlog = Target::Backlog.rows(&harness);
    assert_eq!(selected(&harness), sorted(keys.to_vec()));
    fake.clear_requests();
    let pages = first_pages(&fake);

    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(SPRINT_14.rows(&harness), rows);
    assert_eq!(SPRINT_14.head(&harness), head);
    let kept = backlog_view(&harness).bar.unwrap();
    assert_eq!((kept.filters, kept.count), (bar.filters, bar.count));
    assert_eq!(selected(&harness), sorted(keys.to_vec()));
    assert_eq!(
        SPRINT_14.end(&harness),
        Some(busy(copy::cut_off_line(2 * PRESS)))
    );
    assert_eq!(Target::Backlog.rows(&harness), backlog);
    assert_eq!(Target::Backlog.end(&harness), None);
    let asked = SPRINT_14.asked(&fake).len();
    SPRINT_14.press(&harness);
    assert_eq!(SPRINT_14.asked(&fake).len(), asked);
    release(pages);
}

#[test]
fn a_first_page_replaces_its_list_alone_and_drops_only_the_issues_no_list_draws() {
    let (fake, harness) = pressed_to_two_thousand();
    let keys = filter_bugs_and_select(&harness);
    let backlog = Target::Backlog.rows(&harness);
    let pages = first_pages(&fake);
    harness.send(Intent::Refresh);
    harness.settle();

    let [sprint, _, _, held] = <[Held; 4]>::try_from(pages).ok().unwrap();
    sprint.release();
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(PRESS)));

    assert_eq!(
        summaries_of(&SPRINT_14.rows(&harness)),
        bugs_up_to(&fake, SPRINT_14, PRESS)
    );
    assert_eq!(
        selected(&harness),
        sorted(vec![keys[0].clone(), keys[2].clone()])
    );
    assert_eq!(Target::Backlog.rows(&harness), backlog);
    held.release();
}

#[test]
fn a_page_of_the_old_chain_changes_nothing_once_a_refresh_restarted_the_list() {
    let (fake, harness) = pressed_to_two_thousand();
    let stale = SPRINT_14.hold(&fake, 22);
    SPRINT_14.press(&harness);
    SPRINT_14.await_head(&harness, &plus(2 * PRESS + PAGE));
    let pages = first_pages(&fake);
    harness.send(Intent::Refresh);
    harness.settle();
    let before = (SPRINT_14.rows(&harness), SPRINT_14.end(&harness));
    let asked = SPRINT_14.asked(&fake).len();

    stale.release();
    harness.settle();

    assert_eq!((SPRINT_14.rows(&harness), SPRINT_14.end(&harness)), before);
    assert_eq!(SPRINT_14.asked(&fake).len(), asked);
    release(pages);
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(PRESS)));
    assert_eq!(SPRINT_14.rows(&harness).len(), PRESS);
}

#[test]
fn a_refresh_whose_first_pages_fail_keeps_the_rows_and_says_so_until_try_again_lands() {
    let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300), SPRINT_16.fill(12)]);
    SPRINT_14.press(&harness);
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(2 * PRESS)));
    for target in ["14", "14", "16"] {
        fake.fail_next_on(Call::SprintIssues, target, failure());
    }

    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(SPRINT_14.rows(&harness).len(), 2 * PRESS);
    assert_eq!(SPRINT_14.head(&harness), plus(2 * PRESS));
    assert_eq!(SPRINT_14.end(&harness), Some(SPRINT_14.failed(2 * PRESS)));
    assert_eq!(SPRINT_16.head(&harness), copy::exact_issues(12));
    assert_eq!(SPRINT_16.rows(&harness).len(), 12);
    assert_eq!(SPRINT_16.end(&harness), Some(SPRINT_16.failed(12)));
    assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
    fake.clear_requests();
    let page = SPRINT_14.hold(&fake, 1);

    SPRINT_14.press(&harness);
    harness.settle();

    assert_eq!(
        SPRINT_14.end(&harness),
        Some(busy(copy::page_failed_line(2 * PRESS)))
    );
    assert_eq!(SPRINT_14.rows(&harness).len(), 2 * PRESS);
    let sent = fake.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (sent[0].call, sent[0].target.as_str()),
        (Call::SprintIssues, "14")
    );
    assert_eq!(sent[0].token, None);
    page.release();
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(PRESS)));
    assert_eq!(SPRINT_14.rows(&harness).len(), PRESS);
    assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
    SPRINT_16.press(&harness);
    SPRINT_16.await_end(&harness, None);
    assert_eq!(board_sync(&harness), Some(Indicator::Updated));
}

#[test]
fn a_filter_over_a_cut_off_section_keeps_the_plus_the_end_and_sends_nothing() {
    let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300), Target::Backlog.fill(0)]);
    let summaries = summaries_of(&SPRINT_14.rows(&harness));
    for (text, expected) in [
        (
            "issue 99",
            summaries.iter().filter(|s| s.contains("issue 99")).count(),
        ),
        ("no such issue", 0),
    ] {
        harness.send(Intent::SetFilterText {
            text: text.to_owned(),
        });

        let tally = copy::issue_tally(Some(expected), PRESS, Extent::Open);
        assert_eq!(SPRINT_14.head(&harness), tally, "{text}");
        assert_eq!(toolbar(&harness), Some(tally), "{text}");
        assert_eq!(SPRINT_14.rows(&harness).len(), expected, "{text}");
        assert_eq!(
            SPRINT_14.end(&harness),
            Some(SPRINT_14.more(PRESS)),
            "{text}"
        );
        assert_eq!(fake.requests(), vec![], "{text}");
    }
}

#[test]
fn a_later_400_on_a_kanban_page_is_a_failed_page_and_reads_no_filter() {
    let fake = world(&[Target::Kanban.fill(2100)]);
    fault_backlog(
        &fake,
        "CASE1 board",
        Some(BacklogFault {
            status: 400,
            after: PRESS / PAGE,
        }),
    )
    .unwrap();
    let harness = backlog_open(&fake, "CASE1");
    Target::Kanban.await_end(&harness, Some(Target::Kanban.more(PRESS)));

    Target::Kanban.press(&harness);
    Target::Kanban.await_end(&harness, Some(Target::Kanban.failed(PRESS)));

    assert_eq!(count(&harness, Call::Filter), 0);
    assert_eq!(count(&harness, Call::Search), 0);
    assert_eq!(count(&harness, Call::BoardBacklog), PRESS / PAGE + 1);
    assert_eq!(Target::Kanban.rows(&harness).len(), PRESS);
}

#[test]
fn one_refresh_restarts_the_lists_of_both_tabs_and_reads_the_sprints_once() {
    let (fake, _, harness) = support::backlog::opened();
    harness.send(show_tab(BoardTab::Board));
    board_loaded(&harness);
    fake.clear_requests();

    harness.send(Intent::Refresh);
    harness.settle_until(|_| board_sync(&harness) != Some(Indicator::Refreshing));
    harness.settle();

    let mut sprints: Vec<_> = requests_to(&fake, Call::SprintIssues)
        .into_iter()
        .map(|request| (request.target, request.token))
        .collect();
    sprints.sort();
    let first = |id: &str| (id.to_owned(), None);
    assert_eq!(
        sprints,
        [first("14"), first("14"), first("15"), first("16")]
    );
    assert_eq!(
        requests_to(&fake, Call::BoardBacklog)
            .into_iter()
            .map(|request| request.token)
            .collect::<Vec<_>>(),
        [None]
    );
    assert_eq!(count(&harness, Call::Sprints), 1);
}

#[test]
fn a_refresh_leaves_a_list_in_its_first_run_alone() {
    let (fake, _) = mix_world();
    let harness = board_open(&fake, "CASE");
    let page = Target::Backlog.hold(&fake, 1);
    show_backlog(&harness);
    harness.settle();
    assert_eq!(Target::Backlog.asked(&fake).len(), 1);

    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(Target::Backlog.asked(&fake).len(), 1);
    assert_eq!(Target::Backlog.end(&harness), Some(ListEnd::Loading));
    page.release();
    backlog_loaded(&harness);
    assert_eq!(Target::Backlog.asked(&fake).len(), 1);
}

#[test]
fn a_refresh_that_finds_other_sprints_keeps_the_sections_until_the_new_ones_replace_them() {
    let fake = world(&[SPRINT_16.fill(12)]);
    sprint_state(&fake, 16, "closed");
    let harness = backlog_open(&fake, "CASE");
    let names = |harness: &CoreHarness| -> Vec<String> {
        backlog_sections(harness)
            .into_iter()
            .map(|section| section.name)
            .collect()
    };
    assert_eq!(names(&harness), ["Sprint 14", "Sprint 15", "Backlog"]);
    sprint_state(&fake, 16, "future");
    sprint_state(&fake, 15, "closed");
    let heads = fake.hold(Call::Sprints);

    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(names(&harness), ["Sprint 14", "Sprint 15", "Backlog"]);
    heads.release();
    harness.settle_until(|_| SPRINT_16.view_exists(&harness));
    harness.settle();
    assert_eq!(names(&harness), ["Sprint 14", "Sprint 16", "Backlog"]);
    assert_eq!(SPRINT_16.rows(&harness).len(), 12);
    assert_eq!(SPRINT_16.end(&harness), None);
}

#[test]
fn a_refresh_whose_reads_fail_goes_on_with_the_lists_under_the_failure_message() {
    let (fake, harness) = pressed_to_two_thousand();
    fake.refuse_next(Call::Sprints, 500);

    harness.send(Intent::Refresh);
    harness.settle();

    assert_eq!(
        backlog_view(&harness).banner,
        Some(copy::issues_failure_line(&JiraError::status(
            500,
            Vec::new()
        )))
    );
    assert_eq!(board_sync(&harness), Some(Indicator::RefreshFailed));
    assert_eq!(SPRINT_14.end(&harness), Some(SPRINT_14.more(PRESS)));
    assert_eq!(SPRINT_14.rows(&harness).len(), PRESS);
}

#[derive(Debug, Clone, Copy)]
enum Leave {
    Issues,
    Pick,
    Project,
    SignOut,
}

fn leave(harness: &CoreHarness, how: Leave) {
    match how {
        Leave::Issues => harness.send(Intent::ShowView {
            view: ViewKind::Issues,
        }),
        Leave::Pick => {
            intent(harness, BoardIntent::OpenPicker);
            choose_board(harness, "Other board");
        }
        Leave::Project => select_project(harness, "OPS"),
        Leave::SignOut => harness.send(Intent::SignOut),
    }
}

fn come_back(harness: &CoreHarness, how: Leave) {
    match how {
        Leave::Issues => harness.send(Intent::ShowView {
            view: ViewKind::Board,
        }),
        Leave::Pick => {
            intent(harness, BoardIntent::OpenPicker);
            choose_board(harness, "CASE board");
        }
        Leave::Project => {
            select_project(harness, "CASE");
            harness.send(Intent::ShowView {
                view: ViewKind::Board,
            });
        }
        Leave::SignOut => unreachable!(),
    }
    show_backlog(harness);
}

#[test]
fn a_chain_the_manager_left_sends_no_page_draws_none_and_restarts_on_the_return() {
    for how in [Leave::Issues, Leave::Pick, Leave::Project, Leave::SignOut] {
        let (fake, _) = two_board_world();
        apply(&fake, &SPRINT_14.fill(2300)).unwrap();
        let harness = backlog_open(&fake, "CASE");
        let page = SPRINT_14.hold(&fake, 12);
        SPRINT_14.press(&harness);
        SPRINT_14.await_head(&harness, &plus(PRESS + PAGE));
        let asked = SPRINT_14.asked(&fake).len();

        leave(&harness, how);
        page.release();
        harness.settle();

        assert_eq!(SPRINT_14.asked(&fake).len(), asked, "{how:?}");
        if let Leave::SignOut = how {
            assert!(matches!(harness.snapshot().screen, Screen::SignIn(_)));
            continue;
        }
        let first = SPRINT_14.hold(&fake, 1);
        come_back(&harness, how);
        harness.settle();

        assert_eq!(SPRINT_14.rows(&harness).len(), PRESS + PAGE, "{how:?}");
        assert!(
            SPRINT_14
                .asked(&fake)
                .iter()
                .any(|request| request.token.is_none()),
            "{how:?}"
        );
        first.release();
        SPRINT_14.await_end(&harness, Some(SPRINT_14.more(PRESS)));
        assert_eq!(SPRINT_14.rows(&harness).len(), PRESS, "{how:?}");
    }
}

#[test]
fn a_tab_switch_stops_nothing_in_a_press() {
    let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300)]);
    let page = SPRINT_14.hold(&fake, 12);
    SPRINT_14.press(&harness);
    SPRINT_14.await_head(&harness, &plus(PRESS + PAGE));

    harness.send(show_tab(BoardTab::Board));
    page.release();
    harness.settle();

    assert_eq!(SPRINT_14.asked(&fake).len(), 2 * PRESS / PAGE);
}

#[test]
fn a_page_that_waits_out_a_429_shows_no_failed_end() {
    let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300)]);
    fake.fail_next_on(Call::SprintIssues, "14", rate_limited(Some(30)));

    SPRINT_14.press(&harness);
    harness.settle();

    assert_eq!(
        SPRINT_14.end(&harness),
        Some(busy(copy::cut_off_line(PRESS)))
    );
    harness.advance(Duration::from_secs(60));
    SPRINT_14.await_end(&harness, Some(SPRINT_14.more(2 * PRESS)));
}

#[test]
fn a_page_answering_401_inside_a_press_ends_the_session() {
    let (fake, harness) = opened(SPRINT_14, &[SPRINT_14.fill(2300)]);
    fake.refuse_next_on(Call::SprintIssues, "14", 401);

    SPRINT_14.press(&harness);
    harness.settle_until(|snapshot| matches!(snapshot.screen, Screen::SignIn(_)));

    assert_eq!(
        sign_in_view(&harness).error.as_deref(),
        Some(copy::TOKEN_STOPPED)
    );
}
