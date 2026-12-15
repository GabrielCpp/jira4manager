use std::rc::Rc;

use gpui::{App, Div, Entity, ParentElement as _, Styled as _, Window, div, px};
use gpui_component::h_flex;
use gpui_component::input::InputState;
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::value_pills::{FocusTarget, Pending};
use crate::widget::{button, quiet_line, text_input};

const TEXT_FILTER_WIDTH: f32 = 232.;
const TEXT_FILTER_MIN_WIDTH: f32 = 172.;

pub fn text_box(id: &str, label: &str, input: &Entity<InputState>, enabled: bool) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(text_input(id, label, input).disabled(!enabled))
}

pub fn boxed(content: Div) -> Div {
    h_flex()
        .flex_1()
        .min_w(px(TEXT_FILTER_MIN_WIDTH))
        .max_w(px(TEXT_FILTER_WIDTH))
        .gap_1()
        .items_center()
        .child(content)
}

pub(crate) fn send_and_focus(
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    target: FocusTarget,
    intent: Intent,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let handle = Rc::clone(handle);
    let pending = Rc::clone(pending);
    move |_, _| {
        pending.set(Some(target));
        handle.send(intent.clone());
    }
}

pub fn clear_and_focus(
    handle: &Rc<CoreHandle>,
    pending: &Pending,
) -> impl Fn(&mut Window, &mut App) + 'static {
    send_and_focus(
        handle,
        pending,
        FocusTarget::FilterText,
        Intent::ClearFilters,
    )
}

pub fn no_match_line(
    id: &str,
    clear_id: &str,
    text: &str,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    cx: &App,
) -> Div {
    h_flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(quiet_line(id, text, cx))
        .child(button(clear_id, copy::CLEAR_FILTERS).on_click(clear_and_focus(handle, pending)))
}
