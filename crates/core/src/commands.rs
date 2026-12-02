use crate::copy;
use crate::snapshot::{BoardIntent, BoardTab, CoreEvent, Intent, ViewKind};
use crate::state::properties::Lead;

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
    ChangeStatus,
    Assign,
    ChangePriority,
    SetEpic,
    EditLabels,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueAct {
    Status,
    Lead(Lead),
}

impl CommandId {
    pub const ALL: [CommandId; 20] = [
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
        Self::ChangeStatus,
        Self::Assign,
        Self::ChangePriority,
        Self::SetEpic,
        Self::EditLabels,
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
            Self::ChangeStatus => "change-status",
            Self::Assign => "assign",
            Self::ChangePriority => "change-priority",
            Self::SetEpic => "set-epic",
            Self::EditLabels => "edit-labels",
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
            Self::ChangeStatus => copy::CHANGE_STATUS_COMMAND,
            Self::Assign => copy::ASSIGN_COMMAND,
            Self::ChangePriority => copy::CHANGE_PRIORITY_COMMAND,
            Self::SetEpic => copy::SET_EPIC_COMMAND,
            Self::EditLabels => copy::EDIT_LABELS_COMMAND,
        }
    }

    #[must_use]
    pub fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::NewIssue | Self::NewEpic => Some("C"),
            Self::MoveTo => Some("M"),
            Self::Select => Some("X"),
            Self::FocusFilter => Some("/"),
            Self::ChangeStatus => Some("S"),
            Self::Assign => Some("A"),
            Self::ChangePriority => Some("P"),
            Self::SetEpic => Some("E"),
            Self::EditLabels => Some("L"),
            _ => None,
        }
    }

    #[must_use]
    pub fn act(self) -> Option<IssueAct> {
        match self {
            Self::ChangeStatus => Some(IssueAct::Status),
            Self::Assign => Some(IssueAct::Lead(Lead::Assignee)),
            Self::ChangePriority => Some(IssueAct::Lead(Lead::Priority)),
            Self::SetEpic => Some(IssueAct::Lead(Lead::Epic)),
            Self::EditLabels => Some(IssueAct::Lead(Lead::Labels)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetPane {
    Closed,
    Unread,
    Failed,
    Shown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueFacts {
    pub key: String,
    pub open: Option<Intent>,
    pub pane: TargetPane,
    pub leads: Option<Vec<Lead>>,
    pub standard: bool,
    pub labels_hidden: bool,
}

impl IssueFacts {
    fn offers(&self, act: IssueAct) -> bool {
        if self.pane == TargetPane::Failed {
            return false;
        }
        let IssueAct::Lead(lead) = act else {
            return true;
        };
        let held = self
            .leads
            .as_ref()
            .is_none_or(|leads| leads.contains(&lead));
        held && match lead {
            Lead::Epic => self.standard,
            Lead::Labels => !self.labels_hidden,
            _ => true,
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
    pub issue: Option<IssueFacts>,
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
    Issue {
        key: String,
        open: Option<Intent>,
        act: IssueAct,
    },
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
        CommandId::ChangeStatus
        | CommandId::Assign
        | CommandId::ChangePriority
        | CommandId::SetEpic
        | CommandId::EditLabels => command
            .act()
            .zip(place.issue.as_ref())
            .is_some_and(|(act, issue)| issue.offers(act)),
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
        CommandId::ChangeStatus
        | CommandId::Assign
        | CommandId::ChangePriority
        | CommandId::SetEpic
        | CommandId::EditLabels => {
            let issue = place.issue.as_ref()?;
            Some(Run::Issue {
                key: issue.key.clone(),
                open: issue.open.clone(),
                act: command.act()?,
            })
        }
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
            issue: None,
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
    fn the_registry_keeps_the_twenty_ids_in_order_and_parses_each() {
        assert_eq!(CommandId::ALL.len(), 20);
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

    fn issue(pane: TargetPane, leads: Option<Vec<Lead>>) -> Place {
        let mut here = place();
        here.selected = Some("A-1".to_owned());
        here.issue = Some(IssueFacts {
            key: "A-1".to_owned(),
            open: Some(Intent::OpenHighlighted),
            pane,
            leads,
            standard: true,
            labels_hidden: false,
        });
        here
    }

    fn issue_names(place: &Place) -> Vec<&'static str> {
        names(place)
            .into_iter()
            .filter(|name| {
                [
                    "Change status",
                    "Assign",
                    "Change priority",
                    "Set epic",
                    "Edit labels",
                ]
                .contains(name)
            })
            .collect()
    }

    const ALL_FIVE: [&str; 5] = [
        "Change status",
        "Assign",
        "Change priority",
        "Set epic",
        "Edit labels",
    ];
    const ALL_LEADS: [Lead; 4] = [Lead::Assignee, Lead::Priority, Lead::Epic, Lead::Labels];

    #[test]
    fn no_target_lists_none_of_the_five_and_a_row_with_no_known_screen_lists_all() {
        assert_eq!(issue_names(&place()), Vec::<&str>::new());
        assert_eq!(issue_names(&issue(TargetPane::Closed, None)), ALL_FIVE);
        assert_eq!(issue_names(&issue(TargetPane::Unread, None)), ALL_FIVE);
    }

    #[test]
    fn the_five_come_after_the_view_commands() {
        let listed = names(&issue(TargetPane::Closed, None));
        assert_eq!(listed[listed.len() - 5..], ALL_FIVE);
        assert_eq!(listed[listed.len() - 6], "Sign out");
    }

    #[test]
    fn a_failed_pane_lists_none() {
        assert_eq!(
            issue_names(&issue(TargetPane::Failed, None)),
            Vec::<&str>::new()
        );
        assert_eq!(
            issue_names(&issue(TargetPane::Failed, Some(ALL_LEADS.to_vec()))),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_screen_without_a_lead_drops_that_command_and_keeps_change_status() {
        for (lead, name) in [
            (Lead::Assignee, "Assign"),
            (Lead::Priority, "Change priority"),
            (Lead::Epic, "Set epic"),
            (Lead::Labels, "Edit labels"),
        ] {
            let leads = ALL_LEADS.into_iter().filter(|held| *held != lead).collect();
            let listed = issue_names(&issue(TargetPane::Shown, Some(leads)));
            assert!(!listed.contains(&name), "{name}");
            assert!(listed.contains(&"Change status"), "{name}");
            assert_eq!(listed.len(), 4, "{name}");
        }
        let none = issue_names(&issue(TargetPane::Shown, Some(Vec::new())));
        assert_eq!(none, ["Change status"]);
    }

    #[test]
    fn set_epic_needs_a_standard_type_and_edit_labels_a_layout_that_draws_them() {
        let mut here = issue(TargetPane::Closed, None);
        if let Some(facts) = here.issue.as_mut() {
            facts.standard = false;
        }
        let listed = issue_names(&here);
        assert!(!listed.contains(&"Set epic"));
        assert_eq!(listed.len(), 4);
        if let Some(facts) = here.issue.as_mut() {
            facts.labels_hidden = true;
        }
        let listed = issue_names(&here);
        assert_eq!(listed, ["Change status", "Assign", "Change priority"]);
    }

    #[test]
    fn running_an_issue_command_names_the_issue_its_open_intent_and_its_act() {
        let here = issue(TargetPane::Closed, None);
        assert_eq!(
            run(CommandId::Assign, &here),
            Some(Run::Issue {
                key: "A-1".to_owned(),
                open: Some(Intent::OpenHighlighted),
                act: IssueAct::Lead(Lead::Assignee),
            })
        );
        assert_eq!(
            run(CommandId::ChangeStatus, &issue(TargetPane::Shown, None)),
            Some(Run::Issue {
                key: "A-1".to_owned(),
                open: Some(Intent::OpenHighlighted),
                act: IssueAct::Status,
            })
        );
        assert_eq!(run(CommandId::Assign, &place()), None);
        let mut lacking = issue(TargetPane::Shown, Some(vec![Lead::Priority]));
        assert_eq!(run(CommandId::Assign, &lacking), None);
        lacking.issue = None;
        assert_eq!(run(CommandId::ChangeStatus, &lacking), None);
    }

    #[test]
    fn each_issue_command_has_its_shortcut_and_act() {
        let held: Vec<_> = CommandId::ALL[15..]
            .iter()
            .map(|command| (command.id(), command.shortcut(), command.act()))
            .collect();
        assert_eq!(
            held,
            [
                ("change-status", Some("S"), Some(IssueAct::Status)),
                ("assign", Some("A"), Some(IssueAct::Lead(Lead::Assignee))),
                (
                    "change-priority",
                    Some("P"),
                    Some(IssueAct::Lead(Lead::Priority))
                ),
                ("set-epic", Some("E"), Some(IssueAct::Lead(Lead::Epic))),
                ("edit-labels", Some("L"), Some(IssueAct::Lead(Lead::Labels))),
            ]
        );
        assert!(
            CommandId::ALL[..15]
                .iter()
                .all(|command| command.act().is_none())
        );
    }
}
