use std::rc::Rc;

use gpui::{App, Entity, FocusHandle, IntoElement, ParentElement as _, Role, Styled as _, div};
use gpui_component::input::InputState;
use gpui_component::spinner::Spinner;
use gpui_component::{ActiveTheme as _, Sizable as _, Size, h_flex, v_flex};
use j4m_core::snapshot::{Indicator, ToolbarView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::{issue_filters, send};
use crate::widgets::{button, note, region};

pub fn render(
    toolbar: &ToolbarView,
    input: &Entity<InputState>,
    list: &FocusHandle,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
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
    let bar = bar
        .child(div().flex_1())
        .child(indicator(toolbar.indicator, cx));
    v_flex().gap_2().child(bar).child(issue_filters::render(
        &toolbar.filters,
        input,
        list,
        handle,
        cx,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Glyph {
    Spinner,
    Failed,
    Updated,
}

fn glyph(state: Indicator) -> Glyph {
    match state {
        Indicator::Refreshing => Glyph::Spinner,
        Indicator::RefreshFailed => Glyph::Failed,
        Indicator::Updated => Glyph::Updated,
    }
}

fn indicator(state: Indicator, cx: &App) -> impl IntoElement {
    let text = match state {
        Indicator::Refreshing => copy::REFRESHING,
        Indicator::RefreshFailed => copy::REFRESH_FAILED,
        Indicator::Updated => copy::UPDATED_JUST_NOW,
    };
    let color = cx.theme().muted_foreground;
    let glyph = match glyph(state) {
        Glyph::Spinner => Spinner::new()
            .with_size(Size::XSmall)
            .color(color)
            .into_any_element(),
        Glyph::Failed => div().child("!").into_any_element(),
        Glyph::Updated => div().child("✓").into_any_element(),
    };
    region("issues-indicator", text, Role::Status)
        .flex()
        .items_center()
        .gap_1()
        .text_color(color)
        .child(glyph)
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::{Glyph, glyph};
    use j4m_core::snapshot::Indicator;

    #[test]
    fn only_the_refreshing_indicator_spins() {
        assert_eq!(glyph(Indicator::Refreshing), Glyph::Spinner);
        assert_eq!(glyph(Indicator::RefreshFailed), Glyph::Failed);
        assert_eq!(glyph(Indicator::Updated), Glyph::Updated);
    }
}
