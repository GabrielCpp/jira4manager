use std::rc::Rc;

use gpui::{
    App, FocusHandle, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Role, Styled as _, Window, deferred, div, px,
};
use gpui_component::{ActiveTheme as _, FocusTrapElement as _, h_flex, v_flex};
use j4m_core::snapshot::SignOutPromptView;
use j4m_core::{CoreHandle, Intent};

use crate::views::body_walk::Way;
use crate::views::send;
use crate::widget::{button, described, note, region};
use crate::{a11y, strings};

pub const DIALOG_ID: &str = "sign-out-prompt";
pub const TITLE_ID: &str = "sign-out-prompt-title";
pub const DESCRIPTION_ID: &str = "sign-out-prompt-description";
pub const CANCEL_ID: &str = "sign-out-prompt-cancel";
pub const KEEP_ID: &str = "sign-out-prompt-keep";
pub const DELETE_ID: &str = "sign-out-prompt-delete";
pub const SCRIM_ID: &str = "sign-out-prompt-scrim";
pub const WIDTH: f32 = 440.;
pub const PRIORITY: usize = 5;

const STOPS: [&str; 3] = [CANCEL_ID, KEEP_ID, DELETE_ID];

#[must_use]
pub fn owns_focus(id: &str) -> bool {
    STOPS.contains(&id)
}

pub fn hold_focus(deleting: bool, force_cancel: bool, window: &mut Window, cx: &mut App) {
    let focused = a11y::focused_id(window);
    if deleting {
        if focused.as_deref() != Some(DELETE_ID) {
            a11y::focus(DELETE_ID, window, cx);
        }
    } else if force_cancel || !focused.as_deref().is_some_and(owns_focus) {
        a11y::focus(CANCEL_ID, window, cx);
    }
}

pub fn tab(deleting: bool, way: Way, window: &mut Window, cx: &mut App) {
    if deleting {
        a11y::focus(DELETE_ID, window, cx);
        return;
    }
    let at = a11y::focused_id(window).and_then(|id| STOPS.iter().position(|stop| *stop == id));
    let next = match (at, way) {
        (Some(index), Way::Forward) => (index + 1) % STOPS.len(),
        (Some(index), Way::Back) => (index + STOPS.len() - 1) % STOPS.len(),
        (None, Way::Forward) => 0,
        (None, Way::Back) => STOPS.len() - 1,
    };
    a11y::focus(STOPS[next], window, cx);
}

pub fn render(
    view: &SignOutPromptView,
    focus: &FocusHandle,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter(DIALOG_ID);
    let mut cancel = button(CANCEL_ID, strings::CANCEL).disabled(view.deleting);
    let mut keep = button(KEEP_ID, strings::SIGN_OUT_KEEP_COPY).disabled(view.deleting);
    let mut delete = button(
        DELETE_ID,
        if view.deleting {
            strings::DELETING
        } else {
            strings::SIGN_OUT_DELETE_COPY
        },
    )
    .danger()
    .pending(view.deleting)
    .disabled(view.deleting);
    if !view.deleting {
        cancel = cancel.on_click(send(handle, Intent::CancelSignOut));
        keep = keep.on_click(send(handle, Intent::KeepCopyAndSignOut));
        delete = delete.on_click(send(handle, Intent::DeleteCopyAndSignOut));
    }
    let card = described(
        DIALOG_ID,
        region(DIALOG_ID, &view.title, Role::AlertDialog),
        strings::SIGN_OUT_PROMPT_DESCRIPTION,
    )
    .flex()
    .flex_col()
    .w(px(WIDTH))
    .max_w_full()
    .p_4()
    .gap_3()
    .rounded(px(12.))
    .border_1()
    .border_color(cx.theme().border)
    .bg(cx.theme().background)
    .text_color(cx.theme().foreground)
    .shadow_lg()
    .child(
        v_flex()
            .gap_2()
            .child(
                note(TITLE_ID, Role::Heading, &view.title)
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                note(
                    DESCRIPTION_ID,
                    Role::Label,
                    strings::SIGN_OUT_PROMPT_DESCRIPTION,
                )
                .text_sm()
                .text_color(cx.theme().muted_foreground),
            ),
    )
    .child(
        h_flex()
            .justify_end()
            .items_center()
            .gap_2()
            .child(cancel)
            .child(keep)
            .child(delete),
    )
    .focus_trap(DIALOG_ID, focus);
    deferred(
        div()
            .id(SCRIM_ID)
            .debug_selector(|| SCRIM_ID.to_owned())
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .items_center()
            .justify_center()
            .px_4()
            .bg(cx.theme().overlay)
            .child(card),
    )
    .with_priority(PRIORITY)
}
