use gpui::{Context, FocusHandle, ListState, Window, point, px};
use j4m_core::snapshot::{CreateReturn, MainView, ViewKind};

use crate::a11y;
use crate::views::child_row::ChildRowFocus;
use crate::views::child_rows::ChildRows;
use crate::views::description::Reveal;
use crate::views::pane_focus::{FOCUS_TRIES, Homes, keep_focus, return_to};
use crate::views::{epic_list, windowed};

const LINE_STEP: f32 = 40.;

fn shown_project(main: &MainView) -> Option<&str> {
    let epics = main.epics.as_ref().map(|epics| epics.project_key.as_str());
    epics.or_else(|| main.board.as_ref().map(|board| board.project_key.as_str()))
}

fn selected_row(main: &MainView) -> Option<(String, usize)> {
    main.epics.as_ref().and_then(epic_list::selected)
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
        .and_then(|epics| epic_list::row_index(epics, key))
}

pub struct EpicsScreen {
    pub rows: ListState,
    pub pane_focus: FocusHandle,
    pub main_focus: FocusHandle,
    pub reveal: Reveal,
    pub child_focus: ChildRowFocus,
    pub child_rows: ChildRows,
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
            child_focus: ChildRowFocus::default(),
            child_rows: ChildRows::default(),
            highlighted: None,
            pane_key: None,
            returning: None,
            held: None,
            after_create: None,
        }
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
        suppress_focus: bool,
    ) {
        self.child_focus.apply(after, suppress_focus);
        if let Some(key) = self.child_focus.due_key() {
            self.child_rows.want(&key);
        }
        let pane_key = after
            .and_then(|main| main.pane.as_ref())
            .filter(|pane| pane.epic_parts.is_some())
            .map(|pane| pane.key.clone());
        if pane_key != self.pane_key {
            self.reveal.scroll.set_offset(point(px(0.), px(0.)));
            self.child_rows.forget();
            self.pane_key = pane_key;
        }
        if suppress_focus {
            self.returning = None;
            self.held = None;
            self.after_create = None;
            return;
        }
        let Some(after) = after.filter(|main| main.view == ViewKind::Epics) else {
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
                && after.settings.is_none()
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
    pub fn needs_focus(&self, main: &MainView, covering: bool) -> bool {
        let create_due = self.after_create.as_ref().is_some_and(|due| {
            due.fresh
                || due
                    .created
                    .as_ref()
                    .is_some_and(|key| row_at(main, key).is_some())
        });
        main.view == ViewKind::Epics
            && (self.returning.is_some()
                || self.held.is_some()
                || create_due
                || (covering && (main.nav.is_some() || main.settings.is_some())))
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
        let control = epic_list::row_id(&key);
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
        covering: bool,
        homes: &Homes,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        if main.view != ViewKind::Epics {
            return;
        }
        let held = self.held.take();
        if self.settle_after_create(main, homes, window, cx) {
            return;
        }
        if let Some((key, tries)) = self.returning.take() {
            let at = row_at(main, &key);
            let control = epic_list::row_id(&key);
            let place = at.map(|at| (&self.rows, at));
            self.returning = return_to(place, &control, tries, &homes.list, window, cx)
                .map(|tries| (key, tries));
            return;
        }
        keep_focus(main, covering, held.as_deref(), homes, window, cx);
    }
}
