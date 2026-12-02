use std::borrow::Cow;
use std::collections::HashMap;

use jira_api::IssueRow;

use super::option_list::single_view;
use super::{AppModel, Cmd, Place};
use crate::commands::{
    self, BacklogFacts, CommandId, FilterFacts, IssueAct, IssueFacts, Place as Here, Run,
    TargetPane,
};
use crate::copy;
use crate::snapshot::{
    BacklogContent, BoardContent, BoardIntent, BoardTab, EpicsContent, Intent, IssueOption,
    ListFooter, ListRowView, MainView, NewEpic, PaletteContext, PaletteIntent, PaletteMode,
    PaletteView, ProjectsView, RowGroup, RowMark, Trailing, ViewKind,
};
use crate::state::detail::{Pane, ReadState};
use crate::state::filters::is_standard;
use crate::state::palette::{Palette, PendingPick};
use crate::state::properties::Lead;
use crate::state::{fuzzy, highlight};

const RECENT: RowGroup = RowGroup {
    id: "recent",
    name: Cow::Borrowed(copy::PALETTE_RECENT),
};
const COMMANDS: RowGroup = RowGroup {
    id: "commands",
    name: Cow::Borrowed(copy::PALETTE_COMMANDS),
};

struct Target {
    key: String,
    open: Option<Intent>,
}

pub(super) struct Row {
    pub token: String,
    pub label: String,
    pub trailing: Option<Trailing>,
    pub group: Option<RowGroup>,
    pub command: Option<CommandId>,
    pub chosen: bool,
    pub issue: Option<IssueOption>,
    pub mark: Option<RowMark>,
}

struct Shown {
    here: Here,
    rows: Vec<Row>,
    highlighted: Option<String>,
}

fn card_keys(main: &MainView) -> Vec<&str> {
    match main.board.as_ref().map(|board| &board.content) {
        Some(BoardContent::Columns { columns, .. }) => columns
            .iter()
            .flat_map(|column| column.cards.iter().map(|card| card.key.as_str()))
            .collect(),
        _ => Vec::new(),
    }
}

fn selected_epic(main: &MainView) -> Option<String> {
    let epics = main.epics.as_ref()?;
    let EpicsContent::Groups { groups, .. } = &epics.content else {
        return None;
    };
    groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.selected)
        .map(|row| row.key.clone())
}

fn target_of(main: &MainView, card: Option<String>, row: Option<String>) -> Option<Target> {
    main.pane
        .as_ref()
        .map(|pane| Target {
            key: pane.key.clone(),
            open: None,
        })
        .or_else(|| {
            main.issues
                .as_ref()
                .and_then(|issues| issues.highlighted())
                .map(|key| Target {
                    key: key.to_owned(),
                    open: Some(Intent::OpenHighlighted),
                })
        })
        .or_else(|| {
            selected_epic(main).map(|key| Target {
                key,
                open: Some(Intent::OpenHighlighted),
            })
        })
        .or_else(|| {
            card.map(|key| Target {
                open: Some(Intent::Board(BoardIntent::OpenCard { key: key.clone() })),
                key,
            })
        })
        .or_else(|| {
            row.map(|key| Target {
                open: Some(Intent::Board(BoardIntent::OpenRow { key: key.clone() })),
                key,
            })
        })
}

fn filter_on(main: &MainView) -> bool {
    let issues = main.issues.as_ref().map(|issues| &issues.toolbar.filters);
    let board = main
        .board
        .as_ref()
        .and_then(|board| board.bar.as_ref())
        .map(|bar| &bar.filters);
    let backlog = main
        .backlog
        .as_ref()
        .and_then(|backlog| backlog.bar.as_ref())
        .map(|bar| &bar.filters);
    [issues, board, backlog]
        .into_iter()
        .flatten()
        .any(|filters| filters.clear.is_some())
}

impl AppModel {
    fn here(&self, main: &MainView, context: &PaletteContext) -> Here {
        let on_board = main.view == ViewKind::Board;
        let tab = on_board.then(|| {
            if main.backlog.is_some() {
                BoardTab::Backlog
            } else {
                BoardTab::Board
            }
        });
        let backlog_known = if on_board {
            main.header
                .as_ref()
                .and_then(|header| header.tabs.as_ref())
                .is_some_and(|tabs| tabs.backlog.is_some())
        } else {
            self.current.as_deref().is_some_and(|project| {
                self.board_draws_backlog(project, self.listed_board(project), false)
            })
        };
        let row = context
            .row
            .clone()
            .filter(|_| tab == Some(BoardTab::Backlog))
            .filter(|key| {
                main.backlog
                    .as_ref()
                    .is_some_and(|backlog| backlog.rows().iter().any(|row| &row.key == key))
            });
        let card = context
            .card
            .clone()
            .filter(|_| tab == Some(BoardTab::Board))
            .filter(|key| card_keys(main).contains(&key.as_str()));
        let toggle = match main.view {
            ViewKind::Issues => main.issues.as_ref().map(|issues| &issues.toolbar.show_done),
            ViewKind::Epics => main.epics.as_ref().map(|epics| &epics.show_done),
            ViewKind::Board => None,
        };
        let target = target_of(main, card, row.clone());
        let selected = target.as_ref().map(|target| target.key.clone());
        let issue = target.map(|target| self.issue_facts(main, target, context.narrow));
        Here {
            projects: matches!(&main.projects, ProjectsView::Loaded(list) if !list.is_empty()),
            project: main.header.is_some(),
            new_epic: main
                .epics
                .as_ref()
                .is_some_and(|epics| epics.new_epic == NewEpic::Enabled),
            view: main.view,
            tab,
            backlog: BacklogFacts {
                known: backlog_known,
                scrum: matches!(
                    main.backlog.as_ref().map(|backlog| &backlog.content),
                    Some(BacklogContent::Sections(_))
                ),
                ticked: main
                    .backlog
                    .as_ref()
                    .is_some_and(|backlog| backlog.selection.is_some()),
            },
            filters: FilterFacts {
                on: filter_on(main),
                shown: context.filter_box,
            },
            done: toggle
                .filter(|toggle| toggle.enabled)
                .map(|toggle| toggle.on),
            selected,
            issue,
            row,
            opener: context.focused.clone(),
        }
    }

    fn target_row(&self, key: &str) -> Option<IssueRow> {
        self.listed_row(key)
            .or_else(|| self.held_epic(key).cloned())
            .or_else(|| self.drawn_card(key).cloned())
            .or_else(|| self.drawn_backlog_row(key))
    }

    fn issue_facts(&self, main: &MainView, target: Target, narrow: bool) -> IssueFacts {
        let row = self.target_row(&target.key);
        let project = self.current.clone().unwrap_or_default();
        let pane = self.shown_pane().filter(|pane| pane.key == target.key);
        let kind = pane
            .and_then(|pane| pane.crumb.issue_type.clone())
            .or_else(|| {
                row.as_ref()
                    .and_then(|row| row.fields.issuetype.as_ref())
                    .map(|kind| kind.name.clone())
            });
        let state = match pane.map(|pane| &pane.read) {
            None => TargetPane::Closed,
            Some(ReadState::Loading) => TargetPane::Unread,
            Some(ReadState::Failed(_)) => TargetPane::Failed,
            Some(ReadState::Done(_)) => TargetPane::Shown,
        };
        let leads = match pane.map(|pane| &pane.read) {
            Some(ReadState::Done(loaded)) => Some(loaded.screen.leads()),
            _ => kind
                .as_deref()
                .and_then(|kind| self.kept_screens.leads(&project, kind))
                .map(<[Lead]>::to_vec),
        };
        let typed = match (
            row.as_ref().and_then(|row| row.fields.issuetype.as_ref()),
            &kind,
        ) {
            (Some(kind), _) => is_standard(kind),
            (None, Some(name)) => name != "Epic",
            (None, None) => true,
        };
        let epic_pane = main
            .pane
            .as_ref()
            .is_some_and(|pane| pane.epic_parts.is_some());
        let hidden_layout = if main.pane.is_some() {
            epic_pane
        } else {
            main.view == ViewKind::Epics
        };
        IssueFacts {
            key: target.key,
            open: target.open,
            pane: state,
            leads,
            standard: typed && !pane.is_some_and(Pane::is_epic),
            labels_hidden: narrow && hidden_layout,
        }
    }

    fn start_pick(&mut self, key: &str, act: IssueAct) -> Vec<Cmd> {
        self.pending_pick = None;
        let Some(pane) = self.shown_pane().filter(|pane| pane.key == key) else {
            return Vec::new();
        };
        match pane.read {
            ReadState::Done(_) => self.act_on_pane(act),
            ReadState::Loading => {
                self.pending_pick = Some(PendingPick {
                    generation: pane.generation,
                    act,
                });
                Vec::new()
            }
            ReadState::Failed(_) => Vec::new(),
        }
    }

    pub(super) fn settle_pending_pick(&mut self, generation: u64) -> Vec<Cmd> {
        if self
            .pending_pick
            .as_ref()
            .is_none_or(|pending| pending.generation != generation)
        {
            return Vec::new();
        }
        match self.pending_pick.take() {
            Some(pending) => self.act_on_pane(pending.act),
            None => Vec::new(),
        }
    }

    fn act_on_pane(&mut self, act: IssueAct) -> Vec<Cmd> {
        match act {
            IssueAct::Lead(lead) => self.open_lead(lead),
            IssueAct::Status => {
                if let Some(pane) = self
                    .pane
                    .as_mut()
                    .filter(|pane| matches!(pane.read, ReadState::Done(_)))
                {
                    self.status_asks += 1;
                    pane.status_ask = self.status_asks;
                }
                Vec::new()
            }
        }
    }

    fn command_rows(&self, palette: &Palette, here: &Here) -> Vec<Row> {
        let offered = commands::offered(here);
        let row = |command: CommandId, group: Option<RowGroup>| Row {
            token: command.id().to_owned(),
            label: command.name(here).to_owned(),
            trailing: command
                .shortcut()
                .map(|shortcut| Trailing::Shortcut(shortcut.to_owned())),
            group,
            command: Some(command),
            chosen: false,
            issue: None,
            mark: None,
        };
        let text = palette.text.trim();
        if !text.is_empty() {
            return fuzzy::rank(text, &offered, |command| command.name(here).to_owned())
                .into_iter()
                .map(|command| row(*command, None))
                .collect();
        }
        let recent: Vec<CommandId> = self
            .recent
            .ids()
            .filter(|command| offered.contains(command))
            .collect();
        let mut rows: Vec<Row> = recent
            .iter()
            .map(|command| row(*command, Some(RECENT)))
            .collect();
        let rest = || offered.iter().filter(|command| !recent.contains(command));
        if let Some(issue) = &here.issue {
            let group = RowGroup {
                id: "issue",
                name: Cow::Owned(copy::palette_issue_group(&issue.key)),
            };
            rows.extend(
                rest()
                    .filter(|command| command.act().is_some())
                    .map(|command| row(*command, Some(group.clone()))),
            );
        }
        rows.extend(
            rest()
                .filter(|command| command.act().is_none())
                .map(|command| row(*command, Some(COMMANDS))),
        );
        rows
    }

    fn project_rows(palette: &Palette, main: &MainView) -> Vec<Row> {
        let ProjectsView::Loaded(list) = &main.projects else {
            return Vec::new();
        };
        fuzzy::rank(&palette.text, list, |entry| {
            format!("{} {}", entry.name, entry.key)
        })
        .into_iter()
        .map(|entry| Row {
            token: entry.key.clone(),
            label: entry.name.clone(),
            trailing: Some(Trailing::Key(entry.key.clone())),
            group: None,
            command: None,
            chosen: entry.current,
            issue: None,
            mark: None,
        })
        .collect()
    }

    fn palette_shown_in(&self, main: &MainView) -> Option<Shown> {
        let palette = self.palette.as_ref()?;
        let here = self.here(main, &palette.context);
        let rows = match palette.mode {
            PaletteMode::Commands => self.command_rows(palette, &here),
            PaletteMode::Projects => Self::project_rows(palette, main),
            PaletteMode::Issues => self.issue_rows(&palette.text),
        };
        let tokens: Vec<String> = rows.iter().map(|row| row.token.clone()).collect();
        let highlighted = highlight::settle(&tokens, palette.highlight.as_deref());
        Some(Shown {
            here,
            rows,
            highlighted,
        })
    }

    fn palette_shown(&self) -> Option<Shown> {
        self.palette_shown_in(&self.main_view())
    }

    pub(super) fn palette_view(&self, main: &MainView) -> Option<PaletteView> {
        let palette = self.palette.as_ref()?;
        let Shown {
            here,
            rows,
            highlighted,
        } = self.palette_shown_in(main)?;
        let (name, placeholder) = match palette.mode {
            PaletteMode::Commands => (copy::PALETTE_COMMANDS, copy::PALETTE_COMMAND_PLACEHOLDER),
            PaletteMode::Projects => (copy::PALETTE_PROJECTS, copy::PALETTE_PROJECT_PLACEHOLDER),
            PaletteMode::Issues => (copy::PALETTE_ISSUES, copy::PALETTE_ISSUE_PLACEHOLDER),
        };
        let trimmed = palette.text.trim();
        let nothing =
            (rows.is_empty() && !trimmed.is_empty()).then(|| copy::nothing_matches(trimmed));
        let views = rows
            .into_iter()
            .map(|row| ListRowView {
                highlighted: highlighted.as_deref() == Some(row.token.as_str()),
                token: row.token,
                label: row.label,
                detail: None,
                chosen: row.chosen,
                group: row.group,
                issue: row.issue,
                trailing: row.trailing,
                mark: row.mark,
            })
            .collect();
        let mut list = single_view("palette", name, views);
        list.title = Some(name.to_owned());
        name.clone_into(&mut list.search_label);
        list.nothing = nothing;
        let hint = match palette.mode {
            PaletteMode::Issues => copy::PALETTE_ISSUE_HINT,
            _ => copy::PALETTE_HINT,
        };
        hint.clone_into(&mut list.hint);
        list.footer = match palette.mode {
            PaletteMode::Commands => here.selected.as_deref().map(copy::palette_context),
            PaletteMode::Issues => self
                .current
                .as_ref()
                .map(|_| copy::palette_searching(&self.selected_project_name())),
            PaletteMode::Projects => None,
        }
        .map(|text| ListFooter { text, clear: false });
        Some(PaletteView {
            mode: palette.mode,
            placeholder,
            list,
            origin: palette.context.focused.clone(),
            revision: palette.revision,
            text: palette.text.clone(),
        })
    }

    pub(super) fn palette_intent(&mut self, intent: PaletteIntent) -> Vec<Cmd> {
        if self.place != Place::Main {
            return Vec::new();
        }
        match intent {
            PaletteIntent::Open { context, mode } => {
                if self.palette.is_none() && self.create.is_none() {
                    self.palette_serial += 1;
                    self.palette = Some(Palette {
                        mode,
                        text: String::new(),
                        highlight: None,
                        context,
                        revision: self.palette_serial,
                        lookups: HashMap::new(),
                        queued: None,
                    });
                }
                Vec::new()
            }
            PaletteIntent::Chord { mode } => {
                self.palette_chord(mode);
                Vec::new()
            }
            PaletteIntent::Retry => self.retry_lookup(),
            PaletteIntent::Close => {
                self.palette = None;
                Vec::new()
            }
            PaletteIntent::Search { text, revision } => {
                if let Some(palette) = self.palette.as_mut().filter(|p| p.revision == revision) {
                    palette.text = text;
                    palette.highlight = None;
                    palette.queued = None;
                }
                Vec::new()
            }
            PaletteIntent::Step { down } => {
                if let Some(shown) = self.palette_shown() {
                    let tokens: Vec<String> =
                        shown.rows.iter().map(|row| row.token.clone()).collect();
                    let next = highlight::moved(&tokens, shown.highlighted.as_deref(), down);
                    if let Some(palette) = self.palette.as_mut() {
                        palette.highlight = next;
                    }
                }
                Vec::new()
            }
            PaletteIntent::ChooseHighlighted => {
                let token = self
                    .palette_shown()
                    .and_then(|shown| shown.highlighted.clone());
                token.map_or_else(Vec::new, |token| self.palette_run(&token))
            }
            PaletteIntent::Choose { token } => self.palette_run(&token),
        }
    }

    fn palette_chord(&mut self, mode: PaletteMode) {
        let Some(open) = self.palette.as_ref().map(|palette| palette.mode) else {
            return;
        };
        if (open == PaletteMode::Issues) == (mode == PaletteMode::Issues) {
            self.palette = None;
            return;
        }
        self.palette_serial += 1;
        let revision = self.palette_serial;
        if let Some(palette) = self.palette.as_mut() {
            palette.mode = mode;
            palette.text.clear();
            palette.highlight = None;
            palette.revision = revision;
            palette.lookups.clear();
            palette.queued = None;
        }
    }

    fn palette_run(&mut self, token: &str) -> Vec<Cmd> {
        let Some(shown) = self.palette_shown() else {
            return Vec::new();
        };
        let Some(mode) = self.palette.as_ref().map(|palette| palette.mode) else {
            return Vec::new();
        };
        let Some(row) = shown.rows.iter().find(|row| row.token == token) else {
            return Vec::new();
        };
        if mode == PaletteMode::Issues {
            let token = row.token.clone();
            return self.choose_issue(&token);
        }
        if mode == PaletteMode::Projects {
            let key = row.token.clone();
            self.palette = None;
            return self.intent(Intent::SelectProject { key });
        }
        let Some(command) = row.command else {
            return Vec::new();
        };
        let Some(run) = commands::run(command, &shown.here) else {
            return Vec::new();
        };
        match run {
            Run::Projects => {
                self.palette_serial += 1;
                let revision = self.palette_serial;
                if let Some(palette) = self.palette.as_mut() {
                    palette.mode = PaletteMode::Projects;
                    palette.text.clear();
                    palette.highlight = None;
                    palette.revision = revision;
                }
                self.recent.push(command);
                Vec::new()
            }
            Run::Send(intents) => {
                self.palette = None;
                self.recent.push(command);
                let mut cmds = Vec::new();
                for intent in intents {
                    cmds.extend(self.intent(intent));
                }
                cmds
            }
            Run::Issue { key, open, act } => {
                self.palette = None;
                self.recent.push(command);
                let mut cmds = open.map_or_else(Vec::new, |intent| self.intent(intent));
                cmds.extend(self.start_pick(&key, act));
                cmds
            }
            Run::Notify(event) => {
                self.palette = None;
                self.recent.push(command);
                vec![Cmd::Notify(event)]
            }
        }
    }
}
