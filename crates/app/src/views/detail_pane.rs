use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Canvas, DispatchPhase, Div, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, MouseUpEvent, ParentElement as _, Role, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, div, px,
};
use gpui_component::input::InputState;
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{CrumbView, PaneBody, PaneView, TitleControl};
use j4m_core::{CoreHandle, Intent};

use crate::views::content_editor::EditorParts;
use crate::views::description::Reveal;
use crate::views::{description, issue_properties, send, status_picker};
use crate::widgets::{button, danger_text, note, region, region_of, ring_color, text_input};
use crate::{a11y, strings};

const MAIN_MIN_WIDTH: f32 = 200.;
const PROPERTIES_WIDTH: f32 = 300.;
const PROPERTIES_MIN_WIDTH: f32 = 240.;
pub const PANE_WIDTH: f32 = 660.;
const PANE_MIN_WIDTH: f32 = MAIN_MIN_WIDTH + PROPERTIES_MIN_WIDTH;

pub struct TitleField<'a> {
    pub state: &'a Entity<InputState>,
    pub pressed_out: &'a Rc<Cell<bool>>,
}

pub struct PaneFields<'a> {
    pub title: TitleField<'a>,
    pub editor: EditorParts<'a>,
}

fn crumb_text(crumb: &CrumbView) -> String {
    let mut parts = vec![crumb.project.as_str()];
    if let Some(kind) = &crumb.issue_type {
        parts.push(kind);
    }
    parts.push(&crumb.key);
    parts.join(" › ")
}

fn heading(text: &str) -> Stateful<Div> {
    note("pane-title", Role::Heading, text).text_lg()
}

fn title(pane: &PaneView, field: &TitleField<'_>, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    let text = pane.title.as_deref().unwrap_or_default();
    match &pane.title_control {
        TitleControl::Absent => region("pane-title-loading", strings::LOADING_ISSUE, Role::Status)
            .h(px(20.))
            .w(px(260.))
            .rounded_sm()
            .bg(cx.theme().muted)
            .into_any_element(),
        TitleControl::Held | TitleControl::Plain => heading(text).into_any_element(),
        TitleControl::Saving => h_flex()
            .gap_2()
            .items_start()
            .child(heading(text).flex_1().min_w_0())
            .child(note("pane-title-saving", Role::Status, strings::SAVING))
            .into_any_element(),
        TitleControl::Editable => button("pane-title", text)
            .role(Role::Heading)
            .title()
            .on_click(send(
                handle,
                Intent::StartTitleEdit {
                    key: pane.key.clone(),
                },
            ))
            .into_any_element(),
        TitleControl::Open { required, .. } => {
            title_field(&pane.key, required.as_deref(), field, handle, cx).into_any_element()
        }
    }
}

fn title_field(
    key: &str,
    required: Option<&str>,
    field: &TitleField<'_>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let cancel = send(
        handle,
        Intent::CancelTitleEdit {
            key: key.to_owned(),
        },
    );
    let pressed_out = Rc::clone(field.pressed_out);
    let mut column = v_flex().gap_1().child(
        div()
            .id("pane-title-box")
            .border_1()
            .border_color(ring_color(cx))
            .rounded_md()
            .on_mouse_down_out(move |_, _, _| pressed_out.set(true))
            .child(text_input(
                "pane-title-field",
                strings::TITLE_FIELD,
                field.state,
            )),
    );
    if let Some(message) = required {
        column = column
            .child(note("pane-title-required", Role::Alert, message).text_color(danger_text(cx)));
    }
    column.child(on_release_outside(field, cancel))
}

fn on_release_outside(
    field: &TitleField<'_>,
    leave: impl Fn(&mut Window, &mut App) + 'static,
) -> Canvas<()> {
    let state = field.state.clone();
    let pressed_out = Rc::clone(field.pressed_out);
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && pressed_out.replace(false)
                    && !menu_focused(&state, window, cx)
                {
                    leave(window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

fn menu_focused(state: &Entity<InputState>, window: &Window, cx: &App) -> bool {
    let input = state.read(cx);
    input.has_selection_focus(window, cx) && !input.focus_handle(cx).is_focused(window)
}

fn header(pane: &PaneView, handle: &Rc<CoreHandle>, cx: &App) -> Div {
    h_flex()
        .gap_2()
        .p_3()
        .child(
            note("pane-crumb", Role::Label, &crumb_text(&pane.crumb))
                .flex_1()
                .min_w_0()
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            button("pane-open-in-browser", strings::OPEN_IN_BROWSER).on_click(send(
                handle,
                Intent::OpenInBrowser {
                    key: pane.key.clone(),
                },
            )),
        )
        .child(button("pane-close", strings::CLOSE).on_click(send(handle, Intent::ClosePane)))
}

fn columns(
    pane: &PaneView,
    fields: &PaneFields<'_>,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> (Div, Option<AnyElement>) {
    let mut main = v_flex()
        .gap_3()
        .child(title(pane, &fields.title, handle, cx));
    if let Some(text) = &pane.note {
        main = main.child(
            note("pane-title-note", Role::Status, text)
                .text_sm()
                .text_color(cx.theme().muted_foreground),
        );
    }
    let mut side = None;
    if pane.saving {
        main = main.child(note("pane-saving", Role::Status, strings::SAVING));
    }
    for content in &pane.held {
        main = main.child(description::render_block(
            content,
            &pane.key,
            &fields.editor,
            reveal,
            handle,
            cx,
        ));
    }
    match &pane.body {
        PaneBody::Loading => {}
        PaneBody::Failed(message) => {
            main = main
                .child(note("pane-error", Role::Alert, message).text_color(cx.theme().danger))
                .child(
                    button("pane-retry", strings::TRY_AGAIN)
                        .on_click(send(handle, Intent::RetryIssue)),
                );
        }
        PaneBody::Shown {
            description: content,
            picker,
            properties,
            paragraphs,
        } => {
            main = main.child(description::render_block(
                content,
                &pane.key,
                &fields.editor,
                reveal,
                handle,
                cx,
            ));
            if !paragraphs.is_empty() {
                main = main.child(issue_properties::paragraphs(
                    paragraphs,
                    &pane.key,
                    &fields.editor,
                    reveal,
                    handle,
                    cx,
                ));
            }
            main = main.child(status_picker::render(&pane.key, picker, handle, cx));
            side = Some(
                issue_properties::properties(properties, &pane.key, handle, cx).into_any_element(),
            );
        }
    }
    (main, side)
}

pub fn render(
    pane: &PaneView,
    fields: &PaneFields<'_>,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("pane");
    let header = header(pane, handle, cx);
    let (main, side) = columns(pane, fields, reveal, handle, cx);
    let mut body = h_flex().flex_1().min_h_0().items_start().child(
        region_of(
            main.flex_1().min_w(px(MAIN_MIN_WIDTH)).h_full().p_3(),
            "pane-main",
            strings::PANE_MAIN,
            Role::Group,
        )
        .debug_selector(|| "pane-main".to_owned())
        .overflow_y_scroll()
        .track_scroll(&reveal.scroll),
    );
    if let Some(side) = side {
        body = body.child(
            div()
                .id("pane-properties-scroll")
                .debug_selector(|| "pane-properties".to_owned())
                .w(px(PROPERTIES_WIDTH))
                .min_w(px(PROPERTIES_MIN_WIDTH))
                .h_full()
                .p_3()
                .border_l_1()
                .border_color(cx.theme().border)
                .overflow_y_scroll()
                .child(side),
        );
    }
    region(
        "issue-pane",
        &format!("{} {}", strings::ISSUE_PANE, pane.key),
        Role::Complementary,
    )
    .debug_selector(|| "issue-pane".to_owned())
    .w(px(PANE_WIDTH))
    .min_w(px(PANE_MIN_WIDTH))
    .h_full()
    .flex()
    .flex_col()
    .border_l_1()
    .border_color(cx.theme().border)
    .child(header)
    .child(body)
}
