use gpui::{Context, FocusHandle, ListAlignment, ListState, Pixels, Window, point, px};
use j4m_core::snapshot::{MainView, ViewKind};

use crate::a11y;
use crate::views::description::Reveal;
use crate::views::header::MENU_ID;
use crate::views::pane_focus::{FOCUS_TRIES, return_to};
use crate::views::{epics_list, issues_list, sidebar};

pub const NARROW_MAX: f32 = 860.;
const LINE_STEP: f32 = 40.;
const PANE_PREFIXES: [&str; 5] = [
    "epic-pane",
    "epic-child-",
    "epic-children",
    "epic-description",
    "pane-",
];

#[must_use]
pub fn is_narrow(main: &MainView, width: Pixels) -> bool {
    main.view == ViewKind::Epics && width <= px(NARROW_MAX)
}

#[must_use]
pub fn pane_fills(main: &MainView, width: Pixels) -> bool {
    width <= px(NARROW_MAX)
        && main
            .nav
            .as_ref()
            .is_some_and(|nav| main.view == ViewKind::Epics || nav.navigated)
}

fn shown_project(main: &MainView) -> Option<&str> {
    main.epics.as_ref().map(|epics| epics.project_key.as_str())
}

fn selected_row(main: &MainView) -> Option<(String, usize)> {
    main.epics.as_ref().and_then(epics_list::selected)
}

pub struct EpicsScreen {
    pub rows: ListState,
    pub pane_focus: FocusHandle,
    pub main_focus: FocusHandle,
    pub reveal: Reveal,
    nav_open: bool,
    nav_due: bool,
    highlighted: Option<String>,
    pane_key: Option<String>,
    returning: Option<(String, u8)>,
    held: Option<String>,
}

impl EpicsScreen {
    #[must_use]
    pub fn new(pane_focus: FocusHandle, main_focus: FocusHandle) -> Self {
        Self {
            rows: ListState::new(0, ListAlignment::Top, issues_list::OVERDRAW),
            pane_focus,
            main_focus,
            reveal: Reveal::default(),
            nav_open: false,
            nav_due: false,
            highlighted: None,
            pane_key: None,
            returning: None,
            held: None,
        }
    }

    #[must_use]
    pub fn nav_open(&self) -> bool {
        self.nav_open
    }

    pub fn toggle_nav(&mut self) {
        self.nav_open = !self.nav_open;
        self.nav_due = self.nav_open;
    }

    pub fn close_nav(&mut self) {
        self.nav_open = false;
        self.nav_due = false;
    }

    pub fn dismiss_nav(&mut self, window: &mut Window, cx: &mut gpui::App) {
        self.close_nav();
        a11y::focus(MENU_ID, window, cx);
    }

    #[must_use]
    pub fn scroll_pane(&self, key: &str) -> bool {
        let scroll = &self.reveal.scroll;
        let page = scroll.bounds().size.height;
        let step = match key {
            "up" => px(LINE_STEP),
            "down" => px(-LINE_STEP),
            "pageup" => page,
            "pagedown" => -page,
            _ => return false,
        };
        let offset = scroll.offset();
        let y = (offset.y + step).max(-scroll.max_offset().y).min(px(0.));
        scroll.set_offset(point(offset.x, y));
        true
    }

    pub fn apply(
        &mut self,
        before: Option<&MainView>,
        after: Option<&MainView>,
        held: Option<String>,
    ) {
        let pane_key = after
            .and_then(|main| main.epic_pane.as_ref())
            .map(|pane| pane.key.clone());
        if pane_key != self.pane_key {
            self.reveal.scroll.set_offset(point(px(0.), px(0.)));
            self.pane_key = pane_key;
        }
        let Some(after) = after.filter(|main| main.view == ViewKind::Epics) else {
            self.close_nav();
            self.returning = None;
            self.held = None;
            return;
        };
        self.held = held;
        let closed = before.is_some_and(|before| {
            before.nav.is_some()
                && after.nav.is_none()
                && shown_project(before) == shown_project(after)
        });
        if closed {
            self.returning = selected_row(after).map(|(key, _)| (key, FOCUS_TRIES));
        } else if after.nav.is_some() {
            self.returning = None;
        }
        let selected = selected_row(after);
        let key = selected.as_ref().map(|(key, _)| key.clone());
        if key != self.highlighted {
            if let Some((_, at)) = selected {
                self.rows.scroll_to_reveal_item(at);
            }
            self.highlighted = key;
        }
    }

    #[must_use]
    pub fn needs_focus(&self, main: &MainView, narrow: bool) -> bool {
        main.view == ViewKind::Epics
            && (self.nav_due
                || self.returning.is_some()
                || self.held.is_some()
                || (narrow && main.nav.is_some()))
    }

    pub fn settle_focus<T: 'static>(
        &mut self,
        main: &MainView,
        narrow: bool,
        list_focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        if std::mem::take(&mut self.nav_due)
            && let Some(project) = shown_project(main)
        {
            a11y::focus(&sidebar::view_id(project, main.view), window, cx);
        }
        let held = self.held.take();
        if let Some((key, tries)) = self.returning.take() {
            let at = selected_row(main).map(|(_, at)| at);
            let control = epics_list::row_id(&key);
            self.returning = return_to(&self.rows, &control, at, tries, list_focus, window, cx)
                .map(|tries| (key, tries));
            return;
        }
        if a11y::focused_id(window).is_some() || self.pane_focus.is_focused(window) {
            return;
        }
        let pane_open = main.nav.is_some();
        if narrow && pane_open {
            self.focus_pane(main, window, cx);
            return;
        }
        let Some(held) = held else {
            return;
        };
        if list_focus.is_focused(window) {
            return;
        }
        if pane_open && PANE_PREFIXES.iter().any(|prefix| held.starts_with(prefix)) {
            self.focus_pane(main, window, cx);
        } else {
            window.focus(list_focus, cx);
        }
    }

    fn focus_pane(&self, main: &MainView, window: &mut Window, cx: &mut gpui::App) {
        if main.pane.is_some() {
            a11y::focus("pane-header", window, cx);
        } else {
            window.focus(&self.pane_focus, cx);
        }
    }
}
