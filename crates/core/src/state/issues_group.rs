use std::collections::{HashMap, HashSet};

use jira_api::{IssueRow, JiraError, Status};

use crate::copy;
use crate::jql::{ListQuery, Picks};
use crate::state::groups::{Category, GroupKind};
use crate::state::issue_list::{IssueList, PriorityOrder, RowPatch};
use crate::state::paged_list::{Ask, Departure, Header, PageAnswer, PagedList, Phase, Run};
use crate::state::refused_filter::RefusedLine;
use crate::state::seen_rows::SeenRows;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Throttle {
    pub seconds: u64,
    pub label: String,
    pub tick: u64,
    pub since: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    Filter,
    Refresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwedBy {
    Visit,
    Refresh,
}

#[derive(Debug, Clone)]
pub struct Pending {
    pub list: PagedList,
    pub throttle: Option<Throttle>,
    pub sent: Sent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    chosen: Option<String>,
    text: Option<String>,
    picks: Picks,
}

#[derive(Debug, Clone)]
pub struct IssuesGroup {
    pub shown: PagedList,
    pub scope: Vec<String>,
    pub pending: Option<Pending>,
    pub refresh: Option<PagedList>,
    pub paused: bool,
    owed_read: Option<u64>,
    visit: u64,
    gave_up: bool,
    chosen: Option<String>,
    held: Option<Asked>,
    counts_filter: bool,
    refused: Option<Asked>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    Shown,
    Excluded,
    Waiting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Routed {
    Asks(Vec<Ask>),
    Refreshed(Vec<Ask>),
    RefreshFailed(String),
    Refused(Vec<Ask>, String, ListQuery),
    Unanswered(Vec<Ask>, ListQuery),
}

fn list_in(
    scope: &[String],
    query: ListQuery,
    generation: u64,
    chosen: Option<&str>,
) -> (PagedList, Vec<Ask>) {
    let narrowed = !query.is_unfiltered(scope);
    let (mut list, asks) = PagedList::start(query, generation);
    list.narrowed = narrowed;
    list.by_chip = chosen.is_some();
    (list, asks)
}

impl IssuesGroup {
    #[must_use]
    pub fn start(
        query: ListQuery,
        scope: Vec<String>,
        generation: u64,
        chosen: Option<&str>,
    ) -> (Self, Vec<Ask>) {
        let (shown, asks) = list_in(&scope, query, generation, chosen);
        let group = Self {
            shown,
            scope,
            pending: None,
            refresh: None,
            paused: false,
            owed_read: None,
            visit: 0,
            gave_up: false,
            chosen: chosen.map(str::to_owned),
            held: None,
            counts_filter: false,
            refused: None,
        };
        (group, asks)
    }

    #[must_use]
    pub fn settled(query: ListQuery, scope: Vec<String>, generation: u64) -> Self {
        let mut shown = PagedList::empty(query, generation);
        shown.narrowed = !shown.query.is_unfiltered(&scope);
        Self {
            shown,
            scope,
            pending: None,
            refresh: None,
            paused: false,
            owed_read: None,
            visit: 0,
            gave_up: false,
            chosen: None,
            held: None,
            counts_filter: false,
            refused: None,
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

    pub fn try_again(&mut self, query: ListQuery, generation: u64, known_cut: bool) -> Vec<Ask> {
        let failed = matches!(self.shown.phase, Phase::FailedEmpty { .. });
        if !failed || self.filtering() {
            return Vec::new();
        }
        let query = if self.takes_filters(known_cut) {
            query
        } else {
            ListQuery::unfiltered(query.kind, &query.project, &self.scope)
        };
        self.restart(query, generation)
    }

    fn list(&self, query: ListQuery, generation: u64) -> (PagedList, Vec<Ask>) {
        list_in(&self.scope, query, generation, self.chosen.as_deref())
    }

    fn restart(&mut self, query: ListQuery, generation: u64) -> Vec<Ask> {
        let (list, asks) = self.list(query, generation);
        self.show(list);
        self.pending = None;
        self.refresh = None;
        self.paused = false;
        self.held = None;
        self.counts_filter = false;
        self.refused = None;
        asks
    }

    fn show(&mut self, list: PagedList) {
        self.shown = list;
        self.counts_filter &= self.shown.header() == Header::Counting;
    }

    pub fn owes_read(&mut self, read: u64, by: OwedBy) {
        if by == OwedBy::Visit {
            self.visit = read;
        }
        self.owed_read = Some(read);
        self.gave_up = false;
        self.held = None;
        if self.kind() != GroupKind::ToDo {
            self.refused = None;
        }
    }

    fn stale(&self) -> bool {
        self.owed_read.is_some_and(|read| self.shown.sent < read)
    }

    fn gave_up_read(&mut self, sent: u64) {
        self.gave_up |= self.owed_read.is_some_and(|read| read < sent);
    }

    #[must_use]
    pub fn needs_read(&self, scope: &[String]) -> bool {
        (self.stale() && !self.gave_up) || self.scope != scope
    }

    fn withdraw_re_read(&mut self) {
        if let Some(refresh) = self.refresh.take() {
            self.owed_read = self.owed_read.max(Some(refresh.sent));
        }
    }

    pub fn set_chosen_type(&mut self, chosen: Option<&str>) {
        self.chosen = chosen.map(str::to_owned);
    }

    fn reads_chosen_type(&self) -> bool {
        let read = &self.shown.query.type_ids;
        self.chosen
            .as_ref()
            .is_none_or(|chosen| read.is_empty() || read.contains(chosen))
    }

    #[must_use]
    pub fn left(mut self) -> Option<Self> {
        self.paused = false;
        self.counts_filter = false;
        self.owed_read = self.owed_read.max(Some(self.shown.sent + 1));
        self.pending = None;
        self.refresh = None;
        self.shown.halt();
        if self.shown.in_first_run() {
            return (!self.shown.rows.is_empty()).then_some(self);
        }
        self.shown.resume_halted(copy::ISSUES_FAILED);
        Some(self)
    }

    #[must_use]
    pub fn left_view(self) -> Option<Self> {
        if self.waits_on_filter() {
            return Some(self);
        }
        self.left()
    }

    #[must_use]
    pub fn waits_on_filter(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.sent == Sent::Filter)
    }

    #[must_use]
    pub fn waits(&self) -> bool {
        self.pending.is_some()
    }

    pub fn open_failed(&mut self) -> Vec<Ask> {
        if self.busy() {
            return Vec::new();
        }
        self.put_back(copy::ISSUES_FAILED)
    }

    fn put_back(&mut self, line: &str) -> Vec<Ask> {
        if self.shown.in_first_run() {
            self.shown.fail_halted(line);
        } else {
            self.shown.resume_halted(line);
        }
        self.shown.count_owed().into_iter().collect()
    }

    fn settle(&mut self) -> Vec<Ask> {
        self.pending = None;
        self.shown.settle_halted()
    }

    pub fn retire(&mut self, generation: u64) {
        self.pending = None;
        self.withdraw_re_read();
        self.shown.halt();
        self.shown.restamp(generation);
        self.paused = true;
    }

    pub fn end_pause(&mut self, query: ListQuery, generation: u64) -> Vec<Ask> {
        self.paused = false;
        if self.on_screen() || query == self.shown.query {
            if self.stale() {
                let scope = self.scope.clone();
                return self.refresh(query, scope, generation, false);
            }
            return self.shown.settle_halted();
        }
        self.ask(query, generation, Sent::Filter)
    }

    #[must_use]
    pub fn asks_filter_for(&self, query: &ListQuery) -> bool {
        !self.on_screen()
            && (self.shown.is_whole() || !self.shown.rows.is_empty())
            && *query != self.shown.query
    }

    #[must_use]
    pub fn on_screen(&self) -> bool {
        self.idle_unfiltered() && (self.shown.is_whole() || self.shown.arriving())
    }

    fn idle_unfiltered(&self) -> bool {
        self.pending.is_none() && !self.paused && !self.lists_a_filter() && self.reads_chosen_type()
    }

    #[must_use]
    pub fn whole(&self) -> bool {
        self.on_screen() && self.shown.is_whole()
    }

    #[must_use]
    pub fn fails_unfiltered(&self) -> bool {
        self.idle_unfiltered() && matches!(self.shown.phase, Phase::FailedEmpty { .. })
    }

    #[must_use]
    pub fn asks_jira(&self) -> bool {
        !self.on_screen() && !self.fails_unfiltered()
    }

    #[must_use]
    pub fn takes_filters(&self, known_cut: bool) -> bool {
        self.asks_jira() || (known_cut && self.fails_unfiltered())
    }

    #[must_use]
    pub fn lists_a_filter(&self) -> bool {
        self.shown.narrowed
    }

    #[must_use]
    pub fn filtering(&self) -> bool {
        self.paused || self.pending.is_some()
    }

    #[must_use]
    pub fn in_filter_spell(&self) -> bool {
        self.filtering() || self.owes_filter_count()
    }

    fn owes_filter_count(&self) -> bool {
        self.counts_filter && self.shown.header() == Header::Counting
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        self.filtering() || self.refresh.is_some()
    }

    #[must_use]
    pub fn current_query(&self) -> &ListQuery {
        self.pending
            .as_ref()
            .map_or(&self.shown.query, |pending| &pending.list.query)
    }

    pub fn filter(&mut self, query: ListQuery, generation: u64, known_cut: bool) -> Vec<Ask> {
        if !self.takes_filters(known_cut)
            || query == *self.current_query()
            || (self.holds_back(&query)
                && (self.kind() == GroupKind::ToDo || self.held == Some(self.asked(&query))))
        {
            return Vec::new();
        }
        self.ask(query, generation, Sent::Filter)
    }

    fn asked(&self, query: &ListQuery) -> Asked {
        Asked {
            chosen: self.chosen.clone(),
            text: query.text.clone(),
            picks: query.picks.clone(),
        }
    }

    fn holds_back(&self, query: &ListQuery) -> bool {
        let asked = Some(self.asked(query));
        self.held == asked || self.refused == asked
    }

    #[must_use]
    pub fn retry_ready(&self) -> bool {
        !self.busy() && !matches!(self.shown.phase, Phase::Running { .. })
    }

    pub fn try_filter_again(&mut self, query: ListQuery, generation: u64) -> Vec<Ask> {
        if !self.retry_ready() || query == self.shown.query {
            return Vec::new();
        }
        self.ask(query, generation, Sent::Filter)
    }

    fn ask(&mut self, query: ListQuery, generation: u64, sent: Sent) -> Vec<Ask> {
        self.paused = false;
        self.counts_filter = false;
        self.refused = None;
        self.held = None;
        self.shown.halt();
        self.withdraw_re_read();
        let (list, asks) = self.list(query, generation);
        self.pending = Some(Pending {
            list,
            throttle: None,
            sent,
        });
        asks
    }

    #[cfg(test)]
    pub fn on_page(&mut self, generation: u64, token: Option<&str>, answer: PageAnswer) -> Routed {
        self.on_tried_page(generation, token, answer, false)
    }

    pub fn on_tried_page(
        &mut self,
        generation: u64,
        token: Option<&str>,
        answer: PageAnswer,
        tries_spent: bool,
    ) -> Routed {
        if let Some(pending) = self.pending.as_mut()
            && pending.list.generation == generation
        {
            let refusal = answer
                .as_ref()
                .err()
                .and_then(|error| copy::refused_filter_line(error, tries_spent));
            let sent = pending.sent;
            let sent_at = pending.list.sent;
            let asks = pending.list.on_page(token, answer);
            if matches!(pending.list.phase, Phase::FailedEmpty { .. }) {
                let query = pending.list.query.clone();
                let settled = self.settle();
                if sent == Sent::Refresh {
                    self.gave_up_read(sent_at);
                }
                if refusal.is_some() && sent == Sent::Filter {
                    self.refused = Some(self.asked(&query));
                }
                return match (refusal, sent) {
                    (Some(message), Sent::Filter) => Routed::Refused(settled, message, query),
                    (None, Sent::Filter) => Routed::Unanswered(settled, query),
                    (_, Sent::Refresh) => Routed::Asks(settled),
                };
            }
            if let Some(pending) = self.pending.take() {
                self.counts_filter = pending.sent == Sent::Filter;
                self.show(pending.list);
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
                    let sent_at = refresh.sent;
                    self.refresh = None;
                    self.gave_up_read(sent_at);
                    let first_run = self.shown.in_first_run();
                    let owed = self.put_back(&line);
                    if first_run {
                        Routed::Asks(owed)
                    } else {
                        Routed::RefreshFailed(line)
                    }
                }
                Phase::Whole | Phase::CutOff { .. } | Phase::Halted { .. } => {
                    if let Some(refresh) = self.refresh.take() {
                        self.counts_filter =
                            self.owes_filter_count() && refresh.query == self.shown.query;
                        self.show(refresh);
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
        if self.shown.generation == generation {
            self.counts_filter = false;
        }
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

    pub fn refresh(
        &mut self,
        query: ListQuery,
        scope: Vec<String>,
        generation: u64,
        known_cut: bool,
    ) -> Vec<Ask> {
        let takes = self.takes_filters(known_cut);
        self.paused = false;
        self.scope = scope;
        let mut query = if takes {
            query
        } else {
            ListQuery::unfiltered(query.kind, &query.project, &self.scope)
        };
        let held_back = takes && self.pending.is_none() && self.holds_back(&query);
        if held_back {
            self.held = Some(self.asked(&query));
            if self.shown.rows.is_empty() && !self.shown.is_whole() {
                return Vec::new();
            }
            query = self.shown_again();
        }
        if self.asking(&query) {
            self.share_re_read(generation);
            return Vec::new();
        }
        if self.shown.rows.is_empty() && !self.shown.is_whole() {
            return self.restart(query, generation);
        }
        if takes && !held_back && self.asks_filter_for(&query) {
            return self.ask(query, generation, Sent::Refresh);
        }
        self.pending = None;
        self.shown.halt();
        let mut asks: Vec<Ask> = self.shown.count_owed().into_iter().collect();
        let (mut list, page) = self.list(query, generation);
        if held_back {
            list.by_chip = self.shown.by_chip;
        }
        self.refresh = Some(list);
        asks.extend(page);
        asks
    }

    fn share_re_read(&mut self, generation: u64) {
        let re_read = match &mut self.pending {
            Some(pending) => (pending.sent == Sent::Refresh).then_some(&mut pending.list),
            None => self.refresh.as_mut(),
        };
        if let Some(list) = re_read {
            list.sent = generation;
        }
    }

    fn shown_again(&self) -> ListQuery {
        if self.lists_a_filter() {
            let mut query = self.shown.query.clone();
            if !self.shown.by_chip {
                query.type_ids.clone_from(&self.scope);
            }
            query
        } else {
            ListQuery::unfiltered(self.kind(), &self.shown.query.project, &self.scope)
        }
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
        let (label, since) = pending.throttle.as_ref().map_or_else(
            || (copy::throttle_line(seconds), tick),
            |held| (held.label.clone(), held.since),
        );
        pending.throttle = Some(Throttle {
            seconds,
            label,
            tick,
            since,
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
        let stopped = self.asked(&self.pending.as_ref()?.list.query);
        self.held = Some(stopped);
        self.gave_up |= self.shown.sent >= self.visit;
        Some(self.settle())
    }

    #[must_use]
    pub fn kind(&self) -> GroupKind {
        self.shown.query.kind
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

    fn lists(&self) -> impl Iterator<Item = &PagedList> {
        [
            Some(&self.shown),
            self.pending.as_ref().map(|pending| &pending.list),
            self.refresh.as_ref(),
        ]
        .into_iter()
        .flatten()
    }

    fn paged_mut(&mut self) -> impl Iterator<Item = &mut PagedList> {
        [
            Some(&mut self.shown),
            self.pending.as_mut().map(|pending| &mut pending.list),
            self.refresh.as_mut(),
        ]
        .into_iter()
        .flatten()
    }

    pub fn take_local(
        &mut self,
        row: &IssueRow,
        stamp: Option<i64>,
        order: &PriorityOrder,
    ) -> Taken {
        let mut shown = false;
        let shown_generation = self.shown.generation;
        for list in self.paged_mut() {
            if list.query.admits(row)
                && list.take_local(row.clone(), stamp, order)
                && list.generation == shown_generation
            {
                shown = true;
            }
        }
        if shown {
            Taken::Shown
        } else if self.current_query().admits(row) {
            Taken::Waiting
        } else {
            Taken::Excluded
        }
    }

    pub fn drop_local(
        &mut self,
        key: &str,
        departure: &Departure,
    ) -> Option<(IssueRow, Option<i64>)> {
        let mut dropped = None;
        for list in self.paged_mut() {
            if let Some(row) = list.drop_local(key, departure) {
                dropped.get_or_insert(row);
            }
        }
        dropped
    }

    pub fn returned(&mut self, key: &str) {
        for list in self.paged_mut() {
            list.returned(key);
        }
    }

    pub fn lists_mut(&mut self) -> impl Iterator<Item = &mut IssueList> {
        self.paged_mut().map(|list| &mut list.rows)
    }

    #[must_use]
    pub fn throttle(&self) -> Option<&Throttle> {
        self.pending.as_ref()?.throttle.as_ref()
    }
}

#[derive(Debug, Clone, Default)]
pub struct IssuesGroups {
    held: [Option<IssuesGroup>; 3],
    seen: SeenRows,
    priorities: Vec<String>,
    parked: HashMap<String, Parked>,
    pub refused: RefusedLine,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThrottleState {
    pub seconds: u64,
    pub label: String,
}

impl IssuesGroups {
    #[must_use]
    pub fn get(&self, kind: GroupKind) -> Option<&IssuesGroup> {
        self.held[kind.index()].as_ref()
    }

    #[must_use]
    pub fn known_cut(&self) -> bool {
        [GroupKind::InProgress, GroupKind::ToDo]
            .into_iter()
            .any(|kind| self.get(kind).is_some_and(IssuesGroup::asks_jira))
    }

    pub fn get_mut(&mut self, kind: GroupKind) -> Option<&mut IssuesGroup> {
        self.held[kind.index()].as_mut()
    }

    pub fn set(&mut self, kind: GroupKind, group: Option<IssuesGroup>) {
        self.held[kind.index()] = group;
    }

    pub fn take(&mut self, kind: GroupKind) -> Option<IssuesGroup> {
        self.held[kind.index()].take()
    }

    pub fn on_page(
        &mut self,
        kind: GroupKind,
        (generation, token): (u64, Option<&str>),
        (answer, tries_spent): (PageAnswer, bool),
        view_filtered: bool,
    ) -> Option<Routed> {
        let answered = answer.is_ok();
        let read: HashSet<String> = answer
            .iter()
            .flat_map(|(rows, _)| rows)
            .map(|row| row.key.clone())
            .collect();
        let group = self.held[kind.index()].as_mut()?;
        let was = group.shown.generation;
        let routed = group.on_tried_page(generation, token, answer, tries_spent);
        let group = self.held[kind.index()].as_ref()?;
        let landed = answered
            && group.shown.generation == generation
            && (was != generation || token.is_none());
        if landed && !group.lists_a_filter() {
            let held = &self.held;
            self.seen
                .forget(|seen| seen == kind || (!view_filtered && held[seen.index()].is_none()));
            self.seen.read(kind, group.shown.rows.rows());
        } else if let Some(list) = group.lists().find(|list| list.generation == generation) {
            let rows = list.rows.rows().iter();
            self.seen
                .read(kind, rows.filter(|row| read.contains(&row.key)));
        }
        Some(routed)
    }

    pub fn forget_hidden(&mut self) {
        let held = &self.held;
        self.seen.forget(|seen| held[seen.index()].is_none());
    }

    pub fn iter(&self) -> impl Iterator<Item = &IssuesGroup> {
        self.held.iter().flatten()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut IssuesGroup> {
        self.held.iter_mut().flatten()
    }

    pub fn rows(&self) -> impl Iterator<Item = &IssueRow> {
        self.iter().flat_map(|group| group.shown.rows.rows())
    }

    pub fn unlisted_rows(&self) -> impl Iterator<Item = &IssueRow> {
        let picked = self.iter().any(|group| !group.shown.query.picks.is_empty());
        let listed: HashSet<&str> = self.rows().map(|row| row.key.as_str()).collect();
        self.seen
            .oldest_first()
            .filter(move |&(kind, row)| {
                picked && self.get(kind).is_some() && !listed.contains(row.key.as_str())
            })
            .map(|(_, row)| row)
    }

    pub fn lists_mut(&mut self) -> impl Iterator<Item = &mut IssueList> {
        self.held
            .iter_mut()
            .flatten()
            .flat_map(IssuesGroup::lists_mut)
            .chain(std::iter::once(self.seen.list_mut()))
    }

    #[must_use]
    pub fn left_view(self) -> (Self, Vec<GroupKind>) {
        let kept: Vec<GroupKind> = self
            .iter()
            .filter(|group| group.waits_on_filter())
            .map(IssuesGroup::kind)
            .collect();
        let groups = Self {
            held: self
                .held
                .map(|group| group.and_then(IssuesGroup::left_view)),
            seen: self.seen,
            priorities: self.priorities,
            parked: self.parked,
            refused: self.refused,
        };
        (groups, kept)
    }

    #[must_use]
    pub fn waiting_kinds(&self) -> Vec<GroupKind> {
        self.iter()
            .filter(|group| group.waits())
            .map(IssuesGroup::kind)
            .collect()
    }

    #[must_use]
    pub fn left(self) -> Self {
        Self {
            held: self.held.map(|group| group.and_then(IssuesGroup::left)),
            seen: self.seen,
            priorities: self.priorities,
            parked: self.parked,
            refused: self.refused,
        }
    }

    pub fn learn_priorities(&mut self, ids: Vec<String>) {
        if !ids.is_empty() {
            self.priorities = ids;
        }
    }

    pub fn place(&mut self, row: &IssueRow, category: Category) -> Option<Taken> {
        let order = self.priority_order();
        let kind = GroupKind::of(category)?;
        let taken = self.get_mut(kind)?.take_local(row, None, &order);
        self.seen.read(kind, [row]);
        Some(taken)
    }

    #[must_use]
    pub fn priority_order(&self) -> PriorityOrder {
        PriorityOrder::learn(
            &self.priorities,
            self.iter()
                .flat_map(|group| group.lists().map(PagedList::listed)),
        )
    }

    pub fn settle_local(&mut self) {
        let order = self.priority_order();
        for group in self.iter_mut() {
            for list in group.paged_mut() {
                list.settle_local(&order);
            }
        }
        self.refresh_parked();
    }

    fn refresh_parked(&mut self) {
        let listed: Vec<(IssueRow, Option<i64>)> = self
            .iter()
            .flat_map(|group| group.lists().flat_map(PagedList::listed_stamped))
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
        let Some(target) = GroupKind::of(category) else {
            return;
        };
        self.seen.moved(key, target);
        if let Some(group) = self.get_mut(target) {
            group.returned(key);
        }
        let departure = Departure::new(status, at);
        let mut dropped = None;
        for group in self.iter_mut().filter(|group| group.kind() != target) {
            if let Some(row) = group.drop_local(key, &departure) {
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
        if self.get(target).is_some_and(|group| group.holds(key)) {
            if !self.get(target).is_some_and(|group| group.shows(key)) {
                self.parked.insert(key.to_owned(), parked);
            }
            return;
        }
        let taken = self
            .get_mut(target)
            .map(|group| group.take_local(&parked.row, parked.seen, &order));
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

    #[must_use]
    pub fn throttle(&self) -> Option<ThrottleState> {
        let waiting: Vec<&Throttle> = self.iter().filter_map(IssuesGroup::throttle).collect();
        let first = waiting.iter().min_by_key(|throttle| throttle.since)?;
        let latest = waiting.iter().max_by_key(|throttle| throttle.tick)?;
        Some(ThrottleState {
            seconds: latest.seconds,
            label: first.label.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::issue_list::RowPatch;
    use crate::state::paged_list::{CountState, Header};
    use crate::test_rows::{to_do_rows as rows, token_of};

    const SCOPE: &str = "1";

    fn scope() -> Vec<String> {
        vec![SCOPE.to_owned()]
    }

    fn query(text: &str) -> ListQuery {
        ListQuery::of(GroupKind::ToDo, "ACME", &scope(), None, text)
    }

    fn whole(count: usize) -> IssuesGroup {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        group.on_page(1, None, Ok((rows(0, count), None)));
        group
    }

    fn cut_off_of(kind: GroupKind) -> IssuesGroup {
        let first = ListQuery::of(kind, "ACME", &scope(), None, "");
        let (mut group, _) = IssuesGroup::start(first, scope(), 1, None);
        group.on_page(1, None, Ok((rows(0, 100), Some("t1".to_owned()))));
        for n in 1..10 {
            let next = format!("t{}", n + 1);
            group.on_page(1, Some(&format!("t{n}")), Ok((Vec::new(), Some(next))));
        }
        group
    }

    fn cut_off() -> IssuesGroup {
        cut_off_of(GroupKind::ToDo)
    }

    fn arriving() -> IssuesGroup {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        group.on_page(1, None, Ok((rows(0, 100), Some("t1".to_owned()))));
        group
    }

    fn cut_off_run() -> IssuesGroup {
        let mut group = arriving();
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
    fn a_retired_group_ignores_every_late_answer_of_its_older_query() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);
        group.throttled(2, 20, 7);

        group.retire(3);
        let late = group.on_page(2, None, Ok((rows(500, 510), None)));
        group.on_count(1, Ok(3_980));
        group.on_page(1, Some("t1"), Ok((rows(100, 200), Some("t2".to_owned()))));

        assert_eq!(late, Routed::Asks(Vec::new()));
        assert!(!group.throttled(2, 20, 8));
        assert_eq!(group.throttle(), None);
        assert_eq!(group.shown.rows.len(), 100);
        assert_eq!(group.shown.count, CountState::None);
        assert!(group.filtering());
        assert!(group.busy());
        assert!(!group.on_screen());
    }

    #[test]
    fn a_pause_ending_on_other_filters_asks_them_under_the_new_generation() {
        let mut group = cut_off();
        group.retire(2);

        let asks = group.end_pause(query("export"), 3);

        assert_eq!(page_asked(&asks), Some(3));
        assert!(!group.paused);
        assert!(group.filtering());
    }

    #[test]
    fn a_pause_ending_on_the_shown_filters_keeps_the_pages_and_asks_the_owed_count() {
        let mut group = cut_off();
        group.retire(2);

        let asks = group.end_pause(query(""), 3);

        assert_eq!(asks, vec![Ask::Count { generation: 2 }]);
        assert!(!group.filtering());
        assert!(matches!(&group.shown.phase, Phase::CutOff { token } if token == "t10"));
        assert_eq!(group.shown.header(), Header::Counting);
        group.on_count(2, Ok(3_980));
        assert_eq!(group.shown.header(), Header::About(3_980));
    }

    #[test]
    fn a_first_run_retired_before_any_page_asks_its_first_page_again_on_the_shown_filters() {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        group.retire(2);

        let asks = group.end_pause(query(""), 3);

        assert_eq!(
            asks,
            vec![Ask::Page {
                generation: 2,
                token: None
            }]
        );
        assert!(!group.filtering());
    }

    #[test]
    fn a_pause_ending_on_the_shown_filters_refreshes_remembered_rows_a_pending_search_replaced() {
        let mut group = cut_off_run().left().unwrap();
        group.refresh(query("export"), scope(), 5, false);
        assert!(group.pending.is_some());

        group.retire(6);
        let asks = group.end_pause(query(""), 7);

        assert_eq!(page_asked(&asks), Some(7));
        assert!(group.refresh.is_some());
        assert!(!group.paused);
    }

    #[test]
    fn a_pause_ending_on_the_shown_filters_asks_no_page_when_the_rows_were_read_this_visit() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);

        group.retire(3);
        let asks = group.end_pause(query(""), 4);

        assert_eq!(page_asked(&asks), None);
        assert!(group.refresh.is_none());
        assert!(!group.filtering());
    }

    #[test]
    fn a_landed_refresh_ends_the_debt_of_remembered_rows() {
        let mut group = cut_off_run().left().unwrap();
        group.refresh(query(""), scope(), 5, false);
        group.on_page(5, None, Ok((rows(0, 40), None)));

        group.retire(6);
        let asks = group.end_pause(query(""), 7);

        assert_eq!(page_asked(&asks), None);
    }

    #[test]
    fn load_more_and_try_again_ask_nothing_while_a_refresh_runs() {
        let mut group = cut_off_run();
        assert!(matches!(group.shown.phase, Phase::CutOff { .. }));
        group.refresh(query(""), scope(), 2, false);

        assert_eq!(group.load_more(), Vec::<Ask>::new());
        assert_eq!(group.try_again_page(), Vec::<Ask>::new());
        assert!(matches!(group.shown.phase, Phase::CutOff { .. }));
        assert_swaps_in_forty(&mut group);
    }

    fn assert_swaps_in_forty(group: &mut IssuesGroup) {
        group.on_page(2, None, Ok((rows(0, 40), None)));

        assert!(group.refresh.is_none());
        assert!(group.shown.is_whole());
        assert_eq!(group.shown.rows.len(), 40);
    }

    #[test]
    fn a_refresh_for_other_filters_drops_the_pending_search_and_asks_the_new_query() {
        let mut group = cut_off_run();
        group.filter(query("export"), 2, false);

        let asks = group.refresh(query(""), scope(), 3, false);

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
        group.filter(query("export"), 2, false);

        let asks = group.refresh(query("export"), scope(), 3, false);

        assert_eq!(asks, Vec::<Ask>::new());
        assert!(group.filtering());
        assert!(group.refresh.is_none());
    }

    #[test]
    fn an_arriving_group_filters_on_screen_and_lets_its_run_go_on() {
        let mut group = arriving();

        filter_on_screen(&mut group);

        assert!(!group.whole());
        assert!(!group.asks_jira());
        assert!(matches!(group.shown.phase, Phase::Running { .. }));
    }

    #[test]
    fn a_cut_off_group_asks_jira_and_a_whole_one_does_not() {
        assert!(cut_off().asks_jira());
        assert!(!cut_off().on_screen());
        assert!(whole(30).whole());
        assert!(!whole(30).asks_jira());
    }

    fn failed_first_page() -> IssuesGroup {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        first_page_fails(&mut group, 1);
        group
    }

    #[test]
    fn a_group_whose_first_page_failed_takes_the_filters_only_beside_a_cut_off_group() {
        let mut group = failed_first_page();

        assert!(group.fails_unfiltered());
        assert!(!group.asks_jira());
        assert_eq!(group.filter(query("export"), 2, false), Vec::<Ask>::new());
        assert_eq!(page_asked(&group.filter(query("export"), 2, true)), Some(2));
    }

    #[test]
    fn try_again_after_a_failed_first_page_reads_without_the_filters_in_a_view_not_known_cut() {
        let mut group = failed_first_page();

        let asks = group.try_again(query("export"), 3, false);

        assert_eq!(page_asked(&asks), Some(3));
        assert_eq!(group.shown.query, query(""));
    }

    #[test]
    fn a_refresh_of_a_failed_first_page_reads_with_the_filters_only_beside_a_cut_off_group() {
        for (known_cut, read) in [(false, query("")), (true, query("export"))] {
            let mut group = failed_first_page();

            group.refresh(query("export"), scope(), 3, known_cut);

            assert_eq!(group.shown.query, read, "{known_cut}");
        }
    }

    #[test]
    fn the_view_is_known_cut_by_an_open_group_alone() {
        let mut groups = to_do_whole();
        groups.set(GroupKind::Done, Some(cut_off_of(GroupKind::Done)));
        assert!(!groups.known_cut());

        groups.set(
            GroupKind::InProgress,
            Some(cut_off_of(GroupKind::InProgress)),
        );

        assert!(groups.known_cut());
    }

    #[test]
    fn a_refresh_of_an_arriving_group_asks_nothing_and_lets_the_run_go_on() {
        let mut group = arriving();

        assert_eq!(
            group.refresh(query("export"), scope(), 2, false),
            Vec::<Ask>::new()
        );
        assert!(group.refresh.is_none());
    }

    fn filter_on_screen(group: &mut IssuesGroup) {
        let asks = group.filter(query("export"), 2, false);

        assert_eq!(asks, Vec::<Ask>::new());
        assert!(group.on_screen());
    }

    #[test]
    fn a_whole_group_stays_on_screen_while_a_re_read_for_other_types_is_out_or_fails() {
        for added in [vec!["1".to_owned(), "9".to_owned()], Vec::new()] {
            let mut group = whole(30);
            let read = ListQuery::of(GroupKind::ToDo, "ACME", &added, None, "");

            group.refresh(read, added.clone(), 2, false);

            assert!(group.whole(), "{added:?}");
            assert_eq!(group.filter(query("export"), 3, false), Vec::<Ask>::new());
            group.on_page(2, None, Err(JiraError::status(500, Vec::new())));
            assert!(group.whole(), "{added:?}");
        }
    }

    #[test]
    fn an_arriving_group_stays_on_screen_while_a_re_read_for_other_types_is_out() {
        let mut group = arriving();
        let types = vec!["1".to_owned(), "9".to_owned()];
        let read = ListQuery::of(GroupKind::ToDo, "ACME", &types, None, "");

        group.refresh(read, types, 2, false);

        assert!(group.on_screen());
        assert!(!group.asks_jira());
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

        filter_on_screen(&mut group);

        assert!(!group.filtering());
    }

    #[test]
    fn a_group_that_is_not_whole_asks_page_one_of_the_new_query() {
        let mut group = cut_off();

        let asks = group.filter(query("export"), 2, false);

        assert_eq!(page_asked(&asks), Some(2));
        assert!(group.filtering());
        assert_eq!(group.current_query(), &query("export"));
    }

    #[test]
    fn the_same_query_asked_twice_sends_one_search() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);

        let asks = group.filter(query("export"), 3, false);

        assert_eq!(asks, Vec::<Ask>::new());
    }

    #[test]
    fn the_filter_answer_replaces_the_rows_and_clears_the_dimming() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);

        group.on_page(2, None, Ok((rows(500, 503), None)));

        assert!(!group.filtering());
        assert_eq!(group.shown.rows.len(), 3);
        assert_eq!(group.shown.query, query("export"));
    }

    #[test]
    fn a_filter_answer_with_a_token_keeps_the_spell_until_its_count_lands() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);

        group.on_page(2, None, Ok((rows(500, 600), Some("t9".to_owned()))));

        assert!(!group.filtering());
        assert!(group.in_filter_spell());
        group.on_count(2, Ok(40));
        assert!(!group.in_filter_spell());
    }

    #[test]
    fn a_whole_filter_answer_and_a_failed_count_end_the_spell_at_once() {
        let mut whole = cut_off();
        whole.filter(query("export"), 2, false);
        whole.on_page(2, None, Ok((rows(500, 503), None)));
        let mut failed = cut_off();
        failed.filter(query("export"), 2, false);
        failed.on_page(2, None, Ok((rows(500, 600), Some("t9".to_owned()))));

        failed.on_count(2, Err(JiraError::status(500, Vec::new())));

        assert!(!whole.in_filter_spell());
        assert!(!failed.in_filter_spell());
    }

    fn run_to_the_cut_off(group: &mut IssuesGroup, generation: u64) {
        let mut token = None::<String>;
        for n in 0..10 {
            let next = format!("t{}", n + 1);
            group.on_page(
                generation,
                token.as_deref(),
                Ok((rows(n * 100, n * 100 + 100), Some(next.clone()))),
            );
            token = Some(next);
        }
    }

    fn counting_filter_answer() -> IssuesGroup {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);
        run_to_the_cut_off(&mut group, 2);
        group.refresh(query("export"), scope(), 3, false);
        assert!(group.refresh.is_some());
        group
    }

    #[test]
    fn a_refreshs_count_leaves_the_spell_open_until_the_filter_count_lands() {
        let mut group = counting_filter_answer();

        group.on_count(3, Ok(4_000));

        assert!(group.in_filter_spell());
        group.on_count(2, Ok(4_000));
        assert!(!group.in_filter_spell());
    }

    #[test]
    fn a_refresh_landing_before_any_count_keeps_the_spell_until_its_own_count() {
        let mut group = counting_filter_answer();

        run_to_the_cut_off(&mut group, 3);

        assert!(group.refresh.is_none());
        assert!(group.in_filter_spell());
        group.on_count(3, Ok(4_000));
        assert!(!group.in_filter_spell());
    }

    #[test]
    fn a_refresh_whose_count_failed_leaves_no_spell_for_a_later_load_more() {
        let mut group = counting_filter_answer();
        group.on_count(3, Err(JiraError::Unreachable));
        run_to_the_cut_off(&mut group, 3);

        let asks = group.load_more();

        assert!(asks.contains(&Ask::Count { generation: 3 }));
        assert!(!group.in_filter_spell());
    }

    #[test]
    fn a_reverted_edit_asks_the_stopped_count_again_and_the_spell_ends_with_it() {
        let mut group = counting_filter_answer();
        group.retire(4);

        let asks = group.end_pause(query("export"), 5);
        group.on_count(5, Ok(4_000));
        group.on_page(5, None, Err(JiraError::Unreachable));

        assert!(asks.contains(&Ask::Count { generation: 4 }));
        assert!(group.in_filter_spell());
        group.on_count(4, Ok(4_000));
        assert!(!group.in_filter_spell());
    }

    #[test]
    fn a_reverted_edit_during_load_more_asks_the_stopped_count_again() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);
        run_to_the_cut_off(&mut group, 2);
        assert_ne!(group.load_more(), Vec::new());
        group.refresh(query("export"), scope(), 3, false);
        group.retire(4);

        let asks = group.end_pause(query("export"), 5);
        group.on_page(5, None, Err(JiraError::Unreachable));

        assert!(asks.contains(&Ask::Count { generation: 4 }));
        group.on_count(4, Ok(4_000));
        assert!(!group.in_filter_spell());
    }

    #[test]
    fn a_refresh_during_a_pause_asks_the_count_the_pause_stopped() {
        for first_run_over in [false, true] {
            let mut group = cut_off();
            group.filter(query("export"), 2, false);
            if first_run_over {
                run_to_the_cut_off(&mut group, 2);
            } else {
                group.on_page(2, None, Ok((rows(0, 100), Some("t1".to_owned()))));
            }
            group.retire(4);

            let asks = group.refresh(query("export"), scope(), 5, false);
            group.on_page(5, None, Err(JiraError::Unreachable));

            assert!(
                asks.contains(&Ask::Count { generation: 4 }),
                "{first_run_over}"
            );
            group.on_count(4, Ok(4_000));
            assert!(!group.in_filter_spell(), "{first_run_over}");
            assert_eq!(group.shown.header(), Header::About(4_000));
        }
    }

    #[test]
    fn a_refresh_answer_never_opens_the_spell() {
        let mut group = cut_off();
        group.refresh(query(""), scope(), 3, false);

        group.on_page(3, None, Ok((rows(0, 100), Some("t1".to_owned()))));

        assert!(!group.in_filter_spell());
    }

    #[test]
    fn an_older_filter_answer_landing_last_changes_nothing() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);
        group.filter(query("export timeout"), 3, false);
        group.on_page(3, None, Ok((rows(500, 501), None)));

        group.on_page(2, None, Ok((rows(600, 640), None)));

        assert_eq!(group.shown.query, query("export timeout"));
        assert_eq!(group.shown.rows.len(), 1);
    }

    #[test]
    fn a_failed_filter_search_puts_back_the_cut_off_rows() {
        let mut group = cut_off_run();
        group.filter(query("export"), 2, false);

        let routed = first_page_fails(&mut group, 2);

        assert_eq!(routed, unanswered());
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
    fn a_failed_filter_search_over_a_cut_off_group_offers_load_more_at_the_kept_token() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);

        let routed = first_page_fails(&mut group, 2);

        assert_eq!(routed, unanswered());
        assert!(!group.filtering());
        assert_eq!(group.shown.rows.len(), 100);
        assert_kept_cut_off(&group);
    }

    fn first_page_fails(group: &mut IssuesGroup, generation: u64) -> Routed {
        group.on_page(generation, None, Err(JiraError::status(500, Vec::new())))
    }

    fn unanswered() -> Routed {
        Routed::Refused(
            Vec::new(),
            copy::SEARCH_NOT_ANSWERED.to_owned(),
            query("export"),
        )
    }

    fn answers(group: &mut IssuesGroup, generation: u64, error: JiraError) -> Routed {
        group.on_page(generation, None, Err(error))
    }

    #[test]
    fn a_refused_filter_search_routes_jiras_first_message_and_keeps_the_rows() {
        let mut group = cut_off();
        group.filter(query("export \"timeout"), 2, false);

        let routed = answers(
            &mut group,
            2,
            JiraError::status(400, vec!["first".to_owned(), "second".to_owned()]),
        );

        assert_eq!(
            routed,
            Routed::Refused(Vec::new(), "first".to_owned(), query("export \"timeout"))
        );
        assert_eq!(group.shown.rows.len(), 100);
        assert!(!group.filtering());
    }

    #[test]
    fn a_search_that_ends_without_an_http_answer_raises_no_refusal() {
        for error in [
            JiraError::Unreachable,
            JiraError::NoSuchHost,
            JiraError::Decode("x".to_owned()),
            JiraError::status(401, Vec::new()),
        ] {
            let mut group = cut_off();
            group.filter(query("export"), 2, false);

            let routed = answers(&mut group, 2, error.clone());

            assert_eq!(
                routed,
                Routed::Unanswered(Vec::new(), query("export")),
                "{error:?}"
            );
            assert!(!group.filtering());
            assert_eq!(group.shown.rows.len(), 100);
        }
    }

    #[test]
    fn a_429_ends_a_filter_search_in_the_four_tries_line_or_the_fallback() {
        for (spent, message) in [
            (true, copy::THROTTLE_TRIES_SPENT),
            (false, copy::SEARCH_NOT_ANSWERED),
        ] {
            let mut group = cut_off();
            group.filter(query("export"), 2, false);

            let routed = group.on_tried_page(2, None, Err(JiraError::rate_limited(Some(1))), spent);

            assert_eq!(
                routed,
                Routed::Refused(Vec::new(), message.to_owned(), query("export"))
            );
            assert!(!group.filtering());
            assert_eq!(group.shown.rows.len(), 100);
        }
    }

    #[test]
    fn a_429_of_a_refresh_search_raises_no_line_and_leaves_no_guard() {
        let mut group = cut_off();
        group.refresh(query("export"), scope(), 2, false);
        group.pending.as_mut().unwrap().sent = Sent::Refresh;

        let routed = group.on_tried_page(2, None, Err(JiraError::rate_limited(Some(1))), true);

        assert_eq!(routed, Routed::Asks(Vec::new()));
        let asks = group.refresh(query("export"), scope(), 3, false);
        assert_eq!(asks.len(), 1);
    }

    #[test]
    fn a_filter_search_survives_a_visit_away_and_a_refresh_search_does_not() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);
        assert!(group.waits_on_filter());
        let kept = group.left_view().unwrap();
        assert!(kept.pending.is_some());

        let mut group = cut_off();
        group.refresh(query("export"), scope(), 2, false);
        group.pending.as_mut().unwrap().sent = Sent::Refresh;
        assert!(group.left_view().unwrap().pending.is_none());
    }

    #[test]
    fn a_refused_search_of_another_group_keeps_its_re_ask() {
        let progress =
            |text: &str| ListQuery::of(GroupKind::InProgress, "ACME", &scope(), None, text);
        let mut group = cut_off_of(GroupKind::InProgress);
        group.filter(progress("export \"timeout"), 2, false);
        answers(&mut group, 2, JiraError::status(400, vec!["no".to_owned()]));

        let asks = group.filter(progress("export \"timeout"), 3, false);

        assert_eq!(page_asked(&asks), Some(3));
    }

    #[test]
    fn a_refused_to_do_search_blocks_its_own_re_ask_of_the_same_query() {
        let mut group = cut_off();
        group.filter(query("export \"timeout"), 2, false);
        answers(&mut group, 2, JiraError::status(400, vec!["no".to_owned()]));

        assert_eq!(
            group.filter(query("export \"timeout"), 3, false),
            Vec::new()
        );
        assert_eq!(
            page_asked(&group.filter(query("export timeout"), 3, false)),
            Some(3)
        );
    }

    #[test]
    fn a_refused_refresh_search_raises_no_refusal() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);
        group.on_page(2, None, Ok((rows(0, 3), None)));

        let asks = group.refresh(query("gateway"), scope(), 3, false);
        assert_eq!(page_asked(&asks), Some(3));
        let routed = answers(&mut group, 3, JiraError::status(400, vec!["no".to_owned()]));

        assert_eq!(routed, Routed::Asks(Vec::new()));
    }

    #[test]
    fn a_refusal_of_a_retired_filter_changes_nothing() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);
        group.filter(query("export timeout"), 3, false);

        let late = answers(
            &mut group,
            2,
            JiraError::status(400, vec!["old".to_owned()]),
        );

        assert_eq!(late, Routed::Asks(Vec::new()));
        assert!(group.filtering());
        assert_eq!(group.current_query(), &query("export timeout"));
    }

    #[test]
    fn try_again_asks_the_current_filters_once_and_waits_for_its_answer() {
        let mut group = cut_off();
        group.filter(query("export \"timeout"), 2, false);
        answers(&mut group, 2, JiraError::status(400, Vec::new()));
        assert!(group.retry_ready());

        let asks = group.try_filter_again(query("export \"timeout"), 3);

        assert_eq!(page_asked(&asks), Some(3));
        assert!(group.filtering());
        assert!(!group.retry_ready());
        assert_eq!(group.shown.rows.len(), 100);
        assert_eq!(
            group.try_filter_again(query("export \"timeout"), 4),
            Vec::<Ask>::new()
        );
    }

    #[test]
    fn try_again_asks_nothing_while_a_load_more_page_is_in_flight_or_for_the_shown_query() {
        let mut group = cut_off();
        assert_eq!(group.try_filter_again(query(""), 2), Vec::<Ask>::new());
        group.load_more();
        assert!(!group.retry_ready());
        assert_eq!(
            group.try_filter_again(query("export"), 2),
            Vec::<Ask>::new()
        );
    }

    fn assert_kept_cut_off(group: &IssuesGroup) {
        assert!(matches!(
            &group.shown.phase,
            Phase::CutOff { token } if token == "t10"
        ));
        assert_eq!(group.shown.header(), Header::Counting);
    }

    #[test]
    fn a_kept_list_with_its_count_out_keeps_counting_and_try_again_sends_no_second_count() {
        let mut group = left_during_the_first_run();
        assert_eq!(group.shown.count, CountState::None);
        assert_eq!(group.open_failed(), vec![Ask::Count { generation: 1 }]);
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
        group.open_failed();
        group.on_count(1, Err(JiraError::status(500, Vec::new())));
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
    fn a_kept_first_run_is_read_again_without_the_filters() {
        let mut group = left_during_the_first_run();

        assert!(!group.asks_filter_for(&query("export")));
        let asks = group.refresh(query("export"), scope(), 2, false);

        assert_eq!(page_asked(&asks), Some(2));
        assert!(!group.filtering());
        assert!(group.on_screen());
        assert_eq!(
            group.refresh.as_ref().map(|list| &list.query),
            Some(&query(""))
        );
    }

    #[test]
    fn the_throttle_label_stays_the_first_text_while_the_seconds_restart() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);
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
        group.filter(query("export"), 2, false);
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
        group.filter(query("export"), 2, false);
        group.throttled(2, 20, 7);

        let asks = group.stop();

        assert_eq!(asks, Some(Vec::new()));
        assert!(!group.filtering());
        assert_eq!(group.throttle(), None);
        assert_eq!(group.shown.rows.len(), 100);
        assert_kept_cut_off(&group);
    }

    #[test]
    fn stop_ends_a_pending_search_that_is_not_throttled_too() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);

        assert!(group.stop().is_some());
        assert!(!group.filtering());
        assert_eq!(cut_off().stop(), None);
    }

    fn priority_row(key: &str, id: &str) -> IssueRow {
        let mut row = rows(0, 1).remove(0);
        row.key = key.to_owned();
        row.fields.priority = Some(jira_api::Priority {
            id: id.to_owned(),
            name: id.to_owned(),
        });
        row
    }

    fn ranked(count: usize, id: &str) -> Vec<IssueRow> {
        (0..count)
            .map(|n| priority_row(&format!("ACME-{id}{n}"), id))
            .collect()
    }

    #[test]
    fn a_local_row_sits_above_the_loaded_rows_of_its_priority_and_moves_about_n_by_one() {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        let mut page = ranked(2, "2");
        page.extend(ranked(2, "3"));
        group.on_page(1, None, Ok((page, Some("t1".to_owned()))));
        group.on_count(1, Ok(40));

        assert_eq!(
            group.take_local(
                &priority_row("ACME-NEW", "3"),
                None,
                &PriorityOrder::default()
            ),
            Taken::Shown
        );
        let keys: Vec<&str> = group
            .shown
            .rows
            .rows()
            .iter()
            .map(|row| row.key.as_str())
            .collect();

        assert_eq!(
            keys,
            ["ACME-20", "ACME-21", "ACME-NEW", "ACME-30", "ACME-31"]
        );
        assert_eq!(group.shown.header(), Header::About(41));
        assert!(
            group
                .drop_local("ACME-20", &Departure::new(&in_progress("Done"), None))
                .is_some()
        );
        assert_eq!(group.shown.header(), Header::About(40));
    }

    #[test]
    fn a_local_row_outranked_by_every_loaded_row_goes_last_and_a_later_page_shows_it_once() {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        group.on_page(1, None, Ok((ranked(2, "1"), Some("t1".to_owned()))));

        group.take_local(
            &priority_row("ACME-NEW", "4"),
            None,
            &PriorityOrder::default(),
        );
        group.on_page(
            1,
            Some("t1"),
            Ok((vec![priority_row("ACME-NEW", "4")], None)),
        );

        let keys: Vec<&str> = group
            .shown
            .rows
            .rows()
            .iter()
            .map(|row| row.key.as_str())
            .collect();
        assert_eq!(keys, ["ACME-10", "ACME-11", "ACME-NEW"]);
        assert_eq!(group.shown.header(), Header::Exact(3));
    }

    #[test]
    fn a_counting_header_stays_counting_after_a_local_row() {
        let mut group = cut_off();
        group.take_local(
            &priority_row("ACME-NEW", "1"),
            None,
            &PriorityOrder::default(),
        );
        assert_eq!(group.shown.header(), Header::Counting);

        group.on_count(1, Err(JiraError::status(500, Vec::new())));
        group.take_local(
            &priority_row("ACME-NEXT", "1"),
            None,
            &PriorityOrder::default(),
        );
        assert_eq!(group.shown.header(), Header::Unavailable);
    }

    #[test]
    fn a_failed_empty_group_takes_no_local_row() {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        group.on_page(1, None, Err(JiraError::status(500, Vec::new())));

        assert_ne!(
            group.take_local(
                &priority_row("ACME-NEW", "1"),
                None,
                &PriorityOrder::default()
            ),
            Taken::Shown
        );
        assert!(group.shown.rows.is_empty());
    }

    #[test]
    fn a_jira_answer_takes_only_a_row_that_matches_its_text() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);
        group.on_page(2, None, Ok((Vec::new(), None)));

        let mut row = priority_row("ACME-NEW", "1");
        row.fields.summary = "Gateway queue".to_owned();
        assert_eq!(
            group.take_local(&row, None, &PriorityOrder::default()),
            Taken::Excluded
        );
        row.fields.summary = "Export the claims".to_owned();
        assert_eq!(
            group.take_local(&row, None, &PriorityOrder::default()),
            Taken::Shown
        );
    }

    fn in_progress(status: &str) -> jira_api::Status {
        jira_api::Status {
            id: status.to_owned(),
            name: status.to_owned(),
            status_category: None,
        }
    }

    fn of_kind(kind: GroupKind, rows: Vec<IssueRow>) -> IssuesGroup {
        let query = ListQuery::of(kind, "ACME", &scope(), None, "");
        let (mut group, _) = IssuesGroup::start(query, scope(), 1, None);
        group.on_page(1, None, Ok((rows, None)));
        group
    }

    #[test]
    fn a_move_across_categories_takes_the_row_out_and_places_it_in_the_target() {
        let mut groups = IssuesGroups::default();
        groups.set(
            GroupKind::ToDo,
            Some(of_kind(GroupKind::ToDo, ranked(2, "3"))),
        );
        groups.set(
            GroupKind::InProgress,
            Some(of_kind(GroupKind::InProgress, ranked(1, "1"))),
        );

        groups.move_row(
            "ACME-30",
            &in_progress("In Progress"),
            Category::InProgress,
            None,
        );
        groups.move_row(
            "ACME-10",
            &in_progress("In Review"),
            Category::InProgress,
            None,
        );

        let keys = |kind| -> Vec<String> {
            groups
                .get(kind)
                .unwrap()
                .shown
                .rows
                .rows()
                .iter()
                .map(|row| row.key.clone())
                .collect()
        };
        assert_eq!(keys(GroupKind::ToDo), ["ACME-31"]);
        assert_eq!(keys(GroupKind::InProgress), ["ACME-10", "ACME-30"]);
        let moved = groups.get(GroupKind::InProgress).unwrap().shown.rows.rows();
        assert_eq!(moved[0].fields.status.name, "In Review");
    }

    #[test]
    fn a_move_into_a_hidden_done_group_leaves_the_view() {
        let mut groups = IssuesGroups::default();
        groups.set(
            GroupKind::InProgress,
            Some(of_kind(GroupKind::InProgress, ranked(2, "2"))),
        );

        groups.move_row("ACME-20", &in_progress("Done"), Category::Done, None);

        assert_eq!(groups.rows().count(), 1);
    }

    fn shown_keys(group: &IssuesGroup) -> Vec<String> {
        group
            .shown
            .rows
            .rows()
            .iter()
            .map(|row| row.key.clone())
            .collect()
    }

    #[test]
    fn a_local_row_takes_the_place_jira_gives_its_priority_not_the_order_of_its_id() {
        let mut page = ranked(2, "10001");
        page.extend(ranked(2, "1"));
        page.extend(ranked(1, "3"));
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        group.on_page(1, None, Ok((page, Some("t1".to_owned()))));
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::ToDo, Some(group));

        groups.place(&priority_row("ACME-NEW", "10001"), Category::ToDo);
        groups.place(&priority_row("ACME-LOW", "2"), Category::ToDo);

        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            [
                "ACME-NEW",
                "ACME-100010",
                "ACME-100011",
                "ACME-10",
                "ACME-11",
                "ACME-LOW",
                "ACME-30"
            ]
        );
    }

    #[test]
    fn a_custom_priority_no_loaded_row_shows_takes_the_place_jira_lists_it_at() {
        let mut page = ranked(1, "1");
        page.extend(ranked(1, "5"));
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::ToDo, Some(of_kind(GroupKind::ToDo, page)));
        groups.set(
            GroupKind::InProgress,
            Some(of_kind(GroupKind::InProgress, Vec::new())),
        );
        groups.learn_priorities(
            ["10001", "1", "2", "3", "4", "5"]
                .map(str::to_owned)
                .to_vec(),
        );

        groups.place(&priority_row("ACME-URGENT", "10001"), Category::ToDo);
        groups.place(&priority_row("ACME-FIRST", "10001"), Category::InProgress);
        groups.place(&priority_row("ACME-LOW", "4"), Category::InProgress);

        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-URGENT", "ACME-10", "ACME-50"]
        );
        assert_eq!(
            shown_keys(groups.get(GroupKind::InProgress).unwrap()),
            ["ACME-FIRST", "ACME-LOW"]
        );
    }

    #[test]
    fn a_moved_row_takes_the_place_another_group_shows_for_its_priority() {
        let mut progress = ranked(1, "10001");
        progress.extend(ranked(1, "1"));
        let mut groups = IssuesGroups::default();
        groups.set(
            GroupKind::InProgress,
            Some(of_kind(GroupKind::InProgress, progress)),
        );
        groups.set(
            GroupKind::ToDo,
            Some(of_kind(GroupKind::ToDo, ranked(2, "1"))),
        );

        groups.move_row("ACME-100010", &in_progress("To Do"), Category::ToDo, None);

        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-100010", "ACME-10", "ACME-11"]
        );
    }

    #[test]
    fn a_local_row_placed_before_the_first_page_takes_its_place_when_pages_land() {
        let (group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::ToDo, Some(group));
        groups.place(&priority_row("ACME-NEW", "3"), Category::ToDo);

        let mut page = ranked(2, "1");
        page.extend(ranked(1, "3"));
        let landed = groups.get_mut(GroupKind::ToDo).unwrap();
        landed.on_page(1, None, Ok((page, Some("t1".to_owned()))));
        groups.settle_local();
        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-10", "ACME-11", "ACME-NEW", "ACME-30"]
        );

        let landed = groups.get_mut(GroupKind::ToDo).unwrap();
        landed.on_page(
            1,
            Some("t1"),
            Ok((vec![priority_row("ACME-NEW", "3")], None)),
        );
        groups.settle_local();
        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-10", "ACME-11", "ACME-30", "ACME-NEW"]
        );
        assert_eq!(
            groups.get(GroupKind::ToDo).unwrap().shown.header(),
            Header::Exact(4)
        );
    }

    #[test]
    fn two_local_rows_of_one_priority_keep_the_later_one_above_as_pages_land() {
        let (group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::ToDo, Some(group));
        groups.place(&priority_row("ACME-FIRST", "3"), Category::ToDo);
        groups.place(&priority_row("ACME-LATER", "3"), Category::ToDo);

        let landed = groups.get_mut(GroupKind::ToDo).unwrap();
        landed.on_page(1, None, Ok((ranked(1, "1"), Some("t1".to_owned()))));
        groups.settle_local();
        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-10", "ACME-LATER", "ACME-FIRST"]
        );

        let landed = groups.get_mut(GroupKind::ToDo).unwrap();
        landed.on_page(1, Some("t1"), Ok((ranked(1, "3"), None)));
        groups.settle_local();
        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-10", "ACME-LATER", "ACME-FIRST", "ACME-30"]
        );
    }

    fn progress_running() -> IssuesGroup {
        let (mut progress, _) = IssuesGroup::start(
            ListQuery::of(GroupKind::InProgress, "ACME", &scope(), None, ""),
            scope(),
            1,
            None,
        );
        progress.on_page(1, None, Ok((ranked(2, "1"), Some("t1".to_owned()))));
        progress
    }

    fn progress_row(key: &str) -> IssueRow {
        let mut row = priority_row(key, "1");
        row.fields.status = in_progress("In Progress");
        row
    }

    #[test]
    fn a_page_asked_before_a_move_does_not_bring_the_row_back_or_count_it_twice() {
        let mut progress = progress_running();
        progress.on_count(1, Ok(40));
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::InProgress, Some(progress));
        groups.set(
            GroupKind::ToDo,
            Some(of_kind(GroupKind::ToDo, ranked(1, "3"))),
        );
        let to_do = in_progress("To Do");

        groups.move_row("ACME-10", &to_do, Category::ToDo, None);
        let landed = groups.get_mut(GroupKind::InProgress).unwrap();
        landed.on_page(
            1,
            Some("t1"),
            Ok((
                vec![progress_row("ACME-10"), progress_row("ACME-12")],
                Some("t2".to_owned()),
            )),
        );
        groups.move_row("ACME-10", &to_do, Category::ToDo, None);

        let progress = groups.get(GroupKind::InProgress).unwrap();
        assert_eq!(shown_keys(progress), ["ACME-11", "ACME-12"]);
        assert_eq!(progress.shown.header(), Header::About(39));
        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-10", "ACME-30"]
        );
    }

    #[test]
    fn a_page_asked_after_a_row_left_shows_it_again_when_jira_moved_it_back() {
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::InProgress, Some(progress_running()));

        groups.move_row("ACME-10", &in_progress("Done"), Category::Done, Some(1_000));
        let landed = groups.get_mut(GroupKind::InProgress).unwrap();
        landed.on_page(
            1,
            Some("t1"),
            Ok((vec![priority_row("ACME-10", "1")], Some("t2".to_owned()))),
        );
        assert_eq!(shown_keys(landed), ["ACME-11"]);
        let mut moved_back = priority_row("ACME-10", "1");
        moved_back.fields.updated = jira_api::format_jira_time(2_000);
        landed.on_page(1, Some("t2"), Ok((vec![moved_back], None)));

        assert_eq!(
            shown_keys(groups.get(GroupKind::InProgress).unwrap()),
            ["ACME-11", "ACME-10"]
        );
    }

    #[test]
    fn a_row_moved_back_from_hidden_done_shows_on_the_next_page_of_its_group() {
        let (mut to_do, _) = IssuesGroup::start(query(""), scope(), 1, None);
        to_do.on_page(1, None, Ok((ranked(2, "3"), Some("t1".to_owned()))));
        to_do.on_page(1, Some("t1"), Ok((Vec::new(), Some("t2".to_owned()))));
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::ToDo, Some(to_do));
        let cut_off = groups.get_mut(GroupKind::ToDo).unwrap();
        for n in 2..10 {
            let next = format!("t{}", n + 1);
            cut_off.on_page(1, Some(&format!("t{n}")), Ok((Vec::new(), Some(next))));
        }
        assert!(matches!(cut_off.shown.phase, Phase::CutOff { .. }));

        groups.move_row("ACME-30", &in_progress("Done"), Category::Done, None);
        groups.move_row("ACME-30", &in_progress("To Do"), Category::ToDo, None);
        let cut_off = groups.get_mut(GroupKind::ToDo).unwrap();
        cut_off.load_more();
        cut_off.on_page(
            1,
            Some("t10"),
            Ok((vec![priority_row("ACME-30", "3")], None)),
        );

        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-31", "ACME-30"]
        );
    }

    #[test]
    fn a_row_moved_back_while_a_page_is_out_shows_when_that_page_lands() {
        let (mut to_do, _) = IssuesGroup::start(query(""), scope(), 1, None);
        to_do.on_page(1, None, Ok((ranked(1, "3"), Some("t1".to_owned()))));
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::ToDo, Some(to_do));

        groups.move_row("ACME-30", &in_progress("Done"), Category::Done, None);
        groups.move_row("ACME-30", &in_progress("To Do"), Category::ToDo, None);
        let running = groups.get_mut(GroupKind::ToDo).unwrap();
        running.on_page(
            1,
            Some("t1"),
            Ok((vec![priority_row("ACME-30", "3")], None)),
        );

        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-30"]
        );
    }

    #[test]
    fn a_row_moved_to_hidden_done_and_back_returns_to_its_whole_group_with_its_count() {
        let mut groups = to_do_whole();

        groups.move_row("ACME-30", &in_progress("Done"), Category::Done, None);
        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-31"]
        );
        let to_do = move_back_to_to_do(&mut groups);
        assert_eq!(to_do.shown.rows.rows()[0].fields.status.name, "To Do");
    }

    fn move_back_to_to_do(groups: &mut IssuesGroups) -> &IssuesGroup {
        groups.move_row("ACME-30", &in_progress("To Do"), Category::ToDo, None);
        let to_do = groups.get(GroupKind::ToDo).unwrap();
        assert_eq!(shown_keys(to_do), ["ACME-30", "ACME-31"]);
        assert_eq!(to_do.shown.header(), Header::Exact(2));
        to_do
    }

    #[test]
    fn a_later_page_that_still_lists_a_moved_row_under_its_old_status_skips_it() {
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::InProgress, Some(progress_running()));
        groups.set(
            GroupKind::ToDo,
            Some(of_kind(GroupKind::ToDo, ranked(1, "3"))),
        );

        groups.move_row("ACME-10", &in_progress("To Do"), Category::ToDo, None);
        let progress = groups.get_mut(GroupKind::InProgress).unwrap();
        progress.on_page(1, Some("t1"), Ok((Vec::new(), Some("t2".to_owned()))));
        progress.on_page(1, Some("t2"), Ok((vec![progress_row("ACME-10")], None)));

        assert_eq!(
            shown_keys(groups.get(GroupKind::InProgress).unwrap()),
            ["ACME-11"]
        );
        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-10", "ACME-30"]
        );
    }

    fn done_row(key: &str, summary: &str, priority: &str) -> IssueRow {
        let mut row = priority_row(key, priority);
        row.fields.status = in_progress("Done");
        row.fields.summary = summary.to_owned();
        row
    }

    fn done_started() -> IssuesGroup {
        let query = ListQuery::of(GroupKind::Done, "ACME", &scope(), None, "");
        IssuesGroup::start(query, scope(), 1, None).0
    }

    fn to_do_whole() -> IssuesGroups {
        let mut groups = IssuesGroups::default();
        groups.set(
            GroupKind::ToDo,
            Some(of_kind(GroupKind::ToDo, ranked(2, "3"))),
        );
        groups
    }

    #[test]
    fn a_done_page_asked_before_a_row_returned_from_hidden_done_leaves_it_in_to_do_alone() {
        let mut groups = to_do_whole();
        groups.move_row("ACME-30", &in_progress("Done"), Category::Done, None);
        groups.set(GroupKind::Done, Some(done_started()));

        groups.move_row("ACME-30", &in_progress("To Do"), Category::ToDo, None);
        let done = groups.get_mut(GroupKind::Done).unwrap();
        done.on_page(
            1,
            None,
            Ok((
                vec![done_row("ACME-30", "s", "3"), done_row("ACME-90", "s", "3")],
                None,
            )),
        );
        groups.settle_local();
        move_back_to_to_do(&mut groups);
        let done = groups.get(GroupKind::Done).unwrap();
        assert_eq!(shown_keys(done), ["ACME-90"]);
        assert_eq!(done.shown.header(), Header::Exact(1));
    }

    fn progress_failed() -> IssuesGroup {
        let (mut failed, _) = IssuesGroup::start(
            ListQuery::of(GroupKind::InProgress, "ACME", &scope(), None, ""),
            scope(),
            1,
            None,
        );
        first_page_fails(&mut failed, 1);
        assert!(matches!(failed.shown.phase, Phase::FailedEmpty { .. }));
        failed
    }

    #[test]
    fn a_row_moved_into_a_failed_group_and_back_returns_with_its_count() {
        let mut groups = to_do_whole();
        groups.set(GroupKind::InProgress, Some(progress_failed()));

        groups.move_row(
            "ACME-30",
            &in_progress("In Progress"),
            Category::InProgress,
            None,
        );
        assert_eq!(
            shown_keys(groups.get(GroupKind::ToDo).unwrap()),
            ["ACME-31"]
        );
        move_back_to_to_do(&mut groups);
    }

    fn land_done_then_hide_it(groups: &mut IssuesGroups, rows: Vec<IssueRow>) {
        groups.set(GroupKind::Done, Some(done_started()));
        let done = groups.get_mut(GroupKind::Done).unwrap();
        done.on_page(1, None, Ok((rows, None)));
        groups.settle_local();
        groups.set(GroupKind::Done, None);
    }

    #[test]
    fn a_row_returned_from_hidden_done_carries_the_copy_jira_last_listed() {
        let mut groups = to_do_whole();
        groups.move_row("ACME-30", &in_progress("Done"), Category::Done, None);
        land_done_then_hide_it(&mut groups, vec![done_row("ACME-30", "renamed", "1")]);

        let to_do = move_back_to_to_do(&mut groups);
        let returned = &to_do.shown.rows.rows()[0].fields;
        assert_eq!(returned.summary, "renamed");
        assert_eq!(returned.priority.as_ref().unwrap().id, "1");
        assert_eq!(returned.status.name, "To Do");
    }

    fn moved_into_a_pending_search() -> IssuesGroups {
        let mut groups = to_do_whole();
        let typed = |text| ListQuery::of(GroupKind::InProgress, "ACME", &scope(), None, text);
        let (mut progress, _) = IssuesGroup::start(typed("zzz"), scope(), 1, None);
        progress.on_page(1, None, Ok((Vec::new(), None)));
        progress.filter(typed(""), 2, false);
        groups.set(GroupKind::InProgress, Some(progress));
        let started = in_progress("In Progress");
        groups.move_row("ACME-30", &started, Category::InProgress, None);
        groups
    }

    #[test]
    fn a_row_only_a_stopped_search_took_returns_to_to_do_with_its_count() {
        let mut groups = moved_into_a_pending_search();

        let started = in_progress("In Progress");
        groups.move_row("ACME-30", &started, Category::InProgress, None);
        groups.get_mut(GroupKind::InProgress).unwrap().stop();
        move_back_to_to_do(&mut groups);
    }

    #[test]
    fn a_page_asked_before_the_pane_read_leaves_the_read_fields_on_a_row_in_hidden_done() {
        let mut groups = to_do_whole();
        groups.move_row("ACME-30", &in_progress("Done"), Category::Done, None);
        groups.offer_parked(
            "ACME-30",
            &RowPatch {
                summary: Some("read".to_owned()),
                ..RowPatch::default()
            },
            Some(2_000),
        );
        let mut stale = done_row("ACME-30", "stale", "3");
        stale.fields.updated = jira_api::format_jira_time(1_000);
        land_done_then_hide_it(&mut groups, vec![stale]);

        let to_do = move_back_to_to_do(&mut groups);
        assert_eq!(to_do.shown.rows.rows()[0].fields.summary, "read");
    }

    #[test]
    fn a_row_only_a_failed_refresh_carried_returns_to_to_do_with_its_count() {
        let mut groups = to_do_whole();
        let query = ListQuery::of(GroupKind::InProgress, "ACME", &scope(), None, "");
        let mut progress = of_kind(GroupKind::InProgress, Vec::new());
        progress.refresh(query, scope(), 2, false);
        let mut listed = priority_row("ACME-30", "3");
        listed.fields.status = in_progress("In Progress");
        progress.on_page(2, None, Ok((vec![listed], Some("t1".to_owned()))));
        assert!(progress.holds("ACME-30") && !progress.shows("ACME-30"));
        groups.set(GroupKind::InProgress, Some(progress));

        groups.move_row(
            "ACME-30",
            &in_progress("In Progress"),
            Category::InProgress,
            None,
        );
        let progress = groups.get_mut(GroupKind::InProgress).unwrap();
        progress.on_page(2, Some("t1"), Err(JiraError::status(500, Vec::new())));
        assert!(progress.refresh.is_none());
        move_back_to_to_do(&mut groups);
    }

    fn read_at(summary: &str) -> RowPatch {
        RowPatch {
            summary: Some(summary.to_owned()),
            ..RowPatch::default()
        }
    }

    #[test]
    fn a_row_held_again_keeps_the_jira_time_of_the_copy_it_holds() {
        let mut groups = to_do_whole();
        groups.set(GroupKind::InProgress, Some(progress_failed()));
        groups.move_row("ACME-30", &in_progress("Done"), Category::Done, None);
        groups.offer_parked("ACME-30", &read_at("read"), Some(2_000));

        groups.move_row(
            "ACME-30",
            &in_progress("In Progress"),
            Category::InProgress,
            None,
        );
        groups.offer_parked("ACME-30", &read_at("stale"), Some(1_000));

        let to_do = move_back_to_to_do(&mut groups);
        assert_eq!(to_do.shown.rows.rows()[0].fields.summary, "read");
    }

    #[test]
    fn a_copy_with_no_jira_time_leaves_a_held_row_that_has_one() {
        let mut groups = to_do_whole();
        groups.move_row("ACME-30", &in_progress("Done"), Category::Done, None);
        groups.offer_parked("ACME-30", &read_at("read"), Some(2_000));

        groups.offer_parked("ACME-30", &read_at("unstamped"), None);

        let to_do = move_back_to_to_do(&mut groups);
        assert_eq!(to_do.shown.rows.rows()[0].fields.summary, "read");
    }

    #[test]
    fn a_read_on_a_held_row_outranks_the_unstamped_copy_a_pending_list_placed() {
        let mut groups = moved_into_a_pending_search();
        assert!(groups.get(GroupKind::InProgress).unwrap().holds("ACME-30"));

        groups.offer_parked("ACME-30", &read_at("read"), Some(2_000));

        let to_do = move_back_to_to_do(&mut groups);
        assert_eq!(to_do.shown.rows.rows()[0].fields.summary, "read");
    }

    #[test]
    fn a_row_placed_in_a_shown_group_keeps_its_jira_time_when_held_again() {
        let mut listed = ranked(2, "3");
        listed[0].fields.updated = jira_api::format_jira_time(1_500);
        let summary = listed[0].fields.summary.clone();
        let mut groups = IssuesGroups::default();
        groups.set(GroupKind::ToDo, Some(of_kind(GroupKind::ToDo, listed)));
        groups.set(
            GroupKind::InProgress,
            Some(of_kind(GroupKind::InProgress, ranked(1, "1"))),
        );
        let started = in_progress("In Progress");
        groups.move_row("ACME-30", &started, Category::InProgress, None);
        groups.move_row("ACME-30", &in_progress("Done"), Category::Done, None);

        groups.offer_parked("ACME-30", &read_at("stale"), Some(1_000));

        let to_do = move_back_to_to_do(&mut groups);
        assert_eq!(to_do.shown.rows.rows()[0].fields.summary, summary);
    }

    #[test]
    fn the_throttle_reads_the_first_label_and_the_latest_seconds() {
        let mut groups = IssuesGroups::default();
        for kind in [GroupKind::InProgress, GroupKind::ToDo] {
            let mut group = cut_off_of(kind);
            group.filter(ListQuery::of(kind, "ACME", &scope(), None, "x"), 2, false);
            groups.set(kind, Some(group));
        }
        groups
            .get_mut(GroupKind::InProgress)
            .unwrap()
            .throttled(2, 20, 7);
        groups.get_mut(GroupKind::ToDo).unwrap().throttled(2, 12, 8);

        assert_eq!(
            groups.throttle(),
            Some(ThrottleState {
                seconds: 12,
                label: copy::throttle_line(20),
            })
        );
    }

    #[test]
    fn stop_during_a_load_more_run_keeps_its_pages_and_offers_load_more() {
        let mut group = cut_off_run();
        group.load_more();
        group.filter(query("export"), 2, false);
        group.throttled(2, 20, 7);

        let asks = group.stop();

        assert_eq!(asks, Some(Vec::new()));
        assert!(matches!(
            &group.shown.phase,
            Phase::CutOff { token } if token == "t10"
        ));
        assert_eq!(
            group.load_more().first().and_then(|ask| match ask {
                Ask::Page { token, .. } => token.clone(),
                Ask::Count { .. } => None,
            }),
            Some("t10".to_owned())
        );
    }

    #[test]
    fn stop_over_a_kept_cut_off_list_offers_load_more_and_waits_on_its_count() {
        let mut group = cut_off_run().left().unwrap();
        group.refresh(query("export"), scope(), 2, false);
        group.throttled(2, 20, 7);

        let asks = group.stop().unwrap_or_default();

        assert_eq!(asks, Vec::new());
        assert_kept_cut_off(&group);
        assert_eq!(group.shown.header(), Header::Counting);
        group.on_count(1, Ok(3_980));
        assert_eq!(group.shown.header(), Header::About(3_980));
    }

    #[test]
    fn a_count_left_out_on_leave_that_answers_during_the_reload_survives_a_failed_reload() {
        let mut group = cut_off_run().left().unwrap();
        group.refresh(query(""), scope(), 2, false);

        group.on_count(1, Ok(3_980));
        first_page_fails(&mut group, 2);

        assert_eq!(group.shown.header(), Header::About(3_980));
    }

    #[test]
    fn a_count_left_out_on_leave_reads_counting_after_a_failed_reload_until_it_answers() {
        let mut group = cut_off_run().left().unwrap();
        group.refresh(query(""), scope(), 2, false);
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
        group.refresh(query("export"), scope(), 2, false);

        let routed = first_page_fails(&mut group, 2);

        assert_eq!(routed, Routed::Asks(Vec::new()));
        assert!(matches!(group.shown.phase, Phase::CutOff { .. }));
        assert_eq!(group.shown.count, CountState::Counting);
    }

    #[test]
    fn a_refresh_swaps_in_at_the_end_of_its_run() {
        let mut group = whole(3);
        group.refresh(group.shown.query.clone(), group.scope.clone(), 2, false);

        group.on_page(2, None, Ok((rows(10, 15), None)));

        assert_eq!(group.shown.rows.len(), 5);
        assert!(group.refresh.is_none());
    }

    #[test]
    fn a_failed_refresh_keeps_the_rows_and_reports_its_line() {
        let mut group = whole(3);
        group.refresh(group.shown.query.clone(), group.scope.clone(), 2, false);

        let routed = first_page_fails(&mut group, 2);

        assert!(matches!(routed, Routed::RefreshFailed(_)));
        assert_eq!(group.shown.rows.len(), 3);
        assert!(group.shown.is_whole());
    }

    #[test]
    fn load_more_waits_while_a_filter_is_pending() {
        let mut group = cut_off();
        group.filter(query("export"), 2, false);

        assert_eq!(group.load_more(), Vec::<Ask>::new());
    }

    #[test]
    fn try_again_after_a_failed_first_load_starts_a_new_first_run() {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        group.on_page(1, None, Err(JiraError::status(500, Vec::new())));

        let asks = group.try_again(query(""), 4, false);

        assert_eq!(page_asked(&asks), Some(4));
        assert!(matches!(group.shown.phase, Phase::Running { .. }));
    }

    #[test]
    fn try_again_after_a_failed_search_restarts_on_the_given_filters_not_the_shown_ones() {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
        group.on_page(1, None, Err(JiraError::status(500, Vec::new())));
        group.filter(query("export"), 2, true);
        group.on_page(2, None, Err(JiraError::status(500, Vec::new())));

        let asks = group.try_again(query("export"), 5, true);

        assert_eq!(page_asked(&asks), Some(5));
        assert_eq!(group.shown.query, query("export"));
    }

    #[test]
    fn a_refresh_a_filter_search_dropped_is_owed_again_when_that_search_fails() {
        let mut group = cut_off_run();
        group.refresh(query(""), scope(), 2, false);
        assert!(group.refresh.is_some());
        group.filter(query("export"), 3, false);
        group.on_page(3, None, Err(JiraError::status(500, Vec::new())));
        assert!(!group.filtering());

        group.retire(4);
        let asks = group.end_pause(query(""), 5);

        assert_eq!(page_asked(&asks), Some(5));
        assert!(group.refresh.is_some());
    }

    #[test]
    fn a_refresh_dropping_a_pending_search_over_no_rows_runs_as_the_shown_list() {
        let (mut group, _) = IssuesGroup::start(query("gateway"), scope(), 1, None);
        group.filter(query("export"), 2, false);

        let asks = group.refresh(query(""), scope(), 3, false);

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
        group.filter(query("export"), 2, false);
        group.on_page(2, None, Ok((rows(500, 503), None)));

        let asks = group.refresh(query(""), scope(), 3, false);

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
        group.filter(query("export"), 2, false);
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
        group.refresh(query(""), scope(), 2, false);

        let group = group.left().unwrap();

        assert!(group.refresh.is_none());
        assert!(group.shown.is_whole());
        assert_eq!(group.shown.rows.len(), 3);
    }

    fn left_during_the_first_run() -> IssuesGroup {
        let (mut group, _) = IssuesGroup::start(query(""), scope(), 1, None);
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
        let (group, _) = IssuesGroup::start(query(""), scope(), 1, None);

        assert!(group.left().is_none());
    }

    #[test]
    fn a_new_first_run_runs_beside_the_kept_rows_and_swaps_in_when_it_lands() {
        let mut group = left_during_the_first_run();

        let asks = group.refresh(query(""), scope(), 2, false);

        assert_eq!(page_asked(&asks), Some(2));
        assert_eq!(group.shown.rows.len(), 100);
        assert_swaps_in_forty(&mut group);
    }

    #[test]
    fn a_new_first_run_failing_a_later_page_keeps_the_rows_with_try_again() {
        let mut group = left_during_the_first_run();
        group.refresh(query(""), scope(), 2, false);
        group.on_page(2, None, Ok((rows(0, 100), Some("n1".to_owned()))));

        let routed = group.on_page(2, Some("n1"), Err(JiraError::status(500, Vec::new())));

        assert_eq!(routed, Routed::Asks(vec![Ask::Count { generation: 1 }]));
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

        let asks = group.refresh(query("export"), scope(), 2, false);

        assert_eq!(page_asked(&asks), Some(2));
        assert!(!group.filtering());
        assert_eq!(
            group.refresh.as_ref().map(|list| &list.query),
            Some(&query(""))
        );
        assert!(group.on_screen());
    }
}
