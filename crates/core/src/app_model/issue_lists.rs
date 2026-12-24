use jira_api::{AllowedValue, IssueType};

use super::attach::Landing;
use super::board_filters::FilterScope;
use super::list_end::{added, end_view, page_cmds};
use super::{AppModel, Cmd, Msg, PageQuery, Place, timer};
use crate::copy::{self, ListPlace};
use crate::jql::ListQuery;
use crate::snapshot::{
    Added, FilterBarView, Intent, ListEnd, ListEndView, ListId, PickerTick, RefusedFilterView,
    TextBoxView, TypePickerView,
};
use crate::state::filter_run::FilterRun;
use crate::state::groups::ListKind;
use crate::state::issue_list::{IssuesState, ShowDone};
use crate::state::issue_lists::{FilterState, IssueLists, Outcome, Routed};
use crate::state::paged_list::{Ask, PageAnswer};
use crate::state::pause;
use crate::state::refused_filter::LineSource;

pub(super) fn view_count(lists: &IssueLists) -> (String, bool) {
    if lists.dimmed() {
        return (copy::FILTERING.to_owned(), false);
    }
    let (rows, cut) = lists.counts();
    (copy::issues_counted(rows, cut), lists.paging())
}

pub(super) fn refused_view(run: &FilterRun, people_loading: bool) -> Option<RefusedFilterView> {
    let message = run.refused.message()?;
    let source = run.refused.source()?;
    Some(RefusedFilterView {
        source,
        message: message.to_owned(),
        retry_enabled: match source {
            LineSource::Filters => run.idle(),
            LineSource::People => !people_loading,
        },
        announcement: run.refused.announcement(),
    })
}

pub(super) fn standing_ends(lists: &IssueLists, reading: bool) -> Vec<ListEndView> {
    lists
        .visible_kinds()
        .into_iter()
        .filter_map(|kind| {
            end_view(
                ListId::Issues(kind),
                ListPlace::Issues(kind),
                lists.kept(kind)?,
            )
        })
        .filter(|view| !reading || !matches!(view.end, ListEnd::PageFailed { .. }))
        .collect()
}

pub(super) fn added_views(lists: &IssueLists) -> Vec<Added> {
    lists
        .visible_kinds()
        .into_iter()
        .filter_map(|kind| added(ListId::Issues(kind), lists.kept(kind)?))
        .collect()
}

pub(super) fn type_names<'a>(offered: &'a [IssueType], ids: &[String]) -> Vec<&'a str> {
    ids.iter()
        .filter_map(|id| {
            offered
                .iter()
                .find(|kind| &kind.id == id)
                .map(|kind| kind.name.as_str())
        })
        .collect()
}

fn scope_of(types: Option<&[IssueType]>) -> Vec<String> {
    types
        .unwrap_or_default()
        .iter()
        .map(|kind| kind.id.clone())
        .collect()
}

impl AppModel {
    pub(super) fn learn_priorities<'a>(
        &mut self,
        project: &str,
        values: impl IntoIterator<Item = &'a AllowedValue>,
    ) {
        if let Some(memory) = self.memories.get_mut(project) {
            memory
                .lists
                .learn_priorities(values.into_iter().map(|value| value.id.clone()).collect());
        }
    }

    pub(super) fn timer_fired(&mut self, generation: u64) -> Vec<Cmd> {
        if pause::is_tick(generation) {
            if let Some(cmds) = self.candidate_pause_ended(generation) {
                return cmds;
            }
            if let Some(cmds) = self.palette_pause_ended(generation) {
                return cmds;
            }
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
            } => self.list_page(
                epoch,
                &project,
                kind,
                (generation, asked),
                token.as_deref(),
                result,
            ),
            Msg::ListPage {
                list: list @ (ListId::Board | ListId::Section(_) | ListId::KanbanBacklog),
                epoch,
                project,
                generation,
                asked,
                token,
                result,
            } => self.board_list_page(
                list,
                epoch,
                &project,
                (generation, asked),
                token.as_deref(),
                result,
            ),
            Msg::ListPage {
                list: ListId::AddExisting,
                epoch,
                project,
                generation,
                asked,
                token,
                result,
            } => self.candidates_page(
                (epoch, &project),
                Landing {
                    generation,
                    asked,
                    token: token.as_deref(),
                    result,
                },
            ),
            Msg::ListPage {
                list,
                epoch,
                project,
                generation,
                asked,
                token,
                result,
            } => self.epics_page(
                list,
                epoch,
                &project,
                (generation, asked),
                token.as_deref(),
                result,
            ),
            _ => Vec::new(),
        }
    }

    pub(super) fn list_intent(&mut self, intent: &Intent) -> Vec<Cmd> {
        match intent {
            Intent::LoadMore {
                list: ListId::Issues(kind),
            } => self.press_end(*kind),
            Intent::LoadMore {
                list: ListId::Epics(kind),
            } => self.press_epics_end(*kind),
            Intent::LoadMore {
                list: ListId::Children,
            } => self.press_children_end(),
            Intent::LoadMore {
                list: ListId::AddExisting,
            } => self.press_candidates_end(),
            Intent::LoadMore {
                list: list @ (ListId::Board | ListId::Section(_) | ListId::KanbanBacklog),
            } => self.press_board_end(*list),
            Intent::RetryList {
                list: ListId::Issues(kind),
            } => self.ask_list_again(*kind),
            Intent::TryFilterAgain => self.try_filter_again(),
            Intent::ToggleTypeList => self.toggle_type_list(),
            Intent::CloseTypeList => self.close_type_list(),
            Intent::ClearTypes => self.clear_types(),
            Intent::ToggleAssigneeList => self.toggle_assignee_list(),
            Intent::CloseAssigneeList => self.close_assignee_list(),
            Intent::TickPerson { id } => self.tick_person(id),
            Intent::FindPerson { text } => self.find_person(text),
            Intent::ClearPeople => self.clear_people(),
            Intent::TickType { id } => self.tick_type(id),
            _ => Vec::new(),
        }
    }

    pub(super) fn list_query(&self, kind: ListKind, project: &str, scope: &[String]) -> ListQuery {
        ListQuery::of(kind, project, scope, &self.filters.sent())
    }

    fn scope_in(&self, project: &str) -> Vec<String> {
        self.memories
            .get(project)
            .map_or_default(|memory| scope_of(memory.types.as_deref()))
    }

    fn queries(&self, project: &str, kinds: &[ListKind]) -> Vec<(ListKind, ListQuery)> {
        let scope = self.scope_in(project);
        kinds
            .iter()
            .map(|kind| (*kind, self.list_query(*kind, project, &scope)))
            .collect()
    }

    fn shown_kinds(&self, project: &str) -> Vec<ListKind> {
        let done = self
            .memories
            .get(project)
            .is_some_and(|memory| memory.show_done == ShowDone::On);
        ListKind::ALL
            .into_iter()
            .filter(|kind| *kind == ListKind::Open || done)
            .collect()
    }

    pub(super) fn issues_project(&self) -> Option<String> {
        self.issues.as_ref().map(|load| load.project.clone())
    }

    pub(super) fn main_issues_project(&self) -> Option<String> {
        self.issues_project().filter(|_| self.place == Place::Main)
    }

    fn with_generations<T>(
        &mut self,
        project: &str,
        act: impl FnOnce(&mut IssueLists, &mut dyn FnMut() -> u64) -> T,
    ) -> Option<T> {
        let mut counter = self.generation;
        let memory = self.memories.get_mut(project)?;
        let made = act(&mut memory.lists, &mut || {
            counter += 1;
            counter
        });
        self.generation = counter;
        Some(made)
    }

    fn list_cmds(&self, project: &str, asks: Vec<(ListKind, Ask)>, asked: u64) -> Vec<Cmd> {
        let Some(memory) = self.memories.get(project) else {
            return Vec::new();
        };
        asks.into_iter()
            .flat_map(|(kind, ask)| {
                page_cmds(
                    (self.epoch, project),
                    ListId::Issues(kind),
                    asked,
                    vec![ask],
                    |generation| {
                        memory
                            .lists
                            .query_of(kind, generation)
                            .cloned()
                            .map(PageQuery::Issues)
                    },
                )
            })
            .collect()
    }

    fn stop_cmds(kinds: &[ListKind]) -> Vec<Cmd> {
        kinds
            .iter()
            .map(|kind| Cmd::StopList {
                list: ListId::Issues(*kind),
            })
            .collect()
    }

    pub(super) fn open_lists(
        &mut self,
        project: &str,
        types: Option<&[IssueType]>,
        asked: u64,
    ) -> Vec<Cmd> {
        let kinds = self.shown_kinds(project);
        let queries = self.queries(project, &kinds);
        let empty = types.is_some_and(<[IssueType]>::is_empty);
        let sent = self.filters.sent();
        let asks = self.with_generations(project, |lists, next| {
            lists.settle_answer(&sent);
            let mut asks = Vec::new();
            for (kind, query) in queries {
                let generation = next();
                if empty {
                    lists.settled(kind, query, generation);
                } else {
                    asks.extend(
                        lists
                            .start(kind, query, generation)
                            .into_iter()
                            .map(|ask| (kind, ask)),
                    );
                }
            }
            asks
        });
        self.list_cmds(project, asks.unwrap_or_default(), asked)
    }

    pub(super) fn refresh_lists(&mut self, project: &str, asked: u64) -> Vec<Cmd> {
        let kinds = self.shown_kinds(project);
        let ticked = self.filters.sent();
        let Some(memory) = self.memories.get_mut(project) else {
            return Vec::new();
        };
        memory.lists.discard_hidden_done();
        let queries = self.queries(project, &kinds);
        let asks =
            self.with_generations(project, |lists, next| lists.refresh(queries, &ticked, next));
        self.pause.stop();
        self.list_cmds(project, asks.unwrap_or_default(), asked)
    }

    pub(super) fn send_filter(&mut self, project: &str) -> Vec<Cmd> {
        let kinds = self.shown_kinds(project);
        let ticked = self.filters.sent();
        let queries = self.queries(project, &kinds);
        let asks = self.with_generations(project, |lists, next| lists.send(queries, &ticked, next));
        let asked = self.generation;
        self.list_cmds(project, asks.unwrap_or_default(), asked)
    }

    pub(super) fn begin_filtering(&mut self, project: &str) -> Vec<Cmd> {
        self.stop_lists(project, IssueLists::begin_filtering)
    }

    pub(super) fn filter_in_flight(&self, project: &str) -> bool {
        self.memories.get(project).is_some_and(|memory| {
            !memory.lists.idle() || memory.lists.run.refused.message().is_some()
        })
    }

    pub(super) fn filter_is_sent(&self, project: &str) -> bool {
        self.memories
            .get(project)
            .is_some_and(|memory| memory.lists.state() == FilterState::Filtering)
    }

    pub(super) fn leave_lists(&mut self, project: &str) -> Vec<Cmd> {
        self.stop_lists(project, IssueLists::leave)
    }

    fn stop_lists(
        &mut self,
        project: &str,
        stop: impl FnOnce(&mut IssueLists) -> Vec<ListKind>,
    ) -> Vec<Cmd> {
        self.pause.stop();
        let Some(memory) = self.memories.get_mut(project) else {
            return Vec::new();
        };
        Self::stop_cmds(&stop(&mut memory.lists))
    }

    pub(super) fn drop_unoffered_types(&mut self) {
        let Some(project) = self.issues.as_ref().map(|load| load.project.clone()) else {
            return;
        };
        let offered: Vec<String> = self.scope_in(&project);
        self.filters.type_ids.retain(|id| offered.contains(id));
    }

    fn toggle_type_list(&mut self) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        let filters = self.filters_mut(scope);
        filters.types_open = !filters.types_open;
        if filters.types_open {
            filters.values.close_list();
        }
        Vec::new()
    }

    pub(super) fn close_type_list(&mut self) -> Vec<Cmd> {
        if let Some(scope) = self.filter_scope() {
            self.filters_mut(scope).types_open = false;
        }
        Vec::new()
    }

    pub(super) fn type_picker(
        &self,
        scope: FilterScope,
        project: &str,
        enabled: bool,
    ) -> TypePickerView {
        let offered = self.offered_types(project);
        let filters = self.filters_of(scope);
        let ticked = &filters.type_ids;
        let names = type_names(offered, ticked);
        TypePickerView {
            name: copy::type_button(&names),
            enabled,
            open: enabled && filters.types_open,
            ticked: !ticked.is_empty(),
            options: offered
                .iter()
                .map(|kind| PickerTick {
                    id: kind.id.clone(),
                    name: kind.name.clone(),
                    ticked: ticked.contains(&kind.id),
                })
                .collect(),
        }
    }

    pub(super) fn idle_filters(&self) -> FilterBarView {
        FilterBarView {
            text: self.text_box(FilterScope::Issues, false),
            types: Self::idle_type_picker(),
            assignee: Self::idle_assignee_picker(),
            pills: self.value_pills(FilterScope::Issues, false),
        }
    }

    pub(super) fn idle_type_picker() -> TypePickerView {
        TypePickerView {
            name: copy::type_button(&[]),
            enabled: false,
            open: false,
            ticked: false,
            options: Vec::new(),
        }
    }

    pub(super) fn start_pause(&mut self, project: &str) -> Vec<Cmd> {
        let mut cmds = self.retain_after_tick(project);
        let stamp = self.next_generation();
        cmds.extend(timer(Some(self.pause.restart(stamp))));
        cmds
    }

    pub(super) fn start_filter_pause(&mut self) -> Vec<Cmd> {
        match self.filter_scope() {
            Some(FilterScope::Board) => self.start_board_pause(),
            Some(FilterScope::Issues) => match self.issues_project() {
                Some(project) => self.start_pause(&project),
                None => Vec::new(),
            },
            None => Vec::new(),
        }
    }

    fn retain_after_tick(&mut self, project: &str) -> Vec<Cmd> {
        let Some(memory) = self.memories.get_mut(project) else {
            return Vec::new();
        };
        memory.lists.discard_hidden_done();
        let dropped = memory.lists.tick();
        self.retain_highlight();
        Self::stop_cmds(&dropped)
    }

    pub(super) fn tick_type(&mut self, id: &str) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        let Some(project) = self.scope_project(scope) else {
            return Vec::new();
        };
        let offered = self.offered_types(&project).to_vec();
        if !offered.iter().any(|kind| kind.id == id) {
            return Vec::new();
        }
        self.filters_mut(scope).tick_type(id, &offered);
        self.start_filter_pause()
    }

    pub(super) fn clear_types(&mut self) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        if self.filters_of(scope).type_ids.is_empty() {
            return Vec::new();
        }
        self.filters_mut(scope).type_ids.clear();
        self.send_filter_now()
    }

    pub(super) fn clear_filters(&mut self) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        let Some(run) = self.run_of(scope) else {
            return Vec::new();
        };
        let idle = !run.in_flight();
        let unfiltered = run.answered().is_empty();
        let set = self.filters_of(scope).active();
        self.filters_mut(scope).reset();
        if !set && unfiltered && idle {
            return Vec::new();
        }
        self.send_filter_now()
    }

    pub(super) fn send_filter_now(&mut self) -> Vec<Cmd> {
        match self.filter_scope() {
            Some(FilterScope::Board) => self.send_board_filter(),
            Some(FilterScope::Issues) => match self.issues_project() {
                Some(project) => self.send_now(&project),
                None => Vec::new(),
            },
            None => Vec::new(),
        }
    }

    pub(super) fn send_now(&mut self, project: &str) -> Vec<Cmd> {
        self.pause.stop();
        let mut cmds = self.retain_after_tick(project);
        cmds.extend(self.send_filter(project));
        cmds
    }

    pub(super) fn set_filter_text(&mut self, typed: &str) -> Vec<Cmd> {
        let Some(scope) = self.filter_scope() else {
            return Vec::new();
        };
        let text = typed.replace(['\r', '\n'], " ");
        if text == self.filters_of(scope).text {
            return Vec::new();
        }
        self.filters_mut(scope).text = text;
        self.start_filter_pause()
    }

    pub(super) fn text_box(&self, scope: FilterScope, enabled: bool) -> TextBoxView {
        let filters = self.filters_of(scope);
        TextBoxView {
            text: filters.text.clone(),
            revision: filters.revision,
            enabled,
        }
    }

    fn pause_ended(&mut self, generation: u64) -> Vec<Cmd> {
        if !self.pause.ends(generation) {
            return Vec::new();
        }
        let cmds = match self.filter_scope() {
            Some(FilterScope::Board) => self.send_board_filter(),
            Some(FilterScope::Issues) => match self.main_issues_project() {
                Some(project) => self.send_filter(&project),
                None => Vec::new(),
            },
            None => Vec::new(),
        };
        self.retain_highlight();
        cmds
    }

    fn try_filter_again(&mut self) -> Vec<Cmd> {
        if self.filter_scope() == Some(FilterScope::Board) {
            return self.try_board_filter_again();
        }
        let Some(project) = self.main_issues_project() else {
            return Vec::new();
        };
        let line = self
            .memories
            .get(&project)
            .and_then(|memory| memory.lists.run.refused.source());
        if line == Some(LineSource::People) {
            return self.try_people_again();
        }
        let kinds = self.shown_kinds(&project);
        let ticked = self.filters.sent();
        let queries = self.queries(&project, &kinds);
        let asks = self.with_generations(&project, |lists, next| {
            lists.send_again(queries, &ticked, next)
        });
        let asked = self.generation;
        self.list_cmds(&project, asks.unwrap_or_default(), asked)
    }

    fn press_end(&mut self, kind: ListKind) -> Vec<Cmd> {
        let Some(project) = self.main_issues_project() else {
            return Vec::new();
        };
        let Some(memory) = self.memories.get_mut(&project) else {
            return Vec::new();
        };
        let asks = memory
            .lists
            .press(kind)
            .into_iter()
            .map(|ask| (kind, ask))
            .collect();
        let asked = self.generation;
        self.list_cmds(&project, asks, asked)
    }

    fn ask_list_again(&mut self, kind: ListKind) -> Vec<Cmd> {
        let Some(project) = self.main_issues_project() else {
            return self.reread_after_banner();
        };
        let scope = self.scope_in(&project);
        let query = self.list_query(kind, &project, &scope);
        let generation = self.next_generation();
        let asks = self
            .memories
            .get_mut(&project)
            .map_or_default(|memory| memory.lists.ask_again(kind, query, generation));
        if asks.is_empty() {
            return self.reread_after_banner();
        }
        let asks = asks.into_iter().map(|ask| (kind, ask)).collect();
        self.list_cmds(&project, asks, generation)
    }

    fn reread_after_banner(&mut self) -> Vec<Cmd> {
        let refresh_failed = matches!(
            self.issues.as_ref().map(|load| &load.state),
            Some(IssuesState::Listing(listing)) if listing.banner.is_some()
        );
        if refresh_failed {
            return self.retry_issues();
        }
        Vec::new()
    }

    fn list_page(
        &mut self,
        epoch: u64,
        project: &str,
        kind: ListKind,
        (generation, asked): (u64, u64),
        token: Option<&str>,
        result: PageAnswer,
    ) -> Vec<Cmd> {
        if !self.in_project(epoch, project) {
            return Vec::new();
        }
        let routed = self.with_generations(project, |lists, next| {
            lists.on_page(kind, generation, token, result, next)
        });
        let Some(Some(routed)) = routed else {
            return Vec::new();
        };
        if let Some(memory) = self.memories.get_mut(project) {
            memory.lists.settle_local();
        }
        self.replay_kept_on_issues(asked);
        self.routed_page(project, asked, routed)
    }

    fn routed_page(&mut self, project: &str, asked: u64, routed: Routed) -> Vec<Cmd> {
        let Routed {
            asks,
            stop,
            outcome,
        } = routed;
        let mut cmds = Self::stop_cmds(&stop);
        cmds.extend(self.list_cmds(project, asks, asked));
        match outcome {
            Outcome::Paged => {}
            Outcome::Landed => {
                if let Some(memory) = self.memories.get_mut(project) {
                    memory.lists.run.refused.clear(LineSource::Filters);
                }
            }
            Outcome::Refused(error) => {
                if let Some(memory) = self.memories.get_mut(project) {
                    memory.lists.run.refuse(copy::filter_refusal_line(&error));
                }
            }
            Outcome::RefreshFailed(line) => {
                if let Some(IssuesState::Listing(listing)) =
                    self.issues.as_mut().map(|load| &mut load.state)
                    && listing.banner.is_none()
                {
                    listing.banner = Some(line);
                }
            }
        }
        self.retain_highlight();
        cmds
    }

    pub(super) fn show_done_on(&mut self, project: &str) -> Vec<Cmd> {
        let Some(memory) = self.memories.get_mut(project) else {
            return Vec::new();
        };
        memory.show_done = ShowDone::On;
        let scope = scope_of(memory.types.as_deref());
        let answered = ListQuery::of(ListKind::Done, project, &scope, memory.lists.answered());
        let current = self.list_query(ListKind::Done, project, &scope);
        let asks = self.with_generations(project, |lists, next| {
            lists.show_done_on(answered, current, next)
        });
        let asked = self.generation;
        self.list_cmds(project, asks.unwrap_or_default(), asked)
    }

    pub(super) fn show_done_off(&mut self, project: &str) -> Vec<Cmd> {
        let Some(memory) = self.memories.get_mut(project) else {
            return Vec::new();
        };
        memory.show_done = ShowDone::Off;
        let routed = memory.lists.show_done_off();
        if routed.outcome == Outcome::Landed {
            memory.lists.run.refused.clear(LineSource::Filters);
        }
        Self::stop_cmds(&routed.stop)
    }
}
