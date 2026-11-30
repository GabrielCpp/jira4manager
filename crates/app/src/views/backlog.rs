use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, ScrollHandle, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{
    BacklogContent, BacklogView, BoardIntent, Category, CategoryCount, KanbanBacklogView, MainView,
    RowView, SectionView,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::detail_pane::browser_button;
use crate::views::drawn_page::DrawnPage;
use crate::views::issue_groups::{
    AGE_WIDTH, LabelChips, RowControls, SPELLED_AGE_WIDTH, category_icon, issue_row,
};
use crate::views::list_states::{self, Area, Failure};
use crate::views::send;
use crate::widgets::{chip, header, note, quiet_line, region};

pub const REGION_ID: &str = "backlog";
const SECTIONS_ID: &str = "backlog-sections";
const ROWS_ID: &str = "backlog-rows";
const BROWSER_ID: &str = "backlog-open-in-browser";
const ROW_PREFIX: &str = "backlog-row-";
const GLYPH_WIDTH: f32 = 14.;
const UNDER_NAME: f32 = 22.;
const SKELETON_SECTIONS: usize = 3;
const SKELETON_ROWS: usize = 3;

enum Item<'a> {
    Head {
        section: &'a SectionView,
        spaced: bool,
    },
    Row(&'a RowView),
    Empty {
        section: &'a SectionView,
        line: &'a str,
    },
    Cap(&'a SectionView),
    Footer,
    Line(&'a str),
    Capped,
}

impl Item<'_> {
    fn holds(&self, control: &str) -> bool {
        match self {
            Self::Head { section, .. } => section.id == control,
            Self::Row(row) => control
                .strip_prefix(ROW_PREFIX)
                .is_some_and(|rest| rest.strip_suffix("-epic").unwrap_or(rest) == row.key.as_str()),
            Self::Footer => control == BROWSER_ID,
            Self::Empty { .. } | Self::Cap(_) | Self::Line(_) | Self::Capped => false,
        }
    }
}

fn items(sections: &[SectionView]) -> Vec<Item<'_>> {
    let mut items = Vec::new();
    for (at, section) in sections.iter().enumerate() {
        items.push(Item::Head {
            section,
            spaced: at > 0,
        });
        items.extend(section.rows.iter().map(Item::Row));
        if let Some(line) = &section.empty {
            items.push(Item::Empty { section, line });
        }
        if section.capped {
            items.push(Item::Cap(section));
        }
    }
    items.push(Item::Footer);
    items
}

fn kanban_items(held: &KanbanBacklogView) -> Vec<Item<'_>> {
    held.line
        .as_deref()
        .map(Item::Line)
        .into_iter()
        .chain(held.rows.iter().map(Item::Row))
        .chain(held.capped.then_some(Item::Capped))
        .collect()
}

#[derive(Default)]
pub struct BacklogScroll {
    list: ScrollHandle,
    page: DrawnPage,
    revealed: Option<(String, usize)>,
}

impl BacklogScroll {
    pub fn apply(&mut self, after: Option<&MainView>) {
        let backlog = after.and_then(|main| main.backlog.as_ref());
        if let Some(page) = self.page.turned_to(backlog) {
            *self = Self {
                page,
                ..Self::default()
            };
        }
    }

    pub fn reveal(&mut self, backlog: &BacklogView, focused: Option<String>) -> bool {
        let found = focused.and_then(|control| {
            let drawn = match &backlog.content {
                BacklogContent::Sections(sections) => items(sections),
                BacklogContent::Kanban(held) => kanban_items(held),
                BacklogContent::Loading | BacklogContent::Failed(_) => return None,
            };
            let at = drawn.iter().position(|item| item.holds(&control))?;
            Some((control, at))
        });
        if found == self.revealed {
            return false;
        }
        self.revealed = found;
        let Some((_, at)) = &self.revealed else {
            return false;
        };
        self.list.scroll_to_item(*at);
        true
    }
}

pub struct Controls<'a> {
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
    list_states::area(area, content, handle, cx)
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
        BacklogContent::Sections(sections) => {
            let drawn = items(sections);
            list(SECTIONS_ID, drawn, backlog, controls, handle, cx)
        }
        BacklogContent::Kanban(held) => match &held.empty {
            Some(line) => quiet_line("backlog-empty", line, cx)
                .p_2()
                .into_any_element(),
            None => list(ROWS_ID, kanban_items(held), backlog, controls, handle, cx),
        },
    }
}

fn list(
    id: &str,
    drawn: Vec<Item<'_>>,
    backlog: &BacklogView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let age_width = match backlog.content {
        BacklogContent::Kanban(_) => SPELLED_AGE_WIDTH,
        BacklogContent::Loading | BacklogContent::Failed(_) | BacklogContent::Sections(_) => {
            AGE_WIDTH
        }
    };
    region(id, copy::BACKLOG, Role::List)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&controls.scroll.list)
        .children(drawn.into_iter().map(|item| match item {
            Item::Head { section, spaced } => head(section, spaced, handle, cx).into_any_element(),
            Item::Row(row) => line_of(row, controls.compact_rows, age_width, handle, cx),
            Item::Empty { section, line } => {
                section_line(&format!("{}-empty", section.id), line, cx)
            }
            Item::Cap(section) => {
                section_line(&format!("{}-cap", section.id), copy::SECTION_CAPPED, cx)
            }
            Item::Footer => footer(&backlog.project_key, handle, cx),
            Item::Line(line) => list_line("backlog-kanban-line", line, cx),
            Item::Capped => list_line("backlog-cap", copy::KANBAN_BACKLOG_CAPPED, cx),
        }))
        .into_any_element()
}

fn head(
    section: &SectionView,
    spaced: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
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
        .when(spaced, gpui::Styled::mt_2)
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

fn line_of(
    item: &RowView,
    compact: bool,
    age_width: f32,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let controls = RowControls {
        id: format!("{ROW_PREFIX}{}", item.key),
        open: Intent::Board(BoardIntent::OpenRow {
            key: item.key.clone(),
        }),
        epic: |row, epic| Intent::Board(BoardIntent::OpenRowEpic { row, epic }),
        labels: LabelChips::Plain,
        age_width,
    };
    issue_row(item, controls, compact, handle, cx)
        .flex_none()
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
