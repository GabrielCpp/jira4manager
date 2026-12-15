use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    ScrollHandle, Styled as _, div, px,
};
use gpui_component::input::{InputState, TextareaState};
use gpui_component::{ActiveTheme as _, Icon, h_flex, v_flex};
use j4m_core::snapshot::{
    CreateView, DESCRIPTION_TARGET, FieldControl, FieldRow, ListView, OptionView, SUBMIT_TARGET,
    SUMMARY_TARGET,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::assets::lock_icon;
use crate::strings;
use crate::views::option_list::{self, ListActions, Loading};
use crate::views::send;
use crate::widget::{button, focus_stop, note, region, text_area, text_input, tick_glyph};

pub const LIST_PREFIX: &str = "create-list";
const LABEL_WIDTH: f32 = 112.;
const LABEL_GAP: f32 = 6.;

pub const LIST_ACTIONS: ListActions = ListActions {
    search: |text| Intent::SetCreateListSearch { text },
    choose_highlighted: Intent::ChooseCreateListHighlight,
    choose: |token| Intent::ChooseCreateListRow { token },
    step: |down| Intent::MoveCreateListHighlight { down },
    retry: Some(Intent::RetryCreateList),
    close: Intent::CloseCreateList,
    clear: Some(Intent::ClearCreateList),
    loading: Loading::Line,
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

fn value_id(field: &str) -> String {
    format!("create-field-{field}-value")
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
                Some(FieldControl::Epic { .. }) => value_id(id),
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
    .flex_row()
    .flex_wrap()
    .gap_1();
    for option in options {
        let id = option_id(&field.id, &option.token);
        let mut choice = button(&id, &option.label)
            .height(26.)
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
        group = group.child(div().max_w_full().min_w_0().child(choice));
    }
    group.into_any_element()
}

fn picker(
    field: &FieldRow,
    text: &str,
    detail: Option<&str>,
    open: bool,
    defaulted: bool,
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
    let mut value = div().w_full().truncate().text_size(px(12.5));
    if text.is_empty() || defaulted {
        value = value.text_color(cx.theme().muted_foreground);
    }
    let button = button(&picker_id(&field.id), &label)
        .body(value.child(shown.to_owned()))
        .role(Role::ComboBox)
        .invalid(field.mark.is_some())
        .expanded(open)
        .on_click(send(
            handle,
            Intent::OpenCreateList {
                id: field.id.clone(),
            },
        ));
    let mut boxed = div().rounded_md();
    if field.mark.is_some() {
        boxed = boxed.border_1().border_color(cx.theme().danger);
    }
    let button = boxed.child(button);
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
            .px_1()
            .text_size(px(11.5))
            .text_color(cx.theme().muted_foreground),
        )
        .into_any_element()
}

fn locked_epic(field: &str, key: &str, summary: &str) -> AnyElement {
    focus_stop(
        &value_id(field),
        &copy::locked_epic_label(key, summary),
        Role::Label,
    )
    .flex()
    .items_center()
    .gap(px(LABEL_GAP))
    .px_1()
    .rounded_md()
    .text_size(px(12.5))
    .child(Icon::empty().path(lock_icon()))
    .child(div().flex_none().child(key.to_owned()))
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .child(summary.to_owned()),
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
            .flex()
            .items_center()
            .gap(px(LABEL_GAP))
            .px_1()
            .text_size(px(12.5))
            .text_color(cx.theme().muted_foreground)
            .child(Icon::empty().path(lock_icon()))
            .child(copy::SET_IN_BROWSER)
            .into_any_element(),
        ),
        FieldControl::Epic { key, summary } => Some(locked_epic(&field.id, key, summary)),
        FieldControl::Picker {
            text,
            detail,
            open,
            defaulted,
            ..
        } => Some(picker(
            field,
            text,
            detail.as_deref(),
            *open,
            *defaulted,
            handle,
            cx,
        )),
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
                        .compact()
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

fn name_text(field: &FieldRow) -> Div {
    let selector = format!("create-field-{}-name", field.id);
    div()
        .debug_selector(move || selector)
        .min_w_0()
        .child(field.name.clone())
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
    let mut head = h_flex()
        .flex_none()
        .gap(px(2.))
        .text_size(px(12.))
        .text_color(cx.theme().muted_foreground)
        .child(name_text(field));
    if field.required {
        head = head.child(
            div()
                .text_color(cx.theme().danger)
                .child(copy::REQUIRED_MARK),
        );
    }
    let paragraph = matches!(field.control, FieldControl::Paragraph { .. });
    let row = region(
        &format!("create-field-{}", field.id),
        &label,
        Role::ListItem,
    )
    .flex()
    .flex_col()
    .min_w_0()
    .gap(px(2.));
    let value = control(field, controls, handle, cx);
    let line = if paragraph {
        v_flex().gap_1().pt(px(6.)).child(head).children(value)
    } else {
        h_flex()
            .gap(px(LABEL_GAP))
            .min_h(px(30.))
            .items_center()
            .child(head.w(px(LABEL_WIDTH)))
            .child(div().flex_1().min_w_0().children(value))
    };
    let mut row = row.child(line);
    if paragraph {
        row = row.col_span_full();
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
    if let Some(mark) = &field.mark {
        let indent = if paragraph {
            0.
        } else {
            LABEL_WIDTH + LABEL_GAP
        };
        row = row.child(
            note(
                &format!("create-field-{}-mark", field.id),
                Role::Alert,
                mark,
            )
            .pl(px(indent))
            .text_size(px(11.5))
            .text_color(cx.theme().danger),
        );
    }
    row.into_any_element()
}

pub fn stop(
    field: &FieldRow,
    disabled: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Option<AnyElement> {
    let stop = field.stop.as_ref()?;
    let _scope = a11y::enter(&format!("create-field-{}", field.id));
    let explanation = note(
        &format!("create-field-{}-stop", field.id),
        Role::Status,
        stop,
    )
    .flex_1()
    .min_w_0();
    let browser = button(
        &format!("create-field-{}-browser", field.id),
        strings::CREATE_IN_BROWSER,
    )
    .linked()
    .height(22.)
    .disabled(disabled)
    .on_click(send(handle, Intent::SubmitCreate));
    Some(
        h_flex()
            .col_span_full()
            .gap(px(10.))
            .mt_2()
            .px_3()
            .py(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_dashed()
            .border_color(cx.theme().border)
            .text_size(px(12.5))
            .text_color(cx.theme().muted_foreground)
            .child(Icon::empty().path(lock_icon()))
            .child(explanation)
            .child(browser)
            .into_any_element(),
    )
}
