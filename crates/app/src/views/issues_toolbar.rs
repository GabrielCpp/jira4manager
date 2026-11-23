use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, App, IntoElement, ParentElement as _, Role, Styled as _, div,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{Indicator, ToolbarView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::send;
use crate::widgets::{button, note, region};

pub fn render(toolbar: &ToolbarView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let switch = button("issues-show-done", &toolbar.show_done.label)
        .role(Role::Switch)
        .selected(toolbar.show_done.on)
        .disabled(!toolbar.show_done.enabled)
        .pending(toolbar.show_done.pending)
        .on_click(send(handle, Intent::ToggleShowDone));
    let mut bar = h_flex().gap_3().items_center().child(switch);
    if let Some(count) = &toolbar.count {
        bar = bar.child(note("issues-count", Role::Status, count));
    }
    bar.child(div().flex_1())
        .child(indicator(toolbar.indicator, cx))
}

fn indicator(state: Indicator, cx: &App) -> impl IntoElement {
    let text = match state {
        Indicator::Refreshing => copy::REFRESHING,
        Indicator::RefreshFailed => copy::REFRESH_FAILED,
        Indicator::Updated => copy::UPDATED_JUST_NOW,
    };
    let color = cx.theme().muted_foreground;
    let glyph = match state {
        Indicator::Refreshing => div()
            .child("↻")
            .with_animation(
                "issues-indicator-spin",
                Animation::new(Duration::from_millis(1200)).repeat(),
                |this, delta| this.opacity(0.4 + 0.6 * (delta * std::f32::consts::TAU).sin().abs()),
            )
            .into_any_element(),
        Indicator::RefreshFailed => div().child("!").into_any_element(),
        Indicator::Updated => div().child("✓").into_any_element(),
    };
    region("issues-indicator", text, Role::Status)
        .flex()
        .items_center()
        .gap_1()
        .text_color(color)
        .child(glyph)
        .child(text)
}
