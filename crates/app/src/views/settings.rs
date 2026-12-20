use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, Window,
};
use gpui_component::{ActiveTheme as _, FocusTrapElement as _, h_flex, v_flex};
use j4m_core::snapshot::SettingsView;
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::folder_picker::FolderPicker;
use crate::views::detail_pane::PaneFit;
use crate::views::send;
use crate::widget::{button, live_note, note, region, switch_row};
use crate::{strings, widget};

pub const PANE_ID: &str = "settings-pane";
pub const CLOSE_ID: &str = "settings-close";
pub const SWITCH_ID: &str = "settings-keep-copy";
pub const CHOOSE_ID: &str = "settings-choose-folder";
pub const FOLDER_ID: &str = "settings-folder";
pub const PREFIX: &str = "settings-";

pub struct Host {
    pub picker: Arc<dyn FolderPicker>,
    pub trap: FocusHandle,
}

impl Host {
    pub fn new(picker: Arc<dyn FolderPicker>, cx: &mut App) -> Self {
        Self {
            picker,
            trap: cx.focus_handle(),
        }
    }
}

fn press(
    handle: &Rc<CoreHandle>,
    control: &'static str,
    intent: Intent,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let send = send(handle, intent);
    move |window, cx| {
        a11y::focus(control, window, cx);
        send(window, cx);
    }
}

pub fn render(
    view: &SettingsView,
    fit: PaneFit,
    covering: bool,
    trap: &FocusHandle,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let close = button(CLOSE_ID, strings::CLOSE)
        .tooltip(strings::CLOSE_TIP)
        .on_click(send(handle, Intent::CloseSettings));
    let head = h_flex()
        .flex_none()
        .justify_between()
        .items_center()
        .gap_2()
        .px_4()
        .py_2()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(note("settings-title", Role::Heading, strings::SETTINGS).text_lg())
        .child(close);
    let body = v_flex()
        .id("settings-body")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_4()
        .gap_3()
        .child(note(
            "settings-kept-copy",
            Role::Heading,
            strings::KEPT_COPY,
        ))
        .child(
            switch_row(
                SWITCH_ID,
                strings::KEEP_COPY,
                view.on,
                view.busy || view.deleting,
                cx,
            )
            .disabled(view.deleting)
            .on_click(press(handle, SWITCH_ID, Intent::PressKeepCopy)),
        )
        .children(lines(view.on, cx))
        .children(
            view.write_failed
                .as_deref()
                .map(|line| alert("settings-write-failed", line, cx)),
        )
        .children(
            view.refusal
                .as_deref()
                .map(|refusal| alert("settings-refused", refusal, cx)),
        )
        .child(widget::field_label(FOLDER_ID, strings::FOLDER))
        .child(
            h_flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    button(CHOOSE_ID, strings::CHOOSE_FOLDER)
                        .pending(view.deleting)
                        .disabled(view.deleting)
                        .on_click(press(handle, CHOOSE_ID, Intent::ChooseFolder)),
                )
                .child(
                    note(FOLDER_ID, Role::Label, &view.folder)
                        .min_w_0()
                        .text_sm(),
                ),
        );
    let panel = fit.size(
        region(PANE_ID, strings::SETTINGS, Role::Group)
            .flex()
            .flex_col()
            .h_full()
            .min_h_0()
            .child(head)
            .child(body),
        cx,
    );
    if covering {
        panel.focus_trap(PANE_ID, trap).into_any_element()
    } else {
        panel.into_any_element()
    }
}

fn alert(id: &'static str, text: &str, cx: &App) -> impl IntoElement {
    live_note(id, Role::Alert, text)
        .text_sm()
        .text_color(cx.theme().danger)
}

fn lines(on: bool, cx: &App) -> Vec<AnyElement> {
    let shown: &[(&str, Role, &str)] = if on {
        &[
            ("settings-holds", Role::Status, copy::HOLDS_WHAT_WAS_SHOWN),
            ("settings-not-encrypted", Role::Status, copy::NOT_ENCRYPTED),
        ]
    } else {
        &[("settings-nothing-kept", Role::Label, copy::NOTHING_KEPT)]
    };
    shown
        .iter()
        .map(|(id, role, text)| {
            live_note(id, *role, text)
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .into_any_element()
        })
        .collect()
}
