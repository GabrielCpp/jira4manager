use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, FocusHandle, FontWeight, InteractiveElement as _, IntoElement, ListState,
    ParentElement as _, Pixels, Role, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{
    BacklogContent, BacklogView, BoardIntent, Category, CategoryCount, KanbanBacklogView, MainView,
    RowView, SectionView,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::board_bar::{self, BarControls};
use crate::views::body_walk::Spot;
use crate::views::detail_pane::browser_button;
use crate::views::drawn_page::DrawnPage;
use crate::views::issue_filters::no_match_line;
use crate::views::issue_groups::{
    AGE_WIDTH, ChipOrder, RowControls, SPELLED_AGE_WIDTH, category_icon, chip_owner, issue_row,
};
use crate::views::list_states::{self, Area, Failure};
use crate::views::send;
use crate::views::value_pills::{LabelPress, Pending};
use crate::views::windowed::{self, Items};
use crate::widgets::{chip, header, note, quiet_line, region};

pub const REGION_ID: &str = "backlog";
const SECTIONS_ID: &str = "backlog-sections";
const ROWS_ID: &str = "backlog-rows";
const BROWSER_ID: &str = "backlog-open-in-browser";
const ROW_PREFIX: &str = "backlog-row-";
const ROW_HINT: Pixels = px(32.);
const GLYPH_WIDTH: f32 = 14.;
const UNDER_NAME: f32 = 22.;
const SKELETON_SECTIONS: usize = 3;
const SKELETON_ROWS: usize = 3;

#[derive(Clone, Copy)]
enum Slot {
    Head(usize),
    Row(usize, usize),
    Empty(usize),
    Cap(usize),
    SectionNoMatch(usize),
    Footer,
    Line,
    NoMatch,
    Capped,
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
            Self::Empty(_) | Self::Cap(_) | Self::Line | Self::Capped => None,
        }
    }

    fn holds(self, content: &BacklogContent, control: &str) -> bool {
        match self {
            Self::Head(at) => section(content, at).is_some_and(|section| section.id == control),
            Self::Row(at, row) => control
                .strip_prefix(ROW_PREFIX)
                .zip(row_of(content, at, row))
                .is_some_and(|(rest, row)| chip_owner(rest) == row.key.as_str()),
            Self::SectionNoMatch(at) => section(content, at).is_some_and(|section| {
                control.strip_prefix(&section.id) == Some("-no-match-clear")
            }),
            Self::NoMatch => control == "backlog-no-match-clear",
            Self::Footer => control == BROWSER_ID,
            Self::Empty(_) | Self::Cap(_) | Self::Line | Self::Capped => false,
        }
    }
}

fn section(content: &BacklogContent, at: usize) -> Option<&SectionView> {
    match content {
        BacklogContent::Sections(sections) => sections.get(at),
        BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Kanban(_) => None,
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
        slots.extend(section.capped.then_some(Slot::Cap(at)));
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
        .chain(held.capped.then_some(Slot::Capped))
        .collect()
}

#[derive(Default)]
pub struct BacklogScroll {
    items: Items,
    page: DrawnPage,
    revealed: Option<(String, usize)>,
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
        if let Some(backlog) = backlog {
            let content = &backlog.content;
            let keys = slots(content).into_iter().map(|slot| slot.key(content));
            self.items.sync(keys.collect(), ROW_HINT, cx);
        }
    }

    #[must_use]
    pub fn rows(&self) -> ListState {
        self.items.rows.clone()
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
    pub compact_rows: bool,
}

pub fn render(
    backlog: &BacklogView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let _scope = a11y::enter("backlog");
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
    let bar = backlog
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
            };
            let area = div().id("backlog-failure").flex().flex_col().items_center();
            list_states::failure(area, failed, handle, cx).into_any_element()
        }
        BacklogContent::Sections(_) => list(SECTIONS_ID, backlog, controls, handle),
        BacklogContent::Kanban(held) => match &held.empty {
            Some(line) => quiet_line("backlog-empty", line, cx)
                .p_2()
                .into_any_element(),
            None => list(ROWS_ID, backlog, controls, handle),
        },
    }
}

struct Drawing {
    content: BacklogContent,
    slots: Vec<Slot>,
    project: String,
    compact: bool,
    press: LabelPress,
    pending: Pending,
    handle: Rc<CoreHandle>,
}

impl Drawing {
    fn item(&self, at: usize, cx: &App) -> Option<AnyElement> {
        let content = &self.content;
        let handle = &self.handle;
        match self.slots[at] {
            Slot::Head(at) => section(content, at)
                .map(|held| spaced_head(held, at > 0, handle, cx).into_any_element()),
            Slot::Row(at, row) => row_of(content, at, row).map(|row| self.line_of(row, cx)),
            Slot::Empty(at) => section(content, at).and_then(|held| {
                let line = held.empty.as_deref()?;
                Some(section_line(&format!("{}-empty", held.id), line, cx))
            }),
            Slot::Cap(at) => section(content, at)
                .map(|held| section_line(&format!("{}-cap", held.id), copy::SECTION_CAPPED, cx)),
            Slot::SectionNoMatch(at) => section(content, at).and_then(|held| {
                let id = format!("{}-no-match", held.id);
                let line = held.no_match.as_deref()?;
                let drawn = no_match_line(&id, line, handle, &self.pending, cx);
                Some(drawn.pl_8().py_1().into_any_element())
            }),
            Slot::Footer => Some(footer(&self.project, handle, cx)),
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
            Slot::Capped => Some(list_line("backlog-cap", copy::KANBAN_BACKLOG_CAPPED, cx)),
        }
    }

    fn line_of(&self, item: &RowView, cx: &App) -> AnyElement {
        let age_width = match self.content {
            BacklogContent::Kanban(_) => SPELLED_AGE_WIDTH,
            BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Sections(_) => {
                AGE_WIDTH
            }
        };
        let controls = RowControls {
            id: format!("{ROW_PREFIX}{}", item.key),
            open: Intent::Board(BoardIntent::OpenRow {
                key: item.key.clone(),
            }),
            epic: |row, epic| Intent::Board(BoardIntent::OpenRowEpic { row, epic }),
            press: &self.press,
            order: ChipOrder::EpicFirst,
            age_width,
        };
        issue_row(item, controls, self.compact, &self.handle, cx)
            .flex_none()
            .into_any_element()
    }
}

fn list(
    id: &str,
    backlog: &BacklogView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
) -> AnyElement {
    let drawing = Drawing {
        slots: slots(&backlog.content),
        content: backlog.content.clone(),
        project: backlog.project_key.clone(),
        compact: controls.compact_rows,
        press: Rc::clone(controls.bar.pills.label_press),
        pending: Rc::clone(controls.bar.pills.pending),
        handle: Rc::clone(handle),
    };
    let holders = controls.scroll.items.holders();
    let body = controls.focus.clone();
    let rows = gpui::list(controls.scroll.rows(), move |at, _, cx| {
        let _scope = a11y::enter("backlog");
        let holder = holders.get(at).and_then(Option::as_ref);
        windowed::item(holder, &body, || drawing.item(at, cx))
    })
    .size_full();
    region(id, copy::BACKLOG, Role::List)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(rows)
        .into_any_element()
}

fn spaced_head(section: &SectionView, spaced: bool, handle: &Rc<CoreHandle>, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .when(spaced, gpui::Styled::pt_2)
        .child(head(section, handle, cx))
}

fn head(section: &SectionView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let id = &section.id;
    let muted = cx.theme().muted_foreground;
    let part = |name: &str, text: &str| note(&format!("{id}-{name}"), Role::Label, text);
    let quiet = |name: &str, text: &str| part(name, text).text_color(muted);
    let spare = |name: &str, text: Option<&str>| {
        text.map(|text| quiet(name, text).flex_1().min_w_0().truncate())
    };
    let glyph = if section.expanded { "▾" } else { "▸" };
    let toggle = Intent::Board(BoardIntent::ToggleSection {
        section: section.key,
    });
    let title = h_flex()
        .gap_2()
        .items_center()
        .child(div().flex_none().w(px(GLYPH_WIDTH)).child(glyph))
        .child(
            part("name", &section.name)
                .min_w_0()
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
                .map(|dates| quiet("dates", dates).flex_none()),
        );
    let tally = h_flex()
        .flex_none()
        .ml_auto()
        .gap_2()
        .items_center()
        .children(section.counts.iter().map(|held| category(id, held, cx)))
        .child(quiet("count", &section.count_text));
    let facts = h_flex()
        .gap_2()
        .items_center()
        .pl(px(UNDER_NAME))
        .children(spare("subtitle", section.subtitle.as_deref()))
        .children(spare("goal", section.goal.as_deref()))
        .child(tally);
    header(id, &section.label, section.expanded)
        .on_click(send(handle, toggle))
        .flex()
        .flex_none()
        .flex_col()
        .px_2()
        .py_1()
        .child(title)
        .child(facts)
}

fn category(section: &str, held: &CategoryCount, cx: &App) -> impl IntoElement {
    let slug = match held.category {
        Category::ToDo | Category::Unknown => "todo",
        Category::InProgress => "progress",
        Category::Done => "done",
    };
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
