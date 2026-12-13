use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, px,
};
use gpui_component::{h_flex, v_flex};
use j4m_core::snapshot::{ToolbarView, TypePickerView, TypeTick};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::issues_toolbar::show_done_toggle;
use crate::views::value_pills::{
    FocusTarget, LabelPress, Pending, close_on_click_outside, own_press,
};
use crate::views::{filter, send};
use crate::widget::{
    ListStep, button, list_keys, list_moves, note, popover_panel, region, select_option, tick_glyph,
};
use crate::{a11y, strings};

pub const BUTTON_ID: &str = "issues-type";
pub const CLEAR_ID: &str = "issues-type-clear";
const OPTIONS_ID: &str = "issues-type-options";
const PANEL_ID: &str = "issues-type-panel";
const PANEL_WIDTH: f32 = 220.;
const OPTIONS_MAX_HEIGHT: f32 = 240.;

#[derive(Clone, Copy)]
pub struct TypeControls<'a> {
    pub pending: &'a Pending,
    pub press: &'a LabelPress,
}

#[must_use]
pub fn option_id(type_id: &str) -> String {
    format!("issues-type-option-{type_id}")
}

fn option(tick: &TypeTick, handle: &Rc<CoreHandle>) -> AnyElement {
    let text = format!("{} {}", tick_glyph(tick.ticked), tick.name);
    select_option(&option_id(&tick.id), &tick.name)
        .text(&text)
        .selected(tick.ticked)
        .on_click(send(
            handle,
            Intent::TickType {
                id: tick.id.clone(),
            },
        ))
        .into_any_element()
}

fn neighbour(ids: &[String], held: Option<&str>, down: bool) -> Option<String> {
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
    types: &TypePickerView,
    controls: TypeControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let mut list = region(OPTIONS_ID, strings::ISSUE_TYPES, Role::ListBox)
        .flex()
        .flex_col()
        .max_h(px(OPTIONS_MAX_HEIGHT))
        .overflow_y_scroll();
    a11y::update(OPTIONS_ID, |node| node.multiselectable = true);
    if types.options.is_empty() {
        list = list.child(note(
            &format!("{OPTIONS_ID}-empty"),
            Role::Status,
            copy::NO_OPTIONS,
        ));
    }
    list = list.children(types.options.iter().map(|tick| option(tick, handle)));
    let out_handle = Rc::clone(handle);
    let panel = popover_panel(cx)
        .id(PANEL_ID)
        .min_w(px(PANEL_WIDTH))
        .shadow_lg()
        .child(list);
    let panel = close_on_click_outside(panel, controls.press, move |_| {
        out_handle.send(Intent::CloseTypeList);
    });
    panel.into_any_element()
}

fn with_keys(
    wrapper: gpui::Stateful<gpui::Div>,
    types: &TypePickerView,
    controls: TypeControls,
    handle: &Rc<CoreHandle>,
) -> gpui::Stateful<gpui::Div> {
    let ids: Rc<Vec<String>> = Rc::new(
        types
            .options
            .iter()
            .map(|tick| option_id(&tick.id))
            .collect(),
    );
    let step: ListStep = Rc::new(move |down, window, cx| {
        let held = a11y::focused_id(window);
        if let Some(next) = neighbour(&ids, held.as_deref(), down) {
            a11y::focus(&next, window, cx);
        }
    });
    let close_handle = Rc::clone(handle);
    let close_pending = Rc::clone(controls.pending);
    let close: Rc<dyn Fn()> = Rc::new(move || {
        close_pending.set(Some(FocusTarget::TypeButton));
        close_handle.send(Intent::CloseTypeList);
    });
    let keyed = Rc::clone(&step);
    list_keys(
        list_moves(wrapper, step, Rc::clone(&close)),
        move |down, window, cx| keyed(down, window, cx),
        close,
        |key| matches!(key, "j" | "k" | "/"),
    )
}

fn type_control(
    types: &TypePickerView,
    controls: TypeControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let open = types.open;
    let mut head = h_flex()
        .gap_1()
        .items_center()
        .capture_any_mouse_down(own_press(controls.press))
        .child(
            button(BUTTON_ID, &types.name)
                .selected(types.ticked)
                .disabled(!types.enabled)
                .expanded(open)
                .toggled(open)
                .on_click(send(handle, Intent::ToggleTypeList)),
        );
    if types.ticked {
        head = head.child(
            button(CLEAR_ID, strings::REMOVE_TYPE_FILTER)
                .text("×")
                .disabled(!types.enabled)
                .on_click(filter::send_and_focus(
                    handle,
                    controls.pending,
                    FocusTarget::TypeButton,
                    Intent::ClearFilters,
                )),
        );
    }
    let mut wrapper = v_flex().id("issues-type-wrapper").gap_1().child(head);
    if open {
        wrapper =
            with_keys(wrapper, types, controls, handle).child(panel(types, controls, handle, cx));
    }
    wrapper.into_any_element()
}

pub fn render(
    toolbar: &ToolbarView,
    controls: TypeControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("issues-filters");
    region("issues-filters", strings::FILTERS, Role::Group)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap_3()
        .child(type_control(&toolbar.types, controls, handle, cx))
        .child(show_done_toggle(
            "issues-show-done",
            &toolbar.show_done,
            handle,
        ))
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
