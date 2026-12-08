use jira_api::JiraError;

use crate::copy;
use crate::jql::ListQuery;
use crate::state::issues::IssueList;
use crate::state::paged_list::{Ask, PageAnswer, PagedList, Phase, Run};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Throttle {
    pub seconds: u64,
    pub label: String,
    pub tick: u64,
}

#[derive(Debug, Clone)]
pub struct Pending {
    pub list: PagedList,
    pub throttle: Option<Throttle>,
}

#[derive(Debug, Clone)]
pub struct TodoGroup {
    pub shown: PagedList,
    pub scope: Vec<String>,
    pub pending: Option<Pending>,
    pub refresh: Option<PagedList>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Routed {
    Asks(Vec<Ask>),
    Refreshed(Vec<Ask>),
    RefreshFailed(String),
}

impl TodoGroup {
    #[must_use]
    pub fn start(query: ListQuery, scope: Vec<String>, generation: u64) -> (Self, Vec<Ask>) {
        let (shown, asks) = PagedList::start(query, generation);
        let group = Self {
            shown,
            scope,
            pending: None,
            refresh: None,
        };
        (group, asks)
    }

    #[must_use]
    pub fn settled(query: ListQuery, scope: Vec<String>, generation: u64) -> Self {
        Self {
            shown: PagedList::empty(query, generation),
            scope,
            pending: None,
            refresh: None,
        }
    }

    #[must_use]
    pub fn query_of(&self, generation: u64) -> Option<(&ListQuery, bool)> {
        if let Some(pending) = self
            .pending
            .as_ref()
            .filter(|pending| pending.list.generation == generation)
        {
            return Some((&pending.list.query, true));
        }
        [Some(&self.shown), self.refresh.as_ref()]
            .into_iter()
            .flatten()
            .find(|list| list.generation == generation)
            .map(|list| (&list.query, false))
    }

    pub fn load_more(&mut self) -> Vec<Ask> {
        if self.busy() {
            return Vec::new();
        }
        self.shown.load_more()
    }

    pub fn try_again_page(&mut self) -> Vec<Ask> {
        if self.busy() {
            return Vec::new();
        }
        self.shown.try_again_page()
    }

    pub fn try_again(&mut self, generation: u64) -> Vec<Ask> {
        let failed = matches!(self.shown.phase, Phase::FailedEmpty { .. });
        if !failed || self.pending.is_some() {
            return Vec::new();
        }
        self.restart(self.shown.query.clone(), generation)
    }

    fn restart(&mut self, query: ListQuery, generation: u64) -> Vec<Ask> {
        let (list, asks) = PagedList::start(query, generation);
        self.shown = list;
        self.pending = None;
        self.refresh = None;
        asks
    }

    #[must_use]
    pub fn left(mut self) -> Option<Self> {
        self.pending = None;
        self.refresh = None;
        self.shown.halt();
        if self.shown.in_first_run() {
            return (!self.shown.rows.is_empty()).then_some(self);
        }
        self.shown.resume_halted(copy::ISSUES_FAILED);
        Some(self)
    }

    pub fn open_failed(&mut self) {
        if !self.busy() {
            self.put_back(copy::ISSUES_FAILED);
        }
    }

    fn put_back(&mut self, line: &str) {
        if self.shown.in_first_run() {
            self.shown.fail_halted(line);
        } else {
            self.shown.resume_halted(line);
        }
    }

    fn resume(&mut self) -> Vec<Ask> {
        self.pending = None;
        self.shown.resume()
    }

    #[must_use]
    pub fn asks_filter_for(&self, query: &ListQuery) -> bool {
        !self.on_screen()
            && (self.shown.is_whole() || !self.shown.rows.is_empty())
            && *query != self.shown.query
    }

    #[must_use]
    pub fn on_screen(&self) -> bool {
        self.pending.is_none()
            && self.shown.is_whole()
            && self.shown.query.is_unfiltered(&self.scope)
    }

    #[must_use]
    pub fn filtering(&self) -> bool {
        self.pending.is_some()
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.refresh.is_some()
    }

    #[must_use]
    pub fn current_query(&self) -> &ListQuery {
        self.pending
            .as_ref()
            .map_or(&self.shown.query, |pending| &pending.list.query)
    }

    pub fn filter(&mut self, query: ListQuery, generation: u64) -> Vec<Ask> {
        if self.on_screen() || query == *self.current_query() {
            return Vec::new();
        }
        self.ask(query, generation)
    }

    fn ask(&mut self, query: ListQuery, generation: u64) -> Vec<Ask> {
        self.shown.halt();
        self.refresh = None;
        let (list, asks) = PagedList::start(query, generation);
        self.pending = Some(Pending {
            list,
            throttle: None,
        });
        asks
    }

    pub fn on_page(&mut self, generation: u64, token: Option<&str>, answer: PageAnswer) -> Routed {
        if let Some(pending) = self.pending.as_mut()
            && pending.list.generation == generation
        {
            let asks = pending.list.on_page(token, answer);
            if matches!(pending.list.phase, Phase::FailedEmpty { .. }) {
                return Routed::Asks(self.resume());
            }
            if let Some(pending) = self.pending.take() {
                self.shown = pending.list;
            }
            return Routed::Asks(asks);
        }
        if let Some(refresh) = self.refresh.as_mut()
            && refresh.generation == generation
        {
            let asks = refresh.on_page(token, answer);
            return match &refresh.phase {
                Phase::Running { .. } => Routed::Asks(asks),
                Phase::FailedEmpty { line } | Phase::PageFailed { line, .. } => {
                    let line = line.clone();
                    self.refresh = None;
                    let first_run = self.shown.in_first_run();
                    self.put_back(&line);
                    if first_run {
                        Routed::Asks(Vec::new())
                    } else {
                        Routed::RefreshFailed(line)
                    }
                }
                Phase::Whole | Phase::CutOff { .. } | Phase::Halted { .. } => {
                    if let Some(refresh) = self.refresh.take() {
                        self.shown = refresh;
                    }
                    Routed::Refreshed(asks)
                }
            };
        }
        if self.shown.generation == generation {
            return Routed::Asks(self.shown.on_page(token, answer));
        }
        Routed::Asks(Vec::new())
    }

    pub fn on_count(&mut self, generation: u64, answer: Result<u64, JiraError>) {
        for list in [
            Some(&mut self.shown),
            self.pending.as_mut().map(|pending| &mut pending.list),
            self.refresh.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            if list.generation == generation {
                list.on_count(answer);
                return;
            }
        }
    }

    pub fn refresh(&mut self, query: ListQuery, scope: Vec<String>, generation: u64) -> Vec<Ask> {
        self.scope = scope;
        let query = if self.on_screen() {
            ListQuery::todo(&query.project, &self.scope, None, "")
        } else {
            query
        };
        if self.asking(&query) {
            return Vec::new();
        }
        if self.shown.rows.is_empty() && !self.shown.is_whole() {
            return self.restart(query, generation);
        }
        if self.asks_filter_for(&query) {
            return self.ask(query, generation);
        }
        self.pending = None;
        self.shown.halt();
        let (list, asks) = PagedList::start(query, generation);
        self.refresh = Some(list);
        asks
    }

    fn asking(&self, query: &ListQuery) -> bool {
        match &self.pending {
            Some(pending) => pending.list.query == *query,
            None => {
                self.refresh
                    .as_ref()
                    .is_some_and(|refresh| refresh.query == *query)
                    || (self.shown.query == *query
                        && matches!(
                            self.shown.phase,
                            Phase::Running {
                                run: Run::First,
                                ..
                            }
                        ))
            }
        }
    }

    pub fn throttled(&mut self, generation: u64, seconds: u64, tick: u64) -> bool {
        let Some(pending) = self
            .pending
            .as_mut()
            .filter(|pending| pending.list.generation == generation)
        else {
            return false;
        };
        let label = pending
            .throttle
            .as_ref()
            .map_or_else(|| copy::throttle_line(seconds), |held| held.label.clone());
        pending.throttle = Some(Throttle {
            seconds,
            label,
            tick,
        });
        true
    }

    pub fn tick(&mut self, tick: u64) -> Option<bool> {
        let throttle = self.pending.as_mut()?.throttle.as_mut()?;
        if throttle.tick != tick {
            return None;
        }
        throttle.seconds = throttle.seconds.saturating_sub(1);
        Some(throttle.seconds > 0)
    }

    pub fn stop(&mut self) -> Option<Vec<Ask>> {
        let throttled = self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.throttle.is_some());
        throttled.then(|| self.resume())
    }

    pub fn lists_mut(&mut self) -> impl Iterator<Item = &mut IssueList> {
        [
            Some(&mut self.shown),
            self.pending.as_mut().map(|pending| &mut pending.list),
            self.refresh.as_mut(),
        ]
        .into_iter()
        .flatten()
        .map(|list| &mut list.rows)
    }

    #[must_use]
    pub fn throttle(&self) -> Option<&Throttle> {
        self.pending.as_ref()?.throttle.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::paged_list::{CountState, Header};
    use crate::test_rows::{to_do_rows as rows, token_of};

    const SCOPE: &str = "1";

    fn scope() -> Vec<String> {
        vec![SCOPE.to_owned()]
    }

    fn query(text: &str) -> ListQuery {
        ListQuery::todo("ACME", &scope(), None, text)
    }

    fn whole(count: usize) -> TodoGroup {
        let (mut group, _) = TodoGroup::start(query(""), scope(), 1);
        group.on_page(1, None, Ok((rows(0, count), None)));
        group
    }

    fn cut_off() -> TodoGroup {
        let (mut group, _) = TodoGroup::start(query(""), scope(), 1);
        group.on_page(1, None, Ok((rows(0, 100), Some("t1".to_owned()))));
        group
    }

    fn cut_off_run() -> TodoGroup {
        let mut group = cut_off();
        for n in 1..10 {
            let token = format!("t{n}");
            let next = format!("t{}", n + 1);
            group.on_page(
                1,
                Some(&token),
                Ok((rows(n * 100, n * 100 + 100), Some(next))),
            );
        }
        group
    }

    #[test]
    fn load_more_and_try_again_ask_nothing_while_a_refresh_runs() {
        let mut group = cut_off_run();
        assert!(matches!(group.shown.phase, Phase::CutOff { .. }));
        group.refresh(query(""), scope(), 2);

        assert_eq!(group.load_more(), Vec::<Ask>::new());
        assert_eq!(group.try_again_page(), Vec::<Ask>::new());
        assert!(matches!(group.shown.phase, Phase::CutOff { .. }));
        assert_swaps_in_forty(&mut group);
    }

    fn assert_swaps_in_forty(group: &mut TodoGroup) {
        group.on_page(2, None, Ok((rows(0, 40), None)));

        assert!(group.refresh.is_none());
        assert!(group.shown.is_whole());
        assert_eq!(group.shown.rows.len(), 40);
    }

    #[test]
    fn a_refresh_for_other_filters_drops_the_pending_search_and_asks_the_new_query() {
        let mut group = cut_off_run();
        group.filter(query("export"), 2);

        let asks = group.refresh(query(""), scope(), 3);

        assert!(!group.filtering());
        assert_eq!(page_asked(&asks), Some(3));
        assert_eq!(group.shown.rows.len(), 1_000);
        assert_eq!(
            group.refresh.as_ref().map(|list| &list.query),
            Some(&query(""))
        );
    }

    #[test]
    fn a_refresh_for_the_pending_query_keeps_waiting_on_it() {
        let mut group = cut_off_run();
        group.filter(query("export"), 2);

        let asks = group.refresh(query("export"), scope(), 3);

        assert_eq!(asks, Vec::<Ask>::new());
        assert!(group.filtering());
        assert!(group.refresh.is_none());
    }

    fn page_asked(asks: &[Ask]) -> Option<u64> {
        asks.iter().find_map(|ask| match ask {
            Ask::Page {
                generation,
                token: None,
            } => Some(*generation),
            Ask::Page { .. } | Ask::Count { .. } => None,
        })
    }

    #[test]
    fn a_whole_unfiltered_group_filters_on_screen_and_asks_nothing() {
        let mut group = whole(30);

        let asks = group.filter(query("export"), 2);

        assert_eq!(asks, Vec::<Ask>::new());
        assert!(group.on_screen());
        assert!(!group.filtering());
    }

    #[test]
    fn a_group_that_is_not_whole_asks_page_one_of_the_new_query() {
        let mut group = cut_off();

        let asks = group.filter(query("export"), 2);

        assert_eq!(page_asked(&asks), Some(2));
        assert!(group.filtering());
        assert_eq!(group.current_query(), &query("export"));
    }

    #[test]
    fn the_same_query_asked_twice_sends_one_search() {
        let mut group = cut_off();
        group.filter(query("export"), 2);

        let asks = group.filter(query("export"), 3);

        assert_eq!(asks, Vec::<Ask>::new());
    }

    #[test]
    fn the_filter_answer_replaces_the_rows_and_clears_the_dimming() {
        let mut group = cut_off();
        group.filter(query("export"), 2);

        group.on_page(2, None, Ok((rows(500, 503), None)));

        assert!(!group.filtering());
        assert_eq!(group.shown.rows.len(), 3);
        assert_eq!(group.shown.query, query("export"));
    }

    #[test]
    fn an_older_filter_answer_landing_last_changes_nothing() {
        let mut group = cut_off();
        group.filter(query("export"), 2);
        group.filter(query("export timeout"), 3);
        group.on_page(3, None, Ok((rows(500, 501), None)));

        group.on_page(2, None, Ok((rows(600, 640), None)));

        assert_eq!(group.shown.query, query("export timeout"));
        assert_eq!(group.shown.rows.len(), 1);
    }

    #[test]
    fn a_failed_filter_search_puts_back_the_cut_off_rows() {
        let mut group = cut_off_run();
        group.filter(query("export"), 2);

        let routed = first_page_fails(&mut group, 2);

        assert_eq!(routed, Routed::Asks(Vec::new()));
        assert!(!group.filtering());
        assert_eq!(group.shown.rows.len(), 1_000);
        assert_eq!(
            group.shown.phase,
            Phase::CutOff {
                token: "t10".to_owned()
            }
        );
    }

    #[test]
    fn a_failed_filter_search_during_the_first_run_resumes_the_first_run() {
        let mut group = cut_off();
        group.filter(query("export"), 2);

        let routed = first_page_fails(&mut group, 2);

        assert_eq!(
            routed,
            Routed::Asks(vec![Ask::Page {
                generation: 1,
                token: Some("t1".to_owned())
            }])
        );
        assert!(!group.filtering());
        assert_eq!(group.shown.rows.len(), 100);
        assert_resumed_first_run(&group);
    }

    fn first_page_fails(group: &mut TodoGroup, generation: u64) -> Routed {
        group.on_page(generation, None, Err(JiraError::status(500, Vec::new())))
    }

    fn assert_resumed_first_run(group: &TodoGroup) {
        assert!(matches!(
            &group.shown.phase,
            Phase::Running { run: Run::First, token: Some(token), left: 9 } if token == "t1"
        ));
        assert_eq!(group.shown.header(), Header::Counting);
    }

    #[test]
    fn a_kept_list_with_its_count_out_keeps_counting_and_try_again_sends_no_second_count() {
        let mut group = left_during_the_first_run();
        assert_eq!(group.shown.count, CountState::Counting);
        group.open_failed();
        assert_eq!(group.shown.header(), Header::Counting);

        let asks = group.try_again_page();

        assert_eq!(
            asks,
            vec![Ask::Page {
                generation: 1,
                token: Some("t1".to_owned())
            }]
        );
        assert_eq!(group.shown.count, CountState::Counting);
    }

    #[test]
    fn try_again_after_a_count_jira_failed_counts_again() {
        let mut group = left_during_the_first_run();
        group.on_count(1, Err(JiraError::status(500, Vec::new())));
        group.open_failed();
        assert_eq!(group.shown.header(), Header::Unavailable);

        let asks = group.try_again_page();

        assert!(asks.contains(&Ask::Count { generation: 1 }));
        assert_eq!(group.shown.header(), Header::Counting);
    }

    #[test]
    fn a_failed_open_search_keeps_an_interrupted_first_run_as_a_failed_page() {
        let mut group = left_during_the_first_run();

        group.open_failed();

        assert!(matches!(
            &group.shown.phase,
            Phase::PageFailed {
                run: Run::First,
                left: 9,
                ..
            }
        ));
        assert_eq!(group.shown.rows.len(), 100);
    }

    #[test]
    fn a_kept_first_run_of_another_query_asks_a_filter_search() {
        let mut group = left_during_the_first_run();

        assert!(group.asks_filter_for(&query("export")));
        let asks = group.refresh(query("export"), scope(), 2);

        assert_eq!(page_asked(&asks), Some(2));
        assert!(group.filtering());
        assert!(!group.asks_filter_for(&query("")));
    }

    #[test]
    fn the_throttle_label_stays_the_first_text_while_the_seconds_restart() {
        let mut group = cut_off();
        group.filter(query("export"), 2);
        assert!(group.throttled(2, 20, 7));

        group.throttled(2, 12, 8);

        let throttle = group.throttle().unwrap();
        assert_eq!(throttle.seconds, 12);
        assert_eq!(throttle.label, copy::throttle_line(20));
        assert_eq!(throttle.tick, 8);
    }

    #[test]
    fn a_tick_of_the_wait_counts_down_and_an_older_tick_is_ignored() {
        let mut group = cut_off();
        group.filter(query("export"), 2);
        group.throttled(2, 2, 7);

        assert_eq!(group.tick(6), None);
        assert_eq!(group.tick(7), Some(true));
        assert_eq!(group.tick(7), Some(false));
        assert_eq!(group.throttle().unwrap().seconds, 0);
    }

    #[test]
    fn only_a_pending_filter_is_throttled() {
        let mut group = cut_off();

        assert!(!group.throttled(1, 20, 7));
        assert_eq!(group.throttle(), None);
    }

    #[test]
    fn stop_drops_the_throttled_search_and_keeps_what_was_shown() {
        let mut group = cut_off();
        group.filter(query("export"), 2);
        group.throttled(2, 20, 7);

        let asks = group.stop();

        assert_eq!(
            asks,
            Some(vec![Ask::Page {
                generation: 1,
                token: Some("t1".to_owned())
            }])
        );
        assert!(!group.filtering());
        assert_eq!(group.throttle(), None);
        assert_eq!(group.shown.rows.len(), 100);
        assert_resumed_first_run(&group);
    }

    #[test]
    fn stop_without_a_throttled_search_asks_nothing() {
        let mut group = cut_off();
        group.filter(query("export"), 2);

        assert_eq!(group.stop(), None);
        assert!(group.filtering());
    }

    #[test]
    fn stop_during_a_load_more_run_resumes_the_run() {
        let mut group = cut_off_run();
        group.load_more();
        group.filter(query("export"), 2);
        group.throttled(2, 20, 7);

        let asks = group.stop();

        assert_eq!(token_of(&asks.unwrap_or_default()), Some("t10".to_owned()));
        assert!(matches!(
            group.shown.phase,
            Phase::Running {
                run: Run::More,
                left: 10,
                ..
            }
        ));
    }

    #[test]
    fn stop_over_a_kept_first_run_resumes_it_and_waits_on_its_count() {
        let mut group = left_during_the_first_run();
        group.refresh(query("export"), scope(), 2);
        group.throttled(2, 20, 7);

        let asks = group.stop().unwrap_or_default();

        assert_eq!(
            asks,
            vec![Ask::Page {
                generation: 1,
                token: Some("t1".to_owned())
            }]
        );
        assert_resumed_first_run(&group);
        group.on_count(1, Ok(3_980));
        assert_eq!(group.shown.header(), Header::About(3_980));
    }

    #[test]
    fn a_count_left_out_on_leave_that_answers_during_the_reload_survives_a_failed_reload() {
        let mut group = cut_off_run().left().unwrap();
        group.refresh(query(""), scope(), 2);

        group.on_count(1, Ok(3_980));
        first_page_fails(&mut group, 2);

        assert_eq!(group.shown.header(), Header::About(3_980));
    }

    #[test]
    fn a_count_left_out_on_leave_reads_counting_after_a_failed_reload_until_it_answers() {
        let mut group = cut_off_run().left().unwrap();
        group.refresh(query(""), scope(), 2);
        first_page_fails(&mut group, 2);
        assert_eq!(group.shown.header(), Header::Counting);
        assert!(!group.load_more().contains(&Ask::Count { generation: 1 }));

        group.on_count(1, Ok(3_980));

        assert_eq!(group.shown.header(), Header::About(3_980));
    }

    #[test]
    fn a_failed_filter_search_over_a_kept_cut_off_list_keeps_waiting_on_its_count() {
        let mut group = cut_off_run().left().unwrap();
        assert_eq!(group.shown.header(), Header::Counting);
        group.refresh(query("export"), scope(), 2);

        let routed = first_page_fails(&mut group, 2);

        assert_eq!(routed, Routed::Asks(Vec::new()));
        assert!(matches!(group.shown.phase, Phase::CutOff { .. }));
        assert_eq!(group.shown.count, CountState::Counting);
    }

    #[test]
    fn a_refresh_swaps_in_at_the_end_of_its_run() {
        let mut group = whole(3);
        group.refresh(group.shown.query.clone(), group.scope.clone(), 2);

        group.on_page(2, None, Ok((rows(10, 15), None)));

        assert_eq!(group.shown.rows.len(), 5);
        assert!(group.refresh.is_none());
    }

    #[test]
    fn a_failed_refresh_keeps_the_rows_and_reports_its_line() {
        let mut group = whole(3);
        group.refresh(group.shown.query.clone(), group.scope.clone(), 2);

        let routed = first_page_fails(&mut group, 2);

        assert!(matches!(routed, Routed::RefreshFailed(_)));
        assert_eq!(group.shown.rows.len(), 3);
        assert!(group.shown.is_whole());
    }

    #[test]
    fn load_more_waits_while_a_filter_is_pending() {
        let mut group = cut_off();
        group.filter(query("export"), 2);

        assert_eq!(group.load_more(), Vec::<Ask>::new());
    }

    #[test]
    fn try_again_after_a_failed_first_load_starts_a_new_first_run() {
        let (mut group, _) = TodoGroup::start(query(""), scope(), 1);
        group.on_page(1, None, Err(JiraError::status(500, Vec::new())));

        let asks = group.try_again(4);

        assert_eq!(page_asked(&asks), Some(4));
        assert!(matches!(group.shown.phase, Phase::Running { .. }));
    }

    #[test]
    fn a_refresh_dropping_a_pending_search_over_no_rows_runs_as_the_shown_list() {
        let (mut group, _) = TodoGroup::start(query(""), scope(), 1);
        group.filter(query("export"), 2);

        let asks = group.refresh(query(""), scope(), 3);

        assert_eq!(page_asked(&asks), Some(3));
        assert!(!group.filtering());
        assert!(group.refresh.is_none());
        assert!(matches!(
            group.shown.phase,
            Phase::Running {
                run: Run::First,
                ..
            }
        ));
    }

    #[test]
    fn a_refresh_for_other_filters_than_the_shown_answer_is_a_filter_search() {
        let mut group = cut_off();
        group.filter(query("export"), 2);
        group.on_page(2, None, Ok((rows(500, 503), None)));

        let asks = group.refresh(query(""), scope(), 3);

        assert_eq!(page_asked(&asks), Some(3));
        assert!(group.filtering());
        assert_eq!(group.current_query(), &query(""));
        let routed = group.on_page(3, None, Err(JiraError::status(500, Vec::new())));
        assert_eq!(routed, Routed::Asks(Vec::new()));
        assert!(!group.filtering());
        assert_eq!(group.shown.query, query("export"));
        assert_eq!(group.shown.rows.len(), 3);
        assert!(group.shown.is_whole());
    }

    #[test]
    fn leaving_drops_the_pending_search_and_puts_the_cut_off_rows_back() {
        let mut group = cut_off_run();
        group.load_more();
        group.filter(query("export"), 2);
        group.throttled(2, 20, 7);

        let group = group.left().unwrap();

        assert!(!group.filtering());
        assert_eq!(group.throttle(), None);
        assert!(group.refresh.is_none());
        assert_eq!(group.shown.rows.len(), 1_000);
        assert!(matches!(group.shown.phase, Phase::CutOff { .. }));
    }

    #[test]
    fn leaving_drops_a_refresh_and_keeps_the_whole_rows() {
        let mut group = whole(3);
        group.refresh(query(""), scope(), 2);

        let group = group.left().unwrap();

        assert!(group.refresh.is_none());
        assert!(group.shown.is_whole());
        assert_eq!(group.shown.rows.len(), 3);
    }

    fn left_during_the_first_run() -> TodoGroup {
        let (mut group, _) = TodoGroup::start(query(""), scope(), 1);
        group.on_page(1, None, Ok((rows(0, 100), Some("t1".to_owned()))));
        group.left().unwrap()
    }

    #[test]
    fn leaving_during_the_first_run_keeps_the_landed_rows() {
        let group = left_during_the_first_run();

        assert_eq!(group.shown.rows.len(), 100);
        assert!(group.shown.in_first_run());
    }

    #[test]
    fn leaving_before_the_first_page_lands_drops_the_group() {
        let (group, _) = TodoGroup::start(query(""), scope(), 1);

        assert!(group.left().is_none());
    }

    #[test]
    fn a_new_first_run_runs_beside_the_kept_rows_and_swaps_in_when_it_lands() {
        let mut group = left_during_the_first_run();

        let asks = group.refresh(query(""), scope(), 2);

        assert_eq!(page_asked(&asks), Some(2));
        assert_eq!(group.shown.rows.len(), 100);
        assert_swaps_in_forty(&mut group);
    }

    #[test]
    fn a_new_first_run_failing_a_later_page_keeps_the_rows_with_try_again() {
        let mut group = left_during_the_first_run();
        group.refresh(query(""), scope(), 2);
        group.on_page(2, None, Ok((rows(0, 100), Some("n1".to_owned()))));

        let routed = group.on_page(2, Some("n1"), Err(JiraError::status(500, Vec::new())));

        assert_eq!(routed, Routed::Asks(Vec::new()));
        assert!(group.refresh.is_none());
        assert_eq!(group.shown.rows.len(), 100);
        assert!(matches!(
            &group.shown.phase,
            Phase::PageFailed { token: Some(token), .. } if token == "t1"
        ));
        assert_eq!(group.shown.count, CountState::Counting);
        assert_eq!(token_of(&group.try_again_page()), Some("t1".to_owned()));
    }

    #[test]
    fn a_refresh_of_a_whole_unfiltered_group_under_a_text_filter_stays_unfiltered() {
        let mut group = whole(30);

        let asks = group.refresh(query("export"), scope(), 2);

        assert_eq!(page_asked(&asks), Some(2));
        assert!(!group.filtering());
        assert_eq!(
            group.refresh.as_ref().map(|list| &list.query),
            Some(&query(""))
        );
        assert!(group.on_screen());
    }
}
