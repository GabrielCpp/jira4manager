use std::rc::Rc;

use gpui::{
    App, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window, deferred, div, px,
};
use gpui_component::input::InputState;
use gpui_component::spinner::Spinner;
use gpui_component::{ActiveTheme as _, Sizable as _, Size, h_flex, v_flex};
use j4m_core::snapshot::{Indicator, ToggleView, ToolbarView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::value_pills::PillControls;
use crate::views::{issue_filters, send};
use crate::widgets::{Btn, button, focus_ring, region, ring_color};

pub type HoverFn = Rc<dyn Fn(bool, &mut Window, &mut App)>;

pub struct CountControls<'a> {
    pub focus: &'a FocusHandle,
    pub focused: bool,
    pub shown: bool,
    pub hover: HoverFn,
}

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
        let mut anchor = div().relative().child(count_stop(text, count, cx));
        if let (true, Some(jql)) = (count.shown, &toolbar.filters.jql) {
            anchor = anchor.child(deferred(query_line(jql, cx)).with_priority(1));
        }
        bar = bar.child(anchor);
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

fn count_stop(text: &str, count: &CountControls, cx: &App) -> impl IntoElement {
    let focus = count.focus.clone().tab_index(1).tab_stop(true);
    let stored = focus.clone();
    let hover = Rc::clone(&count.hover);
    let mut stop = region("issues-count", text, Role::Status)
        .relative()
        .px_1()
        .rounded_md()
        .debug_selector(|| "issues-count".to_owned())
        .track_focus(&focus)
        .on_hover(move |over, window, cx| hover(*over, window, cx))
        .child(text.to_owned());
    a11y::update("issues-count", |node| node.focus = Some(stored));
    if count.focused {
        stop = stop.child(focus_ring(ring_color(cx)));
    }
    stop
}

fn query_line(jql: &str, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    region("issues-count-jql", jql, Role::Tooltip)
        .absolute()
        .top(px(30.))
        .left_0()
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .text_xs()
        .whitespace_nowrap()
        .child(jql.to_owned())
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
