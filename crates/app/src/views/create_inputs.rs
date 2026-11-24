use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{AppContext as _, Context, Entity, EventEmitter, Subscription, Window};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use j4m_core::snapshot::{CreateView, FieldControl};
use j4m_core::{CoreHandle, Intent};

use crate::views::create_fields::{FieldInput, focus_id, picker_id};
use crate::views::shell::Shell;

const SEARCH_ID: &str = "create-list-search";

pub struct CreateInputs {
    pub inputs: HashMap<String, FieldInput>,
    pub search: Entity<InputState>,
    subscriptions: HashMap<String, Subscription>,
    revision: Option<(u64, u64)>,
    list_field: Option<String>,
    focus_serial: u64,
    pending: RefCell<Option<String>>,
    _search: Subscription,
}

fn text_of(view: &CreateView, id: &str) -> Option<String> {
    view.fields
        .as_ref()?
        .rows
        .iter()
        .find(|row| row.id == id)
        .and_then(|row| match &row.control {
            FieldControl::Line { text, .. } | FieldControl::Paragraph { text } => {
                Some(text.clone())
            }
            _ => None,
        })
}

impl CreateInputs {
    pub fn new(handle: &Rc<CoreHandle>, window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        let handle = Rc::clone(handle);
        let subscription = cx.subscribe_in(
            &search,
            window,
            move |_, state, event: &InputEvent, _, cx| match event {
                InputEvent::Change => handle.send(Intent::SetCreateListSearch {
                    text: state.read(cx).value().to_string(),
                }),
                InputEvent::PressEnter {
                    secondary: false, ..
                } => handle.send(Intent::ChooseCreateListHighlight),
                _ => {}
            },
        );
        Self {
            inputs: HashMap::new(),
            search,
            subscriptions: HashMap::new(),
            revision: None,
            list_field: None,
            focus_serial: 0,
            pending: RefCell::new(None),
            _search: subscription,
        }
    }

    #[must_use]
    pub fn has_pending(&self) -> bool {
        self.pending.borrow().is_some()
    }

    #[must_use]
    pub fn take_pending(&self) -> Option<String> {
        self.pending.borrow_mut().take()
    }

    fn watch<T: EventEmitter<InputEvent> + 'static>(
        state: &Entity<T>,
        id: &str,
        read: impl Fn(&T) -> String + 'static,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Subscription {
        let id = id.to_owned();
        cx.subscribe_in(
            state,
            window,
            move |shell: &mut Shell, state, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    let text = read(state.read(cx));
                    let held = shell.create_view().and_then(|view| text_of(view, &id));
                    if held.as_deref() != Some(text.as_str()) {
                        shell.send(Intent::SetCreateFieldText {
                            id: id.clone(),
                            text,
                        });
                    }
                }
            },
        )
    }

    fn ensure(&mut self, id: &str, paragraph: bool, window: &mut Window, cx: &mut Context<Shell>) {
        if self.inputs.contains_key(id) {
            return;
        }
        let (input, subscription) = if paragraph {
            let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 8));
            let subscription =
                Self::watch(&state, id, |state| state.value().to_string(), window, cx);
            (FieldInput::Area(state), subscription)
        } else {
            let state = cx.new(|cx| InputState::new(window, cx));
            let subscription =
                Self::watch(&state, id, |state| state.value().to_string(), window, cx);
            (FieldInput::Line(state), subscription)
        };
        self.inputs.insert(id.to_owned(), input);
        self.subscriptions.insert(id.to_owned(), subscription);
    }

    fn sync_texts(&mut self, view: &CreateView, window: &mut Window, cx: &mut Context<Shell>) {
        let key = (view.revision, view.values_revision);
        if self.revision == Some(key) {
            return;
        }
        self.revision = Some(key);
        let rows = view
            .fields
            .as_ref()
            .map(|list| list.rows.clone())
            .unwrap_or_default();
        let wanted: HashSet<String> = rows
            .iter()
            .filter(|row| {
                matches!(
                    row.control,
                    FieldControl::Line { .. } | FieldControl::Paragraph { .. }
                )
            })
            .map(|row| row.id.clone())
            .collect();
        self.inputs.retain(|id, _| wanted.contains(id));
        self.subscriptions.retain(|id, _| wanted.contains(id));
        for row in rows {
            let (text, paragraph) = match row.control {
                FieldControl::Line { text, .. } => (text, false),
                FieldControl::Paragraph { text } => (text, true),
                _ => continue,
            };
            self.ensure(&row.id, paragraph, window, cx);
            match self.inputs.get(&row.id) {
                Some(FieldInput::Line(state)) => {
                    state.update(cx, |state, cx| state.set_value(text, window, cx));
                }
                Some(FieldInput::Area(state)) => {
                    state.update(cx, |state, cx| state.set_value(text, window, cx));
                }
                None => {}
            }
        }
    }

    fn ask(&self, id: String) {
        *self.pending.borrow_mut() = Some(id);
    }

    fn sync_list_and_focus(
        &mut self,
        view: &CreateView,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let now = view.list.as_ref().map(|list| list.field.clone());
        if now != self.list_field {
            match (&now, &self.list_field) {
                (Some(_), _) => {
                    self.search
                        .update(cx, |state, cx| state.set_value("", window, cx));
                    self.ask(SEARCH_ID.to_owned());
                }
                (None, Some(previous)) => self.ask(picker_id(previous)),
                (None, None) => {}
            }
            self.list_field = now;
        }
        if let Some((serial, target)) = &view.focus
            && *serial != self.focus_serial
        {
            self.focus_serial = *serial;
            self.ask(focus_id(target));
        }
    }

    pub fn sync(
        &mut self,
        view: Option<&CreateView>,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let Some(view) = view else {
            self.inputs.clear();
            self.subscriptions.clear();
            self.revision = None;
            self.list_field = None;
            self.focus_serial = 0;
            *self.pending.borrow_mut() = None;
            return;
        };
        if self
            .revision
            .is_some_and(|(revision, _)| revision != view.revision)
        {
            self.revision = None;
            self.list_field = None;
            self.focus_serial = 0;
        }
        self.sync_texts(view, window, cx);
        self.sync_list_and_focus(view, window, cx);
    }
}
