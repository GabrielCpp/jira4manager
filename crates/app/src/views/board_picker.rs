use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Hsla, InteractiveElement as _, IntoElement, KeyBinding, MouseButton,
    ParentElement as _, Pixels, Role, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    TextRun, Window, WindowTextSystem, actions, anchored, deferred, div, font, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{BoardIntent, BoardLineView, BoardOptionView, BoardPickerView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::value_pills::{FocusTarget, LabelPress, Pending, Press, own_press};
use crate::widgets::{button, highlight_frame, list_moves, popover_panel, region, select_option};

pub const PICKER_ID: &str = "board-picker";
pub const LIST_ID: &str = "board-picker-list";
const OPTION_PREFIX: &str = "board-option-";
const CONTEXT: &str = "BoardPicker";
const LIST_MIN_WIDTH: f32 = 220.;
const CHEVRON: &str = "\u{25be}";
const CURRENT: &str = "\u{2713}";
const CHECK_WIDTH: f32 = 14.;
const LINE_TEXT: f32 = 12.;
const LINE_CHROME: f32 = 16.;

actions!(board_picker, [LeaveList]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", LeaveList, Some(CONTEXT)),
        KeyBinding::new("shift-tab", LeaveList, Some(CONTEXT)),
    ]);
}

#[derive(Clone, Copy)]
pub struct PickerControls<'a> {
    pub pending: &'a Pending,
    pub scroll: &'a ScrollHandle,
    pub press: &'a LabelPress,
    pub max_height: Pixels,
    pub text: &'a Rc<WindowTextSystem>,
}

#[must_use]
pub fn floor_width(tail: &[&str], controls: PickerControls, cx: &App) -> Pixels {
    let font = font(cx.theme().font_family.clone());
    let width = |text: &str| {
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        controls
            .text
            .shape_line(text.to_owned().into(), px(LINE_TEXT), &[run], None)
            .width
    };
    tail.iter()
        .chain([&CHEVRON])
        .fold(px(LINE_CHROME), |sum, text| sum + width(text))
}

#[must_use]
pub fn option_id(board: u64) -> String {
    format!("{OPTION_PREFIX}{board}")
}

#[must_use]
pub fn focused_row(picker: &BoardPickerView) -> Option<(String, usize)> {
    let focused = picker.focused?;
    let at = picker.rows.iter().position(|row| row.id == focused)?;
    Some((option_id(focused), at))
}

fn can_step(picker: &BoardPickerView, down: bool) -> bool {
    focused_row(picker).is_some_and(|(_, at)| {
        if down {
            at + 1 < picker.rows.len()
        } else {
            at > 0
        }
    })
}

fn send_focusing(
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    target: FocusTarget,
    intent: BoardIntent,
) {
    pending.set(Some(target));
    handle.send(Intent::Board(intent));
}

fn close(handle: &Rc<CoreHandle>, pending: &Pending) {
    send_focusing(
        handle,
        pending,
        FocusTarget::BoardLine,
        BoardIntent::ClosePicker,
    );
}

fn step(picker: &BoardPickerView, down: bool, handle: &Rc<CoreHandle>, pending: &Pending) {
    if can_step(picker, down) {
        send_focusing(
            handle,
            pending,
            FocusTarget::BoardFocused,
            BoardIntent::MovePicker { down },
        );
    }
}

fn option_row(
    row: &BoardOptionView,
    focused: bool,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    cx: &App,
) -> AnyElement {
    let id = option_id(row.id);
    let board = row.id;
    let check = format!("{id}-check");
    let body = h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(
            div()
                .flex_none()
                .w(px(CHECK_WIDTH))
                .when(row.current, |slot| {
                    slot.child(div().debug_selector(move || check).child(CURRENT))
                }),
        )
        .child(div().min_w_0().truncate().child(row.label.clone()));
    let pressed_id = id.clone();
    let press_handle = Rc::clone(handle);
    let press_pending = Rc::clone(pending);
    let option = select_option(&id, &row.label)
        .body(body)
        .selected(row.current)
        .on_press(move |by, window, _| {
            let on_focused = by == crate::widgets::Press::Keyboard
                && a11y::focused_id(window).as_deref() == Some(pressed_id.as_str());
            let intent = if on_focused {
                BoardIntent::ChooseFocused
            } else {
                BoardIntent::Choose { board }
            };
            send_focusing(
                &press_handle,
                &press_pending,
                FocusTarget::BoardLine,
                intent,
            );
        });
    highlight_frame(h_flex(), focused, cx)
        .child(div().flex_1().child(option))
        .into_any_element()
}

fn list(
    picker: &BoardPickerView,
    handle: &Rc<CoreHandle>,
    controls: PickerControls,
    cx: &App,
) -> impl IntoElement {
    let mut rows = region(LIST_ID, copy::BOARD_LIST, Role::ListBox)
        .flex()
        .flex_col()
        .max_h(controls.max_height)
        .overflow_y_scroll()
        .track_scroll(controls.scroll);
    for row in &picker.rows {
        let focused = picker.focused == Some(row.id);
        rows = rows.child(option_row(row, focused, handle, controls.pending, cx));
    }
    let press = Rc::clone(controls.press);
    let down_press = Rc::clone(&press);
    let out_handle = Rc::clone(handle);
    let out_pending = Rc::clone(controls.pending);
    let panel = popover_panel(cx)
        .id("board-picker-panel")
        .occlude()
        .min_w(px(LIST_MIN_WIDTH))
        .shadow_lg()
        .text_size(px(13.))
        .child(rows)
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
                if holds_no_other_focus(window) {
                    out_pending.set(Some(FocusTarget::BoardLine));
                }
                out_handle.send(Intent::Board(BoardIntent::ClosePicker));
            }
        });
    deferred(anchored().snap_to_window().child(panel)).with_priority(1)
}

fn holds_no_other_focus(window: &Window) -> bool {
    a11y::focused_id(window).is_none_or(|id| id.starts_with(OPTION_PREFIX))
}

fn trigger(
    line: &BoardLineView,
    picker: &BoardPickerView,
    body: impl IntoElement,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
) -> impl IntoElement {
    let open = picker.open;
    let handle = Rc::clone(handle);
    let pending = Rc::clone(pending);
    button(PICKER_ID, &copy::board_picker_label(&line.text()))
        .line(
            h_flex()
                .min_w_0()
                .items_center()
                .gap_1()
                .text_size(px(LINE_TEXT))
                .child(body)
                .child(div().flex_none().child(CHEVRON)),
        )
        .expanded(open)
        .on_click(move |_, _| {
            let (target, intent) = if open {
                (FocusTarget::BoardLine, BoardIntent::ClosePicker)
            } else {
                (FocusTarget::BoardFocused, BoardIntent::OpenPicker)
            };
            send_focusing(&handle, &pending, target, intent);
        })
}

pub fn render(
    line: &BoardLineView,
    picker: &BoardPickerView,
    body: impl IntoElement,
    handle: &Rc<CoreHandle>,
    controls: PickerControls,
    cx: &App,
) -> AnyElement {
    let anchor = v_flex()
        .id("board-picker-anchor")
        .min_w_0()
        .child(
            div()
                .flex()
                .min_w_0()
                .capture_any_mouse_down(own_press(controls.press))
                .child(trigger(line, picker, body, handle, controls.pending)),
        )
        .when(picker.open, |anchor| anchor.key_context(CONTEXT));
    if !picker.open {
        return anchor.into_any_element();
    }
    let keys = picker.clone();
    let key_handle = Rc::clone(handle);
    let key_pending = Rc::clone(controls.pending);
    let moves = picker.clone();
    let move_handle = Rc::clone(handle);
    let move_pending = Rc::clone(controls.pending);
    let esc_handle = Rc::clone(handle);
    let esc_pending = Rc::clone(controls.pending);
    let leave_handle = Rc::clone(handle);
    let leave_pending = Rc::clone(controls.pending);
    list_moves(
        anchor,
        Rc::new(move |down| step(&moves, down, &move_handle, &move_pending)),
        Rc::new(move || close(&esc_handle, &esc_pending)),
    )
    .on_action(move |_: &LeaveList, _, _| close(&leave_handle, &leave_pending))
    .on_key_down(move |event, window, cx| {
        if event.keystroke.modifiers.modified() || a11y::text_input_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => step(&keys, true, &key_handle, &key_pending),
            "up" => step(&keys, false, &key_handle, &key_pending),
            "escape" => close(&key_handle, &key_pending),
            "j" | "k" | "/" | "c" => {}
            _ => return,
        }
        cx.stop_propagation();
    })
    .child(div().child(list(picker, handle, controls, cx)))
    .into_any_element()
}
