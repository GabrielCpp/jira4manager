use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, ListState, ParentElement as _, Pixels, Point, Render,
    Role, Stateful, Styled as _, WeakEntity, Window, canvas, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{
    BacklogContent, BacklogView, BoardIntent, Category, CategoryCount, KanbanBacklogView,
    ListEndView, MainView, MenuSubject, MoveControl, MoveMenuView, RowView, SectionKey,
    SectionView,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::strings;
use crate::views::backlog_menu::{self, MenuControls};
use crate::views::board_bar::{self, BarControls};
use crate::views::body_walk::Spot;
use crate::views::detail_pane::{LEADING_SHRINK, browser_button};
use crate::views::drawn_page::DrawnPage;
use crate::views::edge_scroll::{EdgeScroll, Target};
use crate::views::filter::no_match_line;
use crate::views::issue_groups::{
    AGE_WIDTH, ChipOrder, RowControls, RowSelect, SPELLED_AGE_WIDTH, category_icon, chip_owner,
    issue_row,
};
use crate::views::layout::{BarFit, HeadFit, RowFit};
use crate::views::list_end;
use crate::views::list_states::{self, Area, Failure};
use crate::views::selection;
use crate::views::send;
use crate::views::value_pills::{LabelPress, Pending};
use crate::views::windowed::{self, Items};
use crate::widget::{Row, chip, drag_preview, header, mark_bar, note, quiet_line, region, tally};

pub const REGION_ID: &str = "backlog";
const SECTIONS_ID: &str = "backlog-sections";
const BROWSER_ID: &str = "backlog-open-in-browser";
const ROW_PREFIX: &str = "backlog-row-";
const ROW_HINT: Pixels = px(32.);
const GLYPH_WIDTH: f32 = 14.;
const NAME_MIN: f32 = 60.;
const SKELETON_SECTIONS: usize = 3;
const SKELETON_ROWS: usize = 3;
const PREVIEW_WIDTH: f32 = 260.;
const PREVIEW_INSET: Pixels = px(16.);

#[derive(Clone, Copy)]
enum Slot {
    Head(usize),
    Row(usize, usize),
    Empty(usize),
    End(usize),
    SectionNoMatch(usize),
    Footer,
    Line,
    NoMatch,
    Ended,
}

impl Slot {
    fn key(self, content: &BacklogContent) -> Option<String> {
        match self {
            Self::Head(at) => section(content, at).map(|section| section.id.clone()),
            Self::Row(at, row) => row_of(content, at, row).map(|row| row.key.clone()),
            Self::SectionNoMatch(at) => {
                section(content, at).map(|section| format!("{}-no-match", section.id))
            }
            Self::Footer => Some(BROWSER_ID.to_owned()),
            Self::NoMatch => Some("backlog-no-match".to_owned()),
            Self::End(at) => section(content, at)
                .and_then(|section| section.end.as_ref())
                .map(|end| list_end::more_id(end.list)),
            Self::Ended => kanban_end(content).map(|end| list_end::more_id(end.list)),
            Self::Empty(_) | Self::Line => None,
        }
    }

    fn piece_id(self, content: &BacklogContent) -> Option<String> {
        match self {
            Self::Head(at) => section(content, at).map(|section| section.id.clone()),
            Self::Empty(at) => section(content, at)
                .filter(|section| section.empty.is_some())
                .map(|section| format!("{}-empty", section.id)),
            Self::End(_) | Self::Ended => self.key(content),
            Self::Row(..) | Self::SectionNoMatch(_) | Self::Footer | Self::Line | Self::NoMatch => {
                None
            }
        }
    }

    fn section_key(self, content: &BacklogContent) -> Option<SectionKey> {
        match self {
            Self::Head(at)
            | Self::Row(at, _)
            | Self::Empty(at)
            | Self::End(at)
            | Self::SectionNoMatch(at) => section(content, at).map(|section| section.key),
            Self::Footer | Self::Line | Self::NoMatch | Self::Ended => None,
        }
    }

    fn holds(self, content: &BacklogContent, control: &str) -> bool {
        match self {
            Self::Head(at) => section(content, at).is_some_and(|section| section.id == control),
            Self::Row(at, row) => control_row(control)
                .zip(row_of(content, at, row))
                .is_some_and(|(key, row)| key == row.key.as_str()),
            Self::SectionNoMatch(at) => section(content, at).is_some_and(|section| {
                control.strip_prefix(&section.id) == Some("-no-match-clear")
            }),
            Self::NoMatch => control == "backlog-no-match-clear",
            Self::Footer => control == BROWSER_ID,
            Self::End(at) => section(content, at)
                .and_then(|section| section.end.as_ref())
                .is_some_and(|end| list_end::more_id(end.list) == control),
            Self::Ended => {
                kanban_end(content).is_some_and(|end| list_end::more_id(end.list) == control)
            }
            Self::Empty(_) | Self::Line => false,
        }
    }
}

fn section(content: &BacklogContent, at: usize) -> Option<&SectionView> {
    match content {
        BacklogContent::Sections(sections) => sections.get(at),
        BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Kanban(_) => None,
    }
}

fn kanban_end(content: &BacklogContent) -> Option<&ListEndView> {
    match content {
        BacklogContent::Kanban(held) => held.end.as_ref(),
        BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Sections(_) => None,
    }
}

fn row_of(content: &BacklogContent, at: usize, row: usize) -> Option<&RowView> {
    match content {
        BacklogContent::Kanban(held) => held.rows.get(row),
        BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Sections(_) => {
            section(content, at)?.rows.get(row)
        }
    }
}

fn slots(content: &BacklogContent) -> Vec<Slot> {
    match content {
        BacklogContent::Loading | BacklogContent::Failed(_) => Vec::new(),
        BacklogContent::Sections(sections) => section_slots(sections),
        BacklogContent::Kanban(held) if held.empty.is_some() => Vec::new(),
        BacklogContent::Kanban(held) => kanban_slots(held),
    }
}

fn section_slots(sections: &[SectionView]) -> Vec<Slot> {
    let mut slots = Vec::new();
    for (at, section) in sections.iter().enumerate() {
        slots.push(Slot::Head(at));
        slots.extend((0..section.rows.len()).map(|row| Slot::Row(at, row)));
        slots.extend(section.empty.is_some().then_some(Slot::Empty(at)));
        slots.extend(
            section
                .no_match
                .is_some()
                .then_some(Slot::SectionNoMatch(at)),
        );
        slots.extend(section.end.is_some().then_some(Slot::End(at)));
    }
    slots.push(Slot::Footer);
    slots
}

fn kanban_slots(held: &KanbanBacklogView) -> Vec<Slot> {
    held.line
        .is_some()
        .then_some(Slot::Line)
        .into_iter()
        .chain((0..held.rows.len()).map(|row| Slot::Row(0, row)))
        .chain(held.no_match.is_some().then_some(Slot::NoMatch))
        .chain(held.end.is_some().then_some(Slot::Ended))
        .collect()
}

#[must_use]
pub fn row_id(key: &str) -> String {
    format!("{ROW_PREFIX}{key}")
}

#[must_use]
pub fn move_button_id(key: &str) -> String {
    format!("{ROW_PREFIX}{key}-move")
}

#[must_use]
pub fn control_row(control: &str) -> Option<&str> {
    control.strip_prefix(ROW_PREFIX).map(chip_owner)
}

#[must_use]
pub fn sections(backlog: &BacklogView) -> &[SectionView] {
    match &backlog.content {
        BacklogContent::Sections(sections) => sections,
        BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Kanban(_) => &[],
    }
}

#[must_use]
pub fn rows(backlog: &BacklogView) -> Vec<&RowView> {
    backlog.rows()
}

#[must_use]
pub fn past_cap_header<'a>(backlog: &'a BacklogView, key: &str) -> Option<&'a str> {
    sections(backlog)
        .iter()
        .find(|section| section.past_cap.iter().any(|held| held == key))
        .map(|section| section.id.as_str())
}

fn drawn_row<'a>(backlog: &'a BacklogView, key: &str) -> Option<&'a RowView> {
    rows(backlog).into_iter().find(|row| row.key == key)
}

pub struct Held {
    pub section: SectionKey,
    pub folded: bool,
    pub saving: bool,
    pub id: String,
}

#[must_use]
pub fn held(backlog: &BacklogView, key: &str) -> Option<Held> {
    sections(backlog).iter().find_map(|section| {
        if let Some(row) = section.folded.iter().find(|row| row.key == key) {
            return Some(Held {
                section: section.key,
                folded: true,
                saving: row.saving,
                id: section.id.clone(),
            });
        }
        let row = section.rows.iter().find(|row| row.key == key)?;
        Some(Held {
            section: section.key,
            folded: false,
            saving: row.saving,
            id: row_id(key),
        })
    })
}

#[derive(Clone)]
pub struct MoveFollow {
    pub keys: Vec<String>,
    pub to: SectionKey,
    pub menu: Option<MenuSubject>,
    pub seen: Option<(SectionKey, bool)>,
    pub moved: bool,
}

impl MoveFollow {
    #[must_use]
    pub fn moving(
        shown: &BacklogView,
        subject: Option<&MenuSubject>,
        key: Option<&str>,
        to: SectionKey,
    ) -> Option<Self> {
        let picked = shown.selection.as_ref().filter(|selection| {
            key.is_none_or(|key| selection.keys.iter().any(|held| held == key))
        });
        let keys: Vec<String> = match picked {
            Some(selection) => selection
                .keys
                .iter()
                .filter(|key| held(shown, key).is_none_or(|held| held.section != to))
                .cloned()
                .collect(),
            None => key.map(str::to_owned).into_iter().collect(),
        };
        (!keys.is_empty()).then(|| Self {
            keys,
            to,
            menu: subject.cloned(),
            seen: None,
            moved: false,
        })
    }

    #[must_use]
    pub fn first(&self) -> &str {
        self.keys.first().map_or("", String::as_str)
    }
}

#[must_use]
pub fn menu_row(subject: &MenuSubject) -> Option<&str> {
    match subject {
        MenuSubject::Row(key) => Some(key),
        MenuSubject::Selection { row } => row.as_deref(),
    }
}

pub type Follow = Rc<RefCell<Option<MoveFollow>>>;
type Lifted = Rc<RefCell<Option<(String, WeakEntity<DraggedRow>)>>>;

#[derive(Clone, Default)]
struct Moves {
    follow: Follow,
    over: Rc<Cell<Option<SectionKey>>>,
    lifted: Lifted,
}

impl Moves {
    fn dragged(&self) -> Option<String> {
        self.lifted
            .borrow()
            .as_ref()
            .filter(|(_, preview)| preview.upgrade().is_some())
            .map(|(key, _)| key.clone())
    }
}

#[derive(Clone)]
struct Shared {
    view: Rc<BacklogView>,
    slots: Rc<Vec<Slot>>,
    pieces: Rc<Vec<(usize, String)>>,
}

impl Shared {
    fn of(backlog: &BacklogView) -> Self {
        let slots = slots(&backlog.content);
        let pieces = slots
            .iter()
            .enumerate()
            .filter_map(|(at, slot)| Some((at, slot.piece_id(&backlog.content)?)))
            .collect();
        Self {
            view: Rc::new(backlog.clone()),
            slots: Rc::new(slots),
            pieces: Rc::new(pieces),
        }
    }
}

#[derive(Default)]
pub struct BacklogScroll {
    shared: Option<Shared>,
    items: Items,
    page: DrawnPage,
    revealed: Option<(String, usize)>,
    moves: Moves,
    edge: EdgeScroll,
}

impl BacklogScroll {
    pub fn apply(&mut self, after: Option<&MainView>, cx: &App) {
        let backlog = after.and_then(|main| main.backlog.as_ref());
        if let Some(page) = self.page.turned_to(backlog) {
            *self = Self {
                page,
                ..Self::default()
            };
        }
        self.shared = backlog.map(Shared::of);
        if let (Some(shared), Some(backlog)) = (&self.shared, backlog) {
            let content = &backlog.content;
            let keys = shared.slots.iter().map(|slot| slot.key(content));
            self.items.sync(keys.collect(), ROW_HINT, cx);
        }
    }

    fn shared(&self, backlog: &BacklogView) -> Shared {
        match &self.shared {
            Some(shared) => shared.clone(),
            None => Shared::of(backlog),
        }
    }

    #[must_use]
    pub fn rows(&self) -> ListState {
        self.items.rows.clone()
    }

    #[must_use]
    pub fn follow(&self) -> &Follow {
        &self.moves.follow
    }

    #[must_use]
    pub fn drag_left_the_backlog(&self, backlog: Option<&BacklogView>) -> bool {
        self.moves.dragged().is_some_and(|key| {
            !backlog
                .and_then(|backlog| drawn_row(backlog, &key))
                .is_some_and(|row| row.move_to == MoveControl::Ready)
        })
    }

    #[must_use]
    pub fn place(&self, backlog: &BacklogView, control: &str) -> Option<(ListState, usize)> {
        let at = position(&backlog.content, control)?;
        Some((self.rows(), at))
    }

    pub fn reveal(&mut self, backlog: &BacklogView, focused: Option<String>, keyed: bool) -> bool {
        let Some(control) = focused else {
            return false;
        };
        let found = position(&backlog.content, &control).map(|at| (control, at));
        if found == self.revealed {
            return false;
        }
        let before = std::mem::replace(&mut self.revealed, found);
        let Some((control, at)) = &self.revealed else {
            return false;
        };
        let moved = before.is_some_and(|(before, _)| before == *control);
        if !keyed && !moved {
            return false;
        }
        self.items.rows.scroll_to_reveal_item(*at);
        true
    }
}

#[must_use]
pub fn order(backlog: &BacklogView) -> Vec<Spot> {
    slots(&backlog.content)
        .into_iter()
        .enumerate()
        .filter(|(_, slot)| slot.key(&backlog.content).is_some())
        .map(|(at, _)| (0, at))
        .collect()
}

#[must_use]
pub fn spot(backlog: &BacklogView, control: &str) -> Option<Spot> {
    position(&backlog.content, control).map(|at| (0, at))
}

fn position(content: &BacklogContent, control: &str) -> Option<usize> {
    slots(content)
        .into_iter()
        .position(|slot| slot.holds(content, control))
}

pub struct Controls<'a> {
    pub bar: BarControls<'a>,
    pub scroll: &'a BacklogScroll,
    pub focus: &'a FocusHandle,
    pub focused: bool,
    pub list_width: f32,
    pub menu: MenuControls,
}

pub fn render(
    backlog: &BacklogView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let _scope = a11y::enter("backlog");
    if !cx.has_active_drag() {
        controls.scroll.moves.over.set(None);
    }
    let area = Area {
        id: REGION_ID,
        label: copy::BACKLOG,
        heading: copy::BACKLOG_FAILED,
        banner: backlog.banner.as_deref(),
        retry: retry(),
        focus: controls.focus,
        focused: controls.focused,
    };
    let content = || content(backlog, controls, handle, cx);
    let fit = BarFit::of(controls.list_width);
    let selection = backlog.selection.as_ref().map(|selection| {
        h_flex()
            .absolute()
            .bottom(px(selection::BAR_GAP + list_states::AREA_PADDING))
            .left_0()
            .right_0()
            .justify_center()
            .child(selection::render(
                selection, backlog, controls, fit, handle, cx,
            ))
    });
    let bar = backlog
        .bar
        .as_ref()
        .map(|bar| board_bar::render(bar, &controls.bar, "backlog", handle, cx));
    v_flex().flex_1().min_h_0().children(bar).child(
        v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .child(list_states::area(area, content, handle, cx))
            .children(selection),
    )
}

fn retry() -> Intent {
    Intent::Board(BoardIntent::Retry)
}

fn content(
    backlog: &BacklogView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    match &backlog.content {
        BacklogContent::Loading => skeleton(cx).into_any_element(),
        BacklogContent::Failed(line) => {
            let failed = Failure {
                prefix: REGION_ID,
                heading: copy::BACKLOG_FAILED,
                line,
                retry: retry(),
                retry_name: strings::TRY_AGAIN,
            };
            let area = region("backlog-failure", copy::BACKLOG_FAILED, Role::Group)
                .flex()
                .flex_col()
                .items_center();
            list_states::failure(area, failed, handle, cx).into_any_element()
        }
        BacklogContent::Sections(_) => list(SECTIONS_ID, backlog, controls, handle),
        BacklogContent::Kanban(held) => match &held.empty {
            Some(line) => quiet_line("backlog-empty", line, cx)
                .p_2()
                .into_any_element(),
            None => list(SECTIONS_ID, backlog, controls, handle),
        },
    }
}

struct Drawing {
    shown: Rc<BacklogView>,
    slots: Rc<Vec<Slot>>,
    fit: RowFit,
    head_fit: HeadFit,
    press: LabelPress,
    pending: Pending,
    handle: Rc<CoreHandle>,
    menu_controls: MenuControls,
    moves: Moves,
}

impl Drawing {
    fn item(&self, at: usize, cx: &App) -> Option<AnyElement> {
        let drawn = self.slot(at, cx)?;
        let over = self.moves.over.get();
        if over.is_none() || self.slots[at].section_key(&self.shown.content) != over {
            return Some(drawn);
        }
        Some(
            div()
                .debug_selector(move || format!("backlog-mark-{at}"))
                .relative()
                .flex()
                .flex_col()
                .child(drawn)
                .child(mark_bar(cx))
                .into_any_element(),
        )
    }

    fn slot(&self, at: usize, cx: &App) -> Option<AnyElement> {
        let content = &self.shown.content;
        let handle = &self.handle;
        match self.slots[at] {
            Slot::Head(at) => section(content, at).map(|held| {
                let marked = self.moves.over.get() == Some(held.key);
                let fit = self.head_fit;
                spaced_head(held, (at > 0, marked, fit), handle, cx).into_any_element()
            }),
            Slot::Row(at, row) => row_of(content, at, row).map(|row| self.line_of(row, cx)),
            Slot::Empty(at) => section(content, at).and_then(|held| {
                let line = held.empty.as_deref()?;
                Some(section_line(&format!("{}-empty", held.id), line, cx))
            }),
            Slot::End(at) => section(content, at)
                .and_then(|held| held.end.as_ref())
                .map(|end| section_end(end, handle, cx)),
            Slot::SectionNoMatch(at) => section(content, at).and_then(|held| {
                let id = format!("{}-no-match", held.id);
                let line = held.no_match.as_deref()?;
                let drawn = no_match_line(&id, line, handle, &self.pending, cx);
                Some(drawn.pl_8().py_1().into_any_element())
            }),
            Slot::Footer => Some(footer(&self.shown.project_key, handle, cx)),
            Slot::Line => match content {
                BacklogContent::Kanban(held) => held
                    .line
                    .as_deref()
                    .map(|line| list_line("backlog-kanban-line", line, cx)),
                _ => None,
            },
            Slot::NoMatch => match content {
                BacklogContent::Kanban(held) => held.no_match.as_deref().map(|line| {
                    no_match_line("backlog-no-match", line, handle, &self.pending, cx)
                        .px_2()
                        .py_1()
                        .into_any_element()
                }),
                _ => None,
            },
            Slot::Ended => kanban_end(content).map(|end| section_end(end, handle, cx)),
        }
    }

    fn line_of(&self, item: &RowView, cx: &App) -> AnyElement {
        let (age_width, scrum) = match self.shown.content {
            BacklogContent::Kanban(_) => (SPELLED_AGE_WIDTH, false),
            BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Sections(_) => {
                (AGE_WIDTH, true)
            }
        };
        let controls = RowControls {
            id: row_id(&item.key),
            open: Intent::Board(BoardIntent::OpenRow {
                key: item.key.clone(),
            }),
            epic: |row, epic| Intent::Board(BoardIntent::OpenRowEpic { row, epic }),
            press: Some(&self.press),
            order: ChipOrder::EpicFirst,
            age_width,
            move_to: Some(if scrum {
                Intent::Board(BoardIntent::OpenMoveMenu {
                    key: item.key.clone(),
                    by_key: false,
                })
            } else {
                Intent::Board(BoardIntent::MoveToBoard {
                    key: item.key.clone(),
                })
            }),
            select: Some(RowSelect {
                toggle: Intent::Board(BoardIntent::ToggleSelect {
                    key: item.key.clone(),
                }),
                range: Intent::Board(BoardIntent::RangeSelect {
                    key: item.key.clone(),
                }),
            }),
            to_board: !scrum,
        };
        let mut line = issue_row(item, controls, self.fit, &self.handle, cx).flex_none();
        if scrum && item.move_to == MoveControl::Ready {
            let count = self
                .shown
                .selection
                .as_ref()
                .map(|selection| selection.count)
                .filter(|count| item.checkbox == Some(true) && *count > 1);
            line = draggable(line, item, count, &self.moves.lifted);
        }
        let opened = self
            .shown
            .menu
            .as_ref()
            .filter(|menu| menu_row(&menu.subject) == Some(item.key.as_str()));
        let Some(menu) = opened else {
            return line.into_any_element();
        };
        let controls = &self.menu_controls;
        let follow = &self.moves.follow;
        let anchor = anchored_menu(&self.shown, menu, controls, follow, &self.handle, cx);
        div()
            .flex()
            .flex_col()
            .child(line)
            .child(anchor.px_2())
            .into_any_element()
    }
}

pub fn anchored_menu(
    shown: &BacklogView,
    menu: &MoveMenuView,
    controls: &MenuControls,
    follow: &Follow,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let subject = &menu.subject;
    let key = match subject {
        MenuSubject::Row(key) => Some(key.as_str()),
        MenuSubject::Selection { .. } => None,
    };
    let planned = |to| MoveFollow::moving(shown, Some(subject), key, to);
    let drawn = backlog_menu::render(menu, controls, follow, planned, handle, cx);
    h_flex()
        .when(
            !backlog_menu::opens_rightward(menu),
            gpui::Styled::justify_end,
        )
        .child(div().relative().size_0().child(drawn))
}

fn draggable(line: Row, item: &RowView, count: Option<usize>, lifted: &Lifted) -> Row {
    let dragged = DraggedRow {
        key: item.key.clone(),
        summary: item.summary.clone(),
        count,
        grab: Point::default(),
    };
    let lifted = Rc::clone(lifted);
    line.draggable(dragged, move |dragged, grab, window, cx| {
        a11y::focus(&row_id(&dragged.key), window, cx);
        let preview = cx.new(|_| DraggedRow {
            grab,
            ..dragged.clone()
        });
        lifted.replace(Some((dragged.key.clone(), preview.downgrade())));
        preview
    })
}

#[derive(Clone)]
struct DraggedRow {
    key: String,
    summary: String,
    count: Option<usize>,
    grab: Point<Pixels>,
}

impl Render for DraggedRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shift = (self.grab.x - PREVIEW_INSET).max(px(0.));
        let foot = match self.count {
            Some(count) => {
                note("row-drag-count", Role::Label, &copy::drag_count(count)).into_any_element()
            }
            None => self.key.clone().into_any_element(),
        };
        div()
            .pl(shift)
            .child(drag_preview("row-drag-preview", &self.summary, foot, cx).w(px(PREVIEW_WIDTH)))
    }
}

fn pointed(
    backlog: &BacklogView,
    rows: &ListState,
    dragged: &str,
    at: Point<Pixels>,
) -> Option<SectionKey> {
    if !rows.viewport_bounds().contains(&at) {
        return None;
    }
    let content = &backlog.content;
    let (_, slot) = slots(content).into_iter().enumerate().find(|(item, _)| {
        rows.bounds_for_item(*item)
            .is_some_and(|item| at.y >= item.top() && at.y < item.bottom())
    })?;
    let under = slot.section_key(content)?;
    let row = drawn_row(backlog, dragged)?;
    row.targets.contains(&under).then_some(under)
}

fn pointer_mark(backlog: Rc<BacklogView>, rows: ListState, moves: Moves) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, (), window, cx| {
            let found = moves
                .dragged()
                .filter(|_| cx.has_active_drag())
                .and_then(|key| pointed(&backlog, &rows, &key, window.mouse_position()));
            if moves.over.replace(found) != found {
                window.defer(cx, |window, _| window.refresh());
            }
        },
    )
    .absolute()
    .size_0()
}

fn drop_zone(
    list: Stateful<Div>,
    backlog: Rc<BacklogView>,
    rows: ListState,
    moves: &Moves,
    handle: &Rc<CoreHandle>,
) -> Stateful<Div> {
    let mark = pointer_mark(Rc::clone(&backlog), rows.clone(), moves.clone());
    let follow = Rc::clone(&moves.follow);
    let handle = Rc::clone(handle);
    list.child(mark)
        .on_drop(move |dragged: &DraggedRow, window, _| {
            let at = window.mouse_position();
            let Some(to) = pointed(&backlog, &rows, &dragged.key, at) else {
                return;
            };
            follow.replace(MoveFollow::moving(&backlog, None, Some(&dragged.key), to));
            handle.send(Intent::Board(BoardIntent::MoveRow {
                key: dragged.key.clone(),
                to,
            }));
        })
}

fn list(
    id: &str,
    backlog: &BacklogView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
) -> AnyElement {
    let Shared {
        view: shown,
        slots,
        pieces,
    } = controls.scroll.shared(backlog);
    let drawing = Rc::new(Drawing {
        slots,
        shown: Rc::clone(&shown),
        fit: RowFit::of(controls.list_width),
        head_fit: HeadFit::of(controls.list_width),
        press: Rc::clone(controls.bar.pills.label_press),
        pending: Rc::clone(controls.bar.pills.pending),
        handle: Rc::clone(handle),
        menu_controls: controls.menu.clone(),
        moves: controls.scroll.moves.clone(),
    });
    let holders = controls.scroll.items.holders();
    let body = controls.focus.clone();
    let walked = Rc::clone(&drawing);
    let rows = gpui::list(controls.scroll.rows(), move |at, _, cx| {
        let _scope = a11y::enter("backlog");
        let holder = holders.get(at).and_then(Option::as_ref);
        windowed::item(holder, &body, || walked.item(at, cx))
    })
    .size_full();
    let layer = list_end::layer_of(
        "backlog",
        pieces
            .iter()
            .map(|(at, id)| {
                let (at, drawing) = (*at, Rc::clone(&drawing));
                list_end::Piece {
                    id: id.clone(),
                    draw: Rc::new(move |cx| {
                        drawing
                            .slot(at, cx)
                            .unwrap_or_else(|| div().into_any_element())
                    }),
                }
            })
            .collect(),
    );
    let reserved = backlog
        .selection
        .is_some()
        .then_some(px(selection::BAR_HEIGHT + selection::BAR_GAP));
    let edge = controls.scroll.edge.clone();
    let followed = controls.scroll.rows();
    let area = region(id, copy::BACKLOG, Role::List)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .when_some(reserved, gpui::Styled::pb)
        .on_drag_move::<DraggedRow>(move |event, window, cx| {
            let target = Target::Down(followed.clone());
            edge.follow(target, event.event.position, window, cx);
        })
        .child(rows)
        .child(layer);
    let scrolled = controls.scroll.rows();
    drop_zone(area, shown, scrolled, &controls.scroll.moves, handle).into_any_element()
}

fn spaced_head(
    section: &SectionView,
    (spaced, marked, fit): (bool, bool, HeadFit),
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    div()
        .flex()
        .flex_col()
        .when(spaced, gpui::Styled::pt_2)
        .child(head(section, marked, fit, handle, cx))
}

fn head(
    section: &SectionView,
    marked: bool,
    fit: HeadFit,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let id = &section.id;
    let muted = cx.theme().muted_foreground;
    let part = |name: &str, text: &str| note(&format!("{id}-{name}"), Role::Label, text);
    let quiet = |name: &str, text: &str| part(name, text).text_color(muted);
    let spare = |name: &str, text: Option<&str>, shown: bool| {
        text.filter(|_| shown)
            .map(|text| quiet(name, text).flex_1().min_w_0().truncate())
    };
    let glyph = if section.expanded { "▾" } else { "▸" };
    let toggle = Intent::Board(BoardIntent::ToggleSection {
        section: section.key,
    });
    let subtitle = spare("subtitle", section.subtitle.as_deref(), fit.extras);
    let goal = spare("goal", section.goal.as_deref(), fit.goal);
    let spacer = (subtitle.is_none() && goal.is_none()).then(|| div().flex_1());
    let counts = section.counts.iter().map(|held| {
        if fit.extras {
            category(id, held, cx).into_any_element()
        } else {
            hidden_category(id, held)
        }
    });
    let label = if marked {
        &section.marked_label
    } else {
        &section.label
    };
    header(id, label, section.expanded)
        .on_click(send(handle, toggle))
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .child(div().flex_none().w(px(GLYPH_WIDTH)).child(glyph))
        .child(
            part("name", &section.name)
                .min_w(px(NAME_MIN))
                .flex_shrink(LEADING_SHRINK)
                .truncate()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .children(
            section
                .state
                .as_deref()
                .map(|state| chip(&format!("{id}-state"), state, cx).flex_none()),
        )
        .children(
            section
                .dates
                .as_deref()
                .map(|dates| quiet("dates", dates).min_w_0().truncate()),
        )
        .children(subtitle)
        .children(goal)
        .children(spacer)
        .children(counts)
        .child(
            tally(
                &format!("{id}-count"),
                &section.count_text,
                section.count_quiet,
            )
            .text_color(muted)
            .flex_none()
            .whitespace_nowrap(),
        )
}

fn category_slug(category: Category) -> &'static str {
    match category {
        Category::ToDo | Category::Unknown => "todo",
        Category::InProgress => "progress",
        Category::Done => "done",
    }
}

fn hidden_category(section: &str, held: &CategoryCount) -> AnyElement {
    let id = format!("{section}-count-{}", category_slug(held.category));
    region(&id, &held.count, Role::Label)
        .w(px(1.))
        .h(px(1.))
        .flex_none()
        .into_any_element()
}

fn category(section: &str, held: &CategoryCount, cx: &App) -> impl IntoElement {
    let slug = category_slug(held.category);
    h_flex()
        .flex_none()
        .gap_1()
        .items_center()
        .child(category_icon(
            &format!("{section}-icon-{slug}"),
            held.category,
            cx,
        ))
        .child(note(
            &format!("{section}-count-{slug}"),
            Role::Label,
            &held.count,
        ))
}

fn section_end(end: &ListEndView, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    div()
        .pl_8()
        .py_1()
        .child(list_end::render(end, handle, cx))
        .into_any_element()
}

fn section_line(id: &str, text: &str, cx: &App) -> AnyElement {
    quiet_line(id, text, cx).pl_8().py_1().into_any_element()
}

fn list_line(id: &str, text: &str, cx: &App) -> AnyElement {
    quiet_line(id, text, cx).px_2().py_1().into_any_element()
}

fn footer(project: &str, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    h_flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap_2()
        .px_2()
        .pt_3()
        .child(
            note("backlog-note", Role::Label, copy::JIRA_SPRINTS_NOTE)
                .text_sm()
                .text_color(cx.theme().muted_foreground),
        )
        .child(browser_button(BROWSER_ID, project, handle))
        .into_any_element()
}

fn skeleton(cx: &App) -> impl IntoElement {
    let muted = cx.theme().muted;
    let bar =
        move |width: f32, height: f32| div().w(px(width)).h(px(height)).rounded_sm().bg(muted);
    let section = move || {
        v_flex()
            .gap_2()
            .child(bar(220., 14.))
            .children((0..SKELETON_ROWS).map(|_| bar(0., 28.).w_full()))
    };
    region("backlog-skeleton", copy::BACKLOG_LOADING, Role::Status)
        .flex()
        .flex_col()
        .gap_4()
        .overflow_hidden()
        .children((0..SKELETON_SECTIONS).map(|_| section()))
}
