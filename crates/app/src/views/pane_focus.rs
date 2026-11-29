use gpui::{Context, FocusHandle, ListOffset, ListState, Window, px};
use j4m_core::snapshot::{MainView, NavView, PaneBody, PaneView, SUMMARY_TARGET, ViewKind};

use crate::a11y;
use crate::views::create_dialog::{TYPE_PREFIX, type_choice_id};
use crate::views::create_fields::focus_id;
use crate::views::issues_list;

pub const FOCUS_TRIES: u8 = 3;
const SWAPS: [(&str, &str); 2] = [
    ("pane-close", "pane-back"),
    ("epic-pane-close", "epic-pane-back"),
];
const MOVED_BY_WIDTH: [&str; 2] = ["prop-", "status-"];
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
    let left_the_pane =
        held.is_some_and(|held| PANE_PREFIXES.iter().any(|prefix| held.starts_with(prefix)));
    if main.nav.is_some() && (list_covered || left_the_pane) {
        if issue_pane(main).is_some() {
            a11y::focus("pane-header", window, cx);
        } else {
            window.focus(&homes.epic, cx);
        }
    } else if let Some(held) = held
        && !(main.view == ViewKind::Board && a11y::focus(held, window, cx))
    {
        window.focus(&homes.list, cx);
    }
}

pub fn return_to<T: 'static>(
    rows: &ListState,
    control: &str,
    row: Option<usize>,
    tries: u8,
    list_focus: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<T>,
) -> Option<u8> {
    let in_sight = row.is_none_or(|at| shows_whole(rows, at));
    if in_sight && a11y::focus(control, window, cx) {
        return None;
    }
    match row {
        Some(at) if tries > 0 => {
            if rows.bounds_for_item(at).is_some() {
                rows.scroll_to_reveal_item(at);
            } else {
                rows.scroll_to(ListOffset {
                    item_ix: at.saturating_sub(1),
                    offset_in_item: px(0.),
                });
            }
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

pub fn shows_whole(rows: &ListState, at: usize) -> bool {
    let view = rows.viewport_bounds();
    rows.bounds_for_item(at)
        .is_some_and(|row| row.top() >= view.top() && row.bottom() <= view.bottom())
}

enum Due {
    Control(String),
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

fn board_shown(main: &MainView) -> Option<(&str, Option<u64>)> {
    let board = main.board.as_ref()?;
    let chosen = main
        .header
        .as_ref()
        .and_then(|header| header.board_line.as_ref()?.picker.as_ref())
        .and_then(|picker| picker.rows.iter().find(|row| row.current))
        .map(|row| row.id);
    Some((board.project_key.as_str(), chosen))
}

fn returns_to_origin(held: &NavView, before: &MainView, after: &MainView) -> bool {
    if before.view != after.view {
        return false;
    }
    match after.view {
        ViewKind::Issues => held.navigated && issues_project(before) == issues_project(after),
        ViewKind::Board => board_shown(before) == board_shown(after),
        ViewKind::Epics => false,
    }
}

#[derive(Default)]
pub struct PaneFocus {
    due: Option<Due>,
    filled: Option<bool>,
    narrow: Option<bool>,
    held: Option<String>,
}

impl PaneFocus {
    pub fn apply(
        &mut self,
        before: Option<&MainView>,
        after: Option<&MainView>,
        focused: Option<String>,
    ) {
        self.held = focused;
        let Some(after) = after else {
            self.due = None;
            return;
        };
        let held = before.and_then(|main| main.nav.as_ref());
        match &after.nav {
            Some(nav) if nav.navigated => {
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
            None => {
                if let Some(origin) = held.filter(|held| {
                    before.is_some_and(|before| returns_to_origin(held, before, after))
                }) {
                    self.due = Some(Due::Origin {
                        id: origin.origin_id.clone(),
                        row: origin.origin_row.clone(),
                        tries: FOCUS_TRIES,
                    });
                }
            }
        }
    }

    pub fn resized(&mut self, filled: Option<bool>, narrow: bool, held: Option<&str>) {
        let crossed = self.narrow.replace(narrow).is_some_and(|was| was != narrow);
        let moved = held
            .filter(|held| crossed && MOVED_BY_WIDTH.iter().any(|prefix| held.starts_with(prefix)));
        if let Some(moved) = moved {
            self.due = Some(Due::Control(moved.to_owned()));
        }
        let before = std::mem::replace(&mut self.filled, filled);
        let (Some(before), Some(filled)) = (before, filled) else {
            return;
        };
        if before == filled {
            return;
        }
        let arriving = SWAPS.iter().find_map(|(close, back)| {
            let (leaving, arriving) = if filled { (close, back) } else { (back, close) };
            (held == Some(*leaving)).then_some(*arriving)
        });
        if let Some(arriving) = arriving {
            self.due = Some(Due::Control(arriving.to_owned()));
        }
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
        rows: &ListState,
        homes: &Homes,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let held = self.held.take();
        match self.due.take() {
            Some(Due::Control(id)) => {
                a11y::focus(&id, window, cx);
            }
            Some(Due::Origin { id, row, tries }) => {
                let at = main
                    .issues
                    .as_ref()
                    .and_then(|issues| issues_list::row_index(issues, &row));
                self.due = return_to(rows, &id, at, tries, &homes.list, window, cx)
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
