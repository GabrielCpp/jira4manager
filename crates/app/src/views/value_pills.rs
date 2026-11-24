use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, Role, StatefulInteractiveElement as _,
    Styled as _, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{LabelMode, Pill, PillFooter, PillList, PillView, ValueView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::strings;
use crate::views::send;
use crate::widgets::{button, note, quiet_text, region, select_option};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusTarget {
    Pill(Pill),
    FirstValue(Pill),
}

pub type Pending = Rc<Cell<Option<FocusTarget>>>;

#[must_use]
pub fn pill_id(pill: Pill) -> String {
    format!("issues-pill-{}", pill.slug())
}

#[must_use]
pub fn value_id(pill: Pill, token: &str) -> String {
    format!("{}-value-{token}", pill_id(pill))
}

#[must_use]
pub fn target_id(target: FocusTarget, pills: &[PillView]) -> String {
    match target {
        FocusTarget::Pill(pill) => pill_id(pill),
        FocusTarget::FirstValue(pill) => pills
            .iter()
            .find(|view| view.pill == pill)
            .and_then(|view| view.list.as_ref())
            .and_then(|list| list.values.first())
            .map_or_else(|| pill_id(pill), |value| value_id(pill, &value.token)),
    }
}

fn remove_name(view: &PillView) -> String {
    format!("Remove {} filter", view.name)
}

fn tick_glyph(ticked: bool) -> &'static str {
    if ticked { "☑" } else { "☐" }
}

fn value_option(pill: Pill, value: &ValueView, handle: &Rc<CoreHandle>) -> crate::widgets::Btn {
    let text = format!("{} {}", tick_glyph(value.ticked), value.text);
    select_option(&value_id(pill, &value.token), &value.text)
        .role(Role::CheckBox)
        .text(&text)
        .selected(value.ticked)
        .toggled(value.ticked)
        .on_click(send(
            handle,
            Intent::ToggleValue {
                pill,
                token: value.token.clone(),
            },
        ))
}

fn mode_choice(mode: LabelMode, current: LabelMode, handle: &Rc<CoreHandle>) -> AnyElement {
    let (id, label) = match mode {
        LabelMode::Any => ("issues-pill-label-mode-any", copy::HAS_ANY_OF),
        LabelMode::All => ("issues-pill-label-mode-all", copy::HAS_ALL_OF),
    };
    select_option(id, label)
        .role(Role::RadioButton)
        .selected(mode == current)
        .toggled(mode == current)
        .on_click(send(handle, Intent::SetLabelMode { mode }))
        .into_any_element()
}

fn footer(
    pill: Pill,
    list: &PillList,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    cx: &App,
) -> AnyElement {
    let id = pill_id(pill);
    let text = match list.footer {
        PillFooter::Pick => copy::PICK_ONE_OR_MORE.to_owned(),
        PillFooter::Selected(count) => copy::selected_count(count),
    };
    let mut line = h_flex().gap_2().items_center().child(
        note(&format!("{id}-footer"), Role::Status, &text)
            .text_xs()
            .text_color(quiet_text(false, cx)),
    );
    if matches!(list.footer, PillFooter::Selected(_)) {
        let pending = Rc::clone(pending);
        let clear = send(handle, Intent::ClearPill { pill });
        line = line.child(
            button(&format!("{id}-clear"), copy::CLEAR_PILL)
                .ghost()
                .role(Role::Link)
                .on_click(move |window, app| {
                    pending.set(Some(FocusTarget::FirstValue(pill)));
                    clear(window, app);
                }),
        );
    }
    line.into_any_element()
}

fn open_list(
    view: &PillView,
    list: &PillList,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    cx: &App,
) -> AnyElement {
    let pill = view.pill;
    let id = pill_id(pill);
    let theme = cx.theme();
    let mut body = region(&format!("{id}-list"), &view.name, Role::List)
        .flex()
        .flex_col()
        .max_h(px(240.))
        .overflow_y_scroll();
    if let Some(current) = list.mode {
        body = body.child(
            region(&format!("{id}-mode"), strings::LABEL_MODE, Role::RadioGroup)
                .flex()
                .flex_row()
                .child(mode_choice(LabelMode::Any, current, handle))
                .child(mode_choice(LabelMode::All, current, handle)),
        );
    }
    if let Some(empty) = &list.empty {
        body = body.child(note(&format!("{id}-empty"), Role::Status, empty));
    }
    for value in &list.values {
        body = body.child(value_option(pill, value, handle));
    }
    v_flex()
        .gap_1()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .child(body)
        .child(footer(pill, list, handle, pending, cx))
        .into_any_element()
}

fn render_pill(
    view: &PillView,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    cx: &App,
) -> AnyElement {
    let pill = view.pill;
    let id = pill_id(pill);
    let mut head = h_flex().gap_1().items_center().child(
        button(&id, &view.label)
            .selected(view.applied)
            .disabled(!view.enabled)
            .expanded(view.open)
            .toggled(view.open)
            .on_click(send(handle, Intent::TogglePill { pill })),
    );
    if view.applied {
        let focus = Rc::clone(pending);
        let remove = send(handle, Intent::RemovePill { pill });
        head = head.child(
            button(&format!("{id}-remove"), &remove_name(view))
                .text("×")
                .disabled(!view.enabled)
                .on_click(move |window, app| {
                    focus.set(Some(FocusTarget::Pill(pill)));
                    remove(window, app);
                }),
        );
    }
    let mut wrapper = v_flex().gap_1().child(head);
    if let Some(list) = &view.list {
        wrapper = wrapper.child(open_list(view, list, handle, pending, cx));
    }
    wrapper.into_any_element()
}

pub fn render(
    pills: &[PillView],
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    cx: &App,
) -> Vec<AnyElement> {
    pills
        .iter()
        .map(|view| render_pill(view, handle, pending, cx))
        .collect()
}
