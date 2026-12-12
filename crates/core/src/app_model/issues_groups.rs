use std::time::Duration;

use jira_api::{AllowedValue, IssueType, JiraError};

use super::{AppModel, Cmd, Msg, Place, timer};
use crate::copy;
use crate::jql::ListQuery;
use crate::snapshot::{GroupFoot, Intent, ListId, MoreButton, RefusedFilterView, ThrottleView};
use crate::state::filter::QueryClauses;
use crate::state::groups::GroupKind;
use crate::state::issue_list::{IssuesState, ProjectMemory, ShowDone};
use crate::state::issues_group::{IssuesGroup, IssuesGroups, OwedBy, Routed};
use crate::state::paged_list::{Ask, CountState, Header, PageAnswer, Phase, Run};
use crate::state::pause;

const THROTTLE_TICKS: u64 = 1 << 63;
const TICK: Duration = Duration::from_secs(1);

pub(super) fn is_throttle_tick(generation: u64) -> bool {
    generation & THROTTLE_TICKS != 0
}

pub(super) struct GroupHeadText {
    pub text: String,
    pub label: String,
}

pub(super) fn group_header(group: &IssuesGroup, shown: usize) -> Header {
    match group.shown.header() {
        Header::Exact(_) => Header::Exact(shown),
        Header::Shown(_) => Header::Shown(shown),
        other => other,
    }
}

pub(super) fn head_text(header: Header) -> GroupHeadText {
    match header {
        Header::Exact(count) => GroupHeadText {
            text: copy::grouped(count),
            label: copy::issue_count(count),
        },
        Header::About(count) => GroupHeadText {
            text: copy::about(count),
            label: copy::about_issues(count),
        },
        Header::Shown(count) => GroupHeadText {
            text: copy::shown_of(count, None),
            label: copy::issues_shown(count),
        },
        Header::Counting => GroupHeadText {
            text: copy::COUNTING.to_owned(),
            label: copy::COUNTING.to_owned(),
        },
        Header::Unavailable => GroupHeadText {
            text: copy::COUNT_UNAVAILABLE.to_owned(),
            label: copy::COUNT_UNAVAILABLE.to_owned(),
        },
    }
}

pub(super) fn view_count(headers: &[Header], filtering: bool) -> (String, bool) {
    if filtering {
        return (copy::FILTERING.to_owned(), false);
    }
    if headers.contains(&Header::Counting) {
        return (copy::COUNTING.to_owned(), true);
    }
    if headers.contains(&Header::Unavailable) {
        return (copy::COUNT_UNAVAILABLE.to_owned(), false);
    }
    let mut sum: u64 = 0;
    let mut about = false;
    let mut shown = false;
    for header in headers {
        match *header {
            Header::Exact(count) => sum += count as u64,
            Header::Shown(count) => {
                shown = true;
                sum += count as u64;
            }
            Header::About(count) => {
                about = true;
                sum += count;
            }
            Header::Counting | Header::Unavailable => {}
        }
    }
    let sum_rows = usize::try_from(sum).unwrap_or(usize::MAX);
    if shown {
        (copy::issues_shown(sum_rows), true)
    } else if about {
        (copy::about_issues(sum), false)
    } else {
        (copy::exact_issues(sum_rows), false)
    }
}

pub(super) fn group_foot(
    group: &IssuesGroup,
    shown: usize,
    filtered: bool,
    awaited: bool,
) -> Option<GroupFoot> {
    let list = &group.shown;
    let name = group.kind().name();
    let total = match list.count {
        CountState::About(count) => Some(count),
        CountState::None | CountState::Counting | CountState::Unavailable => None,
    };
    let more = |label: &str, enabled: bool| GroupFoot::More {
        line: copy::shown_of(shown, total),
        button: MoreButton {
            label: label.to_owned(),
            name: copy::load_more_name(name, shown, total),
            enabled,
        },
    };
    match &list.phase {
        Phase::Running {
            run: Run::First, ..
        }
        | Phase::Halted {
            run: Run::First, ..
        } => Some(GroupFoot::Loading),
        Phase::Halted { token: Some(_), .. } if group.filtering() && shown > 0 => {
            Some(more(copy::LOAD_MORE, false))
        }
        Phase::Running { .. } => Some(more(copy::LOADING, false)),
        Phase::Halted { run: Run::More, .. } if shown > 0 => Some(more(copy::LOADING, false)),
        Phase::CutOff { .. } => Some(more(copy::LOAD_MORE, !group.busy())),
        Phase::PageFailed { .. } => Some(GroupFoot::PageFailed {
            line: copy::page_not_loaded(shown, total),
            enabled: !group.busy(),
            retry_name: copy::try_again_name(name),
        }),
        Phase::FailedEmpty { line } => Some(GroupFoot::Failed {
            line: line.clone(),
            retry_name: copy::try_again_name(name),
        }),
        Phase::Whole if shown == 0 && group.kind() == GroupKind::ToDo => {
            Some(if filtered || group.lists_a_filter() {
                let line = if awaited {
                    copy::NO_MATCH_YET
                } else {
                    copy::NO_MATCH
                };
                GroupFoot::NoMatch {
                    line: line.to_owned(),
                }
            } else {
                GroupFoot::Empty {
                    line: copy::NO_TO_DO_ISSUES.to_owned(),
                }
            })
        }
        Phase::Halted { .. } | Phase::Whole => None,
    }
}

pub(super) fn holds_a_state(groups: &IssuesGroups) -> bool {
    groups
        .iter()
        .any(|group| group.filtering() || !group.shown.is_whole())
}

pub(super) fn throttle_view(groups: &IssuesGroups) -> Option<ThrottleView> {
    let throttle = groups.throttle()?;
    Some(ThrottleView {
        text: copy::throttle_line(throttle.seconds),
        label: throttle.label,
    })
}

pub(super) fn refused_view(groups: &IssuesGroups) -> Option<RefusedFilterView> {
    let message = groups.refused.message()?;
    Some(RefusedFilterView {
        message: message.to_owned(),
        retry_enabled: groups
            .get(GroupKind::ToDo)
            .is_none_or(IssuesGroup::retry_ready),
        announcement: groups.refused.announcement(),
    })
}

fn scope_of(types: Option<&[IssueType]>) -> Vec<String> {
    types
        .unwrap_or_default()
        .iter()
        .map(|kind| kind.id.clone())
        .collect()
}

fn shown_kinds(memory: &ProjectMemory) -> impl Iterator<Item = GroupKind> + use<> {
    let done = memory.show_done == ShowDone::On;
    GroupKind::ALL
        .into_iter()
        .filter(move |kind| *kind != GroupKind::Done || done)
}

impl AppModel {
    pub(super) fn learn_priorities<'a>(
        &mut self,
        project: &str,
        values: impl IntoIterator<Item = &'a AllowedValue>,
    ) {
        if let Some(memory) = self.memories.get_mut(project) {
            memory
                .groups
                .learn_priorities(values.into_iter().map(|value| value.id.clone()).collect());
        }
    }

    pub(super) fn timer_fired(&mut self, generation: u64) -> Vec<Cmd> {
        if is_throttle_tick(generation) {
            self.throttle_tick(generation)
        } else if pause::is_tick(generation) {
            self.pause_ended(generation)
        } else {
            timer(self.messages.expire(generation))
        }
    }

    pub(super) fn list_message(&mut self, msg: Msg) -> Vec<Cmd> {
        match msg {
            Msg::ListPage {
                list: ListId::Issues(kind),
                epoch,
                project,
                generation,
                asked,
                token,
                result,
                tries_spent,
            } => self.list_page(
                epoch,
                &project,
                kind,
                (generation, asked),
                token.as_deref(),
                (result, tries_spent),
            ),
            Msg::ListCount {
                list: ListId::Issues(kind),
                epoch,
                project,
                generation,
                result,
            } => self.list_count(epoch, &project, kind, generation, result),
            Msg::ListThrottled {
                list: ListId::Issues(kind),
                epoch,
                project,
                generation,
                seconds,
            } => self.list_throttled(epoch, &project, kind, generation, seconds),
            _ => Vec::new(),
        }
    }

    pub(super) fn list_intent(&mut self, intent: &Intent) -> Vec<Cmd> {
        match intent {
            Intent::LoadMore {
                list: ListId::Issues(kind),
            } => self.load_more(*kind),
            Intent::RetryListPage {
                list: ListId::Issues(kind),
            } => self.retry_list_page(*kind),
            Intent::RetryList {
                list: ListId::Issues(kind),
            } => self.retry_list(*kind),
            Intent::StopThrottle => self.stop_throttle(),
            Intent::TryFilterAgain => self.try_filter_again(),
            _ => Vec::new(),
        }
    }

    fn group_query(&self, kind: GroupKind, project: &str, scope: &[String]) -> ListQuery {
        ListQuery::of(
            kind,
            project,
            scope,
            self.filters.type_id.as_deref(),
            &self.filters.text,
        )
        .with_picks(self.filters.values.picks())
    }

    pub(super) fn open_groups(
        &mut self,
        project: &str,
        types: Option<&[IssueType]>,
        asked: u64,
        read: &[GroupKind],
    ) -> Vec<Cmd> {
        let Some(kinds) = self.memories.get(project).map(|memory| {
            shown_kinds(memory)
                .filter(|kind| !read.contains(kind))
                .collect::<Vec<_>>()
        }) else {
            return Vec::new();
        };
        let mut cmds = Vec::new();
        for kind in kinds {
            cmds.extend(self.open_group(project, kind, types, Some(asked)));
        }
        cmds
    }

    pub(super) fn owe_reads(&mut self, project: &str, read: u64, by: OwedBy) {
        if let Some(memory) = self.memories.get_mut(project) {
            for group in memory.groups.iter_mut() {
                group.owes_read(read, by);
            }
        }
        self.choose_type_in_groups(project);
    }

    pub(super) fn choose_type_in_groups(&mut self, project: &str) {
        if let Some(memory) = self.memories.get_mut(project) {
            for group in memory.groups.iter_mut() {
                group.set_chosen_type(self.filters.type_id.as_deref());
            }
        }
    }

    pub(super) fn groups_read(&self, project: &str, types: Option<&[IssueType]>) -> Vec<GroupKind> {
        let scope = scope_of(types);
        self.memories.get(project).map_or_else(Vec::new, |memory| {
            memory
                .groups
                .iter()
                .filter(|group| !group.needs_read(&scope))
                .map(IssuesGroup::kind)
                .collect()
        })
    }

    fn read_if_owed(&mut self, project: &str, kind: GroupKind) -> Vec<Cmd> {
        let landed = matches!(
            self.issues.as_ref().map(|load| &load.state),
            Some(IssuesState::Listing(listing)) if !listing.reading && listing.banner.is_none()
        );
        let Some(types) = self
            .memories
            .get(project)
            .map(|memory| memory.types.clone())
        else {
            return Vec::new();
        };
        let owed = self
            .issues_group(project, kind)
            .is_some_and(|group| !group.busy() && group.needs_read(&scope_of(types.as_deref())));
        if !landed || !owed {
            return Vec::new();
        }
        self.open_group(project, kind, types.as_deref(), None)
    }

    pub(super) fn open_group(
        &mut self,
        project: &str,
        kind: GroupKind,
        types: Option<&[IssueType]>,
        asked: Option<u64>,
    ) -> Vec<Cmd> {
        let generation = self.next_generation();
        let scope = scope_of(types);
        let query = self.group_query(kind, project, &scope);
        let known_cut = self.known_cut(project);
        let Some(memory) = self.memories.get_mut(project) else {
            return Vec::new();
        };
        let opening = if kind == GroupKind::Done && known_cut {
            query.clone()
        } else {
            ListQuery::unfiltered(kind, project, &scope)
        };
        let asks = match memory.groups.get_mut(kind) {
            _ if types.is_some_and(<[IssueType]>::is_empty) => {
                memory
                    .groups
                    .set(kind, Some(IssuesGroup::settled(opening, scope, generation)));
                Vec::new()
            }
            Some(group) => {
                group.set_chosen_type(self.filters.type_id.as_deref());
                group.refresh(query, scope, generation, known_cut)
            }
            None => {
                let chosen = self.filters.type_id.as_deref();
                let (group, asks) = IssuesGroup::start(opening, scope, generation, chosen);
                memory.groups.set(kind, Some(group));
                asks
            }
        };
        self.choose_type_in_groups(project);
        self.list_cmds(project, kind, asks, asked.unwrap_or(generation))
    }

    fn known_cut(&self, project: &str) -> bool {
        self.memories
            .get(project)
            .is_some_and(|memory| memory.groups.known_cut())
    }

    pub(super) fn open_failed_groups(&mut self, project: &str, asked: u64) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        for kind in GroupKind::ALL {
            let Some(group) = self.issues_group_mut(project, kind) else {
                continue;
            };
            let held = group.on_screen();
            let asks = group.open_failed();
            let cut = held && group.asks_jira();
            cmds.extend(self.list_cmds(project, kind, asks, asked));
            if cut {
                cmds.extend(self.reach_filters(project, kind));
            }
        }
        cmds
    }

    pub(super) fn groups_need_filter_search(&self, project: &str) -> bool {
        self.memories.get(project).is_some_and(|memory| {
            memory.groups.iter().any(|group| {
                group.asks_filter_for(&self.group_query(group.kind(), project, &group.scope))
            })
        })
    }

    pub(super) fn refresh_groups(&mut self, project: &str, asked: u64) -> Vec<Cmd> {
        let Some(types) = self
            .memories
            .get(project)
            .map(|memory| memory.types.clone())
        else {
            return Vec::new();
        };
        self.open_groups(project, types.as_deref(), asked, &[])
    }

    pub(super) fn issues_project(&self) -> Option<String> {
        self.issues.as_ref().map(|load| load.project.clone())
    }

    fn main_issues_project(&self) -> Option<String> {
        self.issues_project().filter(|_| self.place == Place::Main)
    }

    fn issues_group(&self, project: &str, kind: GroupKind) -> Option<&IssuesGroup> {
        self.memories
            .get(project)
            .and_then(|memory| memory.groups.get(kind))
    }

    fn issues_group_mut(&mut self, project: &str, kind: GroupKind) -> Option<&mut IssuesGroup> {
        self.memories
            .get_mut(project)
            .and_then(|memory| memory.groups.get_mut(kind))
    }

    pub(super) fn forget_hidden_when_unfiltered(&mut self, project: &str) {
        if !self.filters.active()
            && let Some(memory) = self.memories.get_mut(project)
        {
            memory.groups.forget_hidden();
        }
    }

    pub(super) fn query_edited(&mut self, before: &QueryClauses) -> Vec<Cmd> {
        if self.filters.clauses() == *before {
            return Vec::new();
        }
        let Some(project) = self.issues_project() else {
            return Vec::new();
        };
        self.forget_hidden_when_unfiltered(&project);
        self.choose_type_in_groups(&project);
        let mut cmds = self.retire_waiting(&project, &GroupKind::ALL);
        let waits = GroupKind::ALL.into_iter().any(|kind| {
            self.issues_group(&project, kind)
                .is_some_and(|group| group.paused)
        });
        if waits {
            let stamp = self.next_generation();
            cmds.extend(timer(Some(self.pause.restart(stamp))));
        }
        cmds
    }

    fn retire_waiting(&mut self, project: &str, kinds: &[GroupKind]) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        let known_cut = self.known_cut(project);
        for &kind in kinds {
            let generation = self.next_generation();
            let Some(group) = self
                .issues_group_mut(project, kind)
                .filter(|group| group.takes_filters(known_cut) && !group.paused)
            else {
                continue;
            };
            group.retire(generation);
            cmds.push(Cmd::StopList {
                list: ListId::Issues(kind),
                counts: true,
            });
        }
        cmds
    }

    fn reach_filters(&mut self, project: &str, kind: GroupKind) -> Vec<Cmd> {
        if !self.pause.running() {
            let known_cut = self.known_cut(project);
            return self.requery(
                project,
                |group| group.kind() == kind && !group.paused,
                |group, query, generation| group.filter(query, generation, known_cut),
            );
        }
        let differs = self.issues_group(project, kind).is_some_and(|group| {
            group.shown.query != self.group_query(kind, project, &group.scope)
        });
        if differs {
            return self.retire_waiting(project, &[kind]);
        }
        Vec::new()
    }

    fn pause_ended(&mut self, generation: u64) -> Vec<Cmd> {
        if !self.pause.ends(generation) {
            return Vec::new();
        }
        let Some(project) = self.main_issues_project() else {
            return Vec::new();
        };
        let cmds = self.requery(&project, |group| group.paused, IssuesGroup::end_pause);
        self.settle_refused(&project);
        self.retain_highlight();
        cmds
    }

    pub(super) fn ask_unanswered_filters(&mut self) -> Vec<Cmd> {
        let Some(project) = self.main_issues_project() else {
            return Vec::new();
        };
        self.requery(&project, |_| true, IssuesGroup::try_filter_again)
    }

    fn requery(
        &mut self,
        project: &str,
        held: impl Fn(&IssuesGroup) -> bool,
        step: impl Fn(&mut IssuesGroup, ListQuery, u64) -> Vec<Ask>,
    ) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        for kind in GroupKind::ALL {
            let generation = self.next_generation();
            let Some(scope) = self
                .issues_group(project, kind)
                .filter(|group| held(group))
                .map(|group| group.scope.clone())
            else {
                continue;
            };
            let query = self.group_query(kind, project, &scope);
            let Some(group) = self.issues_group_mut(project, kind) else {
                continue;
            };
            let asks = step(group, query, generation);
            cmds.extend(self.list_cmds(project, kind, asks, generation));
        }
        cmds
    }

    fn list_cmds(&self, project: &str, kind: GroupKind, asks: Vec<Ask>, asked: u64) -> Vec<Cmd> {
        let Some(group) = self.issues_group(project, kind) else {
            return Vec::new();
        };
        let list = ListId::Issues(kind);
        asks.into_iter()
            .filter_map(|ask| match ask {
                Ask::Page { generation, token } => {
                    let (query, pending) = group.query_of(generation)?;
                    Some(Cmd::ListPage {
                        epoch: self.epoch,
                        project: project.to_owned(),
                        list,
                        generation,
                        asked,
                        query: query.clone(),
                        reports_throttle: pending && token.is_none(),
                        token,
                    })
                }
                Ask::Count { generation } => {
                    let (query, _) = group.query_of(generation)?;
                    Some(Cmd::ListCount {
                        epoch: self.epoch,
                        project: project.to_owned(),
                        list,
                        generation,
                        query: query.clone(),
                    })
                }
            })
            .collect()
    }

    fn held_group(
        &mut self,
        epoch: u64,
        project: &str,
        kind: GroupKind,
    ) -> Option<&mut IssuesGroup> {
        if !self.in_main(epoch) || self.current.as_deref() != Some(project) {
            return None;
        }
        self.issues_group_mut(project, kind)
    }

    fn current_group(&mut self, kind: GroupKind) -> Option<(String, &mut IssuesGroup)> {
        let project = self.main_issues_project()?;
        let group = self.issues_group_mut(&project, kind)?;
        Some((project, group))
    }

    fn list_page(
        &mut self,
        epoch: u64,
        project: &str,
        kind: GroupKind,
        (generation, asked): (u64, u64),
        token: Option<&str>,
        (result, tries_spent): (PageAnswer, bool),
    ) -> Vec<Cmd> {
        let Some(group) = self.held_group(epoch, project, kind) else {
            return Vec::new();
        };
        let held = group.on_screen();
        let counting = group.shown.count == CountState::Counting
            && group
                .pending
                .as_ref()
                .is_some_and(|pending| pending.list.generation == generation);
        let Some(memory) = self.memories.get_mut(project) else {
            return Vec::new();
        };
        let page = (result, tries_spent);
        let filtered = self.filters.active();
        let Some(routed) = memory
            .groups
            .on_page(kind, (generation, token), page, filtered)
        else {
            return Vec::new();
        };
        memory.groups.settle_local();
        self.replay_kept_on_issues(asked);
        let refreshed = matches!(routed, Routed::Refreshed(_));
        let mut cmds = Vec::new();
        if counting
            && self
                .issues_group(project, kind)
                .is_some_and(|group| group.shown.generation == generation)
        {
            cmds.push(Cmd::StopList {
                list: ListId::Issues(kind),
                counts: true,
            });
        }
        cmds.extend(self.routed_page(project, kind, asked, routed));
        let cut = held
            && self
                .issues_group(project, kind)
                .is_some_and(IssuesGroup::asks_jira);
        if refreshed || cut {
            cmds.extend(self.reach_filters(project, kind));
            self.retain_highlight();
        }
        cmds.extend(self.read_if_owed(project, kind));
        self.settle_refused(project);
        cmds
    }

    fn routed_page(
        &mut self,
        project: &str,
        kind: GroupKind,
        asked: u64,
        routed: Routed,
    ) -> Vec<Cmd> {
        match routed {
            Routed::Refused(asks, message, query) => {
                if kind == GroupKind::ToDo
                    && let Some(memory) = self.memories.get_mut(project)
                {
                    memory.groups.refused.raise(message, query);
                }
                self.routed_page(project, kind, asked, Routed::Asks(asks))
            }
            Routed::Unanswered(asks, query) => {
                if kind == GroupKind::ToDo
                    && let Some(memory) = self.memories.get_mut(project)
                {
                    memory.groups.refused.retire_unless_for(&query);
                }
                self.routed_page(project, kind, asked, Routed::Asks(asks))
            }
            Routed::Asks(asks) | Routed::Refreshed(asks) => {
                let cmds = self.list_cmds(project, kind, asks, asked);
                self.retain_highlight();
                cmds
            }
            Routed::RefreshFailed(line) => {
                if let Some(IssuesState::Listing(listing)) =
                    self.issues.as_mut().map(|load| &mut load.state)
                    && listing.banner.is_none()
                {
                    listing.banner = Some(line);
                }
                Vec::new()
            }
        }
    }

    fn settle_refused(&mut self, project: &str) {
        let answered = self
            .issues_group(project, GroupKind::ToDo)
            .is_some_and(|group| {
                group.whole()
                    || (!group.filtering()
                        && group.shown.query
                            == self.group_query(GroupKind::ToDo, project, &group.scope))
            });
        if answered && let Some(memory) = self.memories.get_mut(project) {
            memory.groups.refused.clear();
        }
    }

    fn try_filter_again(&mut self) -> Vec<Cmd> {
        let Some(project) = self.main_issues_project() else {
            return Vec::new();
        };
        let shown = self
            .memories
            .get(&project)
            .is_some_and(|memory| memory.groups.refused.message().is_some());
        let Some(scope) = self
            .issues_group(&project, GroupKind::ToDo)
            .map(|group| group.scope.clone())
            .filter(|_| shown)
        else {
            return Vec::new();
        };
        let generation = self.next_generation();
        let query = self.group_query(GroupKind::ToDo, &project, &scope);
        let asks = self
            .issues_group_mut(&project, GroupKind::ToDo)
            .map(|group| group.try_filter_again(query, generation))
            .unwrap_or_default();
        self.list_cmds(&project, GroupKind::ToDo, asks, generation)
    }

    fn list_count(
        &mut self,
        epoch: u64,
        project: &str,
        kind: GroupKind,
        generation: u64,
        result: Result<u64, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        if let Some(group) = self.issues_group_mut(project, kind) {
            group.on_count(generation, result);
        }
        Vec::new()
    }

    fn list_throttled(
        &mut self,
        epoch: u64,
        project: &str,
        kind: GroupKind,
        generation: u64,
        seconds: u64,
    ) -> Vec<Cmd> {
        let tick = THROTTLE_TICKS | self.next_generation();
        let Some(group) = self.held_group(epoch, project, kind) else {
            return Vec::new();
        };
        if group.throttled(generation, seconds, tick) {
            if kind == GroupKind::ToDo
                && let Some(memory) = self.memories.get_mut(project)
            {
                memory.groups.refused.clear();
            }
            vec![Cmd::StartTimer {
                generation: tick,
                duration: TICK,
            }]
        } else {
            Vec::new()
        }
    }

    fn throttle_tick(&mut self, tick: u64) -> Vec<Cmd> {
        let Some(project) = self.current.clone().filter(|_| self.place == Place::Main) else {
            return Vec::new();
        };
        let Some(memory) = self.memories.get_mut(&project) else {
            return Vec::new();
        };
        for group in memory.groups.iter_mut() {
            match group.tick(tick) {
                Some(true) => {
                    return vec![Cmd::StartTimer {
                        generation: tick,
                        duration: TICK,
                    }];
                }
                Some(false) => return Vec::new(),
                None => {}
            }
        }
        Vec::new()
    }

    fn load_more(&mut self, kind: GroupKind) -> Vec<Cmd> {
        let Some((project, group)) = self.current_group(kind) else {
            return Vec::new();
        };
        let asks = group.load_more();
        let asked = self.generation;
        self.list_cmds(&project, kind, asks, asked)
    }

    fn retry_list_page(&mut self, kind: GroupKind) -> Vec<Cmd> {
        let Some((project, group)) = self.current_group(kind) else {
            return Vec::new();
        };
        let asks = group.try_again_page();
        let asked = self.generation;
        self.list_cmds(&project, kind, asks, asked)
    }

    fn retry_list(&mut self, kind: GroupKind) -> Vec<Cmd> {
        let generation = self.next_generation();
        if let Some(project) = self.main_issues_project()
            && let Some(scope) = self
                .issues_group(&project, kind)
                .map(|group| group.scope.clone())
        {
            let query = self.group_query(kind, &project, &scope);
            let known_cut = self.known_cut(&project);
            let asks = self
                .issues_group_mut(&project, kind)
                .map(|group| group.try_again(query, generation, known_cut))
                .unwrap_or_default();
            return self.list_cmds(&project, kind, asks, generation);
        }
        let refresh_failed = matches!(
            self.issues.as_ref().map(|load| &load.state),
            Some(IssuesState::Listing(listing)) if listing.banner.is_some()
        );
        if refresh_failed {
            return self.retry_issues();
        }
        let Some(project) = self.issues_project() else {
            return Vec::new();
        };
        self.refresh_groups(&project, generation)
    }

    fn stop_throttle(&mut self) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        for kind in GroupKind::ALL {
            let Some((project, group)) = self.current_group(kind) else {
                continue;
            };
            let Some(asks) = group.stop() else {
                continue;
            };
            cmds.push(Cmd::StopList {
                list: ListId::Issues(kind),
                counts: false,
            });
            let asked = self.generation;
            cmds.extend(self.list_cmds(&project, kind, asks, asked));
        }
        cmds
    }

    pub(super) fn show_done_on(&mut self, project: &str) -> Vec<Cmd> {
        let Some(types) = self.memories.get_mut(project).map(|memory| {
            memory.show_done = ShowDone::On;
            memory.types.clone()
        }) else {
            return Vec::new();
        };
        self.open_group(project, GroupKind::Done, types.as_deref(), None)
    }

    pub(super) fn show_done_off(&mut self, project: &str) -> Vec<Cmd> {
        let Some(memory) = self.memories.get_mut(project) else {
            return Vec::new();
        };
        memory.show_done = ShowDone::Off;
        if memory.groups.take(GroupKind::Done).is_none() {
            return Vec::new();
        }
        vec![Cmd::StopList {
            list: ListId::Issues(GroupKind::Done),
            counts: true,
        }]
    }
}
