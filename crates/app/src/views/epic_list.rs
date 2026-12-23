use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, FocusHandle, Hsla, InteractiveElement as _, IntoElement, ListState,
    ParentElement as _, Role, Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, Icon, h_flex, v_flex};
use j4m_core::snapshot::{
    EpicRowView, EpicsContent, EpicsView, ListEndView, ListId, ListKind, NewEpic,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::issue_groups::{self, Entry as GroupEntry, Wrap, category_icon};
use crate::views::layout::RowFit;
use crate::views::list_states::{self, centered, glyph, placeholders, retry_button};
use crate::views::progress_bar::Look;
use crate::views::undrawn::{self, UndrawnNode};
use crate::views::windowed;
use crate::views::{PLUS_ICON, issues_toolbar, list_end, progress_bar, send};
use crate::widget::{
    Btn, avatar, button, focus_ring, note, quiet_text, ring_color, row, saving_mark, select, tally,
};
use crate::{a11y, strings};

const COUNT_WIDTH: f32 = 90.;
const AGE_WIDTH: f32 = 58.;
const FULL_PROGRESS_WIDTH: f32 = COUNT_WIDTH + 8. + 72.;
const DIMMED_GRAPHIC: f32 = 0.6;

const SHORT_BAR_WIDTH: f32 = 90.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RowLook {
    fit: RowFit,
    narrow: bool,
}

#[derive(Clone)]
enum Entry {
    Group(Box<GroupEntry<EpicRowView>>),
    End(Box<ListEndView>),
}

fn entries(content: &EpicsContent) -> Vec<Entry> {
    let EpicsContent::Groups { groups, ends, .. } = content else {
        return Vec::new();
    };
    issue_groups::with_ends(
        None,
        groups
            .iter()
            .map(|group| (group.list, &group.head, group.rows.as_slice())),
        (ListId::Epics(ListKind::Open), ListId::Epics(ListKind::Done)),
        ends,
        &Wrap {
            group: Entry::Group,
            end: |end| Entry::End(Box::new(end)),
        },
    )
}

#[must_use]
pub fn entry_count(epics: &EpicsView) -> usize {
    entries(&epics.content).len()
}

#[must_use]
pub fn selected(epics: &EpicsView) -> Option<(String, usize)> {
    entries(&epics.content)
        .iter()
        .enumerate()
        .find_map(|(at, entry)| match entry {
            Entry::Group(entry) => match entry.as_ref() {
                GroupEntry::Row(row) if row.selected => Some((row.key.clone(), at)),
                _ => None,
            },
            Entry::End(_) => None,
        })
}

#[must_use]
pub fn row_index(epics: &EpicsView, key: &str) -> Option<usize> {
    entries(&epics.content).iter().position(|entry| {
        matches!(
            entry,
            Entry::Group(entry) if matches!(entry.as_ref(), GroupEntry::Row(row) if row.key == key)
        )
    })
}

#[must_use]
pub fn head_index(epics: &EpicsView, id: &str) -> Option<usize> {
    entries(&epics.content)
        .iter()
        .position(|entry| matches!(entry, Entry::Group(entry) if entry.head_id() == Some(id)))
}

#[must_use]
pub fn end_index(epics: &EpicsView, id: &str) -> Option<usize> {
    entries(&epics.content)
        .iter()
        .position(|entry| matches!(entry, Entry::End(end) if list_end::more_id(end.list) == id))
}

#[must_use]
pub fn entry_id(epics: &EpicsView, at: usize) -> Option<String> {
    match entries(&epics.content).get(at)? {
        Entry::Group(entry) => Some(entry.control_id(|row| row_id(&row.key))),
        Entry::End(end) => Some(list_end::more_id(end.list)),
    }
}

#[must_use]
pub fn index_of(epics: &EpicsView, id: &str) -> Option<usize> {
    head_index(epics, id)
        .or_else(|| end_index(epics, id))
        .or_else(|| row_index(epics, id.strip_prefix("epic-")?))
}

#[must_use]
pub fn row_id(key: &str) -> String {
    format!("epic-{key}")
}

fn render_entry(entry: &Entry, look: RowLook, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    match entry {
        Entry::Group(entry) => match entry.as_ref() {
            GroupEntry::Header { head, spaced } => {
                issue_groups::spaced_header(head, *spaced, "epics", handle, cx)
            }
            GroupEntry::Row(item) => render_row(item, look, handle, cx).into_any_element(),
        },
        Entry::End(end) => list_end::render(end, handle, cx),
    }
}

fn row_label(item: &EpicRowView) -> String {
    format!("{} {} {}", item.key, item.summary, item.status)
}

fn node_of(entry: &Entry) -> Option<UndrawnNode> {
    let Entry::Group(entry) = entry else {
        return None;
    };
    Some(entry.node(|row| UndrawnNode {
        role: Role::ListItem,
        id: row_id(&row.key),
        label: row_label(row),
        description: Some(progress_bar::name_of(&row.progress).0),
        selected: Some(row.selected),
    }))
}

fn key_cell(item: &EpicRowView, id: &str, quiet: Hsla) -> Div {
    div()
        .w(px(90.))
        .flex_none()
        .child(item.key.clone())
        .when(item.dimmed, |key| {
            let selector = format!("{id}-dimmed");
            key.text_color(quiet).debug_selector(move || selector)
        })
}

fn render_row(
    item: &EpicRowView,
    look: RowLook,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let RowLook { fit, narrow } = look;
    let quiet = quiet_text(item.selected, cx);
    let id = row_id(&item.key);
    let label = row_label(item);
    let key = key_cell(item, &id, quiet);
    let icon = category_icon(&format!("{id}-icon"), item.category, cx)
        .when(item.dimmed, |icon| icon.opacity(DIMMED_GRAPHIC));
    let status = issue_groups::fit_status(
        note(&format!("{id}-status"), Role::Label, &item.status),
        fit,
        quiet,
    );
    let summary = issue_groups::summary_cell(&id, &item.summary)
        .when(item.dimmed, |summary| summary.text_color(quiet));
    let hidden_bar = (!fit.bar).then(|| progress_bar::named(&id, &item.progress));
    let progress = fit.bar.then(|| {
        let width = if fit.percentage {
            FULL_PROGRESS_WIDTH
        } else {
            SHORT_BAR_WIDTH
        };
        div()
            .w(px(width))
            .flex_none()
            .overflow_hidden()
            .child(progress_bar::render(
                &id,
                &item.progress,
                &Look {
                    selected: item.selected,
                    counted_text: fit.percentage,
                    track_only: false,
                    text: quiet,
                    text_width: fit.percentage.then_some(px(COUNT_WIDTH)),
                },
                cx,
            ))
    });
    let assignee = div().flex_none().child(
        avatar(
            &format!("{id}-assignee"),
            item.assignee.as_deref(),
            copy::UNASSIGNED,
            cx,
        )
        .when(item.dimmed, |assignee| assignee.opacity(DIMMED_GRAPHIC)),
    );
    let age = fit.time.then(|| {
        note(&format!("{id}-age"), Role::Label, &item.age)
            .w(px(AGE_WIDTH))
            .flex_none()
            .text_color(quiet)
            .text_xs()
    });
    let saving = item.saving.then(|| saving_mark(&id, quiet).flex_none());
    let line = if fit.core() {
        h_flex().gap_2()
    } else {
        h_flex().gap_3()
    };
    let body = line
        .items_center()
        .child(key)
        .child(icon)
        .child(status)
        .child(summary)
        .children(progress)
        .children(hidden_bar)
        .child(assignee)
        .children(age)
        .children(saving);
    row(&id, &label)
        .selected(item.selected)
        .on_click(send(
            handle,
            Intent::SelectEpic {
                key: item.key.clone(),
            },
        ))
        .when_else(narrow || fit.core(), gpui::Styled::pl_3, gpui::Styled::pl_8)
        .pr_2()
        .py_1()
        .child(body)
}

fn explained(
    id: &str,
    heading: &str,
    mark: impl IntoElement,
    line: impl IntoElement,
    cx: &App,
) -> Stateful<Div> {
    centered(id, heading)
        .child(mark)
        .child(
            note(&format!("{id}-heading"), Role::Heading, heading)
                .text_color(cx.theme().foreground),
        )
        .child(line)
}

fn explanation_line(id: &str, line: &str, cx: &App) -> Stateful<Div> {
    note(&format!("{id}-line"), Role::Paragraph, line)
        .text_center()
        .text_color(cx.theme().muted_foreground)
}

fn empty_mark(cx: &App) -> Div {
    div()
        .debug_selector(|| "epics-empty-icon".to_owned())
        .child(
            Icon::empty()
                .path(EMPTY_ICON)
                .size(px(28.))
                .text_color(cx.theme().muted_foreground),
        )
}

fn new_epic(id: &str, handle: &Rc<CoreHandle>) -> Btn {
    button(id, copy::NEW_EPIC).on_click(send(
        handle,
        Intent::OpenEpicCreate {
            opener: Some(id.to_owned()),
        },
    ))
}

pub const EMPTY_ICON: &str = "icons/circle-check.svg";

pub fn top_bar_new_epic(state: NewEpic, narrow: bool, handle: &Rc<CoreHandle>) -> Option<Btn> {
    (state != NewEpic::Absent).then(|| {
        let action = new_epic("epics-new-epic", handle)
            .primary()
            .height(28.)
            .disabled(state == NewEpic::Disabled);
        if narrow {
            action.icon_only(PLUS_ICON)
        } else {
            action.mark(PLUS_ICON)
        }
    })
}

fn toolbar(epics: &EpicsView, narrow: bool, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let mut bar =
        h_flex()
            .flex_wrap()
            .gap_3()
            .items_center()
            .child(issues_toolbar::show_done_toggle(
                "epics-show-done",
                &epics.show_done,
                handle,
            ));
    if let Some(count) = &epics.count
        && !narrow
    {
        bar = bar.child(
            tally("epics-count", count, epics.count_quiet)
                .ml_auto()
                .text_xs()
                .text_color(cx.theme().muted_foreground),
        );
    }
    bar
}

pub struct Controls<'a> {
    pub rows: &'a ListState,
    pub list_focus: &'a FocusHandle,
    pub list_focused: bool,
    pub row_fit: RowFit,
    pub narrow: bool,
}

fn progress_banner(line: &str, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    list_states::banner(
        "epics-progress-error",
        &format!("{}. {line}", copy::PROGRESS_UNAVAILABLE),
        retry_button(
            "epics-progress",
            strings::TRY_AGAIN,
            Intent::RetryEpicProgress,
            handle,
        ),
        cx,
    )
    .into_any_element()
}

pub fn render(
    epics: &EpicsView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("epics");
    let toolbar = toolbar(epics, controls.narrow, handle, cx);
    let list_focus = controls.list_focus.clone().tab_index(0).tab_stop(true);
    let windowed = matches!(epics.content, EpicsContent::Groups { .. });
    let mut list = select("epic-list", strings::EPIC_LIST)
        .relative()
        .flex_1()
        .min_h_0()
        .track_focus(&list_focus);
    if !windowed {
        list = list.overflow_y_scroll();
    }
    let stored = list_focus.clone();
    a11y::update("epic-list", |node| node.focus = Some(stored));
    let mut progress_failed = None;
    match &epics.content {
        EpicsContent::Loading => {
            list = list
                .child(note("epics-loading", Role::Status, strings::LOADING_EPICS))
                .child(placeholders(cx));
        }
        EpicsContent::NoType => {
            list = list.child(explained(
                "epics-no-type",
                copy::NO_EPIC_TYPE,
                glyph("∅", cx.theme().muted_foreground),
                explanation_line("epics-no-type", copy::NO_EPIC_TYPE_LINE, cx).px_4(),
                cx,
            ));
        }
        EpicsContent::Empty { heading, ends } => {
            let line = explanation_line("epics-empty", copy::EPICS_EXPLAIN, cx).max_w(px(380.));
            let explanation = explained("epics-empty", heading, empty_mark(cx), line, cx)
                .pt(px(80.))
                .gap(px(10.))
                .when(epics.new_epic == NewEpic::Enabled, |explanation| {
                    explanation.child(
                        new_epic("epics-empty-new-epic", handle)
                            .height(28.)
                            .mark(PLUS_ICON),
                    )
                });
            list = list
                .child(explanation)
                .children(ends.iter().map(|end| list_end::render(end, handle, cx)));
        }
        EpicsContent::Groups {
            progress_failure,
            ends,
            ..
        } => {
            progress_failed = progress_failure.as_deref();
            let all = entries(&epics.content);
            let nodes: Vec<Option<UndrawnNode>> = all.iter().map(node_of).collect();
            let shown = Rc::new(all);
            let handle = Rc::clone(handle);
            let layer_handle = Rc::clone(&handle);
            let look = RowLook {
                fit: controls.row_fit,
                narrow: controls.narrow,
            };
            list = list
                .a11y_synthetic_children(move |tree| undrawn::expose(&nodes, tree))
                .child(
                    gpui::list(controls.rows.clone(), move |at, _, cx| {
                        let _scope = a11y::enter("epics");
                        a11y::item(&windowed::entry_key("epics", at), || {
                            render_entry(&shown[at], look, &handle, cx)
                        })
                    })
                    .size_full(),
                )
                .child(windowed::forget_measured(
                    controls.rows.clone(),
                    |at, _, _| Some(windowed::entry_key("epics", at)),
                ))
                .child(list_end::layer("epics", ends, &layer_handle));
        }
    }
    let banner = progress_failed.map(|line| progress_banner(line, handle, cx));
    let ring = controls.list_focused.then(|| focus_ring(ring_color(cx)));
    v_flex()
        .flex_1()
        .min_h_0()
        .p_3()
        .gap_2()
        .child(toolbar)
        .children(banner)
        .child(
            v_flex()
                .relative()
                .flex_1()
                .min_h_0()
                .child(list)
                .children(ring),
        )
}
