use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, FocusHandle, InteractiveElement as _,
    IntoElement, ListState, ParentElement as _, Pixels, Point, Render, Role, ScrollHandle,
    Stateful, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{BoardContent, BoardIntent, BoardView, CardView, ColumnView, MainView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::strings;
use crate::views::board_bar::{self, BarControls};
use crate::views::body_walk::Spot;
use crate::views::detail_pane::browser_button;
use crate::views::dimmed;
use crate::views::drawn_page::DrawnPage;
use crate::views::edge_scroll::{EdgeScroll, Target};
use crate::views::filter::no_match_line;
use crate::views::issue_groups::{ChipFit, chip_owner, epic_chip, label_chip};
use crate::views::list_end;
use crate::views::list_states::{self, Area, Failure, centered};
use crate::views::scroll_bar;
use crate::views::send;
use crate::views::value_pills::LabelPress;
use crate::views::windowed::{self, Items};
use crate::widget::{
    accent_color, avatar, drag_preview, note, pressable, quiet_line, region, region_of,
    saving_mark, spoken, tally,
};

pub const REGION_ID: &str = "board";
pub const COLUMNS_ID: &str = "board-columns";
pub const SCROLLBAR_ID: &str = "board-columns-scrollbar";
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
    selection: Selection,
    edge: EdgeScroll,
    bar: Rc<Cell<scroll_bar::Shown>>,
}

pub type Followed = Rc<RefCell<Option<String>>>;
type Lifted = Rc<RefCell<Option<(String, WeakEntity<DraggedCard>)>>>;

#[derive(Clone, Default)]
struct Selection {
    follow: Followed,
    lifted: Lifted,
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
        if let Some(page) = self.page.turned_to_board(after) {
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
    pub fn across_offset(&self) -> Point<Pixels> {
        self.across.offset()
    }

    #[must_use]
    pub fn rows(&self, column: usize) -> Option<ListState> {
        self.columns.get(column).map(|items| items.rows.clone())
    }

    #[must_use]
    pub fn follow(&self) -> &Followed {
        &self.selection.follow
    }

    #[must_use]
    pub fn drag_left_the_board(&self, board: Option<&BoardView>) -> bool {
        self.selection
            .lifted
            .borrow()
            .as_ref()
            .filter(|(_, preview)| preview.upgrade().is_some())
            .is_some_and(|(key, _)| {
                !board.is_some_and(|board| {
                    movable_columns(board).is_some() && key_spot(board, key).is_some()
                })
            })
    }

    pub fn across_to(&self, column: usize) {
        self.across.scroll_to_item(column);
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

#[must_use]
pub fn card_id_of(key: &str) -> String {
    format!("{CARD_PREFIX}{key}")
}

#[must_use]
pub fn card_id(board: &BoardView, (column, card): Spot) -> Option<String> {
    let key = card_key(board, (column, card))?;
    Some(format!("{CARD_PREFIX}{key}"))
}

#[must_use]
pub fn card_key(board: &BoardView, (column, card): Spot) -> Option<&str> {
    let BoardContent::Columns { columns, .. } = &board.content else {
        return None;
    };
    Some(columns.get(column)?.cards.get(card)?.key.as_str())
}

#[must_use]
pub fn key_spot(board: &BoardView, key: &str) -> Option<Spot> {
    spot(board, &format!("{CARD_PREFIX}{key}"))
}

#[must_use]
pub fn movable_columns(board: &BoardView) -> Option<Vec<usize>> {
    match &board.content {
        BoardContent::Columns {
            columns,
            movable: true,
            ..
        } => Some(columns.iter().map(|column| column.cards.len()).collect()),
        _ => None,
    }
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
        .map(|bar| board_bar::render(bar, &controls.bar, "board", handle, cx));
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
                retry_name: strings::TRY_AGAIN,
            };
            let area = region("board-failure", copy::BOARD_FAILED, Role::Group)
                .flex()
                .flex_col()
                .items_center();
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
            no_match,
            movable,
            end,
            ..
        } => v_flex()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(columns_row(
                columns,
                (empty.is_some() || no_match.is_some(), *movable),
                (controls, board.bar.as_ref().is_some_and(|bar| bar.dimmed)),
                handle,
                cx,
            ))
            .children(
                empty
                    .as_deref()
                    .map(|line| quiet_line("board-empty", line, cx)),
            )
            .children(no_match.as_deref().map(|line| {
                let pending = controls.bar.inputs.pills.pending;
                no_match_line(
                    "board-empty",
                    "board-clear-filters",
                    line,
                    handle,
                    pending,
                    cx,
                )
            }))
            .children(end.as_ref().map(|end| {
                h_flex()
                    .justify_center()
                    .child(list_end::render(end, handle, cx))
            }))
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
    spoken(
        region("board-skeleton", copy::BOARD_LOADING, Role::Status),
        "board-skeleton",
    )
    .flex()
    .gap_3()
    .overflow_hidden()
    .children((0..SKELETON_COLUMNS).map(|_| column()))
}

fn columns_row(
    columns: &[ColumnView],
    (short, movable): (bool, bool),
    (controls, dimmed): (&Controls, bool),
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let scroll = controls.scroll;
    let mut row = region_of(div(), COLUMNS_ID, copy::BOARD_COLUMNS, Role::Group)
        .flex()
        .gap_3()
        .flex_1()
        .min_h_0()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(&scroll.across)
        .children(columns.iter().enumerate().map(|(at, held)| {
            let drawing = Drawing {
                items: scroll.columns.get(at),
                body: controls.focus,
                press: controls.bar.inputs.pills.label_press,
                selection: movable.then_some(&scroll.selection),
                handle,
            };
            column(at, held, &drawing, cx)
        }));
    if movable {
        let edge = scroll.edge.clone();
        let across = scroll.across.clone();
        row = row.on_drag_move::<DraggedCard>(move |event, window, cx| {
            let target = Target::Across(across.clone());
            edge.follow(target, event.event.position, window, cx);
        });
    }
    let row = dimmed::dimmed(row, dimmed, COLUMNS_ID);
    let shown = scroll_bar::Shown::of(&scroll.across);
    scroll.bar.set(shown);
    let bar = if shown.overflows() {
        scroll_bar::across(SCROLLBAR_ID, copy::BOARD_COLUMNS, &scroll.across, cx).into_any_element()
    } else {
        div()
            .flex_none()
            .h(px(scroll_bar::HEIGHT))
            .into_any_element()
    };
    v_flex()
        .min_h_0()
        .when(!short, gpui::Styled::flex_1)
        .child(row)
        .child(bar)
        .child(scroll_bar::follower(
            scroll.across.clone(),
            Rc::clone(&scroll.bar),
        ))
}

struct Drawing<'a> {
    items: Option<&'a Items>,
    body: &'a FocusHandle,
    press: &'a LabelPress,
    selection: Option<&'a Selection>,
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
            tally(&format!("{id}-count"), &held.count, held.count_quiet)
                .flex_none()
                .text_color(cx.theme().muted_foreground),
        );
    let body_label = copy::column_cards(&held.name);
    let mut body = region(&format!("{id}-cards"), &body_label, Role::Group)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .rounded_md();
    if let Some(selection) = drawing.selection {
        body = drop_target(body, at, &selection.follow, drawing.handle, cx);
    }
    let cards = match &held.drop_line {
        Some(line) => body.child(drop_line(&id, line, cx)),
        None => body.children(
            drawing
                .items
                .map(|items| cards(&id, items, &held.cards, drawing)),
        ),
    };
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

fn drop_target(
    body: Stateful<Div>,
    column: usize,
    follow: &Followed,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let tint = cx.theme().drop_target;
    let follow = Rc::clone(follow);
    let handle = Rc::clone(handle);
    body.drag_over::<DraggedCard>(move |style, _, _, _| style.bg(tint))
        .on_drop(move |dragged: &DraggedCard, _, _| {
            *follow.borrow_mut() = Some(dragged.key.clone());
            handle.send(Intent::Board(BoardIntent::MoveCard {
                key: dragged.key.clone(),
                column,
            }));
        })
}

fn drop_line(column: &str, line: &str, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    note(&format!("{column}-drop"), Role::Label, line)
        .mx_1()
        .mt_1()
        .py_4()
        .flex()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_dashed()
        .border_color(theme.border)
        .bg(theme.background)
        .text_xs()
        .text_color(theme.muted_foreground)
}

#[derive(Clone)]
struct DraggedCard {
    key: String,
    summary: String,
}

impl Render for DraggedCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        drag_preview("card-drag-preview", &self.summary, self.key.clone(), cx).w(px(COLUMN_WIDTH))
    }
}

fn cards(column: &str, items: &Items, held: &[CardView], drawing: &Drawing) -> impl IntoElement {
    let column = column.to_owned();
    let held = held.to_vec();
    let holders = items.holders();
    let body = drawing.body.clone();
    let press = Rc::clone(drawing.press);
    let selection = drawing.selection.cloned();
    let handle = Rc::clone(drawing.handle);
    gpui::list(items.rows.clone(), move |row, _, cx| {
        let _scope = a11y::enter("board");
        let _column = a11y::enter(&column);
        let holder = holders.get(row).and_then(Option::as_ref);
        let drawn = windowed::item(holder, &body, || {
            Some(card(&held[row], selection.as_ref(), &press, &handle, cx).into_any_element())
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
    drag: Option<&Selection>,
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
        .children(item.saving.then(|| saving_mark(&id, muted)))
        .children(item.priority.as_deref().map(|name| part("priority", name)))
        .child(avatar(
            &format!("{id}-assignee"),
            item.assignee.as_deref(),
            copy::UNASSIGNED,
            cx,
        ));
    let mut pressed = pressable(&id, &item.label_text).on_click(send(handle, open));
    if let Some(selection) = drag.filter(|_| !item.saving) {
        let dragged = DraggedCard {
            key: item.key.clone(),
            summary: item.summary.clone(),
        };
        let selection = selection.clone();
        pressed = pressed.draggable(dragged, move |dragged, _, window, cx| {
            a11y::focus(&format!("{CARD_PREFIX}{}", dragged.key), window, cx);
            *selection.follow.borrow_mut() = Some(dragged.key.clone());
            let preview = cx.new(|_| dragged.clone());
            *selection.lifted.borrow_mut() = Some((dragged.key.clone(), preview.downgrade()));
            preview
        });
    }
    pressed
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
        .when(item.saving, |card| {
            card.border_dashed().border_color(accent_color())
        })
        .child(part("summary", &item.summary).min_w_0().truncate())
        .when(item.epic.is_some() || item.label.is_some(), |card| {
            card.child(chips)
        })
        .child(foot)
}
