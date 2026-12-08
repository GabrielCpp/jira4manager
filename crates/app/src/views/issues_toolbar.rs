use std::rc::Rc;

use gpui::{
    App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Role, Styled as _, div,
};
use gpui_component::input::InputState;
use gpui_component::spinner::Spinner;
use gpui_component::{ActiveTheme as _, Sizable as _, Size, h_flex, v_flex};
use j4m_core::snapshot::{Indicator, ToggleView, ToolbarView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::count_tip::{CountControls, Opens, Query, count_anchor};
use crate::views::value_pills::PillControls;
use crate::views::{issue_filters, send};
use crate::widgets::{Btn, button, region};

pub fn render(
    toolbar: &ToolbarView,
    input: &Entity<InputState>,
    pills: PillControls,
    count: &CountControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let switch = show_done_toggle("issues-show-done", &toolbar.show_done, handle);
    let mut bar = h_flex()
        .flex_wrap()
        .gap_3()
        .items_center()
        .child(switch)
        .child(
            button("issues-new-issue", copy::NEW_ISSUE).on_click(send(handle, Intent::OpenCreate)),
        );
    if let Some(text) = &toolbar.count {
        let query = Query {
            jql: toolbar.filters.jql.as_deref(),
            note: toolbar.filters.jql_note.as_deref(),
        };
        let opens = Opens::Rightward;
        bar = bar.child(count_anchor(
            pills.bar.prefix(),
            text,
            toolbar.count_quiet,
            &query,
            opens,
            count,
            cx,
        ));
    }
    let bar = bar
        .child(div().flex_1())
        .child(indicator(toolbar.indicator, cx));
    v_flex().gap_2().child(bar).child(issue_filters::render(
        &toolbar.filters,
        input,
        pills,
        handle,
        cx,
    ))
}

pub fn show_done_toggle(id: &str, toggle: &ToggleView, handle: &Rc<CoreHandle>) -> Btn {
    button(id, &toggle.label)
        .role(Role::Switch)
        .selected(toggle.on)
        .disabled(!toggle.enabled)
        .pending(toggle.pending)
        .on_click(send(handle, Intent::ToggleShowDone))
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
    let text = sync_text(state, copy::REFRESHING);
    sync_mark("issues-indicator", text, state, cx)
}

fn sync_text(state: Indicator, refreshing: &'static str) -> &'static str {
    match state {
        Indicator::Refreshing => refreshing,
        Indicator::RefreshFailed => copy::REFRESH_FAILED,
        Indicator::Updated => copy::UPDATED_JUST_NOW,
    }
}

pub fn refresh_status(state: Indicator, cx: &App) -> impl IntoElement {
    let text = sync_text(state, copy::SYNC_REFRESHING);
    sync_mark("refresh-status", text, state, cx)
}

fn sync_mark(id: &'static str, text: &'static str, state: Indicator, cx: &App) -> impl IntoElement {
    let color = cx.theme().muted_foreground;
    let glyph = match glyph(state) {
        Glyph::Spinner => Spinner::new()
            .with_size(Size::XSmall)
            .color(color)
            .into_any_element(),
        Glyph::Failed => div().child("!").into_any_element(),
        Glyph::Updated => div().child("✓").into_any_element(),
    };
    region(id, text, Role::Status)
        .debug_selector(move || id.to_owned())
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
