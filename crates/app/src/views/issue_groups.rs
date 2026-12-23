use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{
    Category, EpicChip, GroupHead, ListEndView, ListId, MoveControl, RowView,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::layout::RowFit;
use crate::views::send;
use crate::views::undrawn::UndrawnNode;
use crate::views::value_pills::{LabelPress, own_press};
use crate::widget::{
    self, LABEL_MAX, Row, avatar, button, chip_button, header, note, quiet_text, region, row,
    saving_mark, silent_saving_mark, tick_glyph, tip,
};
use crate::{a11y, strings};

const EPIC_CHIP_MAX: f32 = 240.;
const KEY_WIDTH: f32 = 90.;
const STATUS_MAX: f32 = 110.;
const LABEL_CHIP_HEIGHT: f32 = 22.;
const SUMMARY_FLOOR: f32 = 60.;
pub const AGE_WIDTH: f32 = 36.;
pub const SPELLED_AGE_WIDTH: f32 = 56.;
const MOVE_WIDTH: f32 = 76.;
const MOVE_BOARD_WIDTH: f32 = 104.;
const MOVE_HEIGHT: f32 = 22.;
const CHECK_WIDTH: f32 = 24.;

#[derive(Clone, Copy)]
pub enum ChipFit {
    Whole,
    Shrinks,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChipOrder {
    LabelsFirst,
    EpicFirst,
}

pub struct RowControls<'a> {
    pub id: String,
    pub open: Intent,
    pub epic: fn(String, String) -> Intent,
    pub press: Option<&'a LabelPress>,
    pub order: ChipOrder,
    pub age_width: f32,
    pub move_to: Option<Intent>,
    pub select: Option<RowSelect>,
    pub to_board: bool,
}

#[derive(Clone)]
pub struct RowSelect {
    pub toggle: Intent,
    pub range: Intent,
}

#[derive(Clone)]
pub enum Entry<R = RowView> {
    Header { head: GroupHead, spaced: bool },
    Row(R),
}

impl<R> Entry<R> {
    #[must_use]
    pub fn head_id(&self) -> Option<&str> {
        match self {
            Self::Header { head, .. } => Some(&head.id),
            Self::Row(_) => None,
        }
    }

    pub fn control_id(&self, row: impl Fn(&R) -> String) -> String {
        match self {
            Self::Header { head, .. } => head.id.clone(),
            Self::Row(item) => row(item),
        }
    }

    pub fn node(&self, row: impl Fn(&R) -> UndrawnNode) -> UndrawnNode {
        match self {
            Self::Header { head, .. } => UndrawnNode {
                role: Role::Label,
                id: head.id.clone(),
                label: header_label(head),
                description: None,
                selected: None,
            },
            Self::Row(item) => row(item),
        }
    }
}

pub struct Wrap<E, R> {
    pub group: fn(Box<Entry<R>>) -> E,
    pub end: fn(ListEndView) -> E,
}

pub fn with_ends<'a, R: Clone + 'a, E>(
    before: impl IntoIterator<Item = E>,
    groups: impl IntoIterator<Item = (ListId, &'a GroupHead, &'a [R])>,
    (open, done): (ListId, ListId),
    ends: &[ListEndView],
    wrap: &Wrap<E, R>,
) -> Vec<E> {
    let end_of = |list: ListId| {
        ends.iter()
            .find(|end| end.list == list)
            .map(|end| (wrap.end)(end.clone()))
    };
    let mut out: Vec<E> = before.into_iter().collect();
    let mut open_end = end_of(open);
    for (at, (list, head, rows)) in groups.into_iter().enumerate() {
        if list == done {
            out.extend(open_end.take());
        }
        out.push((wrap.group)(Box::new(Entry::Header {
            head: head.clone(),
            spaced: at > 0,
        })));
        out.extend(
            rows.iter()
                .cloned()
                .map(|row| (wrap.group)(Box::new(Entry::Row(row)))),
        );
    }
    out.extend(open_end);
    out.extend(end_of(done));
    out
}

pub fn render(entry: &Entry, handle: &Rc<CoreHandle>, fit: RowFit, cx: &App) -> AnyElement {
    match entry {
        Entry::Header { head, spaced } => spaced_header(head, *spaced, "issues", handle, cx),
        Entry::Row(item) => render_row(item, handle, fit, cx).into_any_element(),
    }
}

pub fn spaced_header(
    head: &GroupHead,
    spaced: bool,
    prefix: &str,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    div()
        .when(spaced, gpui::Styled::pt_2)
        .child(render_header(head, prefix, handle, cx))
        .into_any_element()
}

pub(crate) fn header_label(head: &GroupHead) -> String {
    let state = if head.expanded {
        strings::EXPANDED
    } else {
        strings::COLLAPSED
    };
    format!("{}, {}, {state}", head.name, head.count_label)
}

fn render_header(
    head: &GroupHead,
    prefix: &str,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let (glyph, state) = if head.expanded {
        ("▾", strings::EXPANDED)
    } else {
        ("▸", strings::COLLAPSED)
    };
    let row = header(&head.id, &header_label(head), head.expanded);
    a11y::update(&head.id, |node| node.pending = head.busy);
    row.on_click(send(
        handle,
        Intent::ToggleGroup {
            id: head.id.clone(),
        },
    ))
    .px_2()
    .py_1()
    .child(
        h_flex()
            .gap_2()
            .items_center()
            .child(
                region(&format!("{}-chevron", head.id), state, Role::Status)
                    .w(px(14.))
                    .child(glyph),
            )
            .child(category_icon(
                &format!("{}-icon", head.id),
                head.category,
                cx,
            ))
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(head.name.clone()),
            )
            .child(
                note(
                    &format!("{prefix}-group-count-{}", head.id),
                    Role::Label,
                    &head.count_text,
                )
                .text_color(cx.theme().muted_foreground),
            ),
    )
}

#[must_use]
pub fn chip_owner(control: &str) -> &str {
    control
        .strip_suffix("-epic")
        .or_else(|| control.strip_suffix("-move"))
        .or_else(|| control.strip_suffix("-select"))
        .or_else(|| control.rsplit_once("-label-").map(|(owner, _)| owner))
        .unwrap_or(control)
}

pub fn category_dot(category: Category, cx: &App) -> Div {
    let theme = cx.theme();
    let color = match category {
        Category::ToDo | Category::Unknown => theme.muted_foreground,
        Category::InProgress => theme.warning,
        Category::Done => theme.primary,
    };
    div()
        .w(px(8.))
        .h(px(8.))
        .flex_none()
        .rounded_full()
        .bg(color)
}

pub fn category_icon(id: &str, category: Category, cx: &App) -> Stateful<Div> {
    let label = copy::category_label(category);
    let theme = cx.theme();
    let base = region(id, label, Role::Status)
        .w(px(18.))
        .h(px(18.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center();
    match category {
        Category::InProgress => base.text_color(theme.foreground).child("◐"),
        Category::ToDo => base.text_color(theme.foreground).child("○"),
        Category::Unknown => base.text_color(theme.muted_foreground).child("◌"),
        Category::Done => base
            .rounded_full()
            .bg(theme.muted_foreground)
            .text_color(theme.background)
            .text_xs()
            .child("✓"),
    }
}

fn chip(id: &str, text: &str, cx: &App) -> Stateful<Div> {
    widget::chip(id, text, cx).on_click(|_, _, cx| cx.stop_propagation())
}

pub fn epic_chip(
    row_id: &str,
    epic: &EpicChip,
    shown_key: Option<&str>,
    fit: ChipFit,
    intent: Intent,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let id = format!("{row_id}-epic");
    if !epic.opens {
        let text = shown_key.map(|key| copy::epic_chip_text(key, &epic.summary));
        let label = chip(&id, text.as_deref().unwrap_or(&epic.summary), cx)
            .max_w(px(EPIC_CHIP_MAX))
            .truncate();
        return tip(&id, label, &epic.key).into_any_element();
    }
    let button = chip_button(
        &id,
        &copy::open_epic_label(&epic.key),
        &copy::epic_chip_text(&epic.key, &epic.summary),
        shown_key,
        &epic.summary,
        cx,
    )
    .on_click(alone(handle, intent))
    .max_w(px(EPIC_CHIP_MAX));
    match fit {
        ChipFit::Whole => button.flex_none(),
        ChipFit::Shrinks => button.min_w_0(),
    }
    .into_any_element()
}

fn alone(handle: &Rc<CoreHandle>, intent: Intent) -> impl Fn(&mut Window, &mut App) + 'static {
    let sent = send(handle, intent);
    move |window, app| {
        app.stop_propagation();
        sent(window, app);
    }
}

pub(crate) fn label_chip(id: &str, text: &str, handle: &Rc<CoreHandle>, press: &LabelPress) -> Div {
    let name = format!("{} {text}", strings::FILTER_BY_LABEL);
    let intent = Intent::TickLabel {
        label: text.to_owned(),
    };
    div()
        .debug_selector(|| id.to_owned())
        .capture_any_mouse_down(own_press(press))
        .child(
            button(id, &name)
                .clipped(text, LABEL_MAX)
                .height(LABEL_CHIP_HEIGHT)
                .ghost()
                .on_click(alone(handle, intent)),
        )
}

fn attribute(id: &str, text: Option<&str>, width: f32, color: gpui::Hsla) -> gpui::AnyElement {
    match text {
        Some(text) => note(id, Role::Label, text)
            .flex_none()
            .w(px(width))
            .truncate()
            .text_color(color)
            .into_any_element(),
        None => div().flex_none().w(px(width)).into_any_element(),
    }
}

fn label_cells(
    meta: Div,
    item: &RowView,
    id: &str,
    press: Option<&LabelPress>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let named = item
        .labels
        .iter()
        .enumerate()
        .map(|(at, text)| (format!("{id}-label-{at}"), text));
    meta.children(named.map(|(id, text)| match press {
        Some(press) => label_chip(&id, text, handle, press).into_any_element(),
        None => widget::label_tag(&id, text, cx).into_any_element(),
    }))
    .children(
        item.more_labels
            .as_deref()
            .map(|more| widget::chip(&format!("{id}-more-labels"), more, cx)),
    )
}

fn render_row(item: &RowView, handle: &Rc<CoreHandle>, fit: RowFit, cx: &App) -> impl IntoElement {
    let controls = RowControls {
        id: format!("issue-{}", item.key),
        open: Intent::SelectIssue {
            key: item.key.clone(),
        },
        epic: |row, epic| Intent::OpenRowEpic { row, epic },
        press: None,
        order: ChipOrder::LabelsFirst,
        age_width: AGE_WIDTH,
        move_to: None,
        select: None,
        to_board: false,
    };
    issue_row(item, controls, fit, handle, cx)
}

#[must_use]
pub fn row_label(item: &RowView, saving: bool) -> String {
    let label = format!("{} {} {}", item.key, item.summary, item.status);
    if saving {
        copy::saving_label(&label)
    } else {
        label
    }
}

pub fn issue_row(
    item: &RowView,
    controls: RowControls,
    fit: RowFit,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Row {
    let quiet = quiet_text(item.selected, cx);
    let id = controls.id.clone();
    let label = row_label(item, item.saving && controls.move_to.is_some());
    let selects = controls.select.is_some();
    let meta = meta_cells(item, &controls, &id, fit, handle, cx);
    let base = row(&id, &label)
        .selected(item.selected)
        .on_click(open_or_pick(handle, controls.open, controls.select.clone()));
    let check = controls
        .select
        .map(|select| check_cell(&id, item, select, handle));
    let to_board = controls.to_board;
    let move_to = controls
        .move_to
        .map(|intent| move_cell(&id, item, intent, to_board, handle));
    let base = if selects {
        base.pl_2()
    } else if fit.core() {
        base.pl_3()
    } else {
        base.pl_8()
    };
    let age = fit.time.then(|| {
        note(&format!("{id}-age"), Role::Label, &item.age)
            .flex_none()
            .min_w(px(controls.age_width))
            .whitespace_nowrap()
            .text_color(quiet)
            .text_xs()
    });
    let cells = if fit.core() {
        h_flex().gap_2()
    } else {
        h_flex().gap_3()
    };
    let mut line = base.pr_2().py_1().child(
        cells
            .items_center()
            .children(check)
            .when(fit.kind, |cells| {
                cells.child(attribute(
                    &format!("{id}-priority"),
                    item.priority.as_deref(),
                    64.,
                    quiet,
                ))
            })
            .child(
                div()
                    .flex_none()
                    .w(px(KEY_WIDTH))
                    .whitespace_nowrap()
                    .child(item.key.clone()),
            )
            .child(status_cell(&id, &item.status, fit, quiet))
            .when(fit.kind, |cells| {
                cells.child(attribute(
                    &format!("{id}-type"),
                    item.issue_type.as_deref(),
                    70.,
                    quiet,
                ))
            })
            .child(summary_cell(&id, &item.summary))
            .children(meta)
            .child(div().flex_none().child(avatar(
                &format!("{id}-assignee"),
                item.assignee.as_deref(),
                copy::UNASSIGNED,
                cx,
            )))
            .children(age)
            .children(move_to),
    );
    if item.saving {
        let mark = if item.open_in_pane {
            silent_saving_mark
        } else {
            saving_mark
        };
        line = line.child(mark(&id, quiet));
    }
    line
}

fn status_cell(id: &str, status: &str, fit: RowFit, quiet: gpui::Hsla) -> Div {
    let cell = div()
        .debug_selector({
            let selector = format!("{id}-status");
            move || selector
        })
        .child(status.to_owned());
    fit_status(cell, fit, quiet)
}

pub(crate) fn fit_status<E: gpui::Styled + gpui::prelude::FluentBuilder>(
    cell: E,
    fit: RowFit,
    quiet: gpui::Hsla,
) -> E {
    cell.max_w(px(STATUS_MAX))
        .when_else(fit.core(), gpui::Styled::min_w_0, gpui::Styled::flex_none)
        .truncate()
        .text_color(quiet)
}

pub(crate) fn summary_cell(id: &str, summary: &str) -> Stateful<Div> {
    note(&format!("{id}-summary"), Role::Label, summary)
        .flex_1()
        .min_w(px(SUMMARY_FLOOR))
        .truncate()
}

fn meta_cells(
    item: &RowView,
    controls: &RowControls,
    id: &str,
    fit: RowFit,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Option<Div> {
    let chip_fit = if fit.labels {
        ChipFit::Whole
    } else {
        ChipFit::Shrinks
    };
    let epic = item.epic.as_ref().filter(|_| fit.epic).map(|epic| {
        let intent = (controls.epic)(item.key.clone(), epic.key.clone());
        epic_chip(id, epic, None, chip_fit, intent, handle, cx)
    });
    let labelled = fit.labels && (!item.labels.is_empty() || item.more_labels.is_some());
    if epic.is_none() && !labelled {
        return None;
    }
    let (leading, trailing) = match controls.order {
        ChipOrder::EpicFirst => (epic, None),
        ChipOrder::LabelsFirst => (None, epic),
    };
    let mut meta = h_flex()
        .debug_selector({
            let selector = format!("{id}-meta");
            move || selector
        })
        .min_w_0()
        .overflow_hidden()
        .gap_2()
        .items_center()
        .children(leading);
    if fit.labels {
        meta = label_cells(meta, item, id, controls.press, handle, cx);
    }
    Some(meta.children(trailing))
}

fn open_or_pick(
    handle: &Rc<CoreHandle>,
    open: Intent,
    select: Option<RowSelect>,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let handle = Rc::clone(handle);
    move |window, _| {
        let held = window.modifiers();
        let intent = match &select {
            Some(select) if held.shift => &select.range,
            Some(select) if held.control || held.platform => &select.toggle,
            _ => &open,
        };
        handle.send(intent.clone());
    }
}

fn check_cell(row_id: &str, item: &RowView, select: RowSelect, handle: &Rc<CoreHandle>) -> Div {
    let cell = div().flex_none().w(px(CHECK_WIDTH));
    let Some(checked) = item.checkbox else {
        return cell;
    };
    let handle = Rc::clone(handle);
    let pressed = button(&format!("{row_id}-select"), &copy::select_label(&item.key))
        .role(Role::CheckBox)
        .body(div().flex().justify_center().child(tick_glyph(checked)))
        .toggled(checked)
        .on_tick(move |ranged, _, _| {
            let intent = if ranged {
                &select.range
            } else {
                &select.toggle
            };
            handle.send(intent.clone());
        });
    cell.child(pressed)
}

fn move_cell(
    row_id: &str,
    item: &RowView,
    intent: Intent,
    to_board: bool,
    handle: &Rc<CoreHandle>,
) -> Div {
    let width = if to_board {
        MOVE_BOARD_WIDTH
    } else {
        MOVE_WIDTH
    };
    let cell = div().flex_none().w(px(width));
    if item.move_to == MoveControl::Hidden {
        return cell;
    }
    let (label, text) = if to_board {
        (copy::move_row_to_board(&item.key), copy::MOVE_TO_BOARD)
    } else {
        (copy::move_to_label(&item.key), copy::MOVE_TO)
    };
    let pressed = button(&format!("{row_id}-move"), &label)
        .text(text)
        .height(MOVE_HEIGHT)
        .disabled(item.move_to == MoveControl::Saving)
        .on_click(alone(handle, intent));
    cell.child(pressed)
}
