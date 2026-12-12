use jira_api::{IssueRow, JiraError, Status, parse_jira_time};

use crate::copy;
use crate::jql::ListQuery;
use std::collections::{HashMap, HashSet};

use crate::state::issue_list::{IssueList, PriorityOrder};

pub const RUN_PAGES: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    First,
    More,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Running {
        run: Run,
        token: Option<String>,
        left: u32,
    },
    Halted {
        run: Run,
        token: Option<String>,
        left: u32,
    },
    PageFailed {
        run: Run,
        token: Option<String>,
        left: u32,
        line: String,
    },
    FailedEmpty {
        line: String,
    },
    CutOff {
        token: String,
    },
    Whole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountState {
    None,
    Counting,
    About(u64),
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Page {
        generation: u64,
        token: Option<String>,
    },
    Count {
        generation: u64,
    },
}

pub type PageAnswer = Result<(Vec<IssueRow>, Option<String>), JiraError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Departure {
    status_id: String,
    at: Option<i64>,
}

impl Departure {
    #[must_use]
    pub fn new(status: &Status, at: Option<i64>) -> Self {
        Self {
            status_id: status.id.clone(),
            at,
        }
    }

    fn current(&self, row: &IssueRow) -> bool {
        row.fields.status.id == self.status_id
            || self
                .at
                .zip(parse_jira_time(&row.fields.updated))
                .is_some_and(|(moved, changed)| changed > moved)
    }
}

#[derive(Debug, Clone)]
pub struct PagedList {
    pub query: ListQuery,
    pub generation: u64,
    pub rows: IssueList,
    pub phase: Phase,
    pub count: CountState,
    pub narrowed: bool,
    pub sent: u64,
    pub by_chip: bool,
    ended_cut: bool,
    local: HashSet<String>,
    departed: HashMap<String, Departure>,
    stamps: HashMap<String, i64>,
}

impl PagedList {
    #[must_use]
    pub fn start(query: ListQuery, generation: u64) -> (Self, Vec<Ask>) {
        let list = Self {
            query,
            generation,
            rows: IssueList::default(),
            phase: Phase::Running {
                run: Run::First,
                token: None,
                left: RUN_PAGES,
            },
            count: CountState::None,
            narrowed: false,
            sent: generation,
            by_chip: false,
            ended_cut: false,
            local: HashSet::new(),
            departed: HashMap::new(),
            stamps: HashMap::new(),
        };
        let asks = vec![list.page(None)];
        (list, asks)
    }

    #[must_use]
    pub fn empty(query: ListQuery, generation: u64) -> Self {
        Self {
            query,
            generation,
            rows: IssueList::default(),
            phase: Phase::Whole,
            count: CountState::None,
            narrowed: false,
            sent: generation,
            by_chip: false,
            ended_cut: false,
            local: HashSet::new(),
            departed: HashMap::new(),
            stamps: HashMap::new(),
        }
    }

    fn page(&self, token: Option<String>) -> Ask {
        Ask::Page {
            generation: self.generation,
            token,
        }
    }

    pub fn on_page(&mut self, token_asked: Option<&str>, answer: PageAnswer) -> Vec<Ask> {
        let Phase::Running { run, token, left } = &self.phase else {
            return Vec::new();
        };
        if token.as_deref() != token_asked {
            return Vec::new();
        }
        let (run, token, left) = (*run, token.clone(), *left);
        let (rows, next) = match answer {
            Ok(page) => page,
            Err(error) => {
                let line = copy::issues_failure_line(&error);
                if self.rows.is_empty() {
                    self.phase = Phase::FailedEmpty { line };
                    return Vec::new();
                }
                self.phase = Phase::PageFailed {
                    run,
                    token,
                    left,
                    line,
                };
                return self.cut().into_iter().collect();
            }
        };
        for row in rows {
            if let Some(departure) = self.departed.get(&row.key) {
                if !departure.current(&row) {
                    continue;
                }
                self.departed.remove(&row.key);
            }
            if self.local.remove(&row.key) {
                self.rows.remove(&row.key);
                self.stamps.remove(&row.key);
            }
            let key = row.key.clone();
            let stamp = parse_jira_time(&row.fields.updated);
            if self.rows.keep(row) {
                match stamp {
                    Some(stamp) => self.stamps.insert(key, stamp),
                    None => self.stamps.remove(&key),
                };
            }
        }
        let left = left.saturating_sub(1);
        match next {
            None => {
                self.phase = Phase::Whole;
                Vec::new()
            }
            Some(next) if left == 0 => {
                self.phase = Phase::CutOff { token: next };
                self.cut().into_iter().collect()
            }
            Some(next) => {
                self.phase = Phase::Running {
                    run,
                    token: Some(next.clone()),
                    left,
                };
                vec![self.page(Some(next))]
            }
        }
    }

    pub fn take_local(&mut self, row: IssueRow, stamp: Option<i64>, order: &PriorityOrder) -> bool {
        if matches!(self.phase, Phase::FailedEmpty { .. }) {
            return false;
        }
        let key = row.key.clone();
        self.returned(&key);
        if !self.rows.place(row, order) {
            return false;
        }
        match stamp {
            Some(stamp) => self.stamps.insert(key.clone(), stamp),
            None => self.stamps.remove(&key),
        };
        self.local.insert(key);
        if let CountState::About(count) = self.count {
            self.count = CountState::About(count + 1);
        }
        true
    }

    pub fn returned(&mut self, key: &str) {
        self.departed.remove(key);
    }

    pub fn listed(&self) -> impl Iterator<Item = &IssueRow> {
        self.rows
            .rows()
            .iter()
            .filter(|row| !self.local.contains(&row.key))
    }

    pub fn settle_local(&mut self, order: &PriorityOrder) {
        let placed: Vec<String> = self
            .rows
            .rows()
            .iter()
            .filter(|row| self.local.contains(&row.key))
            .map(|row| row.key.clone())
            .collect();
        let lifted: Vec<IssueRow> = placed
            .iter()
            .filter_map(|key| self.rows.remove(key))
            .collect();
        for row in lifted.into_iter().rev() {
            self.rows.place(row, order);
        }
    }

    pub fn drop_local(
        &mut self,
        key: &str,
        departure: &Departure,
    ) -> Option<(IssueRow, Option<i64>)> {
        self.departed.insert(key.to_owned(), departure.clone());
        self.local.remove(key);
        let stamp = self.stamps.remove(key);
        let row = self.rows.remove(key)?;
        if let CountState::About(count) = self.count {
            self.count = CountState::About(count.saturating_sub(1));
        }
        Some((row, stamp))
    }

    pub fn listed_stamped(&self) -> impl Iterator<Item = (&IssueRow, Option<i64>)> {
        self.listed()
            .map(|row| (row, self.stamps.get(&row.key).copied()))
    }

    pub fn on_count(&mut self, answer: Result<u64, JiraError>) {
        if matches!(self.count, CountState::About(_)) {
            return;
        }
        self.count = answer.map_or(CountState::Unavailable, CountState::About);
    }

    pub fn load_more(&mut self) -> Vec<Ask> {
        let Phase::CutOff { token } = &self.phase else {
            return Vec::new();
        };
        let token = token.clone();
        self.phase = Phase::Running {
            run: Run::More,
            token: Some(token.clone()),
            left: RUN_PAGES,
        };
        let mut asks = vec![self.page(Some(token))];
        asks.extend(self.recount());
        asks
    }

    fn recount(&mut self) -> Option<Ask> {
        if self.count != CountState::Unavailable {
            return None;
        }
        self.count = CountState::Counting;
        Some(Ask::Count {
            generation: self.generation,
        })
    }

    pub fn try_again_page(&mut self) -> Vec<Ask> {
        let Phase::PageFailed {
            run, token, left, ..
        } = &self.phase
        else {
            return Vec::new();
        };
        let (run, token, left) = (*run, token.clone(), *left);
        let mut asks = self.run_from(run, token, left);
        asks.extend(self.recount());
        asks
    }

    pub fn restamp(&mut self, generation: u64) {
        self.generation = generation;
        if self.count == CountState::Counting {
            self.count = CountState::None;
        }
    }

    fn cut(&mut self) -> Option<Ask> {
        self.ended_cut = true;
        self.count_owed()
    }

    pub fn settle_halted(&mut self) -> Vec<Ask> {
        let mut asks = match &self.phase {
            Phase::Halted {
                token: Some(token), ..
            } => {
                self.phase = Phase::CutOff {
                    token: token.clone(),
                };
                self.ended_cut = true;
                Vec::new()
            }
            Phase::Halted {
                run,
                token: None,
                left,
            } => {
                let (run, left) = (*run, *left);
                self.run_from(run, None, left)
            }
            _ => Vec::new(),
        };
        asks.extend(self.count_owed());
        asks
    }

    pub fn count_owed(&mut self) -> Option<Ask> {
        let more = matches!(
            self.phase,
            Phase::CutOff { .. } | Phase::PageFailed { .. } | Phase::Halted { token: Some(_), .. }
        );
        if !more || self.arriving() || self.count != CountState::None || !self.query.counts() {
            return None;
        }
        self.count = CountState::Counting;
        Some(Ask::Count {
            generation: self.generation,
        })
    }

    fn run_from(&mut self, run: Run, token: Option<String>, left: u32) -> Vec<Ask> {
        self.phase = Phase::Running {
            run,
            token: token.clone(),
            left,
        };
        vec![self.page(token)]
    }

    pub fn halt(&mut self) {
        if let Phase::Running { run, token, left } = &self.phase {
            self.phase = Phase::Halted {
                run: *run,
                token: token.clone(),
                left: *left,
            };
        }
    }

    pub fn fail_halted(&mut self, line: &str) {
        let Phase::Halted { run, token, left } = &self.phase else {
            return;
        };
        if self.rows.is_empty() {
            self.phase = Phase::FailedEmpty {
                line: line.to_owned(),
            };
            return;
        }
        self.phase = Phase::PageFailed {
            run: *run,
            token: token.clone(),
            left: *left,
            line: line.to_owned(),
        };
        self.ended_cut = true;
    }

    pub fn resume_halted(&mut self, line: &str) {
        let Phase::Halted { token, .. } = &self.phase else {
            return;
        };
        self.phase = match token.clone() {
            Some(token) if !self.rows.is_empty() => Phase::CutOff { token },
            _ if self.rows.is_empty() => Phase::FailedEmpty {
                line: line.to_owned(),
            },
            _ => Phase::Whole,
        };
        self.ended_cut |= matches!(self.phase, Phase::CutOff { .. });
    }

    #[must_use]
    pub fn in_first_run(&self) -> bool {
        matches!(
            self.phase,
            Phase::Running {
                run: Run::First,
                ..
            } | Phase::Halted {
                run: Run::First,
                ..
            }
        )
    }

    #[must_use]
    pub fn arriving(&self) -> bool {
        self.in_first_run() && !self.ended_cut && !self.narrowed
    }

    #[must_use]
    pub fn is_whole(&self) -> bool {
        self.phase == Phase::Whole
    }

    #[must_use]
    pub fn header(&self) -> Header {
        if self.is_whole() {
            return Header::Exact(self.rows.len());
        }
        let failed = matches!(self.phase, Phase::FailedEmpty { .. });
        if !self.query.counts() && !failed {
            return Header::Shown(self.rows.len());
        }
        match self.count {
            CountState::None | CountState::Counting if failed => Header::Unavailable,
            CountState::None | CountState::Counting => Header::Counting,
            CountState::About(count) => Header::About(count),
            CountState::Unavailable => Header::Unavailable,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Header {
    Exact(usize),
    Shown(usize),
    Counting,
    About(u64),
    Unavailable,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::{to_do_rows as rows, token_of};

    fn query() -> ListQuery {
        ListQuery::of(
            crate::state::groups::GroupKind::ToDo,
            "ACME",
            &["1".to_owned()],
            None,
            "",
        )
    }

    fn page(from: usize, to: usize, next: Option<&str>) -> PageAnswer {
        let rows = rows(from, to);
        if rows.is_empty() {
            return Err(JiraError::status(500, Vec::new()));
        }
        Ok((rows, next.map(str::to_owned)))
    }

    fn started() -> PagedList {
        PagedList::start(query(), 7).0
    }

    fn run_to_cut_off(list: &mut PagedList) {
        run_pages(list, 0, None);
    }

    fn run_pages(list: &mut PagedList, first: usize, mut token: Option<String>) {
        for n in first..first + 10 {
            let next = format!("t{}", n + 1);
            let asks = list.on_page(token.as_deref(), page(n * 100, n * 100 + 100, Some(&next)));
            token = token_of(&asks);
        }
    }

    #[test]
    fn a_restamped_halted_list_with_an_answered_count_settles_without_asking() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));
        list.on_count(Ok(3_980));
        list.halt();
        list.restamp(9);

        let asks = list.settle_halted();

        assert_eq!(asks, Vec::new());
        assert_eq!(list.generation, 9);
        assert_eq!(
            list.phase,
            Phase::CutOff {
                token: "t1".to_owned()
            }
        );
        assert_eq!(list.header(), Header::About(3_980));
    }

    #[test]
    fn a_count_the_restamp_retired_is_asked_again_under_the_new_generation() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));
        list.halt();
        list.restamp(9);
        assert_eq!(list.header(), Header::Counting);

        let asks = list.settle_halted();

        assert_eq!(asks, vec![Ask::Count { generation: 9 }]);
    }

    #[test]
    fn starting_asks_page_one_without_a_token() {
        let (_, asks) = PagedList::start(query(), 7);

        assert_eq!(
            asks,
            [Ask::Page {
                generation: 7,
                token: None
            }]
        );
    }

    #[test]
    fn a_first_page_with_a_token_asks_the_next_page_and_no_count() {
        let mut list = started();

        let asks = list.on_page(None, page(0, 100, Some("t1")));

        assert_eq!(
            asks,
            [Ask::Page {
                generation: 7,
                token: Some("t1".to_owned())
            }]
        );
        assert_eq!(list.header(), Header::Counting);
        assert!(list.arriving());
    }

    #[test]
    fn a_run_that_leaves_a_token_after_its_tenth_page_asks_one_count() {
        let mut list = started();
        let mut token = None::<String>;
        let mut counts = Vec::new();

        for n in 0..10 {
            let next = format!("t{}", n + 1);
            let asks = list.on_page(token.as_deref(), page(n * 100, n * 100 + 100, Some(&next)));
            counts.extend(
                asks.iter()
                    .filter(|ask| matches!(ask, Ask::Count { .. }))
                    .map(|_| n),
            );
            token = Some(next);
        }

        assert_eq!(counts, [9]);
        assert!(!list.arriving());
    }

    #[test]
    fn a_run_that_ends_with_no_token_asks_no_count() {
        let mut list = started();
        let first = list.on_page(None, page(0, 100, Some("t1")));

        let second = list.on_page(Some("t1"), page(100, 150, None));

        assert!(
            !first
                .iter()
                .chain(&second)
                .any(|ask| matches!(ask, Ask::Count { .. }))
        );
        assert!(!list.arriving());
        assert_eq!(list.header(), Header::Exact(150));
    }

    #[test]
    fn a_failed_later_page_ends_the_run_with_a_token_and_asks_its_count() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));

        let asks = list.on_page(Some("t1"), Err(JiraError::status(500, Vec::new())));

        assert_eq!(asks, [Ask::Count { generation: 7 }]);
        assert!(!list.arriving());
        list.try_again_page();
        assert!(!list.arriving());
    }

    #[test]
    fn an_arriving_list_that_is_halted_owes_no_count() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));
        list.halt();

        assert!(list.arriving());
        assert_eq!(list.count_owed(), None);
    }

    #[test]
    fn a_filter_answers_run_is_never_arriving_and_owes_its_count_when_halted() {
        let mut list = started();
        list.narrowed = true;
        list.on_page(None, page(0, 100, Some("t1")));
        list.halt();

        assert!(!list.arriving());
        assert_eq!(list.count_owed(), Some(Ask::Count { generation: 7 }));
    }

    #[test]
    fn a_list_of_unknown_types_reads_its_shown_rows_and_never_asks_a_count() {
        let unknown = ListQuery::of(crate::state::groups::GroupKind::ToDo, "ACME", &[], None, "");
        let (mut list, _) = PagedList::start(unknown, 7);

        let first = list.on_page(None, page(0, 100, Some("t1")));
        assert_eq!(list.header(), Header::Shown(100));
        assert_eq!(token_of(&first).as_deref(), Some("t1"));
        run_pages(&mut list, 1, token_of(&first));
        let counted = first.iter().any(|ask| matches!(ask, Ask::Count { .. }));
        let more = list.load_more();

        assert!(!counted);
        assert!(!more.iter().any(|ask| matches!(ask, Ask::Count { .. })));
        assert_eq!(list.count, CountState::None);
        assert_eq!(list.header(), Header::Shown(1_000));
    }

    #[test]
    fn a_first_page_without_a_token_is_whole_at_once_and_asks_no_count() {
        let mut list = started();

        let asks = list.on_page(None, page(0, 37, None));

        assert_eq!(asks, Vec::<Ask>::new());
        assert_eq!(list.header(), Header::Exact(37));
    }

    #[test]
    fn the_tenth_page_with_a_token_ends_cut_off_at_a_thousand_rows() {
        let mut list = started();

        run_to_cut_off(&mut list);

        assert_eq!(
            list.phase,
            Phase::CutOff {
                token: "t10".to_owned()
            }
        );
        assert_eq!(list.rows.len(), 1000);
    }

    #[test]
    fn a_count_answer_turns_counting_into_about() {
        let mut list = started();
        run_to_cut_off(&mut list);

        list.on_count(Ok(3980));

        assert_eq!(list.header(), Header::About(3980));
    }

    #[test]
    fn a_count_answered_after_the_list_became_whole_leaves_an_exact_header() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));
        list.on_page(Some("t1"), page(100, 150, None));

        list.on_count(Ok(400));

        assert_eq!(list.header(), Header::Exact(150));
    }

    #[test]
    fn load_more_asks_ten_pages_from_the_kept_token() {
        let mut list = started();
        run_to_cut_off(&mut list);

        let asks = list.load_more();

        assert_eq!(token_of(&asks).as_deref(), Some("t10"));
        assert_eq!(
            list.phase,
            Phase::Running {
                run: Run::More,
                token: Some("t10".to_owned()),
                left: RUN_PAGES
            }
        );
    }

    #[test]
    fn a_failed_later_page_keeps_the_rows_and_try_again_asks_it_again() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));

        list.on_page(Some("t1"), Err(JiraError::status(500, Vec::new())));

        assert!(matches!(list.phase, Phase::PageFailed { left: 9, .. }));
        assert_eq!(list.rows.len(), 100);
        assert_eq!(token_of(&list.try_again_page()).as_deref(), Some("t1"));
    }

    #[test]
    fn a_failed_first_page_with_no_rows_is_failed_empty() {
        let mut list = started();

        list.on_page(None, Err(JiraError::status(500, Vec::new())));

        assert!(matches!(list.phase, Phase::FailedEmpty { .. }));
    }

    #[test]
    fn a_page_asked_with_another_token_is_ignored() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));

        let asks = list.on_page(Some("old"), page(500, 600, None));

        assert_eq!(asks, Vec::<Ask>::new());
        assert_eq!(list.rows.len(), 100);
    }

    #[test]
    fn a_halted_list_drops_its_pages_and_resumes_cut_off_at_the_token_not_yet_landed() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));
        list.halt();

        let dropped = list.on_page(Some("t1"), page(100, 200, Some("t2")));

        assert_eq!(dropped, Vec::<Ask>::new());
        list.resume_halted("x");

        assert_eq!(
            list.phase,
            Phase::CutOff {
                token: "t1".to_owned()
            }
        );
    }

    #[test]
    fn a_halted_list_with_no_rows_resumes_in_its_failure_state() {
        let mut list = started();
        list.halt();

        list.resume_halted("Stopped");

        assert_eq!(
            list.phase,
            Phase::FailedEmpty {
                line: "Stopped".to_owned()
            }
        );
    }

    #[test]
    fn a_failed_first_load_reads_count_unavailable_not_a_number() {
        let mut list = started();

        list.on_page(None, Err(JiraError::status(500, Vec::new())));

        assert_eq!(list.header(), Header::Unavailable);
    }

    #[test]
    fn every_load_more_after_a_failed_count_counts_again() {
        let mut list = started();
        run_to_cut_off(&mut list);
        for first in [10, 20] {
            list.on_count(Err(JiraError::status(500, Vec::new())));
            assert_eq!(list.header(), Header::Unavailable);

            let asks = list.load_more();

            assert!(asks.contains(&Ask::Count { generation: 7 }));
            assert_eq!(list.header(), Header::Counting);
            run_pages(&mut list, first, token_of(&asks));
        }
    }

    #[test]
    fn a_count_in_flight_is_not_asked_again_by_load_more() {
        let mut list = started();
        run_to_cut_off(&mut list);

        let asks = list.load_more();

        assert!(!asks.contains(&Ask::Count { generation: 7 }));
        assert_eq!(list.header(), Header::Counting);
    }

    #[test]
    fn a_repeated_key_is_kept_once_at_its_first_place() {
        let mut list = started();
        list.on_page(None, page(0, 3, Some("t1")));

        list.on_page(Some("t1"), page(2, 5, None));

        assert_eq!(list.rows.len(), 5);
    }
}
