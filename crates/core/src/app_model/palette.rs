use super::option_list::single_view;
use super::{AppModel, Cmd, Place};
use crate::commands::{self, BacklogFacts, CommandId, FilterFacts, Place as Here, Run};
use crate::copy;
use crate::snapshot::{
    BacklogContent, BoardContent, BoardTab, EpicsContent, Intent, ListFooter, ListRowView,
    MainView, NewEpic, PaletteContext, PaletteIntent, PaletteMode, PaletteView, ProjectsView,
    RowGroup, Trailing, ViewKind,
};
use crate::state::palette::Palette;
use crate::state::{fuzzy, highlight};

const RECENT: RowGroup = RowGroup {
    id: "recent",
    name: copy::PALETTE_RECENT,
};
const COMMANDS: RowGroup = RowGroup {
    id: "commands",
    name: copy::PALETTE_COMMANDS,
};

struct Row {
    token: String,
    label: String,
    trailing: Option<Trailing>,
    group: Option<RowGroup>,
    command: Option<CommandId>,
    chosen: bool,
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
        let selected = main
            .pane
            .as_ref()
            .map(|pane| pane.key.clone())
            .or_else(|| {
                main.issues
                    .as_ref()
                    .and_then(|issues| issues.highlighted())
                    .map(str::to_owned)
            })
            .or_else(|| selected_epic(main))
            .or(card)
            .or_else(|| row.clone());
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
            row,
            opener: context.focused.clone(),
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
        rows.extend(
            offered
                .iter()
                .filter(|command| !recent.contains(command))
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
        })
        .collect()
    }

    fn palette_shown_in(&self, main: &MainView) -> Option<Shown> {
        let palette = self.palette.as_ref()?;
        let here = self.here(main, &palette.context);
        let rows = match palette.mode {
            PaletteMode::Commands => self.command_rows(palette, &here),
            PaletteMode::Projects => Self::project_rows(palette, main),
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
                issue: None,
                trailing: row.trailing,
            })
            .collect();
        let mut list = single_view("palette", name, views);
        list.title = Some(name.to_owned());
        name.clone_into(&mut list.search_label);
        list.nothing = nothing;
        copy::PALETTE_HINT.clone_into(&mut list.hint);
        list.footer = here
            .selected
            .as_deref()
            .filter(|_| palette.mode == PaletteMode::Commands)
            .map(|key| ListFooter {
                text: copy::palette_context(key),
                clear: false,
            });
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
            PaletteIntent::Open { context } => {
                if self.palette.is_none() && self.create.is_none() {
                    self.palette_serial += 1;
                    self.palette = Some(Palette {
                        mode: PaletteMode::Commands,
                        text: String::new(),
                        highlight: None,
                        context,
                        revision: self.palette_serial,
                    });
                }
                Vec::new()
            }
            PaletteIntent::Close => {
                self.palette = None;
                Vec::new()
            }
            PaletteIntent::Search { text, revision } => {
                if let Some(palette) = self.palette.as_mut().filter(|p| p.revision == revision) {
                    palette.text = text;
                    palette.highlight = None;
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
            Run::Notify(event) => {
                self.palette = None;
                self.recent.push(command);
                vec![Cmd::Notify(event)]
            }
        }
    }
}
