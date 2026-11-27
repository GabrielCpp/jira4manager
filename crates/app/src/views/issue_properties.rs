use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, Stateful, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{
    ContentView, EmptyLine, EpicParts, KeyHint, PropertiesView, PropertyControl, PropertyRow,
    Reading, ValueStyle,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::assets::lock_icon;
use crate::views::content_editor::EditorParts;
use crate::views::description::{self, Reveal};
use crate::views::option_list::{self, ListActions};
use crate::views::property_controls::PropertyControls;
use crate::views::send;
use crate::widgets::{
    Btn, avatar, button, chip, danger_text, note, region, ring_color, text_input,
};
use crate::{a11y, strings};

const NAME_WIDTH: f32 = 84.;
pub const LIST_PREFIX: &str = "prop-list";
pub const LIST_ACTIONS: ListActions = ListActions {
    search: |text| Intent::SetPropertySearch { text },
    choose_highlighted: Intent::ChoosePropertyHighlight,
    choose: |token| Intent::ChoosePropertyRow { token },
    step: |down| Intent::MovePropertyHighlight { down },
    retry: Intent::RetryPropertyList,
    close: Intent::ClosePropertyControl,
    clear: None,
    loading: option_list::loading_line,
};

#[must_use]
pub fn value_id(field: &str) -> String {
    format!("prop-{field}-value")
}

#[must_use]
pub fn input_id(field: &str) -> String {
    format!("prop-{field}-input")
}

fn shown(value: &Reading) -> String {
    match value {
        Reading::Text(text) => text.clone(),
        Reading::Chips(chips) => chips.join(", "),
    }
}

fn row_id(row: &PropertyRow) -> String {
    format!("prop-{}", row.id)
}

fn spoken(row: &PropertyRow) -> String {
    let value = shown(&row.value);
    let value = match &row.mark {
        Some(mark) => format!("{value}, {mark}"),
        None => value,
    };
    copy::property_label(&row.name, &value)
}

fn lock(row: &PropertyRow, key: &str, handle: &Rc<CoreHandle>) -> Div {
    let label = copy::locked_label(&row.name, &shown(&row.value));
    div().overflow_hidden().child(
        button(&format!("{}-lock", row_id(row)), &label)
            .text(&shown(&row.value))
            .ghost()
            .mark(&lock_icon())
            .on_click(send(
                handle,
                Intent::OpenInBrowser {
                    key: key.to_owned(),
                },
            )),
    )
}

fn chips(id: &str, texts: &[String], cx: &App) -> Div {
    let mut wrap = h_flex().min_w_0().flex_wrap().gap_1();
    for (at, text) in texts.iter().enumerate() {
        wrap = wrap.child(
            chip(&format!("{id}-chip-{at}"), text, cx)
                .min_w_0()
                .max_w_full()
                .truncate(),
        );
    }
    wrap
}

fn drawn(row: &PropertyRow, cx: &App) -> AnyElement {
    let value = unmarked(row, cx);
    let Some(mark) = &row.mark else {
        return value;
    };
    h_flex()
        .min_w_0()
        .gap_2()
        .child(div().min_w_0().child(value))
        .child(chip(&format!("{}-mark", row_id(row)), mark, cx).flex_none())
        .into_any_element()
}

fn unmarked(row: &PropertyRow, cx: &App) -> AnyElement {
    let id = row_id(row);
    let muted = cx.theme().muted_foreground;
    let line = |text: &str| {
        div()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .child(SharedString::from(text.to_owned()))
    };
    match (&row.value, row.style) {
        (Reading::Chips(texts), _) => chips(&id, texts, cx).into_any_element(),
        (Reading::Text(text), ValueStyle::Chip) => {
            chips(&id, std::slice::from_ref(text), cx).into_any_element()
        }
        (Reading::Text(text), ValueStyle::Person { empty }) => h_flex()
            .min_w_0()
            .gap_2()
            .child(avatar(
                &format!("{id}-avatar"),
                (!empty).then_some(text.as_str()),
                text,
                cx,
            ))
            .child(line(text).when(empty, |this| this.text_color(muted)))
            .into_any_element(),
        (Reading::Text(text), style) => line(text)
            .when(style == ValueStyle::Muted, |this| this.text_color(muted))
            .into_any_element(),
    }
}

fn pressable(
    row: &PropertyRow,
    key: &str,
    expanded: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Btn {
    let mut label = spoken(row);
    if row.control == PropertyControl::Saving {
        label = copy::saving_label(&label);
    }
    let value = button(&value_id(&row.id), &label).body(drawn(row, cx));
    let open = send(
        handle,
        Intent::OpenProperty {
            key: key.to_owned(),
            field: row.id.clone(),
        },
    );
    match row.control {
        PropertyControl::Pick => value.role(Role::ComboBox).expanded(expanded).on_click(open),
        PropertyControl::Input => value.on_click(open),
        PropertyControl::None | PropertyControl::Open { .. } | PropertyControl::Saving => value,
    }
}

fn input(
    row: &PropertyRow,
    key: &str,
    message: Option<&str>,
    parts: &PropertyControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let id = row_id(row);
    let cancel = send(
        handle,
        Intent::CancelProperty {
            key: key.to_owned(),
            field: row.id.clone(),
        },
    );
    let field =
        text_input(&input_id(&row.id), &row.name, &parts.line.state).invalid(message.is_some());
    let boxed = div()
        .id(SharedString::from(format!("{id}-box")))
        .border_1()
        .border_color(ring_color(cx))
        .rounded_md()
        .child(field);
    let mut column = v_flex()
        .gap_1()
        .child(parts.line.leave_on_press_outside(boxed, cancel));
    if let Some(message) = message {
        column = column.child(
            note(&format!("{id}-invalid"), Role::Alert, message)
                .text_xs()
                .text_color(danger_text(cx)),
        );
    }
    column
}

fn value_of(
    row: &PropertyRow,
    key: &str,
    expanded: bool,
    (parts, reveal): (&PropertyControls, &Reveal),
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let id = row_id(row);
    if row.locked {
        return reveal
            .track(format!("{id}-lock"), lock(row, key, handle))
            .into_any_element();
    }
    match &row.control {
        PropertyControl::Open { message, .. } => reveal
            .track(
                input_id(&row.id),
                input(row, key, message.as_deref(), parts, handle, cx),
            )
            .into_any_element(),
        PropertyControl::Pick | PropertyControl::Input | PropertyControl::Saving => reveal
            .track(value_id(&row.id), pressable(row, key, expanded, handle, cx))
            .into_any_element(),
        PropertyControl::None => match &row.value {
            Reading::Text(text) if row.id == "status" => note("pane-status", Role::Label, text)
                .px_1()
                .min_w_0()
                .truncate()
                .into_any_element(),
            Reading::Text(_) | Reading::Chips(_) => {
                let selector = value_id(&row.id);
                div()
                    .debug_selector(move || selector)
                    .px_1()
                    .min_w_0()
                    .child(drawn(row, cx))
                    .into_any_element()
            }
        },
    }
}

fn property(
    row: &PropertyRow,
    key: &str,
    expanded: bool,
    drawn_in: (&PropertyControls, &Reveal),
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let label = spoken(row);
    let selector = row_id(row);
    let line = h_flex()
        .gap_2()
        .min_h(px(32.))
        .child(
            div()
                .w(px(NAME_WIDTH))
                .flex_none()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(SharedString::from(row.name.clone())),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(value_of(row, key, expanded, drawn_in, handle, cx)),
        );
    let mut item = region(&row_id(row), &label, Role::ListItem)
        .debug_selector(move || selector)
        .flex()
        .flex_col()
        .child(line);
    if let Some(text) = &row.note {
        item = item.child(
            note(&format!("{}-note", row_id(row)), Role::Status, text)
                .text_xs()
                .text_color(cx.theme().muted_foreground),
        );
    }
    item
}

fn divider(cx: &App) -> Div {
    div().h(px(1.)).my_2().bg(cx.theme().border)
}

fn line(line: &EmptyLine, handle: &Rc<CoreHandle>) -> impl IntoElement {
    button("empty-fields", &line.text)
        .ghost()
        .expanded(line.revealed)
        .on_click(send(handle, Intent::ToggleEmptyFields))
}

pub(super) fn row_with_list(
    row: &PropertyRow,
    view: &PropertiesView,
    key: &str,
    (parts, reveal): (&PropertyControls, &Reveal),
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let open = view.list.as_deref().filter(|open| open.field == row.id);
    let item = property(row, key, open.is_some(), (parts, reveal), handle, cx);
    let Some(open) = open else {
        return item.into_any_element();
    };
    let panel = option_list::panel(
        open,
        LIST_PREFIX,
        &LIST_ACTIONS,
        &parts.search.state,
        &parts.list_scroll.handle,
        handle,
        cx,
    );
    let with_list = v_flex()
        .child(item)
        .child(reveal.track(option_list::search_id(LIST_PREFIX), panel));
    parts
        .search
        .leave_on_press_outside(with_list, send(handle, Intent::ClosePropertyControl))
        .into_any_element()
}

fn keys(hints: &[KeyHint], cx: &App) -> Stateful<Div> {
    let mut line = region("pane-key-hints", &copy::keys_label(hints), Role::Label)
        .debug_selector(|| "pane-key-hints".to_owned())
        .flex()
        .flex_wrap()
        .gap_x_3()
        .gap_y_1()
        .mt_4()
        .text_xs()
        .text_color(cx.theme().muted_foreground);
    for hint in hints {
        line = line.child(
            h_flex()
                .gap_1()
                .child(
                    div()
                        .px_1()
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded_sm()
                        .child(hint.key),
                )
                .child(hint.action),
        );
    }
    line
}

pub fn properties(
    view: &PropertiesView,
    key: &str,
    parts: &PropertyControls,
    epic: Option<&EpicParts>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("properties");
    let mut list = region("properties", strings::PROPERTIES, Role::List).text_sm();
    let mut divided = false;
    for row in &view.rows {
        if !row.leading && !divided {
            list = list.child(divider(cx));
            divided = true;
        }
        let drawn_in = (parts, &parts.reveal);
        list = list.child(row_with_list(row, view, key, drawn_in, handle, cx));
    }
    if let Some(empty) = &view.line {
        if !divided {
            list = list.child(divider(cx));
        }
        list = list.child(line(empty, handle));
    }
    let updated = epic.and_then(|epic| epic.updated.as_ref()).map(|text| {
        v_flex().child(divider(cx)).child(
            note("pane-updated", Role::Label, text)
                .text_xs()
                .text_color(cx.theme().muted_foreground),
        )
    });
    let hints = epic
        .filter(|epic| !epic.hints.is_empty())
        .map(|epic| keys(&epic.hints, cx));
    v_flex()
        .text_sm()
        .child(list)
        .children(updated)
        .children(hints)
}

pub fn paragraphs(
    views: &[ContentView],
    key: &str,
    parts: &EditorParts<'_>,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let mut section = v_flex().gap_3();
    for view in views {
        section = section.child(description::render_block(
            view, key, parts, reveal, handle, cx,
        ));
    }
    section
}
