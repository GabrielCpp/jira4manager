use gpui::{App, Context, FocusHandle, KeyBinding, ListState, Window, actions};
use j4m_core::snapshot::{BacklogView, BoardView, MainView, MenuSubject};

use crate::a11y;
use crate::views::backlog::{self, BacklogScroll};
use crate::views::backlog_menu;
use crate::views::board::{self, BoardScroll};
use crate::views::pane_focus::{self, FOCUS_TRIES, bring_into_sight, shows_whole};
use crate::views::selection;

const CONTEXT: &str = "Shell";
const TOAST_PREFIX: &str = "message-";

actions!(body_walk, [Next, Previous]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", Next, Some(CONTEXT)),
        KeyBinding::new("shift-tab", Previous, Some(CONTEXT)),
    ]);
}

pub type Spot = (usize, usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Forward,
    Back,
}

impl Way {
    fn advance(self, window: &mut Window, cx: &mut App) {
        match self {
            Self::Forward => window.focus_next(cx),
            Self::Back => window.focus_prev(cx),
        }
    }

    fn entry(self, stops: Vec<String>) -> Option<String> {
        match self {
            Self::Forward => stops.into_iter().next(),
            Self::Back => stops.into_iter().next_back(),
        }
    }

    fn first(self, order: &[Spot]) -> Option<Spot> {
        match self {
            Self::Forward => order.first(),
            Self::Back => order.last(),
        }
        .copied()
    }

    fn beside(self, order: &[Spot], from: Spot) -> Option<Spot> {
        let at = order.iter().position(|spot| *spot == from)?;
        let next = match self {
            Self::Forward => at.checked_add(1),
            Self::Back => at.checked_sub(1),
        }?;
        order.get(next).copied()
    }
}

fn redirect(order: &[Spot], before: Option<Spot>, after: Option<Spot>, way: Way) -> Option<Spot> {
    let wanted = match before {
        Some(_) if after == before => None,
        Some(from) => way.beside(order, from),
        None => after.and_then(|_| way.first(order)),
    };
    wanted.filter(|wanted| after != Some(*wanted))
}

#[derive(Debug)]
enum Walk {
    Leave { way: Way, tries: u8 },
    Arrive { spot: Spot, way: Way, tries: u8 },
    Select { key: String, tries: u8 },
    Land { id: String, tries: u8 },
}

struct UnderToast {
    control: String,
    card: Option<String>,
}

struct MenuOpener {
    subject: MenuSubject,
    control: String,
}

#[derive(Default)]
struct Picking {
    row: Option<String>,
    picked: Vec<String>,
}

#[derive(Default)]
pub struct Bodies {
    pub board: BoardScroll,
    pub backlog: BacklogScroll,
    walk: Option<Walk>,
    drawn: bool,
    focus_dropped: bool,
    focused: Option<String>,
    toast_return: Option<UnderToast>,
    menu_opener: Option<MenuOpener>,
    row_focus: Option<String>,
    picking: Picking,
}

impl Bodies {
    pub fn apply(&mut self, after: Option<&MainView>, suppress_focus: bool, cx: &App) {
        self.board.apply(after, cx);
        self.backlog.apply(after, cx);
        if suppress_focus {
            self.clear_focus();
        }
    }

    pub fn clear_focus(&mut self) {
        self.walk = None;
        self.focus_dropped = false;
        self.focused = None;
        self.toast_return = None;
        self.menu_opener = None;
        self.row_focus = None;
        self.picking = Picking::default();
        self.board.follow().borrow_mut().take();
        self.backlog.follow().borrow_mut().take();
    }

    #[must_use]
    pub fn place(&self, main: &MainView, control: &str) -> Option<(ListState, usize)> {
        match (&main.board, &main.backlog) {
            (Some(held), _) => self.board.place(held, control),
            (None, Some(held)) => self.backlog.place(held, control),
            (None, None) => None,
        }
    }

    #[must_use]
    pub fn show_column(&self, main: &MainView, control: &str) -> Option<(ListState, usize)> {
        if let Some(held) = &main.board {
            self.board.show_column(held, control);
        }
        self.place(main, control)
    }

    pub fn reveal(
        &mut self,
        main: &MainView,
        focused: Option<String>,
        keyed: bool,
        covered: bool,
    ) -> bool {
        if covered && focused.as_deref().is_some_and(pane_focus::in_pane) {
            return false;
        }
        match (&main.board, &main.backlog) {
            (Some(held), _) => self.board.reveal(held, focused, keyed),
            (None, Some(held)) => self.backlog.reveal(held, focused, keyed),
            (None, None) => false,
        }
    }

    pub fn frame_starts(&mut self) {
        self.drawn = true;
    }

    pub fn focus_was_dropped(&mut self, dropped: bool) {
        self.focus_dropped = dropped;
    }

    pub fn tab<T: 'static>(
        &mut self,
        main: &MainView,
        way: Way,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> bool {
        self.walk = None;
        let walked = main.create.is_none() && (main.board.is_some() || main.backlog.is_some());
        if walked {
            self.leave(main, way, FOCUS_TRIES, window, cx);
        }
        walked
    }

    pub fn finish<T: 'static>(
        &mut self,
        main: &MainView,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        if !self.drawn {
            return;
        }
        match self.walk.take() {
            Some(Walk::Leave { way, tries }) => self.leave(main, way, tries, window, cx),
            Some(Walk::Arrive { spot, way, tries }) => {
                self.arrive(main, spot, way, tries, window, cx);
            }
            Some(Walk::Select { key, tries }) => self.choose(main, key, tries, window, cx),
            Some(Walk::Land { id, tries }) => self.land(main, id, tries, window, cx),
            None => {}
        }
    }

    pub fn select<T: 'static>(
        &mut self,
        main: &MainView,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let key = main
            .board
            .as_ref()
            .and_then(|held| board::card_key(held, spot));
        if let Some(key) = key {
            self.choose(main, key.to_owned(), FOCUS_TRIES, window, cx);
        }
    }

    pub fn follow_card<T: 'static>(
        &mut self,
        main: &MainView,
        homes: [&FocusHandle; 2],
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let Some(held) = &main.board else {
            return;
        };
        let focused = a11y::focused_id(window);
        let lost = self.focus_dropped
            || (focused.is_none() && !homes.iter().any(|home| home.is_focused(window)));
        let on_home = lost
            || focused.as_deref() == Some(board::REGION_ID)
            || homes.iter().any(|home| home.is_focused(window));
        let at = (focused.as_deref(), on_home);
        self.hand_back(main, held, at, homes[1], window, cx);
        let Some(key) = self.board.follow().borrow().clone() else {
            return;
        };
        let now = board::key_spot(held, &key);
        let on_card = focused
            .as_deref()
            .is_some_and(|id| now.is_some() && board::spot(held, id) == now);
        if on_card || matches!(self.walk, Some(Walk::Select { .. })) {
            return;
        }
        if !lost {
            self.board.follow().borrow_mut().take();
            return;
        }
        if let Some(spot) = now {
            self.select(main, spot, window, cx);
        } else {
            self.board.follow().borrow_mut().take();
            window.focus(homes[1], cx);
        }
    }

    pub fn follow_row<T: 'static>(
        &mut self,
        main: &MainView,
        homes: [&FocusHandle; 2],
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let Some(shown) = &main.backlog else {
            self.menu_opener = None;
            return;
        };
        let focused = a11y::focused_id(window);
        let before = std::mem::replace(&mut self.row_focus, focused.clone());
        if let Some(key) = focused.as_deref().and_then(backlog::control_row) {
            self.picking.row = Some(key.to_owned());
        }
        if shown.menu.is_some() {
            self.hold_menu(shown, focused.as_deref(), window, cx);
            return;
        }
        let on_home = homes.iter().any(|home| home.is_focused(window))
            || focused.as_deref() == Some(backlog::REGION_ID);
        let removed = before.as_deref().is_some_and(|id| !a11y::drawn(id, window));
        let lost = self.focus_dropped || (focused.is_none() && !on_home) || (on_home && removed);
        let in_menu = focused
            .as_deref()
            .is_some_and(|id| id.starts_with(backlog_menu::ITEM_PREFIX));
        let dropped = lost || in_menu;
        if self.return_to_opener(main, shown, dropped, homes[1], window, cx)
            || self.leave_bar(main, shown, before.as_deref(), homes[1], window, cx)
        {
            return;
        }
        let past_cap = before
            .as_deref()
            .filter(|_| lost && removed)
            .and_then(backlog::control_row)
            .and_then(|key| backlog::past_cap_header(shown, key));
        if let Some(header) = past_cap {
            self.land(main, header.to_owned(), FOCUS_TRIES, window, cx);
            return;
        }
        if matches!(self.walk, Some(Walk::Land { .. })) {
            return;
        }
        let Some(mut follow) = self.backlog.follow().borrow_mut().take() else {
            return;
        };
        let Some(held) = backlog::held(shown, follow.first()) else {
            if let Some(header) = backlog::past_cap_header(shown, follow.first())
                && (lost || in_menu)
            {
                self.land(main, header.to_owned(), FOCUS_TRIES, window, cx);
            }
            return;
        };
        let destination = backlog::sections(shown)
            .iter()
            .find(|section| section.key == follow.to);
        let owned = lost
            || in_menu
            || focused.as_deref().is_some_and(|id| {
                backlog::control_row(id)
                    .is_some_and(|key| follow.keys.iter().any(|held| held == key))
                    || destination.is_some_and(|section| section.id == id)
            });
        if !owned {
            return;
        }
        let place = (held.section, held.folded);
        let changed = follow.seen.replace(place) != Some(place);
        let arrived = held.section == follow.to;
        let ended = if arrived { !held.saving } else { follow.moved };
        follow.moved |= arrived;
        if !ended {
            self.backlog.follow().replace(Some(follow));
        }
        if (lost || in_menu || changed) && focused.as_deref() != Some(held.id.as_str()) {
            self.land(main, held.id, FOCUS_TRIES, window, cx);
        }
    }

    fn return_to_opener<T: 'static>(
        &mut self,
        main: &MainView,
        shown: &BacklogView,
        dropped: bool,
        body: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> bool {
        let followed = self
            .backlog
            .follow()
            .borrow()
            .as_ref()
            .and_then(|held| held.menu.clone());
        let Some(opener) = self.menu_opener.take() else {
            return false;
        };
        if !dropped || followed.as_ref() == Some(&opener.subject) {
            return false;
        }
        let row = backlog::menu_row(&opener.subject);
        let back = [Some(opener.control), row.map(backlog::row_id)];
        if !back.iter().flatten().any(|id| a11y::focus(id, window, cx)) {
            match row.and_then(|key| backlog::past_cap_header(shown, key)) {
                Some(header) => self.land(main, header.to_owned(), FOCUS_TRIES, window, cx),
                None => window.focus(body, cx),
            }
        }
        cx.notify();
        true
    }

    fn leave_bar<T: 'static>(
        &mut self,
        main: &MainView,
        shown: &BacklogView,
        before: Option<&str>,
        body: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> bool {
        if let Some(selection) = &shown.selection {
            self.picking.picked.clone_from(&selection.keys);
            return false;
        }
        let first = std::mem::take(&mut self.picking.picked).into_iter().next();
        let from_bar = before.is_some_and(|id| id.starts_with(selection::BAR_PREFIX));
        let Some(first) = first.filter(|_| from_bar) else {
            return false;
        };
        if self.backlog.follow().borrow().is_some() {
            return false;
        }
        let back = [self.picking.row.as_deref(), Some(first.as_str())]
            .into_iter()
            .flatten()
            .find_map(|key| backlog::held(shown, key));
        match back {
            Some(held) => self.land(main, held.id, FOCUS_TRIES, window, cx),
            None => window.focus(body, cx),
        }
        true
    }

    fn hold_menu<T: 'static>(
        &mut self,
        shown: &BacklogView,
        focused: Option<&str>,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let Some(menu) = &shown.menu else {
            return;
        };
        let held = self.menu_opener.as_ref();
        if held.is_none_or(|opener| opener.subject != menu.subject) {
            let control = match backlog::menu_row(&menu.subject) {
                Some(key) if menu.by_key => backlog::row_id(key),
                Some(key) => backlog::move_button_id(key),
                None => focused
                    .filter(|id| menu.by_key && !id.starts_with(backlog_menu::ITEM_PREFIX))
                    .unwrap_or(selection::MOVE_ID)
                    .to_owned(),
            };
            self.menu_opener = Some(MenuOpener {
                subject: menu.subject.clone(),
                control,
            });
        }
        let follow = self.backlog.follow();
        let stale = follow
            .borrow()
            .as_ref()
            .is_some_and(|held| held.menu.as_ref() != Some(&menu.subject));
        if stale {
            follow.replace(None);
        }
        let highlighted = menu.items.iter().find(|item| item.highlighted);
        if let Some(item) = highlighted
            && focused != Some(item.id.as_str())
            && a11y::focus(&item.id, window, cx)
        {
            cx.notify();
        }
    }

    fn land<T: 'static>(
        &mut self,
        main: &MainView,
        id: String,
        tries: u8,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let Some(spot) = spot(main, &id) else {
            return;
        };
        if tries > 0 && self.scrolled_to(main, spot, cx) {
            let tries = tries - 1;
            self.wait_for_a_frame(Walk::Land { id, tries });
            return;
        }
        if a11y::focus(&id, window, cx) {
            cx.notify();
        }
    }

    fn hand_back<T: 'static>(
        &mut self,
        main: &MainView,
        held: &BoardView,
        (focused, on_home): (Option<&str>, bool),
        body: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let before = std::mem::replace(&mut self.focused, focused.map(str::to_owned));
        if let Some(control) = focused.filter(|id| id.starts_with(TOAST_PREFIX)) {
            let card = match self.toast_return.take() {
                Some(under) => under.card,
                None => before
                    .and_then(|id| board::spot(held, &id))
                    .and_then(|spot| board::card_key(held, spot))
                    .map(str::to_owned),
            };
            let control = control.to_owned();
            self.toast_return = Some(UnderToast { control, card });
            return;
        }
        let Some(under) = self.toast_return.take() else {
            return;
        };
        if !on_home || a11y::drawn(&under.control, window) {
            return;
        }
        match under.card.and_then(|key| board::key_spot(held, &key)) {
            Some(spot) => self.select(main, spot, window, cx),
            None => window.focus(body, cx),
        }
    }

    fn choose<T: 'static>(
        &mut self,
        main: &MainView,
        key: String,
        tries: u8,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let found = main
            .board
            .as_ref()
            .and_then(|held| board::key_spot(held, &key));
        let Some(spot) = found else {
            return;
        };
        self.board.across_to(spot.0);
        if tries > 0 && self.scrolled_to(main, spot, cx) {
            let tries = tries - 1;
            self.wait_for_a_frame(Walk::Select { key, tries });
            return;
        }
        let id = main
            .board
            .as_ref()
            .and_then(|held| board::card_id(held, spot));
        if let Some(id) = id {
            a11y::focus(&id, window, cx);
            cx.notify();
        }
    }

    fn leave<T: 'static>(
        &mut self,
        main: &MainView,
        way: Way,
        tries: u8,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let focused = |window: &Window| a11y::focused_id(window).and_then(|id| spot(main, &id));
        let before = focused(window);
        if tries > 0 && before.is_some_and(|spot| self.scrolled_to(main, spot, cx)) {
            let tries = tries - 1;
            self.wait_for_a_frame(Walk::Leave { way, tries });
            return;
        }
        way.advance(window, cx);
        if let Some(spot) = redirect(&order(main), before, focused(window), way) {
            self.arrive(main, spot, way, FOCUS_TRIES, window, cx);
        }
    }

    fn arrive<T: 'static>(
        &mut self,
        main: &MainView,
        target: Spot,
        way: Way,
        tries: u8,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        if tries > 0 && self.scrolled_to(main, target, cx) {
            let tries = tries - 1;
            self.wait_for_a_frame(Walk::Arrive {
                spot: target,
                way,
                tries,
            });
            return;
        }
        let stops = a11y::tab_stops(window, |id| spot(main, id) == Some(target));
        if let Some(id) = way.entry(stops) {
            a11y::focus(&id, window, cx);
        }
    }

    fn wait_for_a_frame(&mut self, walk: Walk) {
        self.walk = Some(walk);
        self.drawn = false;
    }

    fn scrolled_to<T: 'static>(
        &self,
        main: &MainView,
        (list, item): Spot,
        cx: &mut Context<T>,
    ) -> bool {
        let rows = match main.board {
            Some(_) => self.board.rows(list),
            None => Some(self.backlog.rows()),
        };
        let Some(rows) = rows.filter(|rows| !shows_whole(rows, item)) else {
            return false;
        };
        bring_into_sight(&rows, item);
        cx.notify();
        true
    }
}

fn order(main: &MainView) -> Vec<Spot> {
    match (&main.board, &main.backlog) {
        (Some(held), _) => board::order(held),
        (None, Some(held)) => backlog::order(held),
        (None, None) => Vec::new(),
    }
}

fn spot(main: &MainView, control: &str) -> Option<Spot> {
    match (&main.board, &main.backlog) {
        (Some(held), _) => board::spot(held, control),
        (None, Some(held)) => backlog::spot(held, control),
        (None, None) => None,
    }
}
