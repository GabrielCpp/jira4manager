use std::rc::Rc;

use gpui::{AppContext as _, Context, FocusHandle, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};
use j4m_core::snapshot::{ListView, PaneBody, PaneView, PropertiesView, PropertyControl};
use j4m_core::{CoreHandle, Intent};

use crate::a11y;
use crate::views::description::Reveal;
use crate::views::highlight_scroll::HighlightScroll;
use crate::views::inline_input::InlineInput;
use crate::views::shell::Shell;
use crate::views::{issue_properties, option_list};

pub struct OpenInput<'a> {
    pub key: &'a str,
    pub field: &'a str,
    revision: u64,
    text: &'a str,
}

fn properties(pane: &PaneView) -> Option<&PropertiesView> {
    match &pane.body {
        PaneBody::Shown { properties, .. } => Some(properties),
        _ => None,
    }
}

#[must_use]
pub fn open_input(pane: Option<&PaneView>) -> Option<OpenInput<'_>> {
    let pane = pane?;
    properties(pane)?
        .rows
        .iter()
        .find_map(|row| match &row.control {
            PropertyControl::Open { revision, text, .. } => Some(OpenInput {
                key: &pane.key,
                field: &row.id,
                revision: *revision,
                text,
            }),
            _ => None,
        })
}

#[must_use]
pub fn open_list(pane: Option<&PaneView>) -> Option<&ListView> {
    properties(pane?)?.list.as_deref()
}

struct DueFocus {
    value: String,
    holder: Option<FocusHandle>,
}

pub struct PropertyControls {
    pub search: InlineInput<(String, String)>,
    pub line: InlineInput<(u64, String)>,
    pub reveal: Reveal,
    pub list_scroll: HighlightScroll,
    pub status_focus: FocusHandle,
    value_due: Option<DueFocus>,
}

impl PropertyControls {
    pub fn new(
        handle: &Rc<CoreHandle>,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> (Self, [Subscription; 2]) {
        let search = cx.new(|cx| InputState::new(window, cx));
        let line = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = [
            option_list::wire_search(&search, &issue_properties::LIST_ACTIONS, handle, window, cx),
            cx.subscribe_in(&line, window, |shell, state, event: &InputEvent, _, cx| {
                let Some(open) = open_input(shell.pane()) else {
                    return;
                };
                let (key, field) = (open.key.to_owned(), open.field.to_owned());
                match event {
                    InputEvent::Change => shell.send(Intent::SetPropertyText { key, field }),
                    InputEvent::PressEnter { .. } => {
                        let text = state.read(cx).value().to_string();
                        shell.send(Intent::SubmitProperty { key, field, text });
                    }
                    _ => {}
                }
            }),
        ];
        let controls = Self {
            search: InlineInput::new(search),
            line: InlineInput::new(line),
            reveal: Reveal::default(),
            list_scroll: HighlightScroll::default(),
            status_focus: cx.focus_handle(),
            value_due: None,
        };
        (controls, subscriptions)
    }

    pub fn sync(
        &mut self,
        pane: Option<&PaneView>,
        nowhere: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let list = pane
            .zip(open_list(pane))
            .map(|(pane, list)| ((pane.key.clone(), list.field.clone()), String::new()));
        let input = open_input(pane)
            .map(|open| ((open.revision, open.field.to_owned()), open.text.to_owned()));
        let opened = list.is_some() || input.is_some();
        let in_list = a11y::focused_id(window)
            .is_some_and(|id| option_list::holds(issue_properties::LIST_PREFIX, &id))
            || self.search.focus_handle(cx).is_focused(window)
            || window.focused(cx).is_none_or(|focused| focused == *nowhere);
        let in_input = self.line.focus_handle(cx).is_focused(window);
        let list_closed = self.search.sync(list, window, cx);
        let input_closed = self.line.sync(input, window, cx);
        if opened {
            self.value_due = None;
            return;
        }
        let left = list_closed
            .filter(|_| in_list)
            .map(|(_, field)| field)
            .or_else(|| input_closed.filter(|_| in_input).map(|(_, field)| field));
        if let Some(field) = left {
            self.value_due = Some(DueFocus {
                value: issue_properties::value_id(&field),
                holder: window.focused(cx),
            });
        }
    }

    #[must_use]
    pub fn has_due_focus(&self) -> bool {
        self.value_due.is_some()
    }

    pub fn focus_due(
        &mut self,
        nowhere: &FocusHandle,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        if let Some(due) = self.value_due.take()
            && window
                .focused(cx)
                .is_none_or(|now| now == *nowhere || Some(&now) == due.holder.as_ref())
            && !a11y::focus(&due.value, window, cx)
        {
            window.focus(fallback, cx);
        }
    }
}
