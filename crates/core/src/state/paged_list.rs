use jira_api::{IssueRow, JiraError, Status, parse_jira_time};

use crate::copy;
use crate::jql::ListQuery;
use std::collections::{HashMap, HashSet};

use crate::state::issue_list::{IssueList, PriorityOrder};

pub const RUN_PAGES: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Pages(u32),
    Rows(usize),
}

impl Reach {
    fn after_page(self, kept: usize) -> Self {
        match self {
            Self::Pages(pages) => Self::Pages(pages.saturating_sub(1)),
            Self::Rows(rows) => Self::Rows(rows.saturating_sub(kept)),
        }
    }

    fn credit(self) -> Self {
        match self {
            Self::Pages(pages) => Self::Pages(pages),
            Self::Rows(rows) => Self::Rows(rows + 1),
        }
    }

    fn after_rows(self, kept: usize) -> Self {
        match self {
            Self::Pages(pages) => Self::Pages(pages),
            Self::Rows(rows) => Self::Rows(rows.saturating_sub(kept)),
        }
    }

    fn spent(self) -> bool {
        matches!(self, Self::Pages(0) | Self::Rows(0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landing {
    OnFirstPage,
    OnSettling,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Running {
        token: Option<String>,
        left: Reach,
    },
    PageFailed {
        token: Option<String>,
        left: Reach,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub generation: u64,
    pub token: Option<String>,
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
pub struct PagedList<Q = ListQuery> {
    pub query: Q,
    pub generation: u64,
    pub rows: IssueList,
    pub phase: Phase,
    pub first_added: Option<String>,
    pub first_landed: bool,
    pub(crate) landing: Landing,
    run: Reach,
    first_run: bool,
    pressed: bool,
    joined: HashSet<String>,
    spill: Vec<IssueRow>,
    local: HashSet<String>,
    departed: HashMap<String, Departure>,
    stamps: HashMap<String, i64>,
}

impl<Q> PagedList<Q> {
    fn with(query: Q, generation: u64, run: Reach, phase: Phase) -> Self {
        Self {
            query,
            generation,
            rows: IssueList::default(),
            first_landed: phase == Phase::Whole,
            first_run: matches!(phase, Phase::Running { .. }),
            landing: Landing::OnFirstPage,
            run,
            pressed: false,
            joined: HashSet::new(),
            spill: Vec::new(),
            phase,
            first_added: None,
            local: HashSet::new(),
            departed: HashMap::new(),
            stamps: HashMap::new(),
        }
    }

    #[must_use]
    pub fn start(query: Q, generation: u64) -> (Self, Vec<Ask>) {
        let run = Reach::Pages(RUN_PAGES);
        Self::start_with(query, generation, run, run)
    }

    #[must_use]
    pub fn start_with(query: Q, generation: u64, run: Reach, left: Reach) -> (Self, Vec<Ask>) {
        let list = Self::with(query, generation, run, Phase::Running { token: None, left });
        let asks = vec![list.page(None)];
        (list, asks)
    }

    #[must_use]
    pub fn empty(query: Q, generation: u64) -> Self {
        Self::with(query, generation, Reach::Pages(RUN_PAGES), Phase::Whole)
    }

    fn page(&self, token: Option<String>) -> Ask {
        Ask {
            generation: self.generation,
            token,
        }
    }

    pub fn on_page(&mut self, token_asked: Option<&str>, answer: PageAnswer) -> Vec<Ask> {
        let asks = self.land_page(token_asked, answer);
        if !self.loading() {
            self.first_run = false;
        }
        asks
    }

    #[must_use]
    pub fn awaits(&self, token_asked: Option<&str>) -> bool {
        matches!(&self.phase, Phase::Running { token, .. } if token.as_deref() == token_asked)
    }

    fn land_page(&mut self, token_asked: Option<&str>, answer: PageAnswer) -> Vec<Ask> {
        let Phase::Running { token, left } = &self.phase else {
            return Vec::new();
        };
        if token.as_deref() != token_asked {
            return Vec::new();
        }
        let (token, left) = (token.clone(), *left);
        let (rows, next) = match answer {
            Ok(page) => page,
            Err(error) => {
                let line = copy::issues_failure_line(&error);
                self.phase = if self.rows.is_empty() || !self.first_landed {
                    Phase::FailedEmpty { line }
                } else {
                    Phase::PageFailed { token, left, line }
                };
                return Vec::new();
            }
        };
        if token_asked.is_none() {
            self.first_landed = true;
        }
        let mut kept = 0;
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
                kept += 1;
                self.note_added(&key);
                match stamp {
                    Some(stamp) => self.stamps.insert(key, stamp),
                    None => self.stamps.remove(&key),
                };
            }
        }
        let left = left.after_page(kept);
        match next {
            None => {
                self.phase = Phase::Whole;
                Vec::new()
            }
            Some(next) if left.spent() => {
                self.phase = Phase::CutOff { token: next };
                Vec::new()
            }
            Some(next) => {
                self.phase = Phase::Running {
                    token: Some(next.clone()),
                    left,
                };
                vec![self.page(Some(next))]
            }
        }
    }

    fn note_added(&mut self, key: &str) {
        if self.first_added.is_none() {
            self.first_added = Some(key.to_owned());
        }
        self.joined.insert(key.to_owned());
    }

    pub fn take_local(&mut self, row: IssueRow, stamp: Option<i64>, order: &PriorityOrder) -> bool {
        if self.failed_empty() {
            return false;
        }
        self.put_local(row, stamp, |rows, row| rows.place(row, order))
    }

    pub fn take_appended(&mut self, row: IssueRow, stamp: Option<i64>) -> bool {
        if self.failed_empty() {
            return false;
        }
        self.put_local(row, stamp, IssueList::keep)
    }

    pub fn take_placed(&mut self, row: IssueRow, stamp: Option<i64>) -> bool {
        self.put_local(row, stamp, IssueList::keep)
    }

    fn failed_empty(&self) -> bool {
        matches!(self.phase, Phase::FailedEmpty { .. })
    }

    fn put_local(
        &mut self,
        row: IssueRow,
        stamp: Option<i64>,
        put: impl FnOnce(&mut IssueList, IssueRow) -> bool,
    ) -> bool {
        let key = row.key.clone();
        self.returned(&key);
        if !put(&mut self.rows, row) {
            return false;
        }
        match stamp {
            Some(stamp) => self.stamps.insert(key.clone(), stamp),
            None => self.stamps.remove(&key),
        };
        self.local.insert(key);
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
        let stamp = self.stamps.get(key).copied();
        let row = self.remove_row(key)?;
        Some((row, stamp))
    }

    pub fn remove_row(&mut self, key: &str) -> Option<IssueRow> {
        self.local.remove(key);
        self.stamps.remove(key);
        self.joined.remove(key);
        self.spill.retain(|row| row.key != key);
        let removed = self.rows.remove(key);
        if self.first_added.as_deref() == Some(key) {
            self.first_added = self
                .rows
                .rows()
                .iter()
                .find(|row| self.joined.contains(&row.key))
                .map(|row| row.key.clone());
        }
        removed
    }

    pub fn yield_row(&mut self, key: &str) {
        let counted = self.joined.contains(key);
        if self.remove_row(key).is_some()
            && counted
            && let Phase::Running { left, .. } = &mut self.phase
        {
            *left = left.credit();
        }
    }

    pub fn listed_stamped(&self) -> impl Iterator<Item = (&IssueRow, Option<i64>)> {
        self.listed()
            .map(|row| (row, self.stamps.get(&row.key).copied()))
    }

    pub fn load_more(&mut self) -> Vec<Ask> {
        let Phase::CutOff { token } = &self.phase else {
            return Vec::new();
        };
        let token = token.clone();
        self.press();
        let mut left = self.run;
        for row in std::mem::take(&mut self.spill) {
            let (key, stamp) = (row.key.clone(), parse_jira_time(&row.fields.updated));
            if self.rows.keep(row) {
                left = left.after_rows(1);
                self.note_added(&key);
                if let Some(stamp) = stamp {
                    self.stamps.insert(key, stamp);
                }
            }
        }
        if left.spent() {
            self.phase = Phase::CutOff { token };
            return Vec::new();
        }
        self.run_from(Some(token), left)
    }

    pub fn try_again_page(&mut self) -> Vec<Ask> {
        let Phase::PageFailed { token, left, .. } = &self.phase else {
            return Vec::new();
        };
        let (token, left) = (token.clone(), *left);
        self.press();
        self.run_from(token, left)
    }

    pub fn retarget(&mut self, query: Q, generation: u64) -> Vec<Ask> {
        self.query = query;
        self.generation = generation;
        self.first_landed = false;
        self.run_from(None, self.run)
    }

    pub fn retry_first(&mut self) -> Vec<Ask> {
        if !self.failed_empty() {
            return Vec::new();
        }
        self.press();
        self.first_landed = false;
        self.run_from(None, self.run)
    }

    fn press(&mut self) {
        self.first_added = None;
        self.pressed = true;
        self.joined.clear();
    }

    pub fn hold_to(&mut self, count: usize) {
        if !matches!(self.phase, Phase::CutOff { .. }) || self.rows.len() <= count {
            return;
        }
        let tail: Vec<String> = self.rows.rows()[count..]
            .iter()
            .map(|row| row.key.clone())
            .collect();
        for key in tail {
            if let Some(row) = self.remove_row(&key) {
                self.spill.push(row);
            }
        }
    }

    pub fn restamp(&mut self, generation: u64) {
        self.generation = generation;
    }

    pub fn resume(&mut self) -> Vec<Ask> {
        match &self.phase {
            Phase::Running { token, .. } => vec![self.page(token.clone())],
            _ => Vec::new(),
        }
    }

    pub fn stop(&mut self) -> bool {
        let Phase::Running { token, .. } = &self.phase else {
            return true;
        };
        match token.clone() {
            Some(token) if !self.rows.is_empty() => {
                self.phase = Phase::CutOff { token };
                self.first_run = false;
                true
            }
            _ => false,
        }
    }

    fn run_from(&mut self, token: Option<String>, left: Reach) -> Vec<Ask> {
        self.phase = Phase::Running {
            token: token.clone(),
            left,
        };
        vec![self.page(token)]
    }

    #[must_use]
    pub fn loading(&self) -> bool {
        matches!(self.phase, Phase::Running { .. })
    }

    #[must_use]
    pub fn awaits_first_page(&self) -> bool {
        self.loading() && !self.first_landed
    }

    #[must_use]
    pub fn added(&self) -> Option<&str> {
        self.first_added.as_deref().filter(|_| self.pressed)
    }

    #[must_use]
    pub fn first_run(&self) -> bool {
        self.first_run
    }

    #[must_use]
    pub fn run(&self) -> Reach {
        self.run
    }

    #[must_use]
    pub fn goal(&self) -> Option<usize> {
        match &self.phase {
            Phase::Running {
                left: Reach::Rows(left),
                ..
            } => Some(self.rows.len() + left),
            _ => None,
        }
    }

    #[must_use]
    pub fn joined(&self, key: &str) -> bool {
        self.joined.contains(key)
    }

    #[must_use]
    pub fn is_whole(&self) -> bool {
        self.phase == Phase::Whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::groups::ListKind;
    use crate::test_rows::{to_do_rows as rows, token_of};

    fn query() -> ListQuery {
        ListQuery::of(
            ListKind::Open,
            "ACME",
            &["1".to_owned()],
            &crate::state::issue_filter::IssueFilter::default(),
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

    fn run_pages(list: &mut PagedList, first: usize, mut token: Option<String>) {
        for n in first..first + 10 {
            let next = format!("t{}", n + 1);
            let asks = list.on_page(token.as_deref(), page(n * 100, n * 100 + 100, Some(&next)));
            token = token_of(&asks);
        }
    }

    #[test]
    fn a_list_awaits_only_the_token_it_asked() {
        let mut list = started();

        assert!(list.awaits(None));
        assert!(!list.awaits(Some("t1")));

        let asks = list.on_page(None, page(0, 100, Some("t1")));

        assert_eq!(token_of(&asks).as_deref(), Some("t1"));
        assert!(list.awaits(Some("t1")));
        assert!(!list.awaits(None));
    }

    #[test]
    fn starting_asks_page_one_without_a_token() {
        let (list, asks) = PagedList::start(query(), 7);

        assert_eq!(
            asks,
            vec![Ask {
                generation: 7,
                token: None
            }]
        );
        assert!(list.loading());
        assert!(!list.first_landed);
    }

    #[test]
    fn a_first_page_with_a_token_asks_the_next_page() {
        let mut list = started();

        let asks = list.on_page(None, page(0, 100, Some("t1")));

        assert_eq!(token_of(&asks).as_deref(), Some("t1"));
        assert!(list.first_landed);
        assert_eq!(list.rows.len(), 100);
        assert_eq!(list.first_added.as_deref(), Some("ACME-0"));
    }

    #[test]
    fn a_first_page_without_a_token_is_whole_at_once() {
        let mut list = started();

        let asks = list.on_page(None, page(0, 3, None));

        assert_eq!(asks, Vec::<Ask>::new());
        assert!(list.is_whole());
    }

    #[test]
    fn the_tenth_page_with_a_token_ends_cut_off_at_a_thousand_rows() {
        let mut list = started();

        run_pages(&mut list, 0, None);

        assert_eq!(list.rows.len(), 1000);
        assert_eq!(
            list.phase,
            Phase::CutOff {
                token: "t10".to_owned()
            }
        );
    }

    #[test]
    fn load_more_asks_ten_pages_from_the_kept_token_and_notes_its_first_new_row() {
        let mut list = started();
        run_pages(&mut list, 0, None);

        let asks = list.load_more();

        assert_eq!(token_of(&asks).as_deref(), Some("t10"));
        assert_eq!(list.first_added, None);
        run_pages(&mut list, 10, token_of(&asks));
        assert_eq!(list.rows.len(), 2000);
        assert_eq!(list.first_added.as_deref(), Some("ACME-1000"));
    }

    #[test]
    fn a_failed_later_page_keeps_the_rows_and_try_again_asks_it_again() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));

        list.on_page(Some("t1"), Err(JiraError::status(500, Vec::new())));

        assert!(matches!(
            list.phase,
            Phase::PageFailed {
                left: Reach::Pages(9),
                ..
            }
        ));
        assert_eq!(list.rows.len(), 100);
        assert_eq!(token_of(&list.try_again_page()).as_deref(), Some("t1"));
        assert!(list.loading());
    }

    #[test]
    fn a_failed_first_page_with_no_rows_is_failed_empty() {
        let mut list = started();

        fail_first_page(&mut list);

        assert!(!list.first_landed);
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
    fn a_stopped_list_with_rows_is_cut_off_at_the_token_not_yet_landed() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));

        assert!(list.stop());
        let dropped = list.on_page(Some("t1"), page(100, 200, Some("t2")));

        assert_eq!(dropped, Vec::<Ask>::new());
        assert_eq!(
            list.phase,
            Phase::CutOff {
                token: "t1".to_owned()
            }
        );
    }

    #[test]
    fn a_stopped_list_with_no_rows_is_to_be_dropped() {
        let mut list = started();

        assert!(!list.stop());
    }

    #[test]
    fn a_resumed_running_list_asks_its_token_again_under_the_new_generation() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));
        list.restamp(9);

        let asks = list.resume();

        assert_eq!(
            asks,
            vec![Ask {
                generation: 9,
                token: Some("t1".to_owned())
            }]
        );
        assert_eq!(PagedList::empty(query(), 1).resume(), Vec::<Ask>::new());
    }

    #[test]
    fn a_repeated_key_is_kept_once_at_its_first_place() {
        let mut list = started();
        list.on_page(None, page(0, 3, Some("t1")));

        list.on_page(Some("t1"), page(2, 5, None));

        assert_eq!(list.rows.len(), 5);
    }

    #[test]
    fn a_failed_first_page_is_failed_empty_with_a_local_row_in_the_list() {
        let mut list = started();
        let local = rows(900, 901).remove(0);
        assert!(list.take_local(local, None, &PriorityOrder::default()));

        list.on_page(None, Err(JiraError::status(429, Vec::new())));

        assert!(matches!(list.phase, Phase::FailedEmpty { .. }));
    }

    #[test]
    fn try_again_notes_the_first_row_added_after_the_press() {
        let mut list = started();
        list.on_page(None, page(0, 100, Some("t1")));
        list.on_page(Some("t1"), Err(JiraError::status(500, Vec::new())));

        list.try_again_page();

        assert_eq!(list.first_added, None);
        list.on_page(Some("t1"), page(100, 200, None));
        assert_eq!(list.first_added.as_deref(), Some("ACME-100"));
    }

    #[test]
    fn the_first_run_ends_when_the_phase_first_leaves_running() {
        let mut list = started();
        assert!(list.first_run());

        list.on_page(None, page(0, 100, Some("t1")));
        assert!(list.first_run());
        run_pages(&mut list, 1, Some("t1".to_owned()));

        assert!(!list.first_run());
        list.load_more();
        assert!(!list.first_run());
    }

    #[test]
    fn a_failed_first_page_ends_the_first_run() {
        let mut list = started();

        list.on_page(None, Err(JiraError::status(500, Vec::new())));

        assert!(!list.first_run());
    }

    fn fail_first_page(list: &mut PagedList) {
        list.on_page(None, Err(JiraError::status(500, Vec::new())));
        assert!(matches!(list.phase, Phase::FailedEmpty { .. }));
    }

    fn rows_list(run: usize) -> PagedList {
        let reach = Reach::Rows(run);
        PagedList::start_with(query(), 7, reach, reach).0
    }

    fn page_of(list: &mut PagedList, at: usize, token: Option<&str>) -> Vec<Ask> {
        let next = format!("t{}", at + 1);
        list.on_page(token, page(at * 100, at * 100 + 100, Some(&next)))
    }

    fn rows_run_to_the_end(list: &mut PagedList, first: usize) -> usize {
        let mut token = list_token(list);
        let mut at = first;
        while list.loading() {
            token = token_of(&page_of(list, at, token.as_deref()));
            at += 1;
        }
        at - first
    }

    fn list_token(list: &PagedList) -> Option<String> {
        match &list.phase {
            Phase::Running { token, .. } => token.clone(),
            _ => None,
        }
    }

    #[test]
    fn a_rows_run_ends_at_the_page_that_reaches_its_count() {
        let mut list = rows_list(1000);

        let pages = rows_run_to_the_end(&mut list, 0);

        assert_eq!(pages, 10);
        assert_eq!(list.rows.len(), 1000);
        assert_eq!(
            list.phase,
            Phase::CutOff {
                token: "t10".to_owned()
            }
        );
    }

    #[test]
    fn a_rows_run_never_cuts_a_page() {
        let mut list = rows_list(150);

        rows_run_to_the_end(&mut list, 0);

        assert_eq!(list.rows.len(), 200);
    }

    #[test]
    fn a_rows_run_counts_the_rows_it_kept_and_not_the_rows_it_was_given() {
        let mut list = rows_list(150);

        page_of(&mut list, 0, None);
        let asks = list.on_page(Some("t1"), page(0, 100, Some("t2")));

        assert_eq!(token_of(&asks).as_deref(), Some("t2"));
        assert_eq!(list.rows.len(), 100);
        assert!(matches!(
            list.phase,
            Phase::Running {
                left: Reach::Rows(50),
                ..
            }
        ));
    }

    #[test]
    fn a_row_yielded_in_the_run_gives_its_place_in_the_reach_back() {
        let mut list = rows_list(150);
        page_of(&mut list, 0, None);

        list.yield_row("ACME-0");
        list.yield_row("ACME-1");

        assert_eq!(list.rows.len(), 98);
        assert!(matches!(
            list.phase,
            Phase::Running {
                left: Reach::Rows(52),
                ..
            }
        ));
    }

    #[test]
    fn a_row_yielded_from_an_earlier_press_leaves_the_reach_of_this_one_alone() {
        let mut list = rows_list(1000);
        rows_run_to_the_end(&mut list, 0);
        list.load_more();

        list.yield_row("ACME-0");

        assert_eq!(list.rows.len(), 999);
        assert!(matches!(
            list.phase,
            Phase::Running {
                left: Reach::Rows(1000),
                ..
            }
        ));
    }

    fn pressed_once() -> PagedList {
        let mut list = rows_list(1000);
        rows_run_to_the_end(&mut list, 0);
        list.load_more();
        page_of(&mut list, 10, Some("t10"));
        list
    }

    #[test]
    fn a_row_taken_out_hands_the_added_mark_to_the_next_row_the_press_added() {
        for take in [PagedList::yield_row, |list: &mut PagedList, key: &str| {
            list.remove_row(key);
        }] {
            let mut list = pressed_once();
            assert_eq!(list.added(), Some("ACME-1000"));

            take(&mut list, "ACME-1000");
            assert_eq!(list.added(), Some("ACME-1001"));

            take(&mut list, "ACME-1001");
            assert_eq!(list.added(), Some("ACME-1002"));
        }
    }

    #[test]
    fn a_press_whose_added_rows_are_all_taken_out_has_no_added_mark() {
        let mut list = pressed_once();
        for number in 1000..1100 {
            list.remove_row(&format!("ACME-{number}"));
        }

        assert_eq!(list.added(), None);
    }

    #[test]
    fn a_press_of_a_rows_list_starts_from_the_whole_run_again() {
        let mut list = rows_list(1000);
        rows_run_to_the_end(&mut list, 0);

        let asks = list.load_more();

        assert_eq!(token_of(&asks).as_deref(), Some("t10"));
        assert!(matches!(
            list.phase,
            Phase::Running {
                left: Reach::Rows(1000),
                ..
            }
        ));
    }

    #[test]
    fn the_keys_of_a_press_are_joined_and_the_next_press_clears_them() {
        let mut list = rows_list(1000);
        rows_run_to_the_end(&mut list, 0);
        assert!(list.joined("ACME-0"));

        list.load_more();
        page_of(&mut list, 10, Some("t10"));

        assert!(!list.joined("ACME-0"));
        assert!(list.joined("ACME-1000"));
    }

    #[test]
    fn a_failed_first_page_asks_again_in_place_and_keeps_the_rows_a_move_put_in() {
        let mut list = rows_list(1000);
        fail_first_page(&mut list);
        assert!(!list.take_appended(rows(900, 901).remove(0), None));
        assert!(list.take_placed(rows(900, 901).remove(0), None));

        let asks = list.retry_first();

        assert_eq!(token_of(&asks), None);
        assert_eq!(asks.len(), 1);
        assert!(list.awaits_first_page());
        assert_eq!(list.rows.len(), 1);
    }

    #[test]
    fn retry_first_does_nothing_outside_a_failed_first_page() {
        let mut list = rows_list(1000);

        assert_eq!(list.retry_first(), Vec::<Ask>::new());
    }

    #[test]
    fn a_removed_row_leaves_the_rows_the_joined_keys_and_the_spill() {
        let mut list = rows_list(1000);
        rows_run_to_the_end(&mut list, 0);
        list.hold_to(999);
        list.take_placed(rows(5000, 5001).remove(0), None);

        let gone = list.remove_row("ACME-5000");
        let nothing = list.remove_row("ACME-5000");

        assert_eq!(gone.map(|row| row.key), Some("ACME-5000".to_owned()));
        assert!(nothing.is_none());
        assert!(!list.joined("ACME-5000"));
        assert_eq!(list.rows.len(), 999);
    }

    #[test]
    fn a_cut_off_list_longer_than_the_count_spills_the_rest_and_a_press_lands_it_first() {
        let mut list = rows_list(1000);
        rows_run_to_the_end(&mut list, 0);

        list.hold_to(999);
        assert_eq!(list.rows.len(), 999);
        let asks = list.load_more();

        assert_eq!(list.rows.len(), 1000);
        assert_eq!(list.first_added.as_deref(), Some("ACME-999"));
        assert!(list.joined("ACME-999"));
        assert!(matches!(
            list.phase,
            Phase::Running {
                left: Reach::Rows(999),
                ..
            }
        ));
        assert_eq!(token_of(&asks).as_deref(), Some("t10"));
    }

    #[test]
    fn a_whole_list_spills_nothing() {
        let mut list = started();
        list.on_page(None, page(0, 50, None));

        list.hold_to(10);

        assert_eq!(list.rows.len(), 50);
    }

    #[test]
    fn a_spill_that_fills_the_press_ends_it_cut_off_with_no_ask() {
        let mut list = rows_list(5);
        rows_run_to_the_end(&mut list, 0);
        list.hold_to(90);

        let asks = list.load_more();

        assert_eq!(asks, Vec::<Ask>::new());
        assert_eq!(list.rows.len(), 100);
        assert!(matches!(list.phase, Phase::CutOff { .. }));
    }
}
