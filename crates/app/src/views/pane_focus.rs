use gpui::{Context, FocusHandle, ListState, Window};
use j4m_core::snapshot::{
    BacklogView, BoardView, MainView, NavView, PaneBody, PaneView, SUMMARY_TARGET, SettingsTarget,
    ViewKind,
};

use crate::a11y;
use crate::views::create::{TYPE_PREFIX, type_choice_id};
use crate::views::create_fields::focus_id;
use crate::views::header::MENU_ID;
use crate::views::layout::Band;
use crate::views::list_end;
use crate::views::windowed;
use crate::views::{settings, sidebar, sign_out_prompt};

pub const FOCUS_TRIES: u8 = 3;
const SWAPS: [(&str, &str); 2] = [
    ("pane-close", "pane-back"),
    ("epic-pane-close", "epic-pane-back"),
];
const MOVED_BY_WIDTH: [&str; 3] = ["prop-", "status-", settings::PREFIX];
const SIDEBAR_PREFIXES: [&str; 3] = ["project-", "projects-retry", "sidebar-"];
const PANE_PREFIXES: [&str; 9] = [
    "epic-pane",
    "epic-child-",
    "epic-children",
    "description-",
    "paragraph-",
    "prop-",
    "status-",
    "empty-fields",
    "pane-",
];

#[must_use]
pub fn in_pane(control: &str) -> bool {
    PANE_PREFIXES
        .iter()
        .any(|prefix| control.starts_with(prefix))
}

pub struct Homes {
    pub root: FocusHandle,
    pub list: FocusHandle,
    pub epic: FocusHandle,
    pub dialog: FocusHandle,
}

pub fn keep_focus<T: 'static>(
    main: &MainView,
    list_covered: bool,
    held: Option<&str>,
    homes: &Homes,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    if !homes.root.is_focused(window) && homes.root.contains_focused(window, cx) {
        return;
    }
    if let Some(prompt) = &main.sign_out_prompt {
        sign_out_prompt::hold_focus(prompt.deleting, false, window, cx);
        return;
    }
    if let Some(create) = &main.create {
        if let Some(held) = held {
            let chosen = held
                .starts_with(TYPE_PREFIX)
                .then(|| create.types.iter().find(|kind| kind.selected))
                .flatten();
            let home = chosen.map_or_else(
                || focus_id(create, SUMMARY_TARGET),
                |kind| type_choice_id(&kind.id),
            );
            if !a11y::focus(&home, window, cx) {
                window.focus(&homes.dialog, cx);
            }
        }
        return;
    }
    if main.settings.is_some() && list_covered {
        let held = held.filter(|held| held.starts_with(settings::PREFIX));
        if !held.is_some_and(|held| a11y::focus(held, window, cx)) {
            a11y::focus(settings::SWITCH_ID, window, cx);
        }
        return;
    }
    let left_the_pane = held.is_some_and(in_pane);
    if main.nav.is_some() && (list_covered || left_the_pane) {
        if issue_pane(main).is_some() {
            a11y::focus("pane-header", window, cx);
        } else {
            window.focus(&homes.epic, cx);
        }
    } else if let Some(held) = held
        && !((main.view == ViewKind::Board || list_end::is_end_button(held))
            && a11y::focus(held, window, cx))
    {
        window.focus(&homes.list, cx);
    }
}

pub fn return_to<T: 'static>(
    place: Option<(&ListState, usize)>,
    control: &str,
    tries: u8,
    list_focus: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<T>,
) -> Option<u8> {
    let in_sight = place.is_none_or(|(rows, at)| shows_whole(rows, at));
    if in_sight && a11y::focus(control, window, cx) {
        return None;
    }
    match place {
        Some((rows, at)) if tries > 0 => {
            bring_into_sight(rows, at);
            cx.notify();
            Some(tries - 1)
        }
        _ => {
            if !a11y::focus(control, window, cx) {
                window.focus(list_focus, cx);
            }
            None
        }
    }
}

pub fn bring_into_sight(rows: &ListState, at: usize) {
    if rows.bounds_for_item(at).is_some() {
        rows.scroll_to_reveal_item(at);
    } else {
        windowed::scroll_to_item(rows, at.saturating_sub(1));
    }
}

pub fn shows_whole(rows: &ListState, at: usize) -> bool {
    let view = rows.viewport_bounds();
    rows.bounds_for_item(at)
        .is_some_and(|row| row.top() >= view.top() && row.bottom() <= view.bottom())
}

enum Due {
    Control(String),
    Answer(String),
    Cover,
    Origin { id: String, row: String, tries: u8 },
}

fn issue_pane(main: &MainView) -> Option<&PaneView> {
    main.pane.as_ref().filter(|pane| pane.epic_parts.is_none())
}

fn failed(main: &MainView) -> bool {
    matches!(
        main.pane.as_ref().map(|pane| &pane.body),
        Some(PaneBody::Failed(_))
    )
}

fn issues_project(main: &MainView) -> Option<&str> {
    main.issues
        .as_ref()
        .map(|issues| issues.project_key.as_str())
}

type Drawn<'a> = Option<(&'a str, Option<u64>)>;

fn board_pages(main: &MainView) -> [Drawn<'_>; 2] {
    [
        main.board.as_ref().map(BoardView::drawn),
        main.backlog.as_ref().map(BacklogView::drawn),
    ]
}

fn returns_to_origin(held: &NavView, before: &MainView, after: &MainView) -> bool {
    if before.view != after.view {
        return false;
    }
    match after.view {
        ViewKind::Issues => {
            (held.navigated || held.palette) && issues_project(before) == issues_project(after)
        }
        ViewKind::Board => board_pages(before) == board_pages(after),
        ViewKind::Epics => false,
    }
}

#[derive(Default)]
pub struct PaneFocus {
    due: Option<Due>,
    filled: Option<bool>,
    band: Option<Band>,
    held: Option<String>,
}

impl PaneFocus {
    pub fn apply(
        &mut self,
        before: Option<&MainView>,
        after: Option<&MainView>,
        focused: Option<String>,
        suppress_focus: bool,
    ) {
        let Some(after) = after else {
            self.held = None;
            self.due = None;
            return;
        };
        if suppress_focus {
            self.held = None;
            self.due = None;
            return;
        }
        self.held = focused;
        self.apply_pane(before, after);
        self.apply_settings(before, after);
    }

    fn apply_settings(&mut self, before: Option<&MainView>, after: &MainView) {
        let asked = before.and_then(|main| main.settings.as_ref());
        if let Some(shown) = &after.settings {
            if asked.is_none_or(|held| held.focus.serial != shown.focus.serial) {
                let id = match shown.focus.target {
                    SettingsTarget::Keep => settings::SWITCH_ID,
                    SettingsTarget::Choose => settings::CHOOSE_ID,
                };
                self.due = Some(if shown.focus.pressed {
                    Due::Control(id.to_owned())
                } else {
                    Due::Answer(id.to_owned())
                });
            }
        } else if before.is_some_and(|main| main.settings_return != after.settings_return) {
            self.due = Some(Due::Control(sidebar::SETTINGS_ID.to_owned()));
        }
    }

    fn apply_pane(&mut self, before: Option<&MainView>, after: &MainView) {
        let held = before.and_then(|main| main.nav.as_ref());
        match &after.nav {
            Some(nav) if nav.navigated || nav.palette => {
                let chosen = held.is_none_or(|held| held.serial != nav.serial);
                if failed(after) && (chosen || !before.is_some_and(failed)) {
                    self.due = Some(Due::Control("pane-retry".to_owned()));
                } else if chosen {
                    let header = if issue_pane(after).is_some() {
                        "pane-header"
                    } else {
                        "epic-pane-header"
                    };
                    self.due = Some(Due::Control(header.to_owned()));
                }
            }
            Some(_) => self.due = None,
            None if after.settings.is_none() => {
                if let Some(origin) = held.filter(|held| {
                    before.is_some_and(|before| returns_to_origin(held, before, after))
                }) {
                    self.due = Some(Due::Origin {
                        id: origin.origin_id.clone(),
                        row: origin.origin_row.clone(),
                        tries: FOCUS_TRIES,
                    });
                } else if let Some(row) = self.uncovered_row(before, after) {
                    self.due = Some(Due::Control(row));
                }
            }
            None => {}
        }
    }

    pub fn resized(
        &mut self,
        filled: Option<bool>,
        settings_shown: bool,
        suppress_focus: bool,
        band: Band,
        held: Option<&str>,
    ) {
        let crossed = self.band.replace(band).is_some_and(|was| was != band);
        let before = std::mem::replace(&mut self.filled, filled);
        if suppress_focus {
            self.due = None;
            return;
        }
        let moved = held
            .filter(|held| crossed && MOVED_BY_WIDTH.iter().any(|prefix| held.starts_with(prefix)));
        if let Some(moved) = moved {
            self.due = Some(Due::Control(moved.to_owned()));
        }
        let undocked = crossed
            && band == Band::Narrow
            && held.is_some_and(|held| {
                held == sidebar::SETTINGS_ID
                    || held == sidebar::SIGN_OUT_ID
                    || SIDEBAR_PREFIXES
                        .iter()
                        .any(|prefix| held.starts_with(prefix))
            });
        if undocked {
            self.due = Some(Due::Control(MENU_ID.to_owned()));
        }
        let (Some(before), Some(filled)) = (before, filled) else {
            return;
        };
        if before == filled {
            return;
        }
        if settings_shown && filled && !held.is_some_and(|held| held.starts_with(settings::PREFIX))
        {
            self.due = Some(Due::Cover);
        }
        let arriving = SWAPS.iter().find_map(|(close, back)| {
            let (leaving, arriving) = if filled { (close, back) } else { (back, close) };
            (held == Some(*leaving)).then_some(*arriving)
        });
        if let Some(arriving) = arriving {
            self.due = Some(Due::Control(arriving.to_owned()));
        }
    }

    fn uncovered_row(&self, before: Option<&MainView>, after: &MainView) -> Option<String> {
        let closed = before
            .filter(|before| before.view == ViewKind::Issues && after.view == ViewKind::Issues)
            .and_then(issue_pane)
            .filter(|_| self.covers_list() && after.pane.is_none())?;
        Some(format!("issue-{}", closed.key))
    }

    #[must_use]
    pub fn covers_list(&self) -> bool {
        self.filled == Some(true)
    }

    #[must_use]
    pub fn needs_focus(&self, main: &MainView) -> bool {
        self.due.is_some()
            || (main.view != ViewKind::Epics && (self.held.is_some() || self.covers_list()))
    }

    pub fn settle<T: 'static>(
        &mut self,
        main: &MainView,
        place: impl Fn(&str, &str) -> Option<(ListState, usize)>,
        homes: &Homes,
        drawer_shown: bool,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let held = self.held.take();
        if let Some(prompt) = &main.sign_out_prompt {
            self.due = None;
            sign_out_prompt::hold_focus(prompt.deleting, false, window, cx);
            return;
        }
        match self.due.take() {
            Some(Due::Control(id)) => {
                a11y::focus(&id, window, cx);
            }
            Some(Due::Answer(id)) => {
                let lost =
                    homes.root.is_focused(window) || !homes.root.contains_focused(window, cx);
                let in_pane = a11y::focused_id(window)
                    .is_some_and(|focused| focused.starts_with(settings::PREFIX));
                if lost || in_pane {
                    a11y::focus(&id, window, cx);
                }
            }
            Some(Due::Cover) => {
                if main.palette.is_none() && main.create.is_none() && !drawer_shown {
                    a11y::focus(settings::SWITCH_ID, window, cx);
                }
            }
            Some(Due::Origin { id, row, tries }) => {
                let found = place(&id, &row);
                let found = found.as_ref().map(|(rows, at)| (rows, *at));
                self.due = return_to(found, &id, tries, &homes.list, window, cx)
                    .map(|tries| Due::Origin { id, row, tries });
            }
            None => {}
        }
        if self.due.is_none() && main.view != ViewKind::Epics {
            let covered = self.covers_list();
            keep_focus(main, covered, held.as_deref(), homes, window, cx);
        }
    }
}
