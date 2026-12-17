use jira_api::IssueRow;

use crate::jql::ListQuery;
use crate::state::issue_list::PriorityOrder;
use crate::state::paged_list::{
    Ask, Departure, Landing, PageAnswer, PagedList, Phase, RUN_PAGES, Reach,
};

#[derive(Debug, Clone)]
pub struct KeptList<Q = ListQuery> {
    pub shown: PagedList<Q>,
    pub restart: Option<PagedList<Q>>,
    pub refresh_failed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    Unread,
    Open,
    Whole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    Shown,
    Excluded,
    Waiting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Paged {
    Shown(Vec<Ask>),
    Restart(Vec<Ask>),
    RestartFailed { line: String },
}

impl<Q> KeptList<Q> {
    #[must_use]
    pub fn started(query: Q, generation: u64) -> (Self, Vec<Ask>) {
        let (shown, asks) = PagedList::start(query, generation);
        (
            Self {
                shown,
                restart: None,
                refresh_failed: false,
            },
            asks,
        )
    }

    #[must_use]
    pub fn settled(query: Q, generation: u64) -> Self {
        Self {
            shown: PagedList::empty(query, generation),
            restart: None,
            refresh_failed: false,
        }
    }

    #[must_use]
    pub fn started_with(query: Q, generation: u64, run: Reach) -> (Self, Vec<Ask>) {
        let (shown, asks) = PagedList::start_with(query, generation, run, run);
        (
            Self {
                shown,
                restart: None,
                refresh_failed: false,
            },
            asks,
        )
    }

    pub fn lists_mut(&mut self) -> impl Iterator<Item = &mut PagedList<Q>> {
        std::iter::once(&mut self.shown).chain(self.restart.as_mut())
    }

    pub fn lists(&self) -> impl Iterator<Item = &PagedList<Q>> {
        std::iter::once(&self.shown).chain(self.restart.as_ref())
    }

    #[must_use]
    pub fn query_of(&self, generation: u64) -> Option<&Q> {
        self.lists()
            .find(|list| list.generation == generation)
            .map(|list| &list.query)
    }

    #[must_use]
    pub fn holds(&self, key: &str) -> bool {
        self.lists()
            .any(|list| list.rows.rows().iter().any(|row| row.key == key))
    }

    #[must_use]
    pub fn shows(&self, key: &str) -> bool {
        self.shown.rows.rows().iter().any(|row| row.key == key)
    }

    #[must_use]
    pub fn in_flight(&self) -> bool {
        self.restart.is_some() || self.shown.loading()
    }

    #[must_use]
    pub fn holding(&self) -> bool {
        self.restart
            .as_ref()
            .is_some_and(|restart| restart.landing == Landing::OnSettling)
    }

    #[must_use]
    pub fn is_fresh(&self) -> bool {
        self.shown.rows.is_empty() && !self.shown.is_whole()
    }

    #[must_use]
    pub fn first_page_settled(&self) -> bool {
        match &self.restart {
            Some(restart) => restart.first_landed,
            None => !self.shown.awaits_first_page(),
        }
    }

    pub fn restart_in(
        slot: &mut Option<Self>,
        query: Q,
        generation: u64,
        next: &mut dyn FnMut() -> u64,
    ) -> Vec<Ask> {
        if let Some(kept) = slot {
            return kept.restart(query, generation, next);
        }
        let (kept, asks) = Self::started(query, generation);
        *slot = Some(kept);
        asks
    }

    pub fn restart(
        &mut self,
        query: Q,
        generation: u64,
        next: &mut dyn FnMut() -> u64,
    ) -> Vec<Ask> {
        self.restart_with(query, generation, next, Reach::Pages(RUN_PAGES))
    }

    pub fn restart_with(
        &mut self,
        query: Q,
        generation: u64,
        next: &mut dyn FnMut() -> u64,
        run: Reach,
    ) -> Vec<Ask> {
        if self.is_fresh() {
            let (kept, asks) = Self::started_with(query, generation, run);
            *self = kept;
            return asks;
        }
        let suspended = next();
        self.shown.restamp(suspended);
        let (restart, asks) = PagedList::start_with(query, generation, run, run);
        self.restart = Some(restart);
        asks
    }

    pub fn restart_holding(
        &mut self,
        query: Q,
        generation: u64,
        next: &mut dyn FnMut() -> u64,
        rows: usize,
    ) -> Vec<Ask> {
        let run = self.shown.run();
        let suspended = next();
        self.shown.restamp(suspended);
        let (mut restart, asks) =
            PagedList::start_with(query, generation, run, Reach::Rows(rows.max(1)));
        restart.landing = Landing::OnSettling;
        self.restart = Some(restart);
        asks
    }

    pub fn page(
        &mut self,
        generation: u64,
        token: Option<&str>,
        answer: PageAnswer,
    ) -> Option<Paged> {
        if let Some(restart) = self
            .restart
            .as_mut()
            .filter(|restart| restart.generation == generation)
        {
            let asks = restart.on_page(token, answer);
            match &restart.phase {
                Phase::FailedEmpty { line } => {
                    return Some(Paged::RestartFailed { line: line.clone() });
                }
                Phase::PageFailed { line, .. } if restart.landing == Landing::OnSettling => {
                    return Some(Paged::RestartFailed { line: line.clone() });
                }
                _ => {}
            }
            return Some(Paged::Restart(asks));
        }
        if self.shown.generation == generation && self.restart.is_none() {
            return Some(Paged::Shown(self.shown.on_page(token, answer)));
        }
        None
    }

    pub fn page_to_goal(
        &mut self,
        generation: u64,
        token: Option<&str>,
        answer: PageAnswer,
    ) -> Option<Paged> {
        let goal = self
            .lists()
            .find(|list| list.generation == generation)
            .and_then(PagedList::goal);
        let paged = self.page(generation, token, answer)?;
        if let Some(goal) = goal
            && let Some(list) = self.lists_mut().find(|list| list.generation == generation)
        {
            list.hold_to(goal);
        }
        Some(paged)
    }

    #[must_use]
    pub fn restart_landed(&self) -> bool {
        self.restart.as_ref().is_some_and(|restart| {
            if restart.landing == Landing::OnSettling {
                matches!(restart.phase, Phase::Whole | Phase::CutOff { .. })
            } else {
                restart.first_landed
            }
        })
    }

    pub fn land(&mut self) -> bool {
        match self.restart.take() {
            Some(mut restart) => {
                if restart.landing == Landing::OnSettling {
                    restart.landing = Landing::OnFirstPage;
                    restart.hold_to(self.shown.rows.len());
                }
                self.shown = restart;
                self.refresh_failed = false;
                true
            }
            None => false,
        }
    }

    pub fn fail_restart(&mut self, generation: u64) {
        self.restart = None;
        self.refresh_failed = true;
        self.shown.restamp(generation);
        self.shown.stop();
    }

    pub fn drop_restart(&mut self, generation: u64) -> Vec<Ask> {
        if self.restart.take().is_none() {
            return Vec::new();
        }
        self.shown.restamp(generation);
        self.shown.resume()
    }

    pub fn press(&mut self) -> Vec<Ask> {
        if self.restart.is_some() {
            return Vec::new();
        }
        match self.shown.phase {
            Phase::CutOff { .. } => self.shown.load_more(),
            Phase::PageFailed { .. } => self.shown.try_again_page(),
            _ => Vec::new(),
        }
    }

    pub fn place_row(&mut self, row: &IssueRow, stamp: Option<i64>) -> bool {
        let shown_generation = self.shown.generation;
        let mut shown = false;
        for list in self.lists_mut() {
            if list.take_placed(row.clone(), stamp) && list.generation == shown_generation {
                shown = true;
            }
        }
        shown
    }

    pub fn remove_row(&mut self, key: &str) -> Option<IssueRow> {
        let mut removed = None;
        for list in self.lists_mut() {
            if let Some(row) = list.remove_row(key) {
                removed.get_or_insert(row);
            }
        }
        removed
    }

    #[must_use]
    pub fn extent(&self, rows: usize) -> Extent {
        let shown = &self.shown;
        if rows == 0
            && (shown.awaits_first_page() || matches!(shown.phase, Phase::FailedEmpty { .. }))
        {
            Extent::Unread
        } else if shown.is_whole() {
            Extent::Whole
        } else {
            Extent::Open
        }
    }

    pub fn leave(&mut self) -> bool {
        self.restart = None;
        self.shown.stop()
    }

    pub fn drop_local(
        &mut self,
        key: &str,
        departure: &Departure,
    ) -> Option<(IssueRow, Option<i64>)> {
        let mut dropped = None;
        for list in self.lists_mut() {
            if let Some(row) = list.drop_local(key, departure) {
                dropped.get_or_insert(row);
            }
        }
        dropped
    }

    pub fn returned(&mut self, key: &str) {
        for list in self.lists_mut() {
            list.returned(key);
        }
    }

    pub fn append_local(&mut self, row: &IssueRow, stamp: Option<i64>) -> bool {
        let shown_generation = self.shown.generation;
        let mut shown = false;
        for list in self.lists_mut() {
            if list.take_appended(row.clone(), stamp) && list.generation == shown_generation {
                shown = true;
            }
        }
        shown
    }
}

impl KeptList<ListQuery> {
    pub fn take_local(
        &mut self,
        row: &IssueRow,
        stamp: Option<i64>,
        order: &PriorityOrder,
        judge_text: bool,
    ) -> Taken {
        let mut shown = false;
        let shown_generation = self.shown.generation;
        for list in self.lists_mut() {
            if list.query.admits(row, judge_text)
                && list.take_local(row.clone(), stamp, order)
                && list.generation == shown_generation
            {
                shown = true;
            }
        }
        let current = self.restart.as_ref().unwrap_or(&self.shown);
        if shown {
            Taken::Shown
        } else if current.query.admits(row, judge_text) {
            Taken::Waiting
        } else {
            Taken::Excluded
        }
    }
}

pub trait AnsweredList {
    fn awaits(&self, generation: u64, token: Option<&str>) -> bool;
    fn held(&self, generation: u64) -> Vec<&IssueRow>;
    fn all_held(&self) -> Vec<&IssueRow>;
    fn on_screen(&self) -> Vec<&IssueRow>;
}

impl<Q> AnsweredList for KeptList<Q> {
    fn awaits(&self, generation: u64, token: Option<&str>) -> bool {
        self.lists()
            .any(|list| list.generation == generation && list.awaits(token))
    }

    fn held(&self, generation: u64) -> Vec<&IssueRow> {
        self.lists()
            .filter(|list| list.generation == generation)
            .flat_map(PagedList::listed)
            .collect()
    }

    fn all_held(&self) -> Vec<&IssueRow> {
        self.lists().flat_map(PagedList::listed).collect()
    }

    fn on_screen(&self) -> Vec<&IssueRow> {
        self.lists().flat_map(|list| list.rows.rows()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::groups::ListKind;
    use crate::state::issue_filter::IssueFilter;
    use crate::test_rows::{to_do_rows, token_of};
    use jira_api::JiraError;

    fn query() -> ListQuery {
        ListQuery::of(
            ListKind::Open,
            "ACME",
            &["1".to_owned()],
            &IssueFilter::default(),
        )
    }

    fn counter() -> impl FnMut() -> u64 {
        let mut at = 100;
        move || {
            at += 1;
            at
        }
    }

    #[allow(clippy::unnecessary_wraps)]
    fn landed(token: Option<&str>) -> PageAnswer {
        Ok((to_do_rows(0, 100), token.map(str::to_owned)))
    }

    fn shown_with_rows() -> KeptList {
        let (mut kept, _) = KeptList::started(query(), 1);
        kept.page(1, None, landed(Some("t1")));
        kept
    }

    #[test]
    fn an_answered_list_holds_the_rows_of_one_generation_and_awaits_its_token() {
        let kept = shown_with_rows();

        assert!(kept.awaits(1, Some("t1")));
        assert!(!kept.awaits(1, None));
        assert!(!kept.awaits(2, Some("t1")));
        assert_eq!(kept.held(1).len(), 100);
        assert_eq!(kept.held(2).len(), 0);
        assert_eq!(kept.all_held().len(), 100);
    }

    #[test]
    fn a_list_with_rows_restarts_beside_the_chain_on_screen() {
        let mut slot = Some(shown_with_rows());
        let mut next = counter();

        let asks = KeptList::restart_in(&mut slot, query(), 5, &mut next);

        let kept = slot.unwrap();
        assert_eq!(token_of(&asks), None);
        assert_eq!(asks.len(), 1);
        assert_eq!(kept.restart.as_ref().map(|r| r.generation), Some(5));
        assert_eq!(kept.shown.generation, 101);
    }

    #[test]
    fn a_list_with_no_row_that_is_not_whole_starts_afresh() {
        let (kept, _) = KeptList::started(query(), 1);
        let mut slot = Some(kept);

        KeptList::restart_in(&mut slot, query(), 5, &mut counter());

        let kept = slot.unwrap();
        assert!(kept.restart.is_none());
        assert_eq!(kept.shown.generation, 5);
    }

    #[test]
    fn a_page_of_the_restart_lands_it_and_a_page_of_the_chain_waits() {
        let mut slot = Some(shown_with_rows());
        KeptList::restart_in(&mut slot, query(), 5, &mut counter());
        let mut kept = slot.unwrap();

        assert_eq!(kept.page(1, Some("t1"), landed(None)), None);
        assert!(matches!(
            kept.page(5, None, landed(None)),
            Some(Paged::Restart(_))
        ));
        assert!(kept.restart_landed());
        assert!(kept.land());
        assert!(kept.shown.is_whole());
        assert!(!kept.land());
    }

    #[test]
    fn a_failed_first_page_of_the_restart_drops_it_and_asks_the_waiting_page_again() {
        let mut slot = Some(shown_with_rows());
        KeptList::restart_in(&mut slot, query(), 5, &mut counter());
        let mut kept = slot.unwrap();

        let failed = kept.page(5, None, Err(JiraError::status(500, Vec::new())));

        assert!(matches!(failed, Some(Paged::RestartFailed { .. })));
        let asks = kept.drop_restart(9);
        assert!(kept.restart.is_none());
        assert_eq!(
            asks,
            vec![Ask {
                generation: 9,
                token: Some("t1".to_owned())
            }]
        );
    }

    #[test]
    fn a_press_waits_while_a_restart_is_out() {
        let mut kept = shown_with_rows();
        kept.shown.stop();
        assert_eq!(kept.press().len(), 1);

        let mut slot = Some(shown_with_rows());
        KeptList::restart_in(&mut slot, query(), 5, &mut counter());
        let mut kept = slot.unwrap();
        kept.shown.stop();

        assert_eq!(kept.press(), Vec::<Ask>::new());
    }

    #[allow(clippy::unnecessary_wraps)]
    fn landed_second(token: Option<&str>) -> PageAnswer {
        Ok((to_do_rows(100, 200), token.map(str::to_owned)))
    }

    fn fail_second_page(kept: &mut KeptList) -> Option<Paged> {
        kept.page(5, None, landed(Some("u1")));
        kept.page(5, Some("u1"), Err(JiraError::status(500, Vec::new())))
    }

    fn rows_kept() -> KeptList {
        let reach = Reach::Rows(1000);
        let (mut kept, _) = KeptList::started_with(query(), 1, reach);
        kept.page(1, None, landed(Some("t1")));
        kept
    }

    #[test]
    fn a_failed_refresh_keeps_the_rows_stops_the_chain_and_flags_the_list() {
        let mut kept = shown_with_rows();
        kept.restart(query(), 5, &mut counter());

        kept.fail_restart(9);

        assert!(kept.restart.is_none());
        assert!(kept.refresh_failed);
        assert_eq!(kept.shown.rows.len(), 100);
        assert_eq!(kept.shown.generation, 9);
        assert!(matches!(kept.shown.phase, Phase::CutOff { .. }));
    }

    #[test]
    fn a_restart_that_lands_clears_the_flag() {
        let mut kept = shown_with_rows();
        kept.restart(query(), 5, &mut counter());
        kept.fail_restart(9);
        kept.restart(query(), 10, &mut counter());
        kept.page(10, None, landed(None));

        assert!(kept.restart_landed());
        kept.land();

        assert!(!kept.refresh_failed);
    }

    #[test]
    fn a_holding_restart_asks_the_count_and_lands_when_it_settles() {
        let mut kept = rows_kept();
        let asks = kept.restart_holding(query(), 5, &mut counter(), 150);
        assert_eq!(asks.len(), 1);

        kept.page(5, None, landed(Some("u1")));
        assert!(!kept.restart_landed());
        kept.page(5, Some("u1"), landed_second(Some("u2")));
        assert!(kept.restart_landed());
        kept.land();

        assert_eq!(kept.shown.rows.len(), 100);
        assert!(kept.restart.is_none());
    }

    #[test]
    fn a_holding_restart_lands_the_count_the_list_shows_then_and_spills_the_rest() {
        let mut kept = rows_kept();
        kept.restart_holding(query(), 5, &mut counter(), 150);
        kept.page(5, None, landed(Some("u1")));
        kept.page(5, Some("u1"), landed_second(Some("u2")));
        kept.remove_row("ACME-0");

        kept.land();

        assert_eq!(kept.shown.rows.len(), 99);
        let asks = kept.press();
        assert_eq!(kept.shown.rows.len(), 199);
        assert_eq!(token_of(&asks).as_deref(), Some("u2"));
    }

    #[test]
    fn a_holding_restart_fails_on_any_page() {
        let mut kept = rows_kept();
        kept.restart_holding(query(), 5, &mut counter(), 500);

        let paged = fail_second_page(&mut kept);

        assert!(matches!(paged, Some(Paged::RestartFailed { .. })));
    }

    #[test]
    fn a_restart_that_is_not_holding_goes_on_after_its_first_page_fails_late() {
        let mut kept = shown_with_rows();
        kept.restart(query(), 5, &mut counter());

        let paged = fail_second_page(&mut kept);

        assert!(matches!(paged, Some(Paged::Restart(_))));
    }

    #[test]
    fn a_row_is_placed_and_removed_on_the_list_shown_and_on_its_restart() {
        let mut kept = shown_with_rows();
        kept.restart(query(), 5, &mut counter());
        let row = to_do_rows(900, 901).remove(0);

        assert!(kept.place_row(&row, None));
        assert!(kept.shown.rows.rows().iter().any(|r| r.key == "ACME-900"));
        assert!(kept.holds("ACME-900"));
        assert!(kept.restart.as_ref().is_some_and(|r| r.rows.len() == 1));

        assert!(kept.remove_row("ACME-900").is_some());
        assert!(!kept.holds("ACME-900"));
        assert!(kept.restart.as_ref().is_some_and(|r| r.rows.is_empty()));
    }

    #[test]
    fn the_extent_reads_the_list_shown_and_a_restart_changes_nothing() {
        let (mut kept, _) = KeptList::started(query(), 1);
        assert_eq!(kept.extent(0), Extent::Unread);

        kept.page(1, None, landed(Some("t1")));
        assert_eq!(kept.extent(100), Extent::Open);
        assert_eq!(kept.extent(0), Extent::Open);

        kept.restart(query(), 5, &mut counter());
        assert_eq!(kept.extent(100), Extent::Open);

        let mut whole = shown_with_rows();
        whole.shown.phase = Phase::Whole;
        assert_eq!(whole.extent(100), Extent::Whole);
        whole.restart(query(), 6, &mut counter());
        assert_eq!(whole.extent(100), Extent::Whole);
    }

    #[test]
    fn a_first_page_that_failed_has_an_unread_extent() {
        let (mut kept, _) = KeptList::started(query(), 1);
        kept.page(1, None, Err(JiraError::status(500, Vec::new())));

        assert_eq!(kept.extent(0), Extent::Unread);
    }
}
