use std::rc::Rc;

use gpui::{
    App, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Role, Styled as _,
    div,
};
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::PickerView;
use j4m_core::{CoreHandle, Intent};

use crate::views::description::Reveal;
use crate::views::send;
use crate::widget::{button, danger_text, note, ring_color, select, select_option};
use crate::{a11y, strings};

pub fn render(
    issue_key: &str,
    picker: &PickerView,
    focus: &FocusHandle,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("status-picker");
    let mut body = select("status-options", strings::CHANGE_STATUS)
        .gap_1()
        .track_focus(focus)
        .border_1()
        .border_color(cx.theme().transparent)
        .rounded_md()
        .focus_visible(|style| style.border_color(ring_color(cx)))
        .on_key_down(|event, _, cx| {
            let steps = matches!(event.keystroke.key.as_str(), "j" | "k" | "up" | "down");
            if steps && !event.keystroke.modifiers.modified() {
                cx.stop_propagation();
            }
        });
    a11y::update("status-options", |node| node.focus = Some(focus.clone()));
    match picker {
        PickerView::Loading => {
            body = body.child(note(
                "status-loading",
                Role::Status,
                strings::LOADING_STATUSES,
            ));
        }
        PickerView::Ready { options, disabled } => {
            for option in options {
                let id = format!("status-{}", option.status_id);
                let choice = select_option(&id, &option.name)
                    .disabled(*disabled)
                    .on_click(send(
                        handle,
                        Intent::PickStatus {
                            key: issue_key.to_owned(),
                            status_id: option.status_id.clone(),
                        },
                    ));
                body = body.child(reveal.track(id, choice));
            }
        }
        PickerView::Empty(text) => {
            body = body.child(note("status-empty", Role::Status, text));
        }
        PickerView::Failed(message) => {
            body = body
                .child(note("status-error", Role::Alert, message).text_color(danger_text(cx)))
                .child(
                    button("status-retry", strings::RETRY)
                        .on_click(send(handle, Intent::RetryTransitions)),
                );
        }
    }
    v_flex()
        .gap_2()
        .child(div().text_sm().child(strings::CHANGE_STATUS))
        .child(reveal.track("status-options".to_owned(), body))
}
