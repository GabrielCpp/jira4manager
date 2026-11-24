use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Role, SharedString, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{EmptyLine, ParagraphView, PropertiesView, PropertyRow, Reading};
use j4m_core::{CoreHandle, Intent, copy};

use crate::assets::lock_icon;
use crate::views::send;
use crate::widgets::{button, chip, note, region};
use crate::{a11y, strings};

const NAME_WIDTH: f32 = 84.;

fn shown(value: &Reading) -> String {
    match value {
        Reading::Text(text) => text.clone(),
        Reading::Chips(chips) => chips.join(", "),
    }
}

fn row_id(row: &PropertyRow) -> String {
    format!("prop-{}", row.id)
}

fn text_value(id: &str, text: &str) -> Div {
    let selector = format!("{id}-value");
    div()
        .debug_selector(move || selector)
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(SharedString::from(text.to_owned()))
}

fn value_of(row: &PropertyRow, key: &str, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    let id = row_id(row);
    if row.locked {
        let label = copy::locked_label(&row.name, &shown(&row.value));
        return div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(
                button(&format!("{id}-lock"), &label)
                    .text(&shown(&row.value))
                    .ghost()
                    .mark(&lock_icon())
                    .on_click(send(
                        handle,
                        Intent::OpenInBrowser {
                            key: key.to_owned(),
                        },
                    )),
            )
            .into_any_element();
    }
    match &row.value {
        Reading::Text(text) if row.id == "status" => note("pane-status", Role::Label, text)
            .flex_1()
            .min_w_0()
            .truncate()
            .into_any_element(),
        Reading::Text(text) => text_value(&id, text).into_any_element(),
        Reading::Chips(chips) => {
            let mut wrap = h_flex().flex_1().min_w_0().flex_wrap().gap_1();
            for (at, text) in chips.iter().enumerate() {
                wrap = wrap.child(
                    chip(&format!("{id}-chip-{at}"), text, cx)
                        .min_w_0()
                        .max_w_full()
                        .truncate(),
                );
            }
            wrap.into_any_element()
        }
    }
}

fn property(row: &PropertyRow, key: &str, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let label = copy::property_label(&row.name, &shown(&row.value));
    let selector = row_id(row);
    region(&row_id(row), &label, Role::ListItem)
        .debug_selector(move || selector)
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .min_h(px(32.))
        .child(
            div()
                .w(px(NAME_WIDTH))
                .flex_none()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(SharedString::from(row.name.clone())),
        )
        .child(value_of(row, key, handle, cx))
}

fn divider(cx: &App) -> Div {
    div().h(px(1.)).my_2().bg(cx.theme().border)
}

fn line(line: &EmptyLine, handle: &Rc<CoreHandle>) -> impl IntoElement {
    button("empty-fields", &line.text)
        .ghost()
        .expanded(line.revealed)
        .on_click(send(handle, Intent::ToggleEmptyFields))
}

pub fn properties(
    view: &PropertiesView,
    key: &str,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("properties");
    let mut list = region("properties", strings::PROPERTIES, Role::List).text_sm();
    let mut divided = false;
    for row in &view.rows {
        if !row.leading && !divided {
            list = list.child(divider(cx));
            divided = true;
        }
        list = list.child(property(row, key, handle, cx));
    }
    if let Some(empty) = &view.line {
        if !divided {
            list = list.child(divider(cx));
        }
        list = list.child(line(empty, handle));
    }
    list
}

pub fn paragraphs(views: &[ParagraphView], cx: &App) -> impl IntoElement {
    let mut section = v_flex().gap_3();
    for view in views {
        let id = format!("paragraph-{}", view.id);
        let _scope = a11y::enter(&id);
        let mut body = region(&id, &view.name, Role::Document)
            .flex()
            .flex_col()
            .gap_1();
        if view.lines.is_empty() {
            body = body.child(
                note(
                    &format!("{id}-empty"),
                    Role::Paragraph,
                    copy::EMPTY_PARAGRAPH,
                )
                .text_color(cx.theme().muted_foreground),
            );
        }
        for (at, text) in view.lines.iter().enumerate() {
            body = body.child(note(&format!("{id}-line-{at}"), Role::Paragraph, text));
        }
        section = section.child(
            v_flex()
                .gap_1()
                .child(
                    note(&format!("{id}-heading"), Role::Heading, &view.name)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(body),
        );
    }
    section
}
