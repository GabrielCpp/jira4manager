use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, FocusHandle, InteractiveElement as _, IntoElement, ListState,
    ParentElement as _, Pixels, Role, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{BoardContent, BoardIntent, BoardView, CardView, ColumnView, MainView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::board_bar::{self, BarControls};
use crate::views::body_walk::Spot;
use crate::views::detail_pane::browser_button;
use crate::views::drawn_page::DrawnPage;
use crate::views::issue_filters::no_match_line;
use crate::views::issue_groups::{ChipFit, chip_owner, epic_chip, label_chip};
use crate::views::list_states::{self, Area, Failure, centered};
use crate::views::send;
use crate::views::value_pills::LabelPress;
use crate::views::windowed::{self, Items};
use crate::widgets::{avatar, note, pressable, quiet_line, region};

pub const REGION_ID: &str = "board";
const COLUMN_WIDTH: f32 = 260.;
const SKELETON_COLUMNS: usize = 3;
const SKELETON_CARDS: usize = 3;
const CARD_PREFIX: &str = "card-";
const CARD_HINT: Pixels = px(88.);

#[derive(Default)]
pub struct BoardScroll {
    across: ScrollHandle,
    columns: Vec<Items>,
    page: DrawnPage,
    revealed: Option<Revealed>,
}

#[derive(PartialEq, Eq)]
struct Revealed {
    control: String,
    column: usize,
    card: usize,
}

impl BoardScroll {
    pub fn apply(&mut self, after: Option<&MainView>, cx: &App) {
        let board = after.and_then(|main| main.board.as_ref());
        if let Some(page) = self.page.turned_to(board) {
            *self = Self {
                page,
                ..Self::default()
            };
        }
        if let Some(BoardContent::Columns { columns, .. }) = board.map(|board| &board.content) {
            self.columns.resize_with(columns.len(), Items::default);
            for (items, held) in self.columns.iter_mut().zip(columns) {
                let keys = held.cards.iter().map(|card| Some(card.key.clone()));
                items.sync(keys.collect(), CARD_HINT, cx);
            }
        }
    }

    #[must_use]
    pub fn rows(&self, column: usize) -> Option<ListState> {
        self.columns.get(column).map(|items| items.rows.clone())
    }

    #[must_use]
    pub fn place(&self, board: &BoardView, control: &str) -> Option<(ListState, usize)> {
        let found = revealed(board, control.to_owned())?;
        Some((self.rows(found.column)?, found.card))
    }

    pub fn show_column(&self, board: &BoardView, control: &str) {
        if let Some(found) = revealed(board, control.to_owned()) {
            self.across.scroll_to_item(found.column);
        }
    }

    pub fn reveal(&mut self, board: &BoardView, focused: Option<String>, keyed: bool) -> bool {
        let Some(focused) = focused else {
            return false;
        };
        let found = revealed(board, focused);
        if found == self.revealed {
            return false;
        }
        let before = std::mem::replace(&mut self.revealed, found);
        let Some(place) = &self.revealed else {
            return false;
        };
        let moved = before.is_some_and(|before| before.control == place.control);
        if !keyed && !moved {
            return false;
        }
        self.across.scroll_to_item(place.column);
        if let Some(rows) = self.rows(place.column) {
            rows.scroll_to_reveal_item(place.card);
        }
        true
    }
}

#[must_use]
pub fn order(board: &BoardView) -> Vec<Spot> {
    let BoardContent::Columns { columns, .. } = &board.content else {
        return Vec::new();
    };
    columns
        .iter()
        .enumerate()
        .flat_map(|(column, held)| (0..held.cards.len()).map(move |card| (column, card)))
        .collect()
}

#[must_use]
pub fn spot(board: &BoardView, control: &str) -> Option<Spot> {
    let BoardContent::Columns { columns, .. } = &board.content else {
        return None;
    };
    card_place(columns, control)
}

fn revealed(board: &BoardView, control: String) -> Option<Revealed> {
    let BoardContent::Columns { columns, .. } = &board.content else {
        return None;
    };
    let (column, card) = card_place(columns, &control)?;
    Some(Revealed {
        control,
        column,
        card,
    })
}

fn card_place(columns: &[ColumnView], id: &str) -> Option<(usize, usize)> {
    let rest = id.strip_prefix(CARD_PREFIX)?;
    let key = chip_owner(rest);
    columns.iter().enumerate().find_map(|(column, held)| {
        let card = held.cards.iter().position(|card| card.key == key)?;
        Some((column, card))
    })
}

pub struct Controls<'a> {
    pub bar: BarControls<'a>,
    pub scroll: &'a BoardScroll,
    pub focus: &'a FocusHandle,
    pub focused: bool,
}

pub fn render(board: &BoardView, controls: &Controls, handle: &Rc<CoreHandle>, cx: &App) -> Div {
    let _scope = a11y::enter("board");
    let area = Area {
        id: REGION_ID,
        label: copy::BOARD,
        heading: copy::BOARD_FAILED,
        banner: board.banner.as_deref(),
        retry: retry(),
        focus: controls.focus,
        focused: controls.focused,
    };
    let content = || content(board, controls, handle, cx);
    let bar = board
        .bar
        .as_ref()
        .map(|bar| board_bar::render(bar, &controls.bar, handle, cx));
    v_flex()
        .flex_1()
        .min_h_0()
        .children(bar)
        .child(list_states::area(area, content, handle, cx))
}

fn retry() -> Intent {
    Intent::Board(BoardIntent::Retry)
}

fn content(
    board: &BoardView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    match &board.content {
        BoardContent::Loading => skeleton(cx).into_any_element(),
        BoardContent::Failed(line) => {
            let failed = Failure {
                prefix: "board",
                heading: copy::BOARD_FAILED,
                line,
                retry: retry(),
            };
            let area = div().id("board-failure").flex().flex_col().items_center();
            list_states::failure(area, failed, handle, cx).into_any_element()
        }
        BoardContent::NoBoard => {
            with_browser("board-none", copy::NO_BOARD, &board.project_key, handle, cx)
        }
        BoardContent::NoSprint => with_browser(
            "board-no-sprint",
            copy::NO_SPRINT,
            &board.project_key,
            handle,
            cx,
        ),
        BoardContent::Columns {
            columns,
            empty,
            capped,
            no_match,
            ..
        } => v_flex()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(columns_row(
                columns,
                empty.is_some() || no_match.is_some(),
                controls,
                handle,
                cx,
            ))
            .children(
                empty
                    .as_deref()
                    .map(|line| quiet_line("board-empty", line, cx)),
            )
            .children(no_match.as_deref().map(|line| {
                let pending = controls.bar.pills.pending;
                no_match_line("board-no-match", line, handle, pending, cx)
            }))
            .when(*capped, |area| {
                area.child(quiet_line("board-cap", copy::BOARD_CAPPED, cx))
            })
            .into_any_element(),
    }
}

fn with_browser(
    id: &str,
    text: &str,
    project: &str,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    centered(id, text)
        .text_color(cx.theme().foreground)
        .child(text.to_owned())
        .child(browser_button("board-open-in-browser", project, handle))
        .into_any_element()
}

fn skeleton(cx: &App) -> impl IntoElement {
    let muted = cx.theme().muted;
    let column = move || {
        v_flex()
            .w(px(COLUMN_WIDTH))
            .flex_none()
            .gap_2()
            .child(div().w(px(90.)).h(px(12.)).rounded_sm().bg(muted))
            .children((0..SKELETON_CARDS).map(|_| div().h(px(72.)).w_full().rounded_md().bg(muted)))
    };
    region("board-skeleton", copy::BOARD_LOADING, Role::Status)
        .flex()
        .gap_3()
        .overflow_hidden()
        .children((0..SKELETON_COLUMNS).map(|_| column()))
}

fn columns_row(
    columns: &[ColumnView],
    short: bool,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let scroll = controls.scroll;
    div()
        .id("board-columns")
        .flex()
        .gap_3()
        .min_h_0()
        .when(!short, gpui::Styled::flex_1)
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(&scroll.across)
        .children(columns.iter().enumerate().map(|(at, held)| {
            let drawing = Drawing {
                items: scroll.columns.get(at),
                body: controls.focus,
                press: controls.bar.pills.label_press,
                handle,
            };
            column(at, held, &drawing, cx)
        }))
}

struct Drawing<'a> {
    items: Option<&'a Items>,
    body: &'a FocusHandle,
    press: &'a LabelPress,
    handle: &'a Rc<CoreHandle>,
}

fn column(at: usize, held: &ColumnView, drawing: &Drawing, cx: &App) -> impl IntoElement + use<> {
    let id = format!("board-column-{at}");
    let label = format!("{}, {}", held.name, held.count);
    let heading = h_flex()
        .flex_none()
        .gap_2()
        .px_1()
        .text_sm()
        .child(
            note(&format!("{id}-header"), Role::Heading, &held.name)
                .min_w_0()
                .truncate()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground),
        )
        .child(
            note(&format!("{id}-count"), Role::Label, &held.count)
                .flex_none()
                .text_color(cx.theme().muted_foreground),
        );
    let cards = div()
        .id(gpui::SharedString::from(format!("{id}-cards")))
        .flex_1()
        .min_h_0()
        .children(
            drawing
                .items
                .map(|items| cards(&id, items, &held.cards, drawing)),
        );
    region(&id, &label, Role::List)
        .flex()
        .flex_col()
        .flex_none()
        .w(px(COLUMN_WIDTH))
        .min_h_0()
        .gap_1()
        .child(heading)
        .child(cards)
}

fn cards(column: &str, items: &Items, held: &[CardView], drawing: &Drawing) -> impl IntoElement {
    let column = column.to_owned();
    let held = held.to_vec();
    let holders = items.holders();
    let body = drawing.body.clone();
    let press = Rc::clone(drawing.press);
    let handle = Rc::clone(drawing.handle);
    gpui::list(items.rows.clone(), move |at, _, cx| {
        let _scope = a11y::enter("board");
        let _column = a11y::enter(&column);
        let holder = holders.get(at).and_then(Option::as_ref);
        let drawn = windowed::item(holder, &body, || {
            Some(card(&held[at], &press, &handle, cx).into_any_element())
        });
        div()
            .flex()
            .flex_col()
            .w_full()
            .px_1()
            .pt_1()
            .pb_1()
            .child(drawn)
            .into_any_element()
    })
    .size_full()
}

fn card(
    item: &CardView,
    press: &LabelPress,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let id = format!("{CARD_PREFIX}{}", item.key);
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    let open = Intent::Board(BoardIntent::OpenCard {
        key: item.key.clone(),
    });
    let part = |name: &str, text: &str| note(&format!("{id}-{name}"), Role::Label, text);
    let mut chips = h_flex().gap_2().min_w_0();
    if let Some(epic) = &item.epic {
        let intent = Intent::Board(BoardIntent::OpenEpic {
            card: item.key.clone(),
            epic: epic.key.clone(),
        });
        let shown = Some(epic.key.as_str());
        let fit = ChipFit::Shrinks;
        chips = chips.child(epic_chip(&id, epic, shown, fit, intent, handle, cx));
    }
    if let Some(label) = &item.label {
        let tag = label_chip(&format!("{id}-label-0"), label, handle, press).flex_none();
        chips = chips.child(tag);
    }
    let foot = h_flex()
        .gap_2()
        .items_center()
        .text_xs()
        .text_color(muted)
        .children(item.issue_type.as_deref().map(|kind| part("type", kind)))
        .child(part("key", &item.key))
        .child(div().flex_1())
        .children(item.priority.as_deref().map(|name| part("priority", name)))
        .child(avatar(
            &format!("{id}-assignee"),
            item.assignee.as_deref(),
            copy::UNASSIGNED,
            cx,
        ));
    pressable(&id, &item.label_text)
        .on_click(send(handle, open))
        .flex()
        .flex_col()
        .flex_none()
        .gap_1()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .text_sm()
        .text_color(theme.foreground)
        .child(part("summary", &item.summary).min_w_0().truncate())
        .when(item.epic.is_some() || item.label.is_some(), |card| {
            card.child(chips)
        })
        .child(foot)
}
