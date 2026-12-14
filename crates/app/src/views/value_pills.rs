use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement as _,
    Role, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Window, px,
};
use gpui_component::input::InputState;
use gpui_component::{h_flex, v_flex};
use j4m_core::snapshot::{
    BoardPickerView, EpicGroup, LabelMode, Pill, PillFooter, PillList, PillView, ValueView,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::strings;
use crate::views::{assignee_picker, board_picker, send, type_picker};
use crate::widget::{
    ListStep, button, highlight_frame, list_keys, list_moves, note, popover_panel, quiet_text,
    region, select_option, text_input, tick_glyph,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusTarget {
    Pill(Pill),
    Search(Pill),
    Highlighted(Pill),
    BoardLine,
    BoardFocused,
    FilterText,
    TypeButton,
    AssigneeButton,
}

pub type Pending = Rc<Cell<Option<FocusTarget>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    Issues,
    Board,
}

impl Bar {
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Issues => "issues",
            Self::Board => "board",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Press {
    #[default]
    Idle,
    Label,
    Armed,
}

pub type LabelPress = Rc<Cell<Press>>;

pub fn own_press(
    press: &LabelPress,
) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
    let press = Rc::clone(press);
    move |_, window, cx| {
        press.set(Press::Label);
        let press = Rc::clone(&press);
        window.defer(cx, move |window, cx| {
            window.defer(cx, move |_, _| {
                if press.get() == Press::Label {
                    press.set(Press::Idle);
                }
            });
        });
    }
}

pub fn close_on_click_outside<E: InteractiveElement>(
    element: E,
    press: &LabelPress,
    close: impl Fn(&mut Window) + 'static,
) -> E {
    let down_press = Rc::clone(press);
    let press = Rc::clone(press);
    element
        .on_mouse_down_out(move |_, window, cx| {
            let press = Rc::clone(&down_press);
            window.defer(cx, move |_, _| {
                if press.get() != Press::Label {
                    press.set(Press::Armed);
                }
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, window, _| {
            if press.get() == Press::Armed {
                press.set(Press::Idle);
                close(window);
            }
        })
}

#[derive(Clone, Copy)]
pub struct PillControls<'a> {
    pub bar: Bar,
    pub pending: &'a Pending,
    pub search: &'a Entity<InputState>,
    pub scroll: &'a ScrollHandle,
    pub label_press: &'a LabelPress,
}

const PILL_MAX: f32 = 260.;

#[must_use]
pub fn pill_id(bar: Bar, pill: Pill) -> String {
    format!("{}-pill-{}", bar.prefix(), pill.slug())
}

#[must_use]
pub fn search_id(bar: Bar, pill: Pill) -> String {
    format!("{}-search", pill_id(bar, pill))
}

#[must_use]
pub fn value_prefix(bar: Bar, pill: Pill) -> String {
    format!("{}-value-", pill_id(bar, pill))
}

#[must_use]
pub fn value_id(bar: Bar, pill: Pill, token: &str) -> String {
    format!("{}{token}", value_prefix(bar, pill))
}

#[must_use]
pub fn drawn(target: FocusTarget, pills: &[PillView]) -> bool {
    match target {
        FocusTarget::Search(pill) | FocusTarget::Highlighted(pill) => pills
            .iter()
            .any(|view| view.pill == pill && view.list.is_some()),
        FocusTarget::Pill(_)
        | FocusTarget::BoardLine
        | FocusTarget::BoardFocused
        | FocusTarget::FilterText
        | FocusTarget::TypeButton
        | FocusTarget::AssigneeButton => true,
    }
}

#[must_use]
pub fn abandoned(
    target: FocusTarget,
    before: Option<(Bar, &[PillView])>,
    now: Option<(Bar, &[PillView])>,
) -> bool {
    if !matches!(target, FocusTarget::Search(_) | FocusTarget::Highlighted(_)) {
        return false;
    }
    let Some((bar, pills)) = now else {
        return true;
    };
    before.is_some_and(|(held, listed)| {
        held != bar || (drawn(target, listed) && !drawn(target, pills))
    })
}

#[must_use]
pub fn target_id(
    bar: Bar,
    target: FocusTarget,
    pills: &[PillView],
    picker: Option<&BoardPickerView>,
) -> String {
    match target {
        FocusTarget::BoardLine => board_picker::PICKER_ID.to_owned(),
        FocusTarget::BoardFocused => picker
            .and_then(board_picker::focused_row)
            .map_or_else(|| board_picker::PICKER_ID.to_owned(), |(id, _)| id),
        FocusTarget::FilterText => format!("{}-filter-text", bar.prefix()),
        FocusTarget::TypeButton => type_picker::BUTTON_ID.to_owned(),
        FocusTarget::AssigneeButton => assignee_picker::BUTTON_ID.to_owned(),
        FocusTarget::Pill(pill) => pill_id(bar, pill),
        FocusTarget::Search(pill) => search_id(bar, pill),
        FocusTarget::Highlighted(pill) => pills
            .iter()
            .find(|view| view.pill == pill)
            .and_then(|view| view.list.as_ref())
            .and_then(|list| list.highlight.as_ref())
            .map_or_else(|| search_id(bar, pill), |token| value_id(bar, pill, token)),
    }
}

#[must_use]
pub fn child_index(list: &PillList, token: &str) -> Option<usize> {
    let mut index = 0;
    let mut group = None;
    for value in &list.values {
        if value.group.is_some() && value.group != group {
            group = value.group;
            index += 1;
        }
        if value.token == token {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn can_step(list: &PillList, down: bool) -> bool {
    let at = list
        .highlight
        .as_ref()
        .and_then(|token| list.values.iter().position(|value| &value.token == token));
    match at {
        None => !list.values.is_empty(),
        Some(at) if down => at + 1 < list.values.len(),
        Some(at) => at > 0,
    }
}

fn remove_name(view: &PillView) -> String {
    format!("Remove {} filter", view.name)
}

fn group_header(id: &str, group: EpicGroup, cx: &App) -> AnyElement {
    let (slug, text) = match group {
        EpicGroup::Open => ("open", copy::OPEN_EPICS),
        EpicGroup::Done => ("done", copy::DONE_EPICS),
    };
    note(&format!("{id}-group-{slug}"), Role::Heading, text)
        .px_2()
        .pt_1()
        .text_xs()
        .text_color(quiet_text(false, cx))
        .into_any_element()
}

fn value_row(
    bar: Bar,
    pill: Pill,
    value: &ValueView,
    highlighted: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let id = value_id(bar, pill, &value.token);
    let text = format!("{} {}", tick_glyph(value.ticked), value.text);
    let zero = value.count == Some(0);
    let option = select_option(&id, &value.label)
        .role(Role::CheckBox)
        .text(&text)
        .selected(value.ticked)
        .toggled(value.ticked)
        .muted(zero)
        .on_click(send(
            handle,
            Intent::ToggleValue {
                pill,
                token: value.token.clone(),
            },
        ));
    let count = value.count.map(|count| {
        let shown = note(&format!("{id}-count"), Role::Label, &count.to_string())
            .px_2()
            .text_xs();
        if zero {
            shown.text_color(quiet_text(highlighted, cx))
        } else {
            shown
        }
    });
    highlight_frame(h_flex().items_center().justify_between(), highlighted, cx)
        .child(gpui::div().flex_1().child(option))
        .children(count)
        .into_any_element()
}

fn mode_choice(
    bar: Bar,
    mode: LabelMode,
    current: LabelMode,
    handle: &Rc<CoreHandle>,
) -> AnyElement {
    let (slug, label) = match mode {
        LabelMode::Any => ("any", copy::HAS_ANY_OF),
        LabelMode::All => ("all", copy::HAS_ALL_OF),
    };
    let id = format!("{}-mode-{slug}", pill_id(bar, Pill::Label));
    select_option(&id, label)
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
    controls: PillControls,
    cx: &App,
) -> AnyElement {
    let id = pill_id(controls.bar, pill);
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
        let pending = Rc::clone(controls.pending);
        let clear = send(handle, Intent::ClearPill { pill });
        line = line.child(
            button(&format!("{id}-clear"), copy::CLEAR_PILL)
                .ghost()
                .role(Role::Link)
                .on_click(move |window, app| {
                    pending.set(Some(FocusTarget::Search(pill)));
                    clear(window, app);
                }),
        );
    }
    line.into_any_element()
}

fn values_region(
    view: &PillView,
    list: &PillList,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    cx: &App,
) -> AnyElement {
    let pill = view.pill;
    let bar = controls.bar;
    let id = pill_id(bar, pill);
    let list_id = format!("{id}-list");
    let mut body = region(&list_id, &view.name, Role::List)
        .flex()
        .flex_col()
        .debug_selector({
            let list_id = list_id.clone();
            move || list_id
        })
        .max_h(px(240.))
        .overflow_y_scroll()
        .track_scroll(controls.scroll);
    let active = list
        .highlight
        .as_deref()
        .map(|token| value_id(bar, pill, token));
    a11y::update(&list_id, |node| {
        node.active_descendant = active;
        node.multiselectable = true;
    });
    let mut group = None;
    for value in &list.values {
        if value.group.is_some() && value.group != group {
            group = value.group;
            if let Some(group) = group {
                body = body.child(group_header(&id, group, cx));
            }
        }
        let highlighted = list.highlight.as_deref() == Some(value.token.as_str());
        body = body.child(value_row(bar, pill, value, highlighted, handle, cx));
    }
    body.into_any_element()
}

fn open_list(
    view: &PillView,
    list: &PillList,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    cx: &App,
) -> AnyElement {
    let pill = view.pill;
    let bar = controls.bar;
    let id = pill_id(bar, pill);
    let mut panel = popover_panel(cx).child(text_input(
        &search_id(bar, pill),
        &list.search.label,
        controls.search,
    ));
    if let Some(current) = list.mode {
        panel = panel.child(
            region(&format!("{id}-mode"), strings::LABEL_MODE, Role::RadioGroup)
                .flex()
                .flex_row()
                .child(mode_choice(bar, LabelMode::Any, current, handle))
                .child(mode_choice(bar, LabelMode::All, current, handle)),
        );
    }
    if let Some(empty) = &list.empty {
        return panel
            .child(note(&format!("{id}-empty"), Role::Status, empty))
            .into_any_element();
    }
    if let Some(nothing) = &list.nothing {
        panel = panel.child(note(&format!("{id}-nothing"), Role::Status, nothing));
    } else {
        panel = panel.child(values_region(view, list, handle, controls, cx));
    }
    panel
        .child(footer(pill, list, handle, controls, cx))
        .child(
            note(&format!("{id}-hint"), Role::Label, copy::PILL_KEY_HINT)
                .text_xs()
                .text_color(quiet_text(false, cx)),
        )
        .into_any_element()
}

fn step_from_value(
    pill: Pill,
    values: &str,
    list: &PillList,
    down: bool,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    window: &Window,
) {
    if can_step(list, down) && a11y::focused_id(window).is_some_and(|id| id.starts_with(values)) {
        pending.set(Some(FocusTarget::Highlighted(pill)));
    }
    handle.send(Intent::MoveValueHighlight { down });
}

fn close_to_pill(pill: Pill, handle: &Rc<CoreHandle>, pending: &Pending) {
    pending.set(Some(FocusTarget::Pill(pill)));
    handle.send(Intent::ClosePill);
}

fn wire_list_keys(
    wrapper: gpui::Stateful<gpui::Div>,
    pill: Pill,
    list: &PillList,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
) -> gpui::Stateful<gpui::Div> {
    let list_for_keys = list.clone();
    let values = value_prefix(controls.bar, pill);
    let key_handle = Rc::clone(handle);
    let key_pending = Rc::clone(controls.pending);
    let step_handle = Rc::clone(handle);
    let step: ListStep = Rc::new(move |down, _, _| {
        step_handle.send(Intent::MoveValueHighlight { down });
    });
    let esc_handle = Rc::clone(handle);
    let esc_pending = Rc::clone(controls.pending);
    let close: Rc<dyn Fn()> = Rc::new(move || close_to_pill(pill, &esc_handle, &esc_pending));
    let out_handle = Rc::clone(handle);
    let wrapper = close_on_click_outside(wrapper, controls.label_press, move |_| {
        out_handle.send(Intent::ClosePill);
    });
    list_keys(
        list_moves(wrapper, step, Rc::clone(&close)),
        move |down, window, _| {
            step_from_value(
                pill,
                &values,
                &list_for_keys,
                down,
                &key_handle,
                &key_pending,
                window,
            );
        },
        close,
        |key| matches!(key, "j" | "k" | "/"),
    )
}

fn render_pill(
    view: &PillView,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    cx: &App,
) -> AnyElement {
    let pill = view.pill;
    let id = pill_id(controls.bar, pill);
    let open = view.open;
    let toggle = send(handle, Intent::TogglePill { pill });
    let focus = Rc::clone(controls.pending);
    let mut head = h_flex()
        .gap_1()
        .items_center()
        .capture_any_mouse_down(own_press(controls.label_press))
        .child(
            button(&id, &view.label)
                .clipped(&view.label, PILL_MAX)
                .selected(view.applied)
                .disabled(!view.enabled)
                .expanded(open)
                .toggled(open)
                .on_click(move |window, app| {
                    if !open {
                        focus.set(Some(FocusTarget::Search(pill)));
                    }
                    toggle(window, app);
                }),
        );
    if view.applied {
        let focus = Rc::clone(controls.pending);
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
    let mut wrapper = v_flex().id(format!("{id}-wrapper")).gap_1().child(head);
    if let Some(list) = &view.list {
        wrapper = wire_list_keys(wrapper, pill, list, handle, controls)
            .child(open_list(view, list, handle, controls, cx));
    }
    wrapper.into_any_element()
}

pub fn render(
    pills: &[PillView],
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    cx: &App,
) -> Vec<AnyElement> {
    pills
        .iter()
        .map(|view| render_pill(view, handle, controls, cx))
        .collect()
}
