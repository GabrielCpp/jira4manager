use std::collections::HashMap;

use jira_api::{IssueRow, JiraError, Status};

use crate::jql::ListQuery;
use crate::state::groups::{Category, ListKind};
use crate::state::issue_filter::IssueFilter;
use crate::state::issue_list::{IssueList, PriorityOrder, RowPatch};
use crate::state::paged_list::{Ask, Departure, PageAnswer, PagedList, Phase};
use crate::state::refused_filter::{LineSource, RefusedLine};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterState {
    #[default]
    Idle,
    Waiting {
        dimmed: bool,
    },
    Filtering,
}

#[derive(Debug, Clone)]
pub struct KeptList {
    pub shown: PagedList,
    pub restart: Option<PagedList>,
}

impl KeptList {
    fn lists_mut(&mut self) -> impl Iterator<Item = &mut PagedList> {
        std::iter::once(&mut self.shown).chain(self.restart.as_mut())
    }

    fn lists(&self) -> impl Iterator<Item = &PagedList> {
        std::iter::once(&self.shown).chain(self.restart.as_ref())
    }

    #[must_use]
    pub fn query_of(&self, generation: u64) -> Option<&ListQuery> {
        self.lists()
            .find(|list| list.generation == generation)
            .map(|list| &list.query)
    }

    fn holds(&self, key: &str) -> bool {
        self.lists()
            .any(|list| list.rows.rows().iter().any(|row| row.key == key))
    }

    fn shows(&self, key: &str) -> bool {
        self.shown.rows.rows().iter().any(|row| row.key == key)
    }

    fn take_local(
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

    fn drop_local(&mut self, key: &str, departure: &Departure) -> Option<(IssueRow, Option<i64>)> {
        let mut dropped = None;
        for list in self.lists_mut() {
            if let Some(row) = list.drop_local(key, departure) {
                dropped.get_or_insert(row);
            }
        }
        dropped
    }

    fn returned(&mut self, key: &str) {
        for list in self.lists_mut() {
            list.returned(key);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    Shown,
    Excluded,
    Waiting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Paged,
    Landed,
    Refused(JiraError),
    RefreshFailed(String),
}

pub type Next<'a> = &'a mut dyn FnMut() -> u64;
pub type Queries = Vec<(ListKind, ListQuery)>;
pub type Asks = Vec<(ListKind, Ask)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routed {
    pub asks: Asks,
    pub stop: Vec<ListKind>,
    pub outcome: Outcome,
}

impl Routed {
    fn paged(asks: Asks) -> Self {
        Self {
            asks,
            stop: Vec::new(),
            outcome: Outcome::Paged,
        }
    }
}

#[derive(Debug, Clone)]
struct Parked {
    row: IssueRow,
    seen: Option<i64>,
}

impl Parked {
    fn take_jira(&mut self, seen: Option<i64>) -> bool {
        let fresher = match (seen, self.seen) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(seen), Some(held)) => seen >= held,
        };
        if fresher {
            self.seen = seen.max(self.seen);
        }
        fresher
    }
}

#[derive(Debug, Clone, Default)]
pub struct IssueLists {
    held: [Option<KeptList>; 2],
    done_visible: bool,
    state: FilterState,
    answered: IssueFilter,
    pending_ticks: IssueFilter,
    priorities: Vec<String>,
    parked: HashMap<String, Parked>,
    pub refused: RefusedLine,
}

fn tagged(kind: ListKind, asks: Vec<Ask>) -> Asks {
    asks.into_iter().map(|ask| (kind, ask)).collect()
}

impl IssueLists {
    #[must_use]
    pub fn state(&self) -> FilterState {
        self.state
    }

    #[must_use]
    pub fn idle(&self) -> bool {
        self.state == FilterState::Idle
    }

    #[must_use]
    pub fn dimmed(&self) -> bool {
        matches!(
            self.state,
            FilterState::Waiting { dimmed: true } | FilterState::Filtering
        )
    }

    #[must_use]
    pub fn answered(&self) -> &IssueFilter {
        &self.answered
    }

    #[must_use]
    pub fn kept(&self, kind: ListKind) -> Option<&KeptList> {
        self.held[kind.index()].as_ref()
    }

    #[must_use]
    pub fn shown(&self, kind: ListKind) -> Option<&PagedList> {
        self.kept(kind).map(|kept| &kept.shown)
    }

    fn kept_mut(&mut self, kind: ListKind) -> Option<&mut KeptList> {
        self.held[kind.index()].as_mut()
    }

    #[must_use]
    pub fn done_visible(&self) -> bool {
        self.done_visible
    }

    #[cfg(test)]
    pub fn set_done_visible(&mut self, visible: bool) {
        self.done_visible = visible;
    }

    #[must_use]
    pub fn visible_kinds(&self) -> Vec<ListKind> {
        ListKind::ALL
            .into_iter()
            .filter(|kind| *kind == ListKind::Open || self.done_visible)
            .filter(|kind| self.kept(*kind).is_some())
            .collect()
    }

    pub fn visible(&self) -> impl Iterator<Item = &PagedList> {
        self.visible_kinds()
            .into_iter()
            .filter_map(|kind| self.shown(kind))
    }

    pub fn rows(&self) -> impl Iterator<Item = &IssueRow> {
        self.visible().flat_map(|list| list.rows.rows())
    }

    #[must_use]
    pub fn query_of(&self, kind: ListKind, generation: u64) -> Option<&ListQuery> {
        self.kept(kind)?.query_of(generation)
    }

    #[must_use]
    pub fn restarting(&self) -> bool {
        self.held
            .iter()
            .flatten()
            .any(|kept| kept.restart.is_some())
    }

    #[must_use]
    pub fn shows_skeleton(&self) -> bool {
        self.visible()
            .all(|list| list.rows.is_empty() && list.loading() && !list.first_landed)
    }

    #[must_use]
    pub fn counts(&self) -> (usize, bool) {
        let rows = self.visible().map(|list| list.rows.len()).sum();
        let cut = self.visible().any(|list| !list.is_whole());
        (rows, cut)
    }

    #[must_use]
    pub fn paging(&self) -> bool {
        self.visible().any(PagedList::loading)
    }

    #[cfg(test)]
    #[must_use]
    pub fn unreadable(&self) -> bool {
        self.visible()
            .any(|list| matches!(list.phase, Phase::FailedEmpty { .. }))
    }

    #[must_use]
    pub fn empty_and_whole(&self) -> bool {
        self.visible()
            .all(|list| list.is_whole() && list.rows.is_empty())
    }

    pub fn start(&mut self, kind: ListKind, query: ListQuery, generation: u64) -> Vec<Ask> {
        let (shown, asks) = PagedList::start(query, generation);
        self.held[kind.index()] = Some(KeptList {
            shown,
            restart: None,
        });
        asks
    }

    pub fn settled(&mut self, kind: ListKind, query: ListQuery, generation: u64) {
        self.held[kind.index()] = Some(KeptList {
            shown: PagedList::empty(query, generation),
            restart: None,
        });
    }

    pub fn settle_answer(&mut self, answered: &IssueFilter) {
        self.answered.clone_from(answered);
        self.pending_ticks.clone_from(answered);
    }

    pub fn discard_hidden_done(&mut self) {
        if !self.done_visible {
            self.held[ListKind::Done.index()] = None;
        }
    }

    pub fn tick(&mut self) -> Vec<ListKind> {
        let dimmed = self.dimmed();
        self.state = FilterState::Waiting { dimmed };
        self.drop_restarts()
    }

    fn drop_restarts(&mut self) -> Vec<ListKind> {
        let mut dropped = Vec::new();
        for kind in ListKind::ALL {
            if let Some(kept) = self.kept_mut(kind)
                && kept.restart.take().is_some()
            {
                dropped.push(kind);
            }
        }
        dropped
    }

    pub fn begin_filtering(&mut self) -> Vec<ListKind> {
        self.state = FilterState::Filtering;
        self.drop_restarts()
    }

    pub fn send(&mut self, queries: Queries, ticked: &IssueFilter, next: Next) -> Asks {
        self.state = FilterState::Filtering;
        self.restart_all(queries, ticked, next)
    }

    pub fn refresh(&mut self, queries: Queries, ticked: &IssueFilter, next: Next) -> Asks {
        if !self.idle() || self.refused.message().is_some() {
            self.state = FilterState::Filtering;
        }
        self.restart_all(queries, ticked, next)
    }

    fn restart_all(&mut self, queries: Queries, ticked: &IssueFilter, next: Next) -> Asks {
        self.pending_ticks = ticked.clone();
        let mut asks = Vec::new();
        for (kind, query) in queries {
            let generation = next();
            let fresh = self
                .kept(kind)
                .is_none_or(|kept| kept.shown.rows.is_empty() && !kept.shown.is_whole());
            if fresh {
                asks.extend(tagged(kind, self.start(kind, query, generation)));
                continue;
            }
            let suspended = next();
            if let Some(kept) = self.kept_mut(kind) {
                kept.shown.restamp(suspended);
                let (restart, first) = PagedList::start(query, generation);
                kept.restart = Some(restart);
                asks.extend(tagged(kind, first));
            }
        }
        asks
    }

    pub fn press(&mut self, kind: ListKind) -> Vec<Ask> {
        if self.dimmed() || self.restarting() {
            return Vec::new();
        }
        let Some(kept) = self.kept_mut(kind) else {
            return Vec::new();
        };
        match kept.shown.phase {
            Phase::CutOff { .. } => kept.shown.load_more(),
            Phase::PageFailed { .. } => kept.shown.try_again_page(),
            _ => Vec::new(),
        }
    }

    pub fn ask_again(&mut self, kind: ListKind, query: ListQuery, generation: u64) -> Vec<Ask> {
        let failed = self
            .shown(kind)
            .is_some_and(|list| matches!(list.phase, Phase::FailedEmpty { .. }));
        if !failed || self.restarting() {
            return Vec::new();
        }
        self.start(kind, query, generation)
    }

    pub fn show_done_on(
        &mut self,
        answered: ListQuery,
        current: ListQuery,
        next: &mut dyn FnMut() -> u64,
    ) -> Asks {
        self.done_visible = true;
        let kind = ListKind::Done;
        let mut asks = Vec::new();
        let generation = next();
        if self.kept(kind).is_some() {
            if let Some(kept) = self.kept_mut(kind) {
                kept.shown.restamp(generation);
                asks.extend(tagged(kind, kept.shown.resume()));
            }
        } else {
            asks.extend(tagged(kind, self.start(kind, answered, generation)));
        }
        if self.state == FilterState::Filtering {
            let generation = next();
            if let Some(kept) = self.kept_mut(kind) {
                let (restart, first) = PagedList::start(current, generation);
                kept.restart = Some(restart);
                asks.extend(tagged(kind, first));
            }
        }
        asks
    }

    pub fn show_done_off(&mut self) -> Routed {
        self.done_visible = false;
        let kind = ListKind::Done;
        let mut stop = Vec::new();
        let mut was_pending = false;
        if let Some(kept) = self.kept_mut(kind) {
            was_pending = kept.restart.take().is_some() || kept.shown.awaits_first_page();
            if !kept.shown.stop() {
                self.held[kind.index()] = None;
            }
            stop.push(kind);
        }
        let mut routed = Routed {
            asks: Vec::new(),
            stop,
            outcome: Outcome::Paged,
        };
        if self.state == FilterState::Filtering && was_pending && self.first_pages_in() {
            self.land_all();
            routed.outcome = Outcome::Landed;
        }
        routed
    }

    fn first_pages_in(&self) -> bool {
        self.held.iter().flatten().all(|kept| match &kept.restart {
            Some(restart) => restart.first_landed,
            None => !kept.shown.awaits_first_page(),
        })
    }

    fn land_all(&mut self) {
        for kept in self.held.iter_mut().flatten() {
            if let Some(restart) = kept.restart.take() {
                kept.shown = restart;
            }
        }
        self.answered.clone_from(&self.pending_ticks);
        self.state = FilterState::Idle;
    }

    pub fn leave(&mut self) -> Vec<ListKind> {
        self.state = FilterState::Idle;
        let mut stopped = Vec::new();
        for kind in ListKind::ALL {
            let Some(kept) = self.kept_mut(kind) else {
                continue;
            };
            kept.restart = None;
            if !kept.shown.stop() {
                self.held[kind.index()] = None;
            }
            stopped.push(kind);
        }
        stopped
    }

    pub fn on_page(
        &mut self,
        kind: ListKind,
        generation: u64,
        token: Option<&str>,
        answer: PageAnswer,
        next: &mut dyn FnMut() -> u64,
    ) -> Option<Routed> {
        let error = answer.as_ref().err().cloned();
        let grouped = self.state == FilterState::Filtering;
        let kept = self.kept_mut(kind)?;
        if let Some(restart) = kept
            .restart
            .as_mut()
            .filter(|restart| restart.generation == generation)
        {
            let asks = tagged(kind, restart.on_page(token, answer));
            if let Phase::FailedEmpty { line } = &restart.phase {
                let line = line.clone();
                return Some(self.restart_failed(kind, error, line, grouped, next));
            }
            return Some(self.land(kind, asks, grouped));
        }
        if kept.shown.generation == generation && kept.restart.is_none() {
            let asks = tagged(kind, kept.shown.on_page(token, answer));
            if !grouped {
                return Some(Routed::paged(asks));
            }
            if let Phase::FailedEmpty { line } = &kept.shown.phase {
                let line = line.clone();
                return Some(self.restart_failed(kind, error, line, grouped, next));
            }
            return Some(self.land(kind, asks, grouped));
        }
        None
    }

    fn restart_failed(
        &mut self,
        kind: ListKind,
        error: Option<JiraError>,
        line: String,
        grouped: bool,
        next: &mut dyn FnMut() -> u64,
    ) -> Routed {
        let kinds: Vec<ListKind> = if grouped {
            ListKind::ALL.to_vec()
        } else {
            vec![kind]
        };
        let mut stop = Vec::new();
        let mut asks = Vec::new();
        for kind in kinds {
            let Some(kept) = self.kept_mut(kind) else {
                continue;
            };
            if kept.restart.take().is_some() {
                stop.push(kind);
            }
            let generation = next();
            kept.shown.restamp(generation);
            let resumed = kept.shown.resume();
            asks.extend(tagged(kind, resumed));
        }
        if grouped || !self.restarting() {
            self.state = FilterState::Idle;
        }
        let outcome = match (grouped, error) {
            (true, Some(error)) => Outcome::Refused(error),
            _ => Outcome::RefreshFailed(line),
        };
        Routed {
            asks,
            stop,
            outcome,
        }
    }

    fn land(&mut self, kind: ListKind, asks: Asks, grouped: bool) -> Routed {
        if grouped {
            if self.first_pages_in() {
                self.land_all();
                return Routed {
                    asks,
                    stop: Vec::new(),
                    outcome: Outcome::Landed,
                };
            }
            return Routed::paged(asks);
        }
        let landed = self
            .kept(kind)
            .and_then(|kept| kept.restart.as_ref())
            .is_some_and(|restart| restart.first_landed);
        if !landed {
            return Routed::paged(asks);
        }
        if let Some(kept) = self.kept_mut(kind)
            && let Some(restart) = kept.restart.take()
        {
            kept.shown = restart;
        }
        self.answered.clone_from(&self.pending_ticks);
        Routed {
            asks,
            stop: Vec::new(),
            outcome: Outcome::Landed,
        }
    }

    pub fn send_again(&mut self, queries: Queries, ticked: &IssueFilter, next: Next) -> Asks {
        if !self.idle() || self.refused.source() != Some(LineSource::Filters) {
            return Vec::new();
        }
        self.send(queries, ticked, next)
    }

    pub fn lists_mut(&mut self) -> impl Iterator<Item = &mut IssueList> {
        self.held
            .iter_mut()
            .flatten()
            .flat_map(KeptList::lists_mut)
            .map(|list| &mut list.rows)
    }

    pub fn learn_priorities(&mut self, ids: Vec<String>) {
        if !ids.is_empty() {
            self.priorities = ids;
        }
    }

    pub fn place(&mut self, row: &IssueRow, category: Category) -> Option<Taken> {
        let order = self.priority_order();
        let kind = ListKind::of(category);
        Some(self.kept_mut(kind)?.take_local(row, None, &order, true))
    }

    #[must_use]
    pub fn priority_order(&self) -> PriorityOrder {
        PriorityOrder::learn(
            &self.priorities,
            self.held
                .iter()
                .flatten()
                .flat_map(|kept| kept.lists().map(PagedList::listed)),
        )
    }

    pub fn settle_local(&mut self) {
        let order = self.priority_order();
        for kept in self.held.iter_mut().flatten() {
            for list in kept.lists_mut() {
                list.settle_local(&order);
            }
        }
        self.refresh_parked();
    }

    fn refresh_parked(&mut self) {
        let listed: Vec<(IssueRow, Option<i64>)> = self
            .held
            .iter()
            .flatten()
            .flat_map(|kept| kept.lists().flat_map(PagedList::listed_stamped))
            .filter(|(row, _)| self.parked.contains_key(&row.key))
            .map(|(row, stamp)| (row.clone(), stamp))
            .collect();
        for (row, stamp) in listed {
            if let Some(parked) = self.parked.get_mut(&row.key)
                && parked.take_jira(stamp)
            {
                let status = parked.row.fields.status.clone();
                parked.row = row;
                parked.row.fields.status = status;
            }
        }
    }

    pub fn move_row(&mut self, key: &str, status: &Status, category: Category, at: Option<i64>) {
        let order = self.priority_order();
        for list in self.lists_mut() {
            list.set_status(key, status);
        }
        if let Some(parked) = self.parked.get_mut(key) {
            parked.row.fields.status = status.clone();
        }
        let target = ListKind::of(category);
        if let Some(kept) = self.kept_mut(target) {
            kept.returned(key);
        }
        let departure = Departure::new(status, at);
        let mut dropped = None;
        for kind in ListKind::ALL.into_iter().filter(|kind| *kind != target) {
            if let Some(kept) = self.kept_mut(kind)
                && let Some(row) = kept.drop_local(key, &departure)
            {
                dropped.get_or_insert(row);
            }
        }
        let held = self.parked.remove(key);
        let mut parked = match (dropped, held) {
            (Some((row, seen)), Some(mut held)) => {
                if held.take_jira(seen) {
                    held.row = row;
                }
                held
            }
            (Some((row, seen)), None) => Parked { row, seen },
            (None, Some(held)) => held,
            (None, None) => return,
        };
        parked.row.fields.status = status.clone();
        if self.kept(target).is_some_and(|kept| kept.holds(key)) {
            if !self.kept(target).is_some_and(|kept| kept.shows(key)) {
                self.parked.insert(key.to_owned(), parked);
            }
            return;
        }
        let taken = self
            .kept_mut(target)
            .map(|kept| kept.take_local(&parked.row, parked.seen, &order, false));
        if taken != Some(Taken::Shown) {
            self.parked.insert(key.to_owned(), parked);
        }
    }

    pub fn parked_row(&mut self, key: &str) -> Option<&mut IssueRow> {
        self.parked.get_mut(key).map(|parked| &mut parked.row)
    }

    pub fn offer_parked(&mut self, key: &str, patch: &RowPatch, seen: Option<i64>) {
        if let Some(parked) = self.parked.get_mut(key)
            && parked.take_jira(seen)
        {
            patch.write_row(&mut parked.row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::{to_do_rows, token_of};

    fn query(kind: ListKind) -> ListQuery {
        ListQuery::of(
            kind,
            "ACME",
            &["1".to_owned(), "2".to_owned()],
            &IssueFilter::default(),
        )
    }

    fn ticked(id: &str) -> IssueFilter {
        IssueFilter {
            types: vec![id.to_owned()],
            ..IssueFilter::default()
        }
    }

    fn filtered(kind: ListKind, id: &str) -> ListQuery {
        ListQuery::of(kind, "ACME", &["1".to_owned(), "2".to_owned()], &ticked(id))
    }

    fn send_filtered(
        lists: &mut IssueLists,
        kinds: &[ListKind],
        next: &mut dyn FnMut() -> u64,
    ) -> Asks {
        let queries = kinds
            .iter()
            .map(|kind| (*kind, filtered(*kind, "2")))
            .collect();
        lists.send(queries, &ticked("2"), next)
    }

    fn send_both(lists: &mut IssueLists, next: Next) -> (u64, u64) {
        let asks = send_filtered(lists, &[ListKind::Open, ListKind::Done], next);
        (
            generation_of(&asks, ListKind::Open),
            generation_of(&asks, ListKind::Done),
        )
    }

    fn counter() -> impl FnMut() -> u64 {
        let mut at = 100;
        move || {
            at += 1;
            at
        }
    }

    fn page(from: usize, to: usize, next: Option<&str>) -> (Vec<IssueRow>, Option<String>) {
        (to_do_rows(from, to), next.map(str::to_owned))
    }

    fn failure() -> PageAnswer {
        Err(JiraError::status(500, Vec::new()))
    }

    fn open_with_rows(rows: usize, next: Option<&str>) -> IssueLists {
        let mut lists = IssueLists::default();
        lists.start(ListKind::Open, query(ListKind::Open), 1);
        let mut next_generation = counter();
        lists.on_page(
            ListKind::Open,
            1,
            None,
            Ok(page(0, rows, next)),
            &mut next_generation,
        );
        lists
    }

    fn with_done(mut lists: IssueLists) -> IssueLists {
        lists.set_done_visible(true);
        lists.start(ListKind::Done, query(ListKind::Done), 2);
        lists.on_page(
            ListKind::Done,
            2,
            None,
            Ok(page(90, 92, None)),
            &mut counter(),
        );
        lists
    }

    fn generation_of(asks: &[(ListKind, Ask)], kind: ListKind) -> u64 {
        asks.iter()
            .find(|(of, _)| *of == kind)
            .map(|(_, ask)| ask.generation)
            .unwrap_or_default()
    }

    fn page_to(
        lists: &mut IssueLists,
        (kind, generation): (ListKind, u64),
        answer: PageAnswer,
        next: &mut dyn FnMut() -> u64,
    ) -> Routed {
        lists
            .on_page(kind, generation, None, answer, next)
            .unwrap_or_else(|| Routed::paged(Vec::new()))
    }

    fn unreadable_open() -> IssueLists {
        let mut lists = IssueLists::default();
        lists.start(ListKind::Open, query(ListKind::Open), 1);
        lists.on_page(ListKind::Open, 1, None, failure(), &mut counter());
        lists
    }

    fn send_and_answer(
        lists: &mut IssueLists,
        answers: Vec<(ListKind, PageAnswer)>,
    ) -> Vec<Routed> {
        let mut next = counter();
        let kinds: Vec<ListKind> = answers.iter().map(|(kind, _)| *kind).collect();
        let asks = send_filtered(lists, &kinds, &mut next);
        answers
            .into_iter()
            .map(|(kind, answer)| {
                let generation = generation_of(&asks, kind);
                page_to(lists, (kind, generation), answer, &mut next)
            })
            .collect()
    }

    #[test]
    fn a_filter_sent_to_an_unreadable_list_lands_when_its_first_page_does() {
        let mut lists = unreadable_open();

        let routed = send_and_answer(&mut lists, vec![(ListKind::Open, Ok(page(50, 52, None)))]);

        assert_eq!(routed[0].outcome, Outcome::Landed);
        assert_eq!(lists.state(), FilterState::Idle);
        assert_eq!(lists.answered(), &ticked("2"));
    }

    #[test]
    fn a_filter_jira_refuses_on_an_unreadable_list_raises_the_refusal() {
        let mut lists = unreadable_open();
        let refusal = Err(JiraError::status(400, Vec::new()));

        let routed = send_and_answer(&mut lists, vec![(ListKind::Open, refusal)]);

        assert!(matches!(routed[0].outcome, Outcome::Refused(_)));
        assert!(!lists.dimmed());
    }

    #[test]
    fn a_filter_waits_for_the_list_started_in_place_and_the_list_restarted() {
        let mut lists = with_done(unreadable_open());
        let answers = vec![
            (ListKind::Done, Ok(page(90, 91, None))),
            (ListKind::Open, Ok(page(50, 52, None))),
        ];

        let routed = send_and_answer(&mut lists, answers);

        assert_eq!(routed[0].outcome, Outcome::Paged);
        assert_eq!(routed[1].outcome, Outcome::Landed);
        assert_eq!(lists.counts(), (3, false));
    }

    #[test]
    fn a_first_load_asks_page_one_and_reports_a_skeleton_until_rows_land() {
        let mut lists = IssueLists::default();

        let asks = lists.start(ListKind::Open, query(ListKind::Open), 1);

        assert_eq!(token_of(&asks), None);
        assert!(lists.shows_skeleton());
        let routed = lists.on_page(
            ListKind::Open,
            1,
            None,
            Ok(page(0, 3, None)),
            &mut counter(),
        );
        assert!(routed.is_some());
        assert!(!lists.shows_skeleton());
        assert_eq!(lists.counts(), (3, false));
    }

    #[test]
    fn a_tick_waits_without_asking_and_keeps_the_lists() {
        let mut lists = open_with_rows(5, Some("t1"));

        let dropped = lists.tick();

        assert_eq!(dropped, Vec::<ListKind>::new());
        assert_eq!(lists.state(), FilterState::Waiting { dimmed: false });
        assert!(!lists.dimmed());
        assert_eq!(lists.counts(), (5, true));
    }

    #[test]
    fn the_pause_end_sends_a_search_even_for_the_ticks_already_shown() {
        let mut lists = open_with_rows(5, None);
        lists.tick();

        let asks = lists.send(
            vec![(ListKind::Open, query(ListKind::Open))],
            &IssueFilter::default(),
            &mut counter(),
        );

        assert_eq!(asks.len(), 1);
        assert_eq!(lists.state(), FilterState::Filtering);
        assert!(lists.dimmed());
        assert_eq!(lists.counts(), (5, false));
    }

    #[test]
    fn a_filter_answer_replaces_the_list_and_sets_the_answered_ticks() {
        let mut lists = open_with_rows(5, Some("t1"));
        lists.tick();
        let mut next = counter();
        let asks = send_filtered(&mut lists, &[ListKind::Open], &mut next);
        let generation = generation_of(&asks, ListKind::Open);

        let routed = page_to(
            &mut lists,
            (ListKind::Open, generation),
            Ok(page(50, 52, None)),
            &mut next,
        );

        assert_eq!(routed.outcome, Outcome::Landed);
        assert_eq!(lists.state(), FilterState::Idle);
        assert_eq!(lists.answered(), &ticked("2"));
        assert_eq!(lists.counts(), (2, false));
    }

    #[test]
    fn both_lists_wait_for_each_other_before_either_is_swapped() {
        let mut lists = with_done(open_with_rows(5, None));
        let mut next = counter();
        let (open, done) = send_both(&mut lists, &mut next);

        let first = page_to(
            &mut lists,
            (ListKind::Open, open),
            Ok(page(50, 51, None)),
            &mut next,
        );

        assert_eq!(first.outcome, Outcome::Paged);
        assert_eq!(lists.counts(), (7, false));
        let second = page_to(
            &mut lists,
            (ListKind::Done, done),
            Ok(page(60, 62, None)),
            &mut next,
        );
        assert_eq!(second.outcome, Outcome::Landed);
        assert_eq!(lists.counts(), (3, false));
    }

    #[test]
    fn a_refused_search_drops_every_restart_and_resumes_the_chains_on_screen() {
        let mut lists = with_done(open_with_rows(5, Some("t1")));
        let mut next = counter();
        let asks = send_filtered(&mut lists, &[ListKind::Open, ListKind::Done], &mut next);
        let done = generation_of(&asks, ListKind::Done);

        let routed = page_to(&mut lists, (ListKind::Done, done), failure(), &mut next);

        assert!(matches!(routed.outcome, Outcome::Refused(_)));
        assert_eq!(routed.stop.len(), 2);
        assert_eq!(routed.asks.len(), 1);
        assert_eq!(routed.asks[0].0, ListKind::Open);
        assert_eq!(routed.asks[0].1.token.as_deref(), Some("t1"));
        assert_eq!(lists.state(), FilterState::Idle);
        assert!(!lists.restarting());
        assert_eq!(lists.counts(), (7, true));
    }

    #[test]
    fn a_late_page_of_a_suspended_chain_is_dropped() {
        let mut lists = open_with_rows(5, Some("t1"));
        let mut next = counter();
        lists.send(
            vec![(ListKind::Open, filtered(ListKind::Open, "2"))],
            &ticked("2"),
            &mut next,
        );

        let late = lists.on_page(
            ListKind::Open,
            1,
            Some("t1"),
            Ok(page(5, 8, None)),
            &mut next,
        );

        assert!(late.is_none());
        assert_eq!(lists.counts(), (5, true));
    }

    #[test]
    fn a_tick_while_filtering_drops_the_restarts_and_stays_dimmed() {
        let mut lists = open_with_rows(5, None);
        let mut next = counter();
        let asks = send_filtered(&mut lists, &[ListKind::Open], &mut next);
        let generation = generation_of(&asks, ListKind::Open);

        let dropped = lists.tick();
        let late = lists.on_page(
            ListKind::Open,
            generation,
            None,
            Ok(page(50, 52, None)),
            &mut next,
        );

        assert_eq!(dropped, [ListKind::Open]);
        assert!(late.is_none());
        assert_eq!(lists.state(), FilterState::Waiting { dimmed: true });
        assert!(lists.dimmed());
        assert_eq!(lists.counts(), (5, false));
    }

    fn cut_off_at_a_thousand() -> IssueLists {
        let mut lists = IssueLists::default();
        lists.start(ListKind::Open, query(ListKind::Open), 1);
        let mut next = counter();
        let mut token = None;
        for n in 0..10 {
            let next_token = format!("t{}", n + 1);
            let routed = lists
                .on_page(
                    ListKind::Open,
                    1,
                    token.as_deref(),
                    Ok(page(n * 100, n * 100 + 100, Some(&next_token))),
                    &mut next,
                )
                .unwrap_or_else(|| Routed::paged(Vec::new()));
            token = routed.asks.first().and_then(|(_, ask)| ask.token.clone());
        }
        lists
    }

    #[test]
    fn a_press_asks_the_next_run_only_when_cut_off_and_not_dimmed() {
        let mut lists = cut_off_at_a_thousand();
        assert_eq!(lists.counts(), (1000, true));

        let waiting = lists.tick();
        assert_eq!(waiting, Vec::new());
        assert_eq!(lists.press(ListKind::Open).len(), 1);
        assert_eq!(lists.press(ListKind::Open), Vec::<Ask>::new());

        let mut dimmed = cut_off_at_a_thousand();
        dimmed.begin_filtering();
        assert_eq!(dimmed.press(ListKind::Open), Vec::<Ask>::new());
    }

    #[test]
    fn an_idle_refresh_restarts_each_list_alone_and_keeps_the_old_one_until_its_first_page() {
        let mut lists = open_with_rows(5, Some("t1"));
        let mut next = counter();

        let asks = lists.refresh(
            vec![(ListKind::Open, query(ListKind::Open))],
            &IssueFilter::default(),
            &mut next,
        );

        assert_eq!(lists.state(), FilterState::Idle);
        assert!(lists.restarting());
        assert_eq!(lists.counts(), (5, true));
        let generation = generation_of(&asks, ListKind::Open);
        let routed = page_to(
            &mut lists,
            (ListKind::Open, generation),
            Ok(page(0, 2, None)),
            &mut next,
        );
        assert_eq!(routed.outcome, Outcome::Landed);
        assert_eq!(lists.counts(), (2, false));
    }

    #[test]
    fn a_failed_refresh_first_page_keeps_the_old_list_and_reports_the_line() {
        let mut lists = open_with_rows(5, None);
        let mut next = counter();
        let asks = lists.refresh(
            vec![(ListKind::Open, query(ListKind::Open))],
            &IssueFilter::default(),
            &mut next,
        );
        let generation = generation_of(&asks, ListKind::Open);

        let routed = page_to(
            &mut lists,
            (ListKind::Open, generation),
            failure(),
            &mut next,
        );

        assert!(matches!(routed.outcome, Outcome::RefreshFailed(_)));
        assert_eq!(lists.counts(), (5, false));
        assert!(!lists.restarting());
    }

    #[test]
    fn a_refresh_while_refused_goes_to_filtering_at_once() {
        let mut lists = open_with_rows(5, None);
        lists.refused.raise(LineSource::Filters, "no".to_owned());

        lists.refresh(
            vec![(ListKind::Open, query(ListKind::Open))],
            &IssueFilter::default(),
            &mut counter(),
        );

        assert_eq!(lists.state(), FilterState::Filtering);
    }

    #[test]
    fn leaving_stops_a_running_chain_and_drops_a_list_with_no_rows() {
        let mut lists = open_with_rows(5, Some("t1"));
        lists.set_done_visible(true);
        lists.start(ListKind::Done, query(ListKind::Done), 2);
        lists.tick();

        let stopped = lists.leave();

        assert_eq!(stopped, [ListKind::Open, ListKind::Done]);
        assert_eq!(lists.state(), FilterState::Idle);
        assert!(lists.shown(ListKind::Done).is_none());
        assert!(matches!(
            lists.shown(ListKind::Open).map(|list| &list.phase),
            Some(Phase::CutOff { .. })
        ));
    }

    #[test]
    fn show_done_on_starts_the_done_list_with_the_answered_types_and_joins_a_filter_in_flight() {
        let mut lists = open_with_rows(5, None);
        let mut next = counter();
        lists.send(
            vec![(ListKind::Open, filtered(ListKind::Open, "2"))],
            &ticked("2"),
            &mut next,
        );

        let asks = lists.show_done_on(
            query(ListKind::Done),
            filtered(ListKind::Done, "2"),
            &mut next,
        );

        assert_eq!(asks.len(), 2);
        assert!(
            lists
                .kept(ListKind::Done)
                .is_some_and(|kept| kept.restart.is_some())
        );
    }

    #[test]
    fn show_done_off_while_filtering_settles_the_open_answer_when_it_has_landed() {
        let mut lists = with_done(open_with_rows(5, None));
        let mut next = counter();
        let (open, _) = send_both(&mut lists, &mut next);
        page_to(
            &mut lists,
            (ListKind::Open, open),
            Ok(page(50, 51, None)),
            &mut next,
        );

        let routed = lists.show_done_off();

        assert_eq!(routed.outcome, Outcome::Landed);
        assert_eq!(lists.state(), FilterState::Idle);
        assert_eq!(lists.counts(), (1, false));
    }

    #[test]
    fn show_done_off_while_filtering_settles_a_list_started_in_place_that_has_landed() {
        let mut lists = with_done(unreadable_open());
        let mut next = counter();
        let (open, _) = send_both(&mut lists, &mut next);
        let paged = page_to(
            &mut lists,
            (ListKind::Open, open),
            Ok(page(50, 51, None)),
            &mut next,
        );
        assert_eq!(paged.outcome, Outcome::Paged);

        let routed = lists.show_done_off();

        assert_eq!(routed.outcome, Outcome::Landed);
        assert_eq!(lists.state(), FilterState::Idle);
        assert_eq!(lists.answered(), &ticked("2"));
        assert!(!lists.dimmed());
    }

    #[test]
    fn a_hidden_done_list_is_discarded_on_demand() {
        let mut lists = with_done(open_with_rows(5, None));
        lists.show_done_off();
        assert!(lists.kept(ListKind::Done).is_some());

        lists.discard_hidden_done();

        assert!(lists.kept(ListKind::Done).is_none());
    }

    #[test]
    fn a_failed_first_load_is_asked_again_alone() {
        let mut lists = IssueLists::default();
        lists.start(ListKind::Open, query(ListKind::Open), 1);
        lists.on_page(ListKind::Open, 1, None, failure(), &mut counter());
        assert!(lists.unreadable());

        let asks = lists.ask_again(ListKind::Open, query(ListKind::Open), 5);

        assert_eq!(asks.len(), 1);
        assert!(!lists.unreadable());
    }

    #[test]
    fn the_filter_is_sent_again_only_while_idle_with_a_line_up() {
        let mut lists = open_with_rows(5, None);
        let queries = || vec![(ListKind::Open, query(ListKind::Open))];
        assert_eq!(
            lists.send_again(queries(), &IssueFilter::default(), &mut counter()),
            Vec::new()
        );

        lists.refused.raise(LineSource::Filters, "no".to_owned());
        assert_eq!(
            lists
                .send_again(queries(), &IssueFilter::default(), &mut counter())
                .len(),
            1
        );
        assert_eq!(
            lists.send_again(queries(), &IssueFilter::default(), &mut counter()),
            Vec::new()
        );
    }
}
