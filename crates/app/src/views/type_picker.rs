use std::rc::Rc;

use gpui::{AnyElement, App};
use j4m_core::snapshot::TypePickerView;
use j4m_core::{CoreHandle, Intent, copy};

use crate::strings;
use crate::views::tick_picker::{self, Panel, Picker, PickerControls};
use crate::views::value_pills::FocusTarget;

pub const BUTTON_ID: &str = "issues-type";
pub const CLEAR_ID: &str = "issues-type-clear";

fn tick(id: String) -> Intent {
    Intent::TickType { id }
}

pub fn render(
    types: &TypePickerView,
    controls: PickerControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let picker = Picker {
        id: BUTTON_ID,
        options_label: strings::ISSUE_TYPES,
        clear_label: strings::REMOVE_TYPE_FILTER,
        focus: FocusTarget::TypeButton,
        toggle: Intent::ToggleTypeList,
        close: Intent::CloseTypeList,
        clear: Intent::ClearTypes,
        tick,
        name: &types.name,
        enabled: types.enabled,
        ticked: types.ticked,
        open: types.open,
    };
    let parts = Panel {
        above: None,
        busy: false,
        note: types.options.is_empty().then(|| {
            (
                format!("{}-empty", tick_picker::options_id(BUTTON_ID)),
                copy::NO_OPTIONS,
            )
        }),
        options: &types.options,
    };
    tick_picker::render(&picker, parts, controls, handle, cx)
}
