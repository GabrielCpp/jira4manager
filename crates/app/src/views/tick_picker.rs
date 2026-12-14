use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Role, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, px,
};
use gpui_component::{h_flex, v_flex};
use j4m_core::snapshot::PickerTick;
use j4m_core::{CoreHandle, Intent};

use crate::a11y;
use crate::views::filter::send_and_focus;
use crate::views::send;
use crate::views::value_pills::{
    FocusTarget, LabelPress, Pending, close_on_click_outside, own_press,
};
use crate::widget::{
    ListStep, busy, button, list_keys, list_moves, note, popover_panel, region, select_option,
    tick_glyph,
};

const PANEL_WIDTH: f32 = 220.;
const OPTIONS_MAX_HEIGHT: f32 = 240.;

#[derive(Clone, Copy)]
pub struct PickerControls<'a> {
    pub pending: &'a Pending,
    pub press: &'a LabelPress,
    pub scroll: &'a ScrollHandle,
}

pub struct Picker<'a> {
    pub id: &'static str,
    pub options_label: &'a str,
    pub clear_label: &'a str,
    pub focus: FocusTarget,
    pub toggle: Intent,
    pub close: Intent,
    pub clear: Intent,
    pub tick: fn(String) -> Intent,
    pub name: &'a str,
    pub enabled: bool,
    pub ticked: bool,
    pub open: bool,
}

pub struct Panel<'a> {
    pub above: Option<AnyElement>,
    pub busy: bool,
    pub note: Option<(String, &'a str)>,
    pub options: &'a [PickerTick],
}

#[must_use]
pub fn clear_id(id: &str) -> String {
    format!("{id}-clear")
}

#[must_use]
pub fn options_id(id: &str) -> String {
    format!("{id}-options")
}

#[must_use]
pub fn option_id(id: &str, option: &str) -> String {
    format!("{id}-option-{option}")
}

fn option(picker: &Picker, tick: &PickerTick, handle: &Rc<CoreHandle>) -> AnyElement {
    let text = format!("{} {}", tick_glyph(tick.ticked), tick.name);
    select_option(&option_id(picker.id, &tick.id), &tick.name)
        .text(&text)
        .selected(tick.ticked)
        .on_assistive_click(send(handle, (picker.tick)(tick.id.clone())))
        .into_any_element()
}

pub fn neighbour(ids: &[String], held: Option<&str>, down: bool) -> Option<String> {
    let at = held.and_then(|held| ids.iter().position(|id| id == held));
    match (at, down) {
        (None, true) => ids.first(),
        (None, false) => None,
        (Some(at), true) => ids.get(at + 1).or_else(|| ids.last()),
        (Some(at), false) => ids.get(at.saturating_sub(1)),
    }
    .cloned()
}

fn panel(
    picker: &Picker,
    parts: Panel,
    controls: PickerControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let list_id = options_id(picker.id);
    let mut list = region(&list_id, picker.options_label, Role::ListBox)
        .flex()
        .flex_col()
        .max_h(px(OPTIONS_MAX_HEIGHT))
        .overflow_y_scroll()
        .track_scroll(controls.scroll);
    a11y::update(&list_id, |node| node.multiselectable = true);
    if let Some((id, text)) = parts.note {
        list = list.child(note(&id, Role::Status, text));
    }
    list = list.children(
        parts
            .options
            .iter()
            .map(|tick| option(picker, tick, handle)),
    );
    let list = busy(list, &list_id, parts.busy);
    let out_handle = Rc::clone(handle);
    let close = picker.close.clone();
    let panel = popover_panel(cx)
        .id(format!("{}-panel", picker.id))
        .min_w(px(PANEL_WIDTH))
        .shadow_lg()
        .children(parts.above)
        .child(list);
    close_on_click_outside(panel, controls.press, move |_| {
        out_handle.send(close.clone());
    })
    .into_any_element()
}

fn with_keys(
    wrapper: gpui::Stateful<gpui::Div>,
    picker: &Picker,
    options: &[PickerTick],
    controls: PickerControls,
    handle: &Rc<CoreHandle>,
) -> gpui::Stateful<gpui::Div> {
    let ids: Rc<Vec<String>> = Rc::new(
        options
            .iter()
            .map(|tick| option_id(picker.id, &tick.id))
            .collect(),
    );
    let scroll = controls.scroll.clone();
    let step: ListStep = Rc::new(move |down, window, cx| {
        let held = a11y::focused_id(window);
        if let Some(next) = neighbour(&ids, held.as_deref(), down)
            && a11y::focus(&next, window, cx)
            && let Some(at) = ids.iter().position(|id| *id == next)
        {
            scroll.scroll_to_item(at);
        }
    });
    let close_handle = Rc::clone(handle);
    let close_pending = Rc::clone(controls.pending);
    let close_intent = picker.close.clone();
    let focus = picker.focus;
    let close: Rc<dyn Fn()> = Rc::new(move || {
        close_pending.set(Some(focus));
        close_handle.send(close_intent.clone());
    });
    let keyed = Rc::clone(&step);
    list_keys(
        list_moves(wrapper, step, Rc::clone(&close)),
        move |down, window, cx| keyed(down, window, cx),
        close,
        |key| matches!(key, "j" | "k" | "/"),
    )
}

pub fn render(
    picker: &Picker,
    parts: Panel,
    controls: PickerControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let open = picker.open;
    let mut head = h_flex()
        .gap_1()
        .items_center()
        .capture_any_mouse_down(own_press(controls.press))
        .child(
            button(picker.id, picker.name)
                .selected(picker.ticked)
                .disabled(!picker.enabled)
                .expanded(open)
                .toggled(open)
                .on_click(send(handle, picker.toggle.clone())),
        );
    if picker.ticked {
        head = head.child(
            button(&clear_id(picker.id), picker.clear_label)
                .text("×")
                .disabled(!picker.enabled)
                .on_click(send_and_focus(
                    handle,
                    controls.pending,
                    picker.focus,
                    picker.clear.clone(),
                )),
        );
    }
    let mut wrapper = v_flex()
        .id(format!("{}-wrapper", picker.id))
        .gap_1()
        .child(head);
    if open {
        let options = parts.options;
        let drawn = panel(picker, parts, controls, handle, cx);
        wrapper = with_keys(wrapper, picker, options, controls, handle).child(drawn);
    }
    wrapper.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::neighbour;

    fn ids() -> Vec<String> {
        ["a", "b", "c"].map(str::to_owned).to_vec()
    }

    #[test]
    fn down_from_outside_the_list_lands_on_the_first_option() {
        assert_eq!(
            neighbour(&ids(), Some("issues-type"), true).as_deref(),
            Some("a")
        );
        assert_eq!(neighbour(&ids(), None, true).as_deref(), Some("a"));
    }

    #[test]
    fn up_from_outside_the_list_stays_put() {
        assert_eq!(neighbour(&ids(), Some("issues-type"), false), None);
    }

    #[test]
    fn the_ends_of_the_list_hold_focus() {
        assert_eq!(neighbour(&ids(), Some("c"), true).as_deref(), Some("c"));
        assert_eq!(neighbour(&ids(), Some("a"), false).as_deref(), Some("a"));
        assert_eq!(neighbour(&ids(), Some("b"), true).as_deref(), Some("c"));
        assert_eq!(neighbour(&ids(), Some("b"), false).as_deref(), Some("a"));
    }
}
