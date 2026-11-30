use gpui::{App, Context, KeyBinding, ListState, Window, actions};
use j4m_core::snapshot::MainView;

use crate::a11y;
use crate::views::backlog::{self, BacklogScroll};
use crate::views::board::{self, BoardScroll};
use crate::views::pane_focus::{FOCUS_TRIES, bring_into_sight, shows_whole};

const CONTEXT: &str = "Shell";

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

#[derive(Debug, Clone, Copy)]
enum Walk {
    Leave { way: Way, tries: u8 },
    Arrive { spot: Spot, way: Way, tries: u8 },
}

#[derive(Default)]
pub struct Bodies {
    pub board: BoardScroll,
    pub backlog: BacklogScroll,
    walk: Option<Walk>,
    drawn: bool,
}

impl Bodies {
    pub fn apply(&mut self, after: Option<&MainView>, cx: &App) {
        self.board.apply(after, cx);
        self.backlog.apply(after, cx);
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

    pub fn reveal(&mut self, main: &MainView, focused: Option<String>, keyed: bool) -> bool {
        match (&main.board, &main.backlog) {
            (Some(held), _) => self.board.reveal(held, focused, keyed),
            (None, Some(held)) => self.backlog.reveal(held, focused, keyed),
            (None, None) => false,
        }
    }

    pub fn frame_starts(&mut self) {
        self.drawn = true;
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
            None => {}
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
