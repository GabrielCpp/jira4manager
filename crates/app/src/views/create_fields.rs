use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    ScrollHandle, Styled as _, div,
};
use gpui_component::input::{InputState, TextareaState};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{
    CreateView, DESCRIPTION_TARGET, FieldControl, FieldRow, ListView, OptionView, SUBMIT_TARGET,
    SUMMARY_TARGET,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::strings;
use crate::views::option_list::{self, ListActions};
use crate::views::send;
use crate::widgets::{button, note, region, text_area, text_input, tick_glyph};

pub const LIST_PREFIX: &str = "create-list";

pub const LIST_ACTIONS: ListActions = ListActions {
    search: |text| Intent::SetCreateListSearch { text },
    choose_highlighted: Intent::ChooseCreateListHighlight,
    choose: |token| Intent::ChooseCreateListRow { token },
    step: |down| Intent::MoveCreateListHighlight { down },
    retry: Intent::RetryCreateList,
    close: Intent::CloseCreateList,
    clear: Some(Intent::ClearCreateList),
};

#[derive(Clone)]
pub enum FieldInput {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

pub struct FieldControls<'a> {
    pub inputs: &'a HashMap<String, FieldInput>,
    pub search: &'a Entity<InputState>,
    pub list_scroll: &'a ScrollHandle,
    pub busy: bool,
}

#[must_use]
pub fn picker_id(field: &str) -> String {
    format!("create-field-{field}-picker")
}

#[must_use]
pub fn input_id(field: &str) -> String {
    format!("create-field-{field}-input")
}

#[must_use]
pub fn focus_id(view: &CreateView, target: &str) -> String {
    match target {
        SUMMARY_TARGET => "create-summary".to_owned(),
        DESCRIPTION_TARGET => "create-description".to_owned(),
        SUBMIT_TARGET => "create-submit".to_owned(),
        id => {
            let control = view
                .fields
                .as_ref()
                .and_then(|list| list.rows.iter().find(|row| row.id == id))
                .map(|row| &row.control);
            match control {
                Some(FieldControl::Picker { .. }) => picker_id(id),
                Some(FieldControl::Radio(options) | FieldControl::Checkbox(options)) => options
                    .first()
                    .map_or_else(|| input_id(id), |option| option_id(id, &option.token)),
                _ => input_id(id),
            }
        }
    }
}

fn option_id(field: &str, token: &str) -> String {
    format!("create-field-{field}-option-{token}")
}

fn choice_group(
    field: &FieldRow,
    options: &[OptionView],
    role: Role,
    handle: &Rc<CoreHandle>,
) -> AnyElement {
    let group_role = if role == Role::RadioButton {
        Role::RadioGroup
    } else {
        Role::Group
    };
    let mut group = region(
        &format!("create-field-{}-options", field.id),
        &field.name,
        group_role,
    )
    .flex()
    .flex_col()
    .gap_1();
    for option in options {
        let id = option_id(&field.id, &option.token);
        let mut choice = button(&id, &option.label)
            .role(role)
            .invalid(field.mark.is_some())
            .selected(option.chosen)
            .on_click(if role == Role::RadioButton {
                send(
                    handle,
                    Intent::ChooseCreateOption {
                        id: field.id.clone(),
                        option: Some(option.token.clone()),
                    },
                )
            } else {
                send(
                    handle,
                    Intent::ToggleCreateOption {
                        id: field.id.clone(),
                        option: option.token.clone(),
                    },
                )
            });
        if role == Role::CheckBox {
            choice = choice.toggled(option.chosen).text(&format!(
                "{} {}",
                tick_glyph(option.chosen),
                option.label
            ));
        }
        group = group.child(choice);
    }
    group.into_any_element()
}

fn picker(
    field: &FieldRow,
    text: &str,
    detail: Option<&str>,
    open: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let shown = if text.is_empty() {
        strings::CHOOSE
    } else {
        text
    };
    let mut label = if text.is_empty() {
        field.name.clone()
    } else {
        copy::field_value_label(&field.name, text)
    };
    if let Some(detail) = detail {
        label = format!("{label}, {detail}");
    }
    let button = button(&picker_id(&field.id), &label)
        .text(shown)
        .role(Role::ComboBox)
        .invalid(field.mark.is_some())
        .expanded(open)
        .on_click(send(
            handle,
            Intent::OpenCreateList {
                id: field.id.clone(),
            },
        ));
    let Some(detail) = detail else {
        return button.into_any_element();
    };
    v_flex()
        .child(button)
        .child(
            note(
                &format!("create-field-{}-detail", field.id),
                Role::Label,
                detail,
            )
            .text_center()
            .text_xs()
            .text_color(cx.theme().muted_foreground),
        )
        .into_any_element()
}

fn control(
    field: &FieldRow,
    controls: &FieldControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Option<AnyElement> {
    let invalid = field.mark.is_some();
    match &field.control {
        FieldControl::Bare => None,
        FieldControl::Locked => Some(
            region(
                &format!("create-field-{}-lock", field.id),
                copy::SET_IN_BROWSER,
                Role::Label,
            )
            .text_color(cx.theme().muted_foreground)
            .child(format!("🔒 {}", copy::SET_IN_BROWSER))
            .into_any_element(),
        ),
        FieldControl::Picker {
            text, detail, open, ..
        } => Some(picker(field, text, detail.as_deref(), *open, handle, cx)),
        FieldControl::Radio(options) => {
            Some(choice_group(field, options, Role::RadioButton, handle))
        }
        FieldControl::Checkbox(options) => {
            Some(choice_group(field, options, Role::CheckBox, handle))
        }
        FieldControl::Line { .. } | FieldControl::Paragraph { .. } => {
            let id = input_id(&field.id);
            match controls.inputs.get(&field.id)? {
                FieldInput::Line(state) => Some(
                    text_input(&id, &field.name, state)
                        .invalid(invalid)
                        .readonly(controls.busy)
                        .into_any_element(),
                ),
                FieldInput::Area(state) => Some(
                    text_area(&id, &field.name, state)
                        .invalid(invalid)
                        .readonly(controls.busy)
                        .into_any_element(),
                ),
            }
        }
    }
}

pub fn row(
    list: Option<&ListView>,
    field: &FieldRow,
    controls: &FieldControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let _scope = a11y::enter(&format!("create-field-{}", field.id));
    let label = if field.required {
        copy::required_field_label(&field.name)
    } else {
        field.name.clone()
    };
    let mut head = h_flex().gap_1().child(field.name.clone());
    if field.required {
        head = head.child(
            div()
                .text_color(cx.theme().danger)
                .child(copy::REQUIRED_MARK),
        );
    }
    let mut row = region(
        &format!("create-field-{}", field.id),
        &label,
        Role::ListItem,
    )
    .flex()
    .flex_col()
    .gap_1()
    .child(head);
    if let Some(control) = control(field, controls, handle, cx) {
        row = row.child(control);
    }
    if let Some(open) = list.filter(|list| list.field == field.id) {
        let out = Rc::clone(handle);
        row = row.child(
            option_list::panel(
                open,
                LIST_PREFIX,
                &LIST_ACTIONS,
                controls.search,
                controls.list_scroll,
                handle,
                cx,
            )
            .on_mouse_down_out(move |_, _, _| out.send(LIST_ACTIONS.close.clone())),
        );
    }
    if let Some(stop) = &field.stop {
        row = row.child(
            note(
                &format!("create-field-{}-stop", field.id),
                Role::Status,
                stop,
            )
            .text_color(cx.theme().muted_foreground),
        );
    }
    if let Some(mark) = &field.mark {
        row = row.child(
            note(
                &format!("create-field-{}-mark", field.id),
                Role::Alert,
                mark,
            )
            .text_color(cx.theme().danger),
        );
    }
    row.into_any_element()
}
