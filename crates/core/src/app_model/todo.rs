use std::time::Duration;

use jira_api::{IssueRow, IssueType, JiraError};

use super::{AppModel, Cmd, Msg, Place, timer};
use crate::copy;
use crate::jql::ListQuery;
use crate::snapshot::{GroupFoot, Intent, ListId, MoreButton, ThrottleView};
use crate::state::groups::Category;
use crate::state::issues::{Banner, IssuesState, ProjectMemory};
use crate::state::paged_list::{Ask, CountState, Header, PageAnswer, Phase, Run};
use crate::state::todo::{Routed, TodoGroup};

const THROTTLE_TICKS: u64 = 1 << 63;
const TICK: Duration = Duration::from_secs(1);

pub(super) fn is_throttle_tick(generation: u64) -> bool {
    generation & THROTTLE_TICKS != 0
}

fn category_of(memory: &ProjectMemory, row: &IssueRow) -> Category {
    let type_id = row
        .fields
        .issuetype
        .as_ref()
        .map_or("", |kind| kind.id.as_str());
    memory.statuses.category(type_id, &row.fields.status.name)
}

pub(super) fn todo_category(memory: &ProjectMemory, row: &IssueRow) -> bool {
    category_of(memory, row) == Category::ToDo
}

pub(super) fn left_todo(memory: &ProjectMemory, row: &IssueRow) -> bool {
    !matches!(category_of(memory, row), Category::ToDo | Category::Unknown)
}

pub(super) struct TodoHead {
    pub text: String,
    pub label: String,
}

pub(super) fn todo_head(todo: Option<&TodoGroup>, shown: usize) -> TodoHead {
    let header = match todo {
        Some(todo) if todo.on_screen() => Header::Exact(shown),
        Some(todo) => match todo.shown.header() {
            Header::Exact(_) => Header::Exact(shown),
            Header::Shown(_) => Header::Shown(shown),
            other => other,
        },
        None => Header::Counting,
    };
    match header {
        Header::Exact(count) => TodoHead {
            text: copy::grouped(count),
            label: copy::issue_count(count),
        },
        Header::About(count) => TodoHead {
            text: copy::about(count),
            label: copy::about_issues(count),
        },
        Header::Shown(count) => TodoHead {
            text: copy::shown_of(count, None),
            label: copy::issues_shown(count),
        },
        Header::Counting => TodoHead {
            text: copy::COUNTING.to_owned(),
            label: copy::COUNTING.to_owned(),
        },
        Header::Unavailable => TodoHead {
            text: copy::COUNT_UNAVAILABLE.to_owned(),
            label: copy::COUNT_UNAVAILABLE.to_owned(),
        },
    }
}

pub(super) fn view_count(
    todo: Option<&TodoGroup>,
    todo_rows: usize,
    others: usize,
    cap_notice: bool,
) -> (String, bool) {
    let Some(todo) = todo else {
        return (copy::COUNTING.to_owned(), true);
    };
    if todo.filtering() {
        return (copy::FILTERING.to_owned(), false);
    }
    let sum = todo_rows + others;
    let header = if todo.on_screen() {
        Header::Exact(todo_rows)
    } else {
        todo.shown.header()
    };
    let text = match header {
        Header::Counting => return (copy::COUNTING.to_owned(), true),
        Header::Shown(_) => return (copy::issues_shown(sum), true),
        Header::Unavailable => copy::COUNT_UNAVAILABLE.to_owned(),
        Header::About(count) => copy::about_issues(count + others as u64),
        Header::Exact(_) if cap_notice => copy::about_issues(sum as u64),
        Header::Exact(_) => copy::exact_issues(sum),
    };
    (text, false)
}

pub(super) fn todo_foot(
    todo: Option<&TodoGroup>,
    banner: Option<&Banner>,
    shown: usize,
    others: usize,
    filtered: bool,
) -> Option<GroupFoot> {
    let Some(todo) = todo else {
        return Some(match banner {
            Some(Banner::Refresh(line)) => GroupFoot::Failed { line: line.clone() },
            _ => GroupFoot::Loading,
        });
    };
    let list = &todo.shown;
    let total = match list.count {
        CountState::About(count) => Some(count),
        CountState::None | CountState::Counting | CountState::Unavailable => None,
    };
    let more = |label: &str, enabled: bool| GroupFoot::More {
        line: copy::shown_of(shown, total),
        button: MoreButton {
            label: label.to_owned(),
            name: copy::load_more_name(shown, total),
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
        Phase::Running { .. } => Some(more(copy::LOADING, false)),
        Phase::Halted { run: Run::More, .. } if shown > 0 => Some(more(copy::LOADING, false)),
        Phase::CutOff { .. } => Some(more(copy::LOAD_MORE, !todo.busy())),
        Phase::PageFailed { .. } => Some(GroupFoot::PageFailed {
            line: copy::page_not_loaded(shown, total),
            enabled: !todo.busy(),
        }),
        Phase::FailedEmpty { line } => Some(GroupFoot::Failed { line: line.clone() }),
        Phase::Whole if shown == 0 && others > 0 && (filtered || !todo.on_screen()) => {
            Some(GroupFoot::NoMatch {
                line: copy::NO_MATCH.to_owned(),
            })
        }
        Phase::Halted { .. } | Phase::Whole => None,
    }
}

pub(super) fn holds_a_state(todo: Option<&TodoGroup>) -> bool {
    todo.is_none_or(|todo| todo.filtering() || !todo.shown.is_whole())
}

pub(super) fn throttle_view(todo: Option<&TodoGroup>) -> Option<ThrottleView> {
    let throttle = todo?.throttle()?;
    Some(ThrottleView {
        text: copy::throttle_line(throttle.seconds),
        label: throttle.label.clone(),
    })
}

fn scope_of(types: Option<&[IssueType]>) -> Vec<String> {
    types
        .unwrap_or_default()
        .iter()
        .map(|kind| kind.id.clone())
        .collect()
}

impl AppModel {
    pub(super) fn timer_fired(&mut self, generation: u64) -> Vec<Cmd> {
        if is_throttle_tick(generation) {
            self.throttle_tick(generation)
        } else {
            timer(self.messages.expire(generation))
        }
    }

    pub(super) fn list_message(&mut self, msg: Msg) -> Vec<Cmd> {
        match msg {
            Msg::ListPage {
                list: ListId::IssuesToDo,
                epoch,
                project,
                generation,
                asked,
                token,
                result,
                ..
            } => self.list_page(
                epoch,
                &project,
                (generation, asked),
                token.as_deref(),
                result,
            ),
            Msg::ListCount {
                list: ListId::IssuesToDo,
                epoch,
                project,
                generation,
                result,
                ..
            } => self.list_count(epoch, &project, generation, result),
            Msg::ListThrottled {
                list: ListId::IssuesToDo,
                epoch,
                project,
                generation,
                seconds,
                ..
            } => self.list_throttled(epoch, &project, generation, seconds),
            _ => Vec::new(),
        }
    }

    pub(super) fn list_intent(&mut self, intent: &Intent) -> Vec<Cmd> {
        match intent {
            Intent::LoadMore { .. } => self.load_more(),
            Intent::RetryListPage { .. } => self.retry_list_page(),
            Intent::RetryList { .. } => self.retry_list(),
            Intent::StopThrottle { list } => self.stop_throttle(*list),
            _ => Vec::new(),
        }
    }

    pub(super) fn open_todo(&mut self, project: &str, types: Option<&[IssueType]>) -> Vec<Cmd> {
        let generation = self.next_list_generation();
        let scope = scope_of(types);
        let query = ListQuery::todo(
            project,
            &scope,
            self.filters.type_id.as_deref(),
            &self.filters.text,
        );
        let Some(memory) = self.memories.get_mut(project) else {
            return Vec::new();
        };
        let asks = match memory.todo.as_mut() {
            _ if types.is_some_and(<[IssueType]>::is_empty) => {
                memory.todo = Some(TodoGroup::settled(query, scope, generation));
                Vec::new()
            }
            Some(todo) => todo.refresh(query, scope, generation),
            None => {
                let (todo, asks) = TodoGroup::start(query, scope, generation);
                memory.todo = Some(todo);
                asks
            }
        };
        self.list_cmds(project, asks)
    }

    pub(super) fn todo_needs_filter_search(&self, project: &str) -> bool {
        self.memories
            .get(project)
            .and_then(|memory| memory.todo.as_ref())
            .is_some_and(|todo| {
                todo.asks_filter_for(&ListQuery::todo(
                    project,
                    &todo.scope,
                    self.filters.type_id.as_deref(),
                    &self.filters.text,
                ))
            })
    }

    pub(super) fn refresh_todo(&mut self, project: &str) -> Vec<Cmd> {
        let Some(types) = self
            .memories
            .get(project)
            .map(|memory| memory.types.clone())
        else {
            return Vec::new();
        };
        self.open_todo(project, types.as_deref())
    }

    pub(super) fn todo_filter_changed(&mut self) -> Vec<Cmd> {
        let Some(project) = self.issues.as_ref().map(|load| load.project.clone()) else {
            return Vec::new();
        };
        let generation = self.next_list_generation();
        let Some(todo) = self
            .memories
            .get_mut(&project)
            .and_then(|memory| memory.todo.as_mut())
        else {
            return Vec::new();
        };
        let query = ListQuery::todo(
            &project,
            &todo.scope,
            self.filters.type_id.as_deref(),
            &self.filters.text,
        );
        let asks = todo.filter(query, generation);
        if !asks.is_empty()
            && let Some(load) = self.issues.as_mut()
        {
            load.todo_asked = Some(load.generation);
        }
        self.list_cmds(&project, asks)
    }

    fn list_cmds(&self, project: &str, asks: Vec<Ask>) -> Vec<Cmd> {
        let Some(todo) = self
            .memories
            .get(project)
            .and_then(|memory| memory.todo.as_ref())
        else {
            return Vec::new();
        };
        asks.into_iter()
            .filter_map(|ask| match ask {
                Ask::Page { generation, token } => {
                    let (query, pending) = todo.query_of(generation)?;
                    Some(Cmd::ListPage {
                        epoch: self.epoch,
                        project: project.to_owned(),
                        list: ListId::IssuesToDo,
                        generation,
                        asked: self.generation,
                        query: query.clone(),
                        reports_throttle: pending && token.is_none(),
                        token,
                    })
                }
                Ask::Count { generation } => {
                    let (query, _) = todo.query_of(generation)?;
                    Some(Cmd::ListCount {
                        epoch: self.epoch,
                        project: project.to_owned(),
                        list: ListId::IssuesToDo,
                        generation,
                        query: query.clone(),
                    })
                }
            })
            .collect()
    }

    fn shown_todo(&mut self, epoch: u64, project: &str) -> Option<&mut TodoGroup> {
        if !self.in_main(epoch) || self.issues.as_ref()?.project != project {
            return None;
        }
        self.memories.get_mut(project)?.todo.as_mut()
    }

    fn current_todo(&mut self) -> Option<(String, &mut TodoGroup)> {
        if self.place != Place::Main {
            return None;
        }
        let project = self.issues.as_ref()?.project.clone();
        let todo = self.memories.get_mut(&project)?.todo.as_mut()?;
        Some((project, todo))
    }

    fn list_page(
        &mut self,
        epoch: u64,
        project: &str,
        (generation, asked): (u64, u64),
        token: Option<&str>,
        result: PageAnswer,
    ) -> Vec<Cmd> {
        let Some(todo) = self.shown_todo(epoch, project) else {
            return Vec::new();
        };
        let routed = todo.on_page(generation, token, result);
        self.replay_kept_on_issues(asked);
        match routed {
            Routed::Asks(asks) => {
                let cmds = self.list_cmds(project, asks);
                self.retain_highlight();
                cmds
            }
            Routed::Refreshed(asks) => {
                let mut cmds = self.list_cmds(project, asks);
                cmds.extend(self.todo_filter_changed());
                self.retain_highlight();
                cmds
            }
            Routed::RefreshFailed(line) => {
                if let Some(IssuesState::Listing(listing)) =
                    self.issues.as_mut().map(|load| &mut load.state)
                    && listing.banner.is_none()
                {
                    listing.banner = Some(Banner::Refresh(line));
                }
                Vec::new()
            }
        }
    }

    fn list_count(
        &mut self,
        epoch: u64,
        project: &str,
        generation: u64,
        result: Result<u64, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        if let Some(todo) = self
            .memories
            .get_mut(project)
            .and_then(|memory| memory.todo.as_mut())
        {
            todo.on_count(generation, result);
        }
        Vec::new()
    }

    fn list_throttled(
        &mut self,
        epoch: u64,
        project: &str,
        generation: u64,
        seconds: u64,
    ) -> Vec<Cmd> {
        let tick = THROTTLE_TICKS | self.next_list_generation();
        let Some(todo) = self.shown_todo(epoch, project) else {
            return Vec::new();
        };
        if todo.throttled(generation, seconds, tick) {
            vec![Cmd::StartTimer {
                generation: tick,
                duration: TICK,
            }]
        } else {
            Vec::new()
        }
    }

    fn throttle_tick(&mut self, tick: u64) -> Vec<Cmd> {
        let Some((_, todo)) = self.current_todo() else {
            return Vec::new();
        };
        match todo.tick(tick) {
            Some(true) => vec![Cmd::StartTimer {
                generation: tick,
                duration: TICK,
            }],
            Some(false) | None => Vec::new(),
        }
    }

    fn load_more(&mut self) -> Vec<Cmd> {
        let Some((project, todo)) = self.current_todo() else {
            return Vec::new();
        };
        let asks = todo.load_more();
        self.list_cmds(&project, asks)
    }

    fn retry_list_page(&mut self) -> Vec<Cmd> {
        let Some((project, todo)) = self.current_todo() else {
            return Vec::new();
        };
        let asks = todo.try_again_page();
        self.list_cmds(&project, asks)
    }

    fn retry_list(&mut self) -> Vec<Cmd> {
        let generation = self.next_list_generation();
        if let Some((project, todo)) = self.current_todo() {
            let asks = todo.try_again(generation);
            return self.list_cmds(&project, asks);
        }
        let refresh_failed = matches!(
            self.issues.as_ref().map(|load| &load.state),
            Some(IssuesState::Listing(listing)) if matches!(listing.banner, Some(Banner::Refresh(_)))
        );
        if refresh_failed {
            return self.retry_issues();
        }
        let Some(project) = self.issues.as_ref().map(|load| load.project.clone()) else {
            return Vec::new();
        };
        self.refresh_todo(&project)
    }

    fn stop_throttle(&mut self, list: ListId) -> Vec<Cmd> {
        let Some((project, todo)) = self.current_todo() else {
            return Vec::new();
        };
        let Some(asks) = todo.stop() else {
            return Vec::new();
        };
        let mut cmds = vec![Cmd::StopList { list }];
        cmds.extend(self.list_cmds(&project, asks));
        cmds
    }
}
