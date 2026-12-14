use std::rc::Rc;

use gpui::{AnyElement, App, Entity, IntoElement as _};
use gpui_component::input::InputState;
use j4m_core::snapshot::{AssigneePickerView, PeopleView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::strings;
use crate::views::tick_picker::{self, Panel, Picker, PickerControls};
use crate::views::value_pills::FocusTarget;
use crate::widget::text_input;

pub const BUTTON_ID: &str = "issues-assignee";
pub const FIND_ID: &str = "issues-assignee-find";
const LOADING_ID: &str = "issues-assignee-loading";
const NONE_ID: &str = "issues-assignee-none";

fn tick(id: String) -> Intent {
    Intent::TickPerson { id }
}

pub fn render(
    assignee: &AssigneePickerView,
    search: &Entity<InputState>,
    controls: PickerControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let picker = Picker {
        id: BUTTON_ID,
        options_label: copy::ASSIGNEE_BUTTON,
        clear_label: strings::REMOVE_ASSIGNEE_FILTER,
        focus: FocusTarget::AssigneeButton,
        toggle: Intent::ToggleAssigneeList,
        close: Intent::CloseAssigneeList,
        clear: Intent::ClearPeople,
        tick,
        name: &assignee.name,
        enabled: assignee.enabled,
        ticked: assignee.ticked,
        open: assignee.list != PeopleView::Closed,
    };
    let parts = match &assignee.list {
        PeopleView::Closed => Panel {
            above: None,
            busy: false,
            note: None,
            options: &[],
        },
        PeopleView::Loading => Panel {
            above: None,
            busy: true,
            note: Some((LOADING_ID.to_owned(), copy::LOADING_PEOPLE)),
            options: &[],
        },
        PeopleView::Listed {
            search: view,
            people,
        } => Panel {
            above: Some(text_input(FIND_ID, &view.label, search).into_any_element()),
            busy: false,
            note: people
                .is_empty()
                .then(|| (NONE_ID.to_owned(), copy::NO_PERSON_MATCHES)),
            options: people,
        },
    };
    tick_picker::render(&picker, parts, controls, handle, cx)
}
