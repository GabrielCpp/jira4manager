use std::rc::Rc;

use gpui::{
    App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role, Stateful,
    Styled as _, div, px,
};
use gpui_component::spinner::Spinner;
use gpui_component::{ActiveTheme as _, Sizable as _, Size, h_flex, v_flex};
use j4m_core::{CoreHandle, Intent};

use crate::strings;
use crate::views::send;
use crate::widgets::{button, note, region};

pub struct Failure<'a> {
    pub prefix: &'a str,
    pub heading: &'a str,
    pub line: &'a str,
    pub retry: Intent,
}

pub fn failure(
    list: Stateful<Div>,
    failure: Failure,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let Failure {
        prefix,
        heading,
        line,
        retry,
    } = failure;
    let alert = region(
        &format!("{prefix}-error"),
        &format!("{heading}. {line}"),
        Role::Alert,
    )
    .flex()
    .flex_col()
    .items_center()
    .gap_2()
    .py_6()
    .child(glyph("!", cx.theme().danger))
    .child(
        note(&format!("{prefix}-error-heading"), Role::Heading, heading)
            .text_color(cx.theme().foreground),
    )
    .child(
        note(&format!("{prefix}-error-line"), Role::Paragraph, line)
            .text_color(cx.theme().muted_foreground),
    );
    list.child(alert).child(retry_button(prefix, retry, handle))
}

pub fn retry_button(prefix: &str, retry: Intent, handle: &Rc<CoreHandle>) -> impl IntoElement {
    button(&format!("{prefix}-retry"), strings::TRY_AGAIN).on_click(send(handle, retry))
}

pub fn banner(id: &str, text: &str, retry: impl IntoElement, cx: &App) -> Stateful<Div> {
    let selector = id.to_owned();
    region(id, text, Role::Alert)
        .debug_selector(move || selector)
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .border_1()
        .border_color(cx.theme().danger)
        .rounded_md()
        .text_color(cx.theme().foreground)
        .child(div().min_w_0().child(text.to_owned()))
        .child(div().flex_none().child(retry))
}

pub fn centered(id: &str, heading: &str) -> Stateful<Div> {
    region(id, heading, Role::Status)
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_6()
}

pub fn glyph(mark: &'static str, color: gpui::Hsla) -> Div {
    div()
        .w(px(28.))
        .h(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(color)
        .text_color(color)
        .child(mark)
}

pub fn loading(id: &str, label: &str, cx: &App) -> Stateful<Div> {
    region(id, label, Role::Status)
        .flex()
        .items_center()
        .gap_2()
        .text_color(cx.theme().muted_foreground)
        .child(
            Spinner::new()
                .with_size(Size::XSmall)
                .color(cx.theme().muted_foreground),
        )
        .child(label.to_owned())
}

pub fn placeholders(cx: &App) -> Div {
    let mut bars = v_flex().gap_1();
    for _ in 0..9 {
        bars = bars.child(
            h_flex()
                .h(px(32.))
                .px_2()
                .gap_3()
                .items_center()
                .child(
                    div()
                        .w(px(90.))
                        .h(px(10.))
                        .rounded_sm()
                        .bg(cx.theme().muted),
                )
                .child(div().flex_1().h(px(10.)).rounded_sm().bg(cx.theme().muted)),
        );
    }
    bars
}
