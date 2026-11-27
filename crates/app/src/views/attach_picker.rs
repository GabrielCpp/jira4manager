use std::rc::Rc;

use gpui::{App, AppContext as _, Context, FocusHandle, Subscription, Window};
use gpui_component::input::InputState;
use j4m_core::snapshot::{ListView, PaneView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::due_focus::DueFocus;
use crate::views::highlight_scroll::HighlightScroll;
use crate::views::inline_input::InlineInput;
use crate::views::list_states;
use crate::views::option_list::{self, ListActions};
use crate::views::shell::Shell;

pub const ATTACH_PREFIX: &str = "epic-add-existing";
pub const ADD_ID: &str = "epic-add-existing";

pub const ATTACH_ACTIONS: ListActions = ListActions {
    search: |text| Intent::SetAttachSearch { text },
    choose_highlighted: Intent::ChooseAttachHighlight,
    choose: |token| Intent::ChooseAttachRow { token },
    step: |down| Intent::MoveAttachHighlight { down },
    retry: Intent::RetryAttachPicker,
    close: Intent::CloseAttachPicker,
    clear: None,
    loading: list_states::loading,
};

#[must_use]
pub fn open_list(pane: Option<&PaneView>) -> Option<&ListView> {
    pane?.epic_parts.as_ref()?.picker.as_deref()
}

pub struct AttachControls {
    pub search: InlineInput<(String, String)>,
    pub scroll: HighlightScroll,
    pub button_focus: DueFocus,
}

impl AttachControls {
    pub fn new(
        handle: &Rc<CoreHandle>,
        subscriptions: &mut Vec<Subscription>,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(copy::FIND_AN_ISSUE));
        subscriptions.push(option_list::wire_search(
            &search,
            &ATTACH_ACTIONS,
            handle,
            window,
            cx,
        ));
        Self {
            search: InlineInput::new(search),
            scroll: HighlightScroll::default(),
            button_focus: DueFocus::default(),
        }
    }

    pub fn sync(
        &mut self,
        pane: Option<&PaneView>,
        homes: &[&FocusHandle],
        window: &mut Window,
        cx: &mut App,
    ) {
        let open = pane
            .zip(open_list(pane))
            .map(|(pane, list)| ((pane.key.clone(), list.field.clone()), String::new()));
        if open.is_some() {
            self.button_focus.forget();
        }
        let held = a11y::focused_id(window)
            .is_some_and(|id| option_list::holds(ATTACH_PREFIX, &id))
            || self.search.focus_handle(cx).is_focused(window)
            || window
                .focused(cx)
                .is_none_or(|focused| homes.contains(&&focused));
        let Some((closed, _)) = self.search.sync(open, window, cx) else {
            return;
        };
        if held && pane.is_some_and(|pane| pane.key == closed) {
            self.button_focus.owe(ADD_ID.to_owned(), window, cx);
        }
    }
}
