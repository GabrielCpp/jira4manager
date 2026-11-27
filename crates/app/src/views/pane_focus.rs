use gpui::{Context, FocusHandle, ListOffset, ListState, Window, px};
use j4m_core::snapshot::{EpicBody, MainView, PaneBody, SUMMARY_TARGET, ViewKind};

use crate::a11y;
use crate::views::create_dialog::{TYPE_PREFIX, type_choice_id};
use crate::views::create_fields::focus_id;
use crate::views::issues_list;

pub const FOCUS_TRIES: u8 = 3;
const SWAPS: [(&str, &str); 2] = [
    ("pane-close", "pane-back"),
    ("epic-pane-close", "epic-pane-back"),
];
const PANE_PREFIXES: [&str; 5] = [
    "epic-pane",
    "epic-child-",
    "epic-children",
    "epic-description",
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
        if main.pane.is_some() {
            a11y::focus("pane-header", window, cx);
        } else {
            window.focus(&homes.epic, cx);
        }
    } else if held.is_some() {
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
    Control(&'static str),
    Origin { id: String, row: String, tries: u8 },
}

fn failed(main: &MainView) -> bool {
    let issue = main.pane.as_ref().map(|pane| &pane.body);
    let epic = main.epic_pane.as_ref().map(|pane| &pane.body);
    matches!(issue, Some(PaneBody::Failed(_))) || matches!(epic, Some(EpicBody::Failed(_)))
}

fn control(main: &MainView, issue: &'static str, epic: &'static str) -> &'static str {
    if main.pane.is_some() { issue } else { epic }
}

fn issues_project(main: &MainView) -> Option<&str> {
    main.issues
        .as_ref()
        .map(|issues| issues.project_key.as_str())
}

fn stayed_in_issues(before: &MainView, after: &MainView) -> bool {
    before.view == ViewKind::Issues
        && after.view == ViewKind::Issues
        && issues_project(before) == issues_project(after)
}

#[derive(Default)]
pub struct PaneFocus {
    due: Option<Due>,
    filled: Option<bool>,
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
                    self.due = Some(Due::Control(control(
                        after,
                        "pane-retry",
                        "epic-pane-retry",
                    )));
                } else if chosen {
                    let header = control(after, "pane-header", "epic-pane-header");
                    self.due = Some(Due::Control(header));
                }
            }
            Some(_) => self.due = None,
            None => {
                if let Some(origin) = held
                    .filter(|held| held.navigated)
                    .filter(|_| before.is_some_and(|before| stayed_in_issues(before, after)))
                {
                    self.due = Some(Due::Origin {
                        id: origin.origin_id.clone(),
                        row: origin.origin_row.clone(),
                        tries: FOCUS_TRIES,
                    });
                }
            }
        }
    }

    pub fn resized(&mut self, filled: Option<bool>, held: Option<&str>) {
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
            self.due = Some(Due::Control(arriving));
        }
    }

    #[must_use]
    pub fn covers_list(&self) -> bool {
        self.filled == Some(true)
    }

    #[must_use]
    pub fn needs_focus(&self, main: &MainView) -> bool {
        self.due.is_some()
            || (main.view == ViewKind::Issues && (self.held.is_some() || self.covers_list()))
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
                a11y::focus(id, window, cx);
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
        if self.due.is_none() && main.view == ViewKind::Issues {
            let covered = self.covers_list();
            keep_focus(main, covered, held.as_deref(), homes, window, cx);
        }
    }
}
