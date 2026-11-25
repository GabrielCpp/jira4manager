use std::rc::Rc;

use adf::DescriptionView;
use gpui::{
    AnyElement, App, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, Styled as _, div,
};
use gpui_component::input::TextareaState;
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{ContentView, EditorView, Tab};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::description::{self, Reveal};
use crate::views::send;
use crate::widgets::{Btn, button, danger_text, note, region, region_of, ring_color, text_area};
use crate::{a11y, strings};

pub struct EditorParts<'a> {
    pub field: &'a Entity<TextareaState>,
    pub preview: &'a FocusHandle,
}

struct Target<'a> {
    prefix: &'a str,
    key: &'a str,
    field: &'a str,
    text: &'a Entity<TextareaState>,
    handle: &'a Rc<CoreHandle>,
}

impl Target<'_> {
    fn with_text(
        &self,
        control: Btn,
        intent: impl Fn(String, String, String) -> Intent + 'static,
    ) -> Btn {
        let handle = Rc::clone(self.handle);
        let state = self.text.clone();
        let key = self.key.to_owned();
        let field = self.field.to_owned();
        control.on_click(move |_, cx| {
            let text = state.read(cx).value().to_string();
            handle.send(intent(key.clone(), field.clone(), text));
        })
    }

    fn tab(&self, id: String, label: &str, tab: Tab, shown: Tab, reveal: &Reveal, cx: &App) -> Div {
        let selected = tab == shown;
        let control = button(&id, label)
            .role(Role::Tab)
            .ghost()
            .selected(selected);
        let control = self.with_text(control, move |key, field, text| Intent::ChooseContentTab {
            key,
            field,
            tab,
            text,
        });
        let under = if selected {
            ring_color(cx)
        } else {
            cx.theme().transparent
        };
        reveal.track(id, control).border_b_2().border_color(under)
    }

    fn tabs(&self, name: &str, shown: Tab, reveal: &Reveal, cx: &App) -> Div {
        let prefix = self.prefix;
        let list = region(
            &format!("{prefix}-editor-tabs"),
            &copy::editor_tabs_label(name),
            Role::TabList,
        )
        .flex()
        .gap_1()
        .child(self.tab(
            format!("{prefix}-editor-write"),
            copy::WRITE,
            Tab::Write,
            shown,
            reveal,
            cx,
        ))
        .child(self.tab(
            format!("{prefix}-editor-preview-tab"),
            copy::PREVIEW,
            Tab::Preview,
            shown,
            reveal,
            cx,
        ));
        h_flex()
            .w_full()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(list)
            .child(
                note(
                    &format!("{prefix}-editor-hint"),
                    Role::Note,
                    copy::MARKDOWN_HINT,
                )
                .text_xs()
                .text_color(cx.theme().muted_foreground),
            )
    }

    fn footer(&self, reveal: &Reveal, cx: &App) -> Div {
        let prefix = self.prefix;
        let cancel_id = format!("{prefix}-editor-cancel");
        let cancel = button(&cancel_id, strings::CANCEL).on_click(send(
            self.handle,
            Intent::CancelContentEdit {
                key: self.key.to_owned(),
                field: self.field.to_owned(),
            },
        ));
        let save_id = format!("{prefix}-editor-save");
        let save = button(&save_id, copy::SAVE)
            .primary()
            .shortcut(strings::CTRL_ENTER);
        let save = self.with_text(save, |key, field, text| Intent::SubmitContent {
            key,
            field,
            text,
        });
        h_flex()
            .w_full()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap_2()
            .child(
                note(
                    &format!("{prefix}-editor-saved-as"),
                    Role::Note,
                    copy::SAVED_AS_RICH_TEXT,
                )
                .flex_auto()
                .min_w_0()
                .text_xs()
                .text_color(cx.theme().muted_foreground),
            )
            .child(
                h_flex()
                    .min_w_0()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(reveal.track(cancel_id, cancel).flex_none())
                    .child(reveal.track(save_id, save).flex_none()),
            )
    }
}

fn preview(
    content: &ContentView,
    view: Option<&DescriptionView>,
    focus: &FocusHandle,
    key: &str,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let prefix = &content.prefix;
    let id = format!("{prefix}-editor-preview");
    let focus = focus.clone().tab_index(0).tab_stop(true);
    let stored = focus.clone();
    let ring = ring_color(cx);
    let drawn = description::render_view(
        &format!("{prefix}-preview"),
        view.unwrap_or(&DescriptionView::Empty),
        &content.empty_text,
        key,
        reveal,
        handle,
        cx,
    );
    let selector = id.clone();
    let area = region_of(div(), &id, copy::PREVIEW, Role::Document)
        .debug_selector(move || selector)
        .track_focus(&focus)
        .w_full()
        .min_w_0()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().border)
        .focus(move |style| style.border_color(ring))
        .child(drawn);
    a11y::update(&id, |node| node.focus = Some(stored));
    reveal.track(id, area).w_full()
}

pub fn render(
    content: &ContentView,
    editor: &EditorView,
    key: &str,
    parts: &EditorParts<'_>,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let prefix = &content.prefix;
    let _scope = a11y::enter(&format!("{prefix}-editor"));
    let target = Target {
        prefix,
        key,
        field: &content.field,
        text: parts.field,
        handle,
    };
    let mut column = v_flex().w_full().min_w_0().gap_2().child(target.tabs(
        &content.name,
        editor.tab,
        reveal,
        cx,
    ));
    column = match editor.tab {
        Tab::Write => {
            let id = format!("{prefix}-editor-field");
            let field = div()
                .w_full()
                .border_1()
                .border_color(ring_color(cx))
                .rounded_md()
                .child(text_area(&id, &content.name, parts.field));
            column.child(reveal.track(id, field).w_full())
        }
        Tab::Preview => column.child(preview(
            content,
            editor.preview.as_ref(),
            parts.preview,
            key,
            reveal,
            handle,
            cx,
        )),
    };
    if let Some(message) = &editor.message {
        column = column.child(
            note(&format!("{prefix}-editor-message"), Role::Alert, message)
                .text_color(danger_text(cx)),
        );
    }
    column.child(target.footer(reveal, cx)).into_any_element()
}
