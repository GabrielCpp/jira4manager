use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{Category, GroupView, RowView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::strings;
use crate::views::send;
use crate::views::value_pills::{LabelPress, own_press};
use crate::widgets::{self, button, header, note, quiet_text, region, row, tip};

#[derive(Clone)]
pub enum Entry {
    Header { group: GroupView, spaced: bool },
    Row(RowView),
}

#[must_use]
pub fn entries(groups: &[GroupView]) -> Vec<Entry> {
    let mut out = Vec::new();
    for (at, group) in groups.iter().enumerate() {
        out.push(Entry::Header {
            group: GroupView {
                id: group.id.clone(),
                name: group.name.clone(),
                category: group.category,
                count: group.count,
                expanded: group.expanded,
                rows: Vec::new(),
            },
            spaced: at > 0,
        });
        out.extend(group.rows.iter().cloned().map(Entry::Row));
    }
    out
}

pub fn render(
    entry: &Entry,
    handle: &Rc<CoreHandle>,
    press: &LabelPress,
    compact: bool,
    cx: &App,
) -> AnyElement {
    match entry {
        Entry::Header { group, spaced } => div()
            .when(*spaced, gpui::Styled::pt_2)
            .child(render_header(group, handle, cx))
            .into_any_element(),
        Entry::Row(item) => render_row(item, handle, press, compact, cx).into_any_element(),
    }
}

fn header_label(group: &GroupView) -> String {
    let state = if group.expanded {
        strings::EXPANDED
    } else {
        strings::COLLAPSED
    };
    format!(
        "{}, {}, {state}",
        group.name,
        copy::issue_count(group.count)
    )
}

fn render_header(group: &GroupView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let (glyph, state) = if group.expanded {
        ("▾", strings::EXPANDED)
    } else {
        ("▸", strings::COLLAPSED)
    };
    header(&group.id, &header_label(group), group.expanded)
        .on_click(send(
            handle,
            Intent::ToggleGroup {
                id: group.id.clone(),
            },
        ))
        .px_2()
        .py_1()
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    region(&format!("{}-chevron", group.id), state, Role::Status)
                        .w(px(14.))
                        .child(glyph),
                )
                .child(icon(group, cx))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(group.name.clone()),
                )
                .child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(group.count.to_string()),
                ),
        )
}

fn icon(group: &GroupView, cx: &App) -> impl IntoElement {
    let id = format!("{}-icon", group.id);
    let label = copy::category_label(group.category);
    let theme = cx.theme();
    let base = region(&id, label, Role::Status)
        .w(px(18.))
        .h(px(18.))
        .flex()
        .items_center()
        .justify_center();
    match group.category {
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

fn chip(id: &str, text: &str, cx: &App) -> gpui::Stateful<Div> {
    widgets::chip(id, text, cx).on_click(|_, _, cx| cx.stop_propagation())
}

fn label_chip(
    id: &str,
    text: &str,
    handle: &Rc<CoreHandle>,
    press: &LabelPress,
) -> impl IntoElement {
    let name = format!("{} {text}", strings::FILTER_BY_LABEL);
    let intent = Intent::TickLabel {
        label: text.to_owned(),
    };
    let tick = send(handle, intent);
    div()
        .debug_selector(|| id.to_owned())
        .capture_any_mouse_down(own_press(press))
        .child(
            button(id, &name)
                .text(text)
                .ghost()
                .on_click(move |window, app| {
                    app.stop_propagation();
                    tick(window, app);
                }),
        )
}

fn avatar(item: &RowView, cx: &App) -> gpui::Stateful<Div> {
    let id = format!("issue-{}-assignee", item.key);
    let theme = cx.theme();
    match &item.assignee {
        Some(name) => {
            let initial: String = name
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_default();
            let circle = note(&id, Role::Label, &initial)
                .w(px(22.))
                .h(px(22.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme.muted)
                .text_color(theme.foreground)
                .text_xs();
            tip(&id, circle, name)
        }
        None => region(&id, copy::UNASSIGNED, Role::Label)
            .debug_selector({
                let selector = id.clone();
                move || selector
            })
            .w(px(22.))
            .h(px(22.))
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(theme.muted_foreground)
            .bg(theme.muted),
    }
}

fn attribute(id: &str, text: Option<&str>, width: f32, color: gpui::Hsla) -> gpui::AnyElement {
    match text {
        Some(text) => note(id, Role::Label, text)
            .w(px(width))
            .text_color(color)
            .into_any_element(),
        None => div().w(px(width)).into_any_element(),
    }
}

fn render_row(
    item: &RowView,
    handle: &Rc<CoreHandle>,
    press: &LabelPress,
    compact: bool,
    cx: &App,
) -> impl IntoElement {
    let quiet = quiet_text(item.selected, cx);
    let id = format!("issue-{}", item.key);
    let label = format!("{} {} {}", item.key, item.summary, item.status);
    let mut meta = h_flex().gap_2().items_center();
    for (at, text) in item.labels.iter().enumerate() {
        meta = meta.child(label_chip(&format!("{id}-label-{at}"), text, handle, press));
    }
    if let Some(epic) = &item.epic {
        let epic_id = format!("{id}-epic");
        meta = meta.child(tip(&epic_id, chip(&epic_id, &epic.summary, cx), &epic.key));
    }
    let mut line = row(&id, &label)
        .selected(item.selected)
        .on_click(send(
            handle,
            Intent::SelectIssue {
                key: item.key.clone(),
            },
        ))
        .pl_8()
        .pr_2()
        .py_1()
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .child(attribute(
                    &format!("{id}-priority"),
                    item.priority.as_deref(),
                    64.,
                    quiet,
                ))
                .child(div().w(px(90.)).child(item.key.clone()))
                .when(!compact, |cells| {
                    cells.child(div().text_color(quiet).child(item.status.clone()))
                })
                .when(!compact, |cells| {
                    cells.child(attribute(
                        &format!("{id}-type"),
                        item.issue_type.as_deref(),
                        70.,
                        quiet,
                    ))
                })
                .child(
                    div()
                        .debug_selector({
                            let selector = format!("{id}-summary");
                            move || selector
                        })
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(item.summary.clone()),
                )
                .child(meta)
                .child(avatar(item, cx))
                .child(
                    note(&format!("{id}-age"), Role::Label, &item.age)
                        .w(px(36.))
                        .text_color(quiet)
                        .text_xs(),
                ),
        );
    if item.saving {
        line = line.child(
            note(&format!("{id}-saving"), Role::Status, strings::SAVING)
                .text_xs()
                .text_color(quiet),
        );
    }
    line
}
