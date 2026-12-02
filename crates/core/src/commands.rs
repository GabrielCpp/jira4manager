use crate::copy;
use crate::snapshot::{BoardIntent, BoardTab, CoreEvent, Intent, ViewKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandId {
    GoProject,
    GoIssues,
    GoEpics,
    GoBoard,
    GoBacklog,
    NewIssue,
    NewEpic,
    ShowDone,
    ClearFilters,
    MoveTo,
    Select,
    FocusFilter,
    SwitchTheme,
    OpenInBrowser,
    SignOut,
}

impl CommandId {
    pub const ALL: [CommandId; 15] = [
        Self::GoProject,
        Self::GoIssues,
        Self::GoEpics,
        Self::GoBoard,
        Self::GoBacklog,
        Self::NewIssue,
        Self::NewEpic,
        Self::ShowDone,
        Self::ClearFilters,
        Self::MoveTo,
        Self::Select,
        Self::FocusFilter,
        Self::SwitchTheme,
        Self::OpenInBrowser,
        Self::SignOut,
    ];

    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::GoProject => "go-project",
            Self::GoIssues => "go-issues",
            Self::GoEpics => "go-epics",
            Self::GoBoard => "go-board",
            Self::GoBacklog => "go-backlog",
            Self::NewIssue => "new-issue",
            Self::NewEpic => "new-epic",
            Self::ShowDone => "show-done",
            Self::ClearFilters => "clear-filters",
            Self::MoveTo => "move-to",
            Self::Select => "select",
            Self::FocusFilter => "focus-filter",
            Self::SwitchTheme => "switch-theme",
            Self::OpenInBrowser => "open-in-browser",
            Self::SignOut => "sign-out",
        }
    }

    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.id() == id)
    }

    #[must_use]
    pub fn name(self, place: &Place) -> &'static str {
        match self {
            Self::GoProject => copy::GO_TO_PROJECT,
            Self::GoIssues => copy::GO_TO_ISSUES,
            Self::GoEpics => copy::GO_TO_EPICS,
            Self::GoBoard => copy::GO_TO_BOARD,
            Self::GoBacklog => copy::GO_TO_BACKLOG,
            Self::NewIssue => copy::NEW_ISSUE,
            Self::NewEpic => copy::NEW_EPIC,
            Self::ShowDone if place.done == Some(true) => copy::HIDE_DONE_COMMAND,
            Self::ShowDone => copy::SHOW_DONE_COMMAND,
            Self::ClearFilters => copy::CLEAR_FILTERS,
            Self::MoveTo => copy::MOVE_TO,
            Self::Select => copy::SELECT,
            Self::FocusFilter => copy::FOCUS_FILTER,
            Self::SwitchTheme => copy::SWITCH_THEME,
            Self::OpenInBrowser => copy::OPEN_IN_BROWSER,
            Self::SignOut => copy::SIGN_OUT_COMMAND,
        }
    }

    #[must_use]
    pub fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::NewIssue | Self::NewEpic => Some("C"),
            Self::MoveTo => Some("M"),
            Self::Select => Some("X"),
            Self::FocusFilter => Some("/"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub projects: bool,
    pub project: bool,
    pub new_epic: bool,
    pub view: ViewKind,
    pub tab: Option<BoardTab>,
    pub backlog: BacklogFacts,
    pub filters: FilterFacts,
    pub done: Option<bool>,
    pub selected: Option<String>,
    pub row: Option<String>,
    pub opener: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BacklogFacts {
    pub known: bool,
    pub scrum: bool,
    pub ticked: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilterFacts {
    pub on: bool,
    pub shown: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    Send(Vec<Intent>),
    Projects,
    Notify(CoreEvent),
}

#[must_use]
pub fn offered(place: &Place) -> Vec<CommandId> {
    CommandId::ALL
        .into_iter()
        .filter(|command| is_offered(*command, place))
        .collect()
}

fn is_offered(command: CommandId, place: &Place) -> bool {
    let on_backlog = place.tab == Some(BoardTab::Backlog);
    match command {
        CommandId::GoProject => place.projects,
        CommandId::GoIssues | CommandId::GoEpics | CommandId::GoBoard => place.project,
        CommandId::GoBacklog => place.project && place.backlog.known,
        CommandId::NewIssue => {
            place.project && matches!(place.view, ViewKind::Issues | ViewKind::Board)
        }
        CommandId::NewEpic => place.project && place.view == ViewKind::Epics && place.new_epic,
        CommandId::ShowDone => place.done.is_some(),
        CommandId::ClearFilters => place.filters.on,
        CommandId::MoveTo => {
            on_backlog && place.backlog.scrum && (place.backlog.ticked || place.row.is_some())
        }
        CommandId::Select => on_backlog && place.row.is_some(),
        CommandId::FocusFilter => place.filters.shown,
        CommandId::SwitchTheme | CommandId::SignOut => true,
        CommandId::OpenInBrowser => place.selected.is_some(),
    }
}

#[must_use]
pub fn backlog_intent(command: CommandId, row: Option<&str>, ticked: bool) -> Option<BoardIntent> {
    match command {
        CommandId::Select => row.map(|key| BoardIntent::ToggleSelect {
            key: key.to_owned(),
        }),
        CommandId::MoveTo if ticked => Some(BoardIntent::OpenSelectionMenu { by_key: true }),
        CommandId::MoveTo => row.map(|key| BoardIntent::OpenMoveMenu {
            key: key.to_owned(),
            by_key: true,
        }),
        _ => None,
    }
}

#[must_use]
pub fn run(command: CommandId, place: &Place) -> Option<Run> {
    if !is_offered(command, place) {
        return None;
    }
    let send = |intent: Intent| Some(Run::Send(vec![intent]));
    match command {
        CommandId::GoProject => Some(Run::Projects),
        CommandId::GoIssues => send(Intent::ShowView {
            view: ViewKind::Issues,
        }),
        CommandId::GoEpics => send(Intent::ShowView {
            view: ViewKind::Epics,
        }),
        CommandId::GoBoard => send(Intent::ShowView {
            view: ViewKind::Board,
        }),
        CommandId::GoBacklog => {
            let tab = Intent::Board(BoardIntent::ShowTab {
                tab: BoardTab::Backlog,
            });
            if place.view == ViewKind::Board {
                send(tab)
            } else {
                Some(Run::Send(vec![
                    Intent::ShowView {
                        view: ViewKind::Board,
                    },
                    tab,
                ]))
            }
        }
        CommandId::NewIssue => send(Intent::OpenCreate),
        CommandId::NewEpic => send(Intent::OpenEpicCreate {
            opener: place.opener.clone(),
        }),
        CommandId::ShowDone => send(Intent::ToggleShowDone),
        CommandId::ClearFilters => send(Intent::ClearFilters),
        CommandId::MoveTo | CommandId::Select => {
            backlog_intent(command, place.row.as_deref(), place.backlog.ticked)
                .and_then(|intent| send(Intent::Board(intent)))
        }
        CommandId::FocusFilter => Some(Run::Notify(CoreEvent::FocusFilter)),
        CommandId::SwitchTheme => Some(Run::Notify(CoreEvent::SwitchTheme)),
        CommandId::OpenInBrowser => place
            .selected
            .clone()
            .and_then(|key| send(Intent::OpenInBrowser { key })),
        CommandId::SignOut => send(Intent::SignOut),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place() -> Place {
        Place {
            projects: true,
            project: true,
            view: ViewKind::Issues,
            tab: None,
            backlog: BacklogFacts::default(),
            filters: FilterFacts {
                on: false,
                shown: true,
            },
            done: Some(false),
            new_epic: false,
            selected: None,
            row: None,
            opener: None,
        }
    }

    fn names(place: &Place) -> Vec<&'static str> {
        offered(place)
            .into_iter()
            .map(|command| command.name(place))
            .collect()
    }

    #[test]
    fn the_registry_keeps_the_fifteen_ids_in_order_and_parses_each() {
        assert_eq!(CommandId::ALL.len(), 15);
        for command in CommandId::ALL {
            assert_eq!(CommandId::parse(command.id()), Some(command));
        }
        assert_eq!(CommandId::parse("nothing"), None);
    }

    #[test]
    fn issues_offers_its_commands_in_registry_order() {
        assert_eq!(
            names(&place()),
            [
                "Go to project",
                "Go to Issues",
                "Go to Epics",
                "Go to Board",
                "New issue",
                "Show done",
                "Focus filter",
                "Switch theme",
                "Sign out",
            ]
        );
    }

    #[test]
    fn the_done_toggle_is_named_from_its_state_and_absent_without_one() {
        let mut shown = place();
        shown.done = Some(true);
        assert!(names(&shown).contains(&"Hide done"));
        shown.done = None;
        let listed = names(&shown);
        assert!(!listed.contains(&"Hide done") && !listed.contains(&"Show done"));
    }

    #[test]
    fn a_command_the_view_cannot_run_is_not_offered() {
        let mut here = place();
        assert!(!names(&here).contains(&"Clear filters"));
        assert!(!names(&here).contains(&"Open in browser"));
        assert!(!names(&here).contains(&"Go to Backlog"));
        assert!(!names(&here).contains(&"Move to"));
        assert!(!names(&here).contains(&"Select"));
        here.filters.on = true;
        here.selected = Some("A-1".to_owned());
        here.backlog.known = true;
        let listed = names(&here);
        assert!(listed.contains(&"Clear filters"));
        assert!(listed.contains(&"Open in browser"));
        assert!(listed.contains(&"Go to Backlog"));
    }

    #[test]
    fn epics_offers_new_epic_with_the_c_and_no_new_issue() {
        let mut epics = place();
        epics.view = ViewKind::Epics;
        epics.new_epic = true;
        let listed = names(&epics);
        assert!(listed.contains(&"New epic"));
        assert!(!listed.contains(&"New issue"));
        epics.new_epic = false;
        assert!(!names(&epics).contains(&"New epic"));
        assert_eq!(CommandId::NewEpic.shortcut(), Some("C"));
    }

    #[test]
    fn move_to_needs_the_backlog_of_a_scrum_board_and_a_row_or_a_tick() {
        let mut backlog = place();
        backlog.view = ViewKind::Board;
        backlog.tab = Some(BoardTab::Backlog);
        backlog.backlog.scrum = true;
        assert!(!names(&backlog).contains(&"Move to"));
        backlog.row = Some("A-1".to_owned());
        assert!(names(&backlog).contains(&"Move to"));
        assert!(names(&backlog).contains(&"Select"));
        backlog.row = None;
        backlog.backlog.ticked = true;
        assert!(names(&backlog).contains(&"Move to"));
        assert!(!names(&backlog).contains(&"Select"));
        backlog.row = Some("A-1".to_owned());
        backlog.backlog.scrum = false;
        assert!(!names(&backlog).contains(&"Move to"));
        assert!(names(&backlog).contains(&"Select"));
        backlog.tab = Some(BoardTab::Board);
        assert!(!names(&backlog).contains(&"Select"));
    }

    #[test]
    fn no_project_offers_only_the_commands_that_need_none() {
        let mut bare = place();
        bare.project = false;
        bare.projects = false;
        bare.filters.shown = false;
        bare.done = None;
        assert_eq!(names(&bare), ["Switch theme", "Sign out"]);
        bare.projects = true;
        assert_eq!(names(&bare), ["Go to project", "Switch theme", "Sign out"]);
    }

    #[test]
    fn go_to_backlog_from_another_view_opens_the_board_then_its_tab() {
        let mut here = place();
        here.backlog.known = true;
        let tab = Intent::Board(BoardIntent::ShowTab {
            tab: BoardTab::Backlog,
        });
        assert_eq!(
            run(CommandId::GoBacklog, &here),
            Some(Run::Send(vec![
                Intent::ShowView {
                    view: ViewKind::Board
                },
                tab.clone()
            ]))
        );
        here.view = ViewKind::Board;
        assert_eq!(run(CommandId::GoBacklog, &here), Some(Run::Send(vec![tab])));
    }

    #[test]
    fn a_command_sends_the_intent_its_key_sends() {
        let mut here = place();
        here.selected = Some("A-7".to_owned());
        here.opener = Some("issue-row-A-7".to_owned());
        assert_eq!(
            run(CommandId::NewIssue, &here),
            Some(Run::Send(vec![Intent::OpenCreate]))
        );
        assert_eq!(
            run(CommandId::OpenInBrowser, &here),
            Some(Run::Send(vec![Intent::OpenInBrowser {
                key: "A-7".to_owned()
            }]))
        );
        assert_eq!(
            run(CommandId::FocusFilter, &here),
            Some(Run::Notify(CoreEvent::FocusFilter))
        );
        assert_eq!(run(CommandId::GoProject, &here), Some(Run::Projects));
        assert_eq!(run(CommandId::Select, &here), None);
        here.view = ViewKind::Epics;
        here.new_epic = true;
        assert_eq!(
            run(CommandId::NewEpic, &here),
            Some(Run::Send(vec![Intent::OpenEpicCreate {
                opener: Some("issue-row-A-7".to_owned())
            }]))
        );
    }

    #[test]
    fn the_backlog_intent_builder_is_the_one_the_keys_use() {
        assert_eq!(
            backlog_intent(CommandId::Select, Some("A-1"), false),
            Some(BoardIntent::ToggleSelect {
                key: "A-1".to_owned()
            })
        );
        assert_eq!(
            backlog_intent(CommandId::MoveTo, Some("A-1"), false),
            Some(BoardIntent::OpenMoveMenu {
                key: "A-1".to_owned(),
                by_key: true
            })
        );
        assert_eq!(
            backlog_intent(CommandId::MoveTo, None, true),
            Some(BoardIntent::OpenSelectionMenu { by_key: true })
        );
        assert_eq!(backlog_intent(CommandId::MoveTo, None, false), None);
        assert_eq!(backlog_intent(CommandId::SignOut, Some("A-1"), true), None);
    }
}
