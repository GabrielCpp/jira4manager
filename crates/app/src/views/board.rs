use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    ScrollHandle, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{BoardContent, BoardIntent, BoardView, CardView, ColumnView, MainView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::detail_pane::browser_button;
use crate::views::issue_groups::{ChipFit, epic_chip};
use crate::views::list_states::{self, Failure, centered, retry_button};
use crate::views::send;
use crate::widgets::{avatar, chip, focus_ring, note, pressable, region, ring_color};

pub const REGION_ID: &str = "board";
const COLUMN_WIDTH: f32 = 260.;
const LABEL_MAX: f32 = 110.;
const SKELETON_COLUMNS: usize = 3;
const SKELETON_CARDS: usize = 3;
const CARD_PREFIX: &str = "card-";

#[derive(Default)]
pub struct BoardScroll {
    across: ScrollHandle,
    columns: Vec<ScrollHandle>,
    drawn: Option<(String, Option<u64>)>,
    revealed: Option<Revealed>,
}

#[derive(PartialEq, Eq)]
struct Revealed {
    control: String,
    column: usize,
    card: usize,
}

impl BoardScroll {
    pub fn apply(&mut self, after: Option<&MainView>) {
        let board = after.and_then(|main| main.board.as_ref());
        let drawn = board
            .map(BoardView::drawn)
            .map(|(project, board)| (project.to_owned(), board));
        if drawn != self.drawn {
            *self = Self {
                drawn,
                ..Self::default()
            };
        }
        if let Some(BoardContent::Columns { columns, .. }) = board.map(|board| &board.content) {
            self.columns.resize_with(columns.len(), ScrollHandle::new);
        }
    }

    pub fn reveal(&mut self, board: &BoardView, focused: Option<String>) -> bool {
        let found = focused.and_then(|control| revealed(board, control));
        if found == self.revealed {
            return false;
        }
        self.revealed = found;
        let Some(place) = &self.revealed else {
            return false;
        };
        self.across.scroll_to_item(place.column);
        if let Some(scroll) = self.columns.get(place.column) {
            scroll.scroll_to_item(place.card);
        }
        true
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
    let key = rest.strip_suffix("-epic").unwrap_or(rest);
    columns.iter().enumerate().find_map(|(column, held)| {
        let card = held.cards.iter().position(|card| card.key == key)?;
        Some((column, card))
    })
}

pub struct Controls<'a> {
    pub scroll: &'a BoardScroll,
    pub focus: &'a FocusHandle,
    pub focused: bool,
}

pub fn render(
    board: &BoardView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("board");
    let focus = controls.focus.clone().tab_index(0).tab_stop(false);
    let stored = focus.clone();
    let area = region(REGION_ID, copy::BOARD, Role::Group)
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .gap_2()
        .track_focus(&focus);
    a11y::update(REGION_ID, |node| node.focus = Some(stored));
    let banner = board.banner.as_deref().map(|line| {
        list_states::banner(
            "board-error",
            &format!("{}. {line}", copy::BOARD_FAILED),
            retry_button("board", retry(), handle),
            cx,
        )
    });
    let ring = controls.focused.then(|| focus_ring(ring_color(cx)));
    v_flex()
        .relative()
        .flex_1()
        .min_h_0()
        .p_3()
        .child(
            area.children(banner)
                .child(content(board, controls.scroll, handle, cx)),
        )
        .children(ring)
}

fn retry() -> Intent {
    Intent::Board(BoardIntent::Retry)
}

fn content(
    board: &BoardView,
    scroll: &BoardScroll,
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
        } => v_flex()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(columns_row(columns, empty.is_some(), scroll, handle, cx))
            .children(
                empty
                    .as_deref()
                    .map(|line| quiet_line("board-empty", line, cx)),
            )
            .when(*capped, |area| {
                area.child(quiet_line("board-cap", copy::BOARD_CAPPED, cx))
            })
            .into_any_element(),
    }
}

fn quiet_line(id: &str, text: &str, cx: &App) -> impl IntoElement {
    note(id, Role::Status, text)
        .flex_none()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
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
    empty: bool,
    scroll: &BoardScroll,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    div()
        .id("board-columns")
        .flex()
        .gap_3()
        .min_h_0()
        .when(!empty, gpui::Styled::flex_1)
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(&scroll.across)
        .children(
            columns
                .iter()
                .enumerate()
                .map(|(at, held)| column(at, held, scroll.columns.get(at), handle, cx)),
        )
}

fn column(
    at: usize,
    held: &ColumnView,
    scroll: Option<&ScrollHandle>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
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
    let mut cards = div()
        .id(gpui::SharedString::from(format!("{id}-cards")))
        .flex()
        .flex_col()
        .gap_2()
        .flex_1()
        .min_h_0()
        .p_1()
        .overflow_y_scroll()
        .restrict_scroll_to_axis()
        .children(held.cards.iter().map(|item| card(item, handle, cx)));
    if let Some(scroll) = scroll {
        cards = cards.track_scroll(scroll);
    }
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

fn card(item: &CardView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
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
        let tag = chip(&format!("{id}-label"), label, cx)
            .flex_none()
            .max_w(px(LABEL_MAX))
            .truncate();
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
