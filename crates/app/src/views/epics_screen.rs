use gpui::{Context, FocusHandle, ListState, Pixels, Window, point, px};
use j4m_core::snapshot::{CreateReturn, MainView, ViewKind};

use crate::a11y;
use crate::views::child_row::ChildRowFocus;
use crate::views::description::Reveal;
use crate::views::header::MENU_ID;
use crate::views::pane_focus::{FOCUS_TRIES, Homes, keep_focus, return_to};
use crate::views::{epics_list, sidebar, windowed};

const NARROW_MAX: f32 = 860.;
const LINE_STEP: f32 = 40.;
#[must_use]
pub fn narrow_width(width: Pixels) -> bool {
    width <= px(NARROW_MAX)
}

#[must_use]
pub fn is_narrow(main: &MainView, width: Pixels) -> bool {
    let menu_view = match main.view {
        ViewKind::Issues => false,
        ViewKind::Epics => true,
        ViewKind::Board => main.nav.as_ref().is_none_or(|nav| nav.navigated),
    };
    menu_view && narrow_width(width)
}

#[must_use]
pub fn pane_fills(main: &MainView, width: Pixels) -> bool {
    narrow_width(width)
        && main
            .nav
            .as_ref()
            .is_some_and(|nav| main.view == ViewKind::Epics || nav.navigated)
}

fn shown_project(main: &MainView) -> Option<&str> {
    let epics = main.epics.as_ref().map(|epics| epics.project_key.as_str());
    epics.or_else(|| main.board.as_ref().map(|board| board.project_key.as_str()))
}

fn selected_row(main: &MainView) -> Option<(String, usize)> {
    main.epics.as_ref().and_then(epics_list::selected)
}

struct AfterCreate {
    opener: Option<String>,
    created: Option<String>,
    fresh: bool,
    placed: Option<FocusHandle>,
    tries: u8,
}

pub fn returned<'a>(before: Option<&MainView>, after: &'a MainView) -> Option<&'a CreateReturn> {
    let seen = before
        .and_then(|before| before.create_return.as_ref())
        .map(|held| held.serial);
    after.create_return.as_ref().filter(|held| {
        Some(held.serial) != seen && (held.opener.is_some() || held.created.is_some())
    })
}

fn row_at(main: &MainView, key: &str) -> Option<usize> {
    main.epics
        .as_ref()
        .and_then(|epics| epics_list::row_index(epics, key))
}

pub struct EpicsScreen {
    pub rows: ListState,
    pub pane_focus: FocusHandle,
    pub main_focus: FocusHandle,
    pub reveal: Reveal,
    nav_open: bool,
    pub child_focus: ChildRowFocus,
    nav_due: bool,
    highlighted: Option<String>,
    pane_key: Option<String>,
    returning: Option<(String, u8)>,
    held: Option<String>,
    after_create: Option<AfterCreate>,
}

impl EpicsScreen {
    #[must_use]
    pub fn new(pane_focus: FocusHandle, main_focus: FocusHandle) -> Self {
        Self {
            rows: windowed::list(),
            pane_focus,
            main_focus,
            reveal: Reveal::default(),
            nav_open: false,
            child_focus: ChildRowFocus::default(),
            nav_due: false,
            highlighted: None,
            pane_key: None,
            returning: None,
            held: None,
            after_create: None,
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
        self.child_focus.apply(after);
        let pane_key = after
            .and_then(|main| main.pane.as_ref())
            .filter(|pane| pane.epic_parts.is_some())
            .map(|pane| pane.key.clone());
        if pane_key != self.pane_key {
            self.reveal.scroll.set_offset(point(px(0.), px(0.)));
            self.pane_key = pane_key;
        }
        let Some(after) = after.filter(|main| main.view == ViewKind::Epics) else {
            if after.is_none_or(|main| main.view != ViewKind::Board) {
                self.close_nav();
            }
            self.returning = None;
            self.held = None;
            self.after_create = None;
            return;
        };
        self.held = held;
        let left = before.is_some_and(|before| {
            before.view != after.view || shown_project(before) != shown_project(after)
        });
        if left || after.create.is_some() {
            self.after_create = None;
        }
        if let Some(back) = returned(before, after) {
            self.after_create = Some(AfterCreate {
                opener: back.opener.clone(),
                created: back.created.clone(),
                fresh: true,
                placed: None,
                tries: FOCUS_TRIES,
            });
        }
        let closed = before.is_some_and(|before| {
            before.nav.is_some()
                && after.nav.is_none()
                && shown_project(before) == shown_project(after)
        });
        if closed {
            let origin = before
                .and_then(|before| before.nav.as_ref())
                .filter(|nav| nav.palette)
                .and_then(|nav| nav.origin_id.strip_prefix("epic-"))
                .filter(|key| row_at(after, key).is_some())
                .map(str::to_owned);
            self.returning = origin
                .or_else(|| selected_row(after).map(|(key, _)| key))
                .map(|key| (key, FOCUS_TRIES));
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
        let create_due = self.after_create.as_ref().is_some_and(|due| {
            due.fresh
                || due
                    .created
                    .as_ref()
                    .is_some_and(|key| row_at(main, key).is_some())
        });
        let epics_due = main.view == ViewKind::Epics
            && (self.returning.is_some()
                || self.held.is_some()
                || create_due
                || (narrow && main.nav.is_some()));
        epics_due || (main.view != ViewKind::Issues && self.nav_due)
    }

    fn settle_after_create<T: 'static>(
        &mut self,
        main: &MainView,
        homes: &Homes,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> bool {
        let Some(mut due) = self.after_create.take() else {
            return false;
        };
        let fresh = std::mem::take(&mut due.fresh);
        if fresh {
            if !due
                .opener
                .as_deref()
                .is_some_and(|id| a11y::focus(id, window, cx))
            {
                window.focus(&homes.list, cx);
            }
            due.placed = window.focused(cx);
        } else if window.focused(cx) != due.placed {
            return false;
        }
        let Some(key) = due.created.clone() else {
            return fresh;
        };
        let Some(at) = row_at(main, &key) else {
            self.after_create = Some(due);
            return fresh;
        };
        if due
            .opener
            .as_deref()
            .is_some_and(|id| a11y::drawn(id, window))
        {
            return fresh;
        }
        let control = epics_list::row_id(&key);
        let place = Some((&self.rows, at));
        if let Some(tries) = return_to(place, &control, due.tries, &homes.list, window, cx) {
            due.tries = tries;
            self.after_create = Some(due);
        }
        true
    }

    pub fn settle_focus<T: 'static>(
        &mut self,
        main: &MainView,
        narrow: bool,
        homes: &Homes,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        if std::mem::take(&mut self.nav_due)
            && let Some(project) = shown_project(main)
        {
            a11y::focus(&sidebar::view_id(project, main.view), window, cx);
        }
        if main.view != ViewKind::Epics {
            return;
        }
        let held = self.held.take();
        if self.settle_after_create(main, homes, window, cx) {
            return;
        }
        if let Some((key, tries)) = self.returning.take() {
            let at = row_at(main, &key);
            let control = epics_list::row_id(&key);
            let place = at.map(|at| (&self.rows, at));
            self.returning = return_to(place, &control, tries, &homes.list, window, cx)
                .map(|tries| (key, tries));
            return;
        }
        keep_focus(main, narrow, held.as_deref(), homes, window, cx);
    }
}
