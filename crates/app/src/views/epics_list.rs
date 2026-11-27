use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, FocusHandle, Hsla, InteractiveElement as _, IntoElement, ListState,
    ParentElement as _, Role, Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, Icon, h_flex, v_flex};
use j4m_core::snapshot::{DoneLine, EpicRowView, EpicsContent, EpicsView, NewEpic};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::issue_groups::{self, Entry as GroupEntry, category_icon};
use crate::views::list_states::{
    self, Failure, centered, glyph, loading, placeholders, retry_button,
};
use crate::views::progress_bar::Look;
use crate::views::{PLUS_ICON, issues_toolbar, progress_bar, send};
use crate::widgets::{
    Btn, avatar, button, focus_ring, note, quiet_text, ring_color, row, saving_mark, select,
};
use crate::{a11y, strings};

const COUNT_WIDTH: f32 = 58.;
const AGE_WIDTH: f32 = 58.;
const FULL_PROGRESS_WIDTH: f32 = 160. - (AGE_WIDTH - 36.);
const DIMMED_GRAPHIC: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Density {
    Full,
    Compact,
    Narrow,
}

#[derive(Clone)]
enum Entry {
    Cap,
    Group(Box<GroupEntry<EpicRowView>>),
    Done(DoneLine),
}

fn entries(content: &EpicsContent) -> Vec<Entry> {
    let EpicsContent::Groups {
        groups,
        cap_notice,
        done,
        ..
    } = content
    else {
        return Vec::new();
    };
    issue_groups::listed(
        cap_notice.then_some(Entry::Cap),
        groups
            .iter()
            .map(|group| (&group.head, group.rows.as_slice())),
        Entry::Group,
        (*done != DoneLine::None).then(|| Entry::Done(done.clone())),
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
            _ => None,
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
pub fn row_id(key: &str) -> String {
    format!("epic-{key}")
}

fn done_line(done: &DoneLine, handle: &Rc<CoreHandle>, cx: &App) -> Option<AnyElement> {
    match done {
        DoneLine::None => None,
        DoneLine::Loading => Some(
            loading("epics-done-loading", strings::LOADING_DONE_EPICS, cx)
                .justify_center()
                .py_2()
                .into_any_element(),
        ),
        DoneLine::Failed(line) => Some(
            div()
                .pt_2()
                .child(list_states::banner(
                    "epics-done-error",
                    &format!("{}. {line}", copy::DONE_EPICS_FAILED),
                    retry_button("epics-done", Intent::RetryDoneEpics, handle),
                    cx,
                ))
                .into_any_element(),
        ),
    }
}

fn render_entry(entry: &Entry, density: Density, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    match entry {
        Entry::Cap => note("epics-cap-notice", Role::Status, copy::EPICS_CAP_NOTICE)
            .pb_1()
            .into_any_element(),
        Entry::Group(entry) => match entry.as_ref() {
            GroupEntry::Header { head, spaced } => {
                issue_groups::spaced_header(head, *spaced, handle, cx)
            }
            GroupEntry::Row(item) => render_row(item, density, handle, cx).into_any_element(),
        },
        Entry::Done(done) => {
            done_line(done, handle, cx).unwrap_or_else(|| div().into_any_element())
        }
    }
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
    density: Density,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let quiet = quiet_text(item.selected, cx);
    let id = row_id(&item.key);
    let label = format!("{} {} {}", item.key, item.summary, item.status);
    let key = key_cell(item, &id, quiet);
    let icon = category_icon(&format!("{id}-icon"), item.category, cx)
        .when(item.dimmed, |icon| icon.opacity(DIMMED_GRAPHIC));
    let status = note(&format!("{id}-status"), Role::Label, &item.status)
        .w(px(110.))
        .flex_none()
        .truncate()
        .text_color(quiet);
    let summary = div()
        .debug_selector({
            let selector = format!("{id}-summary");
            move || selector
        })
        .flex_1()
        .min_w_0()
        .truncate()
        .child(item.summary.clone())
        .when(item.dimmed, |summary| summary.text_color(quiet));
    let progress = div()
        .flex_none()
        .min_w(px(match density {
            Density::Full => FULL_PROGRESS_WIDTH,
            Density::Compact => 160.,
            Density::Narrow => 90.,
        }))
        .child(progress_bar::render(
            &id,
            &item.progress,
            &Look {
                selected: item.selected,
                counted_text: density != Density::Narrow,
                text: quiet,
                text_width: (density != Density::Narrow).then_some(px(COUNT_WIDTH)),
            },
            cx,
        ));
    let assignee = avatar(
        &format!("{id}-assignee"),
        item.assignee.as_deref(),
        copy::UNASSIGNED,
        cx,
    )
    .when(item.dimmed, |assignee| assignee.opacity(DIMMED_GRAPHIC));
    let age = note(&format!("{id}-age"), Role::Label, &item.age)
        .w(px(AGE_WIDTH))
        .flex_none()
        .text_color(quiet)
        .text_xs();
    let saving = item.saving.then(|| saving_mark(&id, quiet).flex_none());
    let line = || h_flex().gap_3().items_center();
    let body = match density {
        Density::Full => v_flex().child(
            line()
                .child(key)
                .child(icon)
                .child(status)
                .child(summary)
                .child(progress)
                .child(assignee)
                .child(age)
                .children(saving),
        ),
        Density::Compact | Density::Narrow => v_flex()
            .gap_1()
            .child(
                line()
                    .child(key)
                    .child(icon)
                    .child(status.flex_1())
                    .child(assignee)
                    .child(age)
                    .children(saving),
            )
            .child(line().child(summary).child(progress)),
    };
    row(&id, &label)
        .selected(item.selected)
        .on_click(send(
            handle,
            Intent::SelectEpic {
                key: item.key.clone(),
            },
        ))
        .when_else(
            density == Density::Narrow,
            gpui::Styled::pl_3,
            gpui::Styled::pl_8,
        )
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

fn toolbar(
    epics: &EpicsView,
    density: Density,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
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
        && density != Density::Narrow
    {
        bar = bar.child(
            note("epics-count", Role::Status, count)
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
    pub density: Density,
}

pub fn render(
    epics: &EpicsView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("epics");
    let toolbar = toolbar(epics, controls.density, handle, cx);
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
        EpicsContent::Failed(line) => {
            let failed = Failure {
                prefix: "epics",
                heading: copy::EPICS_FAILED,
                line,
                retry: Intent::RetryEpics,
            };
            list = list_states::failure(list.flex().flex_col().items_center(), failed, handle, cx);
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
        EpicsContent::Empty { heading, done } => {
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
                .children(done_line(done, handle, cx));
        }
        EpicsContent::Groups {
            progress_failure, ..
        } => {
            progress_failed = progress_failure.as_deref();
            let shown = Rc::new(entries(&epics.content));
            let handle = Rc::clone(handle);
            let density = controls.density;
            list = list.child(
                gpui::list(controls.rows.clone(), move |at, _, cx| {
                    let _scope = a11y::enter("epics");
                    render_entry(&shown[at], density, &handle, cx)
                })
                .size_full(),
            );
        }
    }
    let banner = progress_failed.map(|line| {
        list_states::banner(
            "epics-progress-error",
            &format!("{}. {line}", copy::PROGRESS_UNAVAILABLE),
            retry_button("epics-progress", Intent::RetryEpicProgress, handle),
            cx,
        )
    });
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
