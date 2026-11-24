use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::input::{InputState, TextareaState};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{FieldControl, FieldRow, ListView, OptionView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::strings;
use crate::views::send;
use crate::widgets::{
    button, highlight_ring, list_moves, note, region, select_option, text_area, text_input,
};

#[derive(Clone)]
pub enum FieldInput {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

pub struct FieldControls<'a> {
    pub inputs: &'a HashMap<String, FieldInput>,
    pub search: &'a Entity<InputState>,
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
pub fn focus_id(target: &str) -> String {
    if target == "summary" {
        "create-summary".to_owned()
    } else {
        input_id(target)
    }
}

fn tick_glyph(ticked: bool) -> &'static str {
    if ticked { "☑" } else { "☐" }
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
        let id = format!("create-field-{}-option-{}", field.id, option.token);
        let mut choice = button(&id, &option.label)
            .role(role)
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

fn picker(field: &FieldRow, text: &str, open: bool, handle: &Rc<CoreHandle>) -> AnyElement {
    let shown = if text.is_empty() {
        strings::CHOOSE
    } else {
        text
    };
    let label = if text.is_empty() {
        field.name.clone()
    } else {
        copy::field_value_label(&field.name, text)
    };
    button(&picker_id(&field.id), &label)
        .text(shown)
        .role(Role::ComboBox)
        .expanded(open)
        .on_click(send(
            handle,
            Intent::OpenCreateList {
                id: field.id.clone(),
            },
        ))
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
        FieldControl::Picker { text, open, .. } => Some(picker(field, text, *open, handle)),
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
        row = row.child(list_panel(open, controls, handle, cx));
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

fn option_row(
    list: &ListView,
    option: &j4m_core::snapshot::ListRowView,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let text = if list.multi {
        format!("{} {}", tick_glyph(option.chosen), option.label)
    } else if option.chosen {
        format!("✓ {}", option.label)
    } else {
        option.label.clone()
    };
    let role = if list.multi {
        Role::CheckBox
    } else {
        Role::ListBoxOption
    };
    let choice = select_option(
        &format!("create-list-option-{}", option.token),
        &option.label,
    )
    .role(role)
    .text(&text)
    .selected(option.chosen)
    .tab_stop(false)
    .on_click(send(
        handle,
        Intent::ChooseCreateListRow {
            token: option.token.clone(),
        },
    ));
    let mut row = div()
        .rounded_md()
        .border_2()
        .border_color(if option.highlighted {
            highlight_ring(cx)
        } else {
            theme.transparent
        })
        .child(choice);
    if option.highlighted {
        row = row.bg(theme.accent);
    }
    row.into_any_element()
}

fn list_panel(
    list: &ListView,
    controls: &FieldControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let mut panel = v_flex()
        .id("create-list")
        .gap_1()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .child(text_input(
            "create-list-search",
            &list.search_label,
            controls.search,
        ));
    if let Some(nothing) = &list.nothing {
        panel = panel.child(note("create-list-nothing", Role::Status, nothing));
    } else {
        let mut options = region("create-list-options", &list.name, Role::ListBox)
            .flex()
            .flex_col()
            .max_h(px(240.))
            .overflow_y_scroll();
        let active = list
            .rows
            .iter()
            .find(|row| row.highlighted)
            .map(|row| format!("create-list-option-{}", row.token));
        a11y::update("create-list-options", |node| {
            node.active_descendant = active;
            node.multiselectable = list.multi;
        });
        for option in &list.rows {
            options = options.child(option_row(list, option, handle, cx));
        }
        panel = panel.child(options);
    }
    let step_handle = Rc::clone(handle);
    let step: Rc<dyn Fn(bool)> = Rc::new(move |down| {
        step_handle.send(Intent::MoveCreateListHighlight { down });
    });
    let close_handle = Rc::clone(handle);
    let close: Rc<dyn Fn()> = Rc::new(move || close_handle.send(Intent::CloseCreateList));
    let out_handle = Rc::clone(handle);
    list_moves(panel, step, close)
        .on_mouse_down_out(move |_, _, _| out_handle.send(Intent::CloseCreateList))
        .into_any_element()
}
