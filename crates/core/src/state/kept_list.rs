use jira_api::IssueRow;

use crate::jql::ListQuery;
use crate::state::issue_list::PriorityOrder;
use crate::state::paged_list::{Ask, Departure, PageAnswer, PagedList, Phase};

#[derive(Debug, Clone)]
pub struct KeptList<Q = ListQuery> {
    pub shown: PagedList<Q>,
    pub restart: Option<PagedList<Q>>,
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
            },
            asks,
        )
    }

    #[must_use]
    pub fn settled(query: Q, generation: u64) -> Self {
        Self {
            shown: PagedList::empty(query, generation),
            restart: None,
        }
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
    pub fn is_fresh(&self) -> bool {
        self.shown.rows.is_empty() && !self.shown.is_whole()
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
        if self.is_fresh() {
            let (kept, asks) = Self::started(query, generation);
            *self = kept;
            return asks;
        }
        let suspended = next();
        self.shown.restamp(suspended);
        let (restart, asks) = PagedList::start(query, generation);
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
            if let Phase::FailedEmpty { line } = &restart.phase {
                return Some(Paged::RestartFailed { line: line.clone() });
            }
            return Some(Paged::Restart(asks));
        }
        if self.shown.generation == generation && self.restart.is_none() {
            return Some(Paged::Shown(self.shown.on_page(token, answer)));
        }
        None
    }

    #[must_use]
    pub fn restart_landed(&self) -> bool {
        self.restart
            .as_ref()
            .is_some_and(|restart| restart.first_landed)
    }

    pub fn land(&mut self) -> bool {
        match self.restart.take() {
            Some(restart) => {
                self.shown = restart;
                true
            }
            None => false,
        }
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
}
