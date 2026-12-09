use std::rc::Rc;

use gpui::{App, IntoElement, ParentElement as _, Role, Styled as _, div};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::ThrottleView;
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::send;
use crate::widgets::{button, region};

pub const STOP_ID: &str = "issues-throttle-stop";

pub fn render(throttle: &ThrottleView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let stop = Intent::StopThrottle;
    h_flex()
        .gap_2()
        .items_center()
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .text_color(cx.theme().muted_foreground)
                .child(
                    region("issues-throttle-countdown", &throttle.text, Role::Label)
                        .child(throttle.text.clone()),
                )
                .child(
                    region("issues-throttle", &throttle.label, Role::Status)
                        .absolute()
                        .inset_0(),
                ),
        )
        .child(button(STOP_ID, copy::STOP).on_click(send(handle, stop)))
}
