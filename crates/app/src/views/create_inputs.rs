use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AppContext as _, Bounds, Context, Entity, EventEmitter, Pixels, ScrollHandle, Subscription,
    Window, point,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use j4m_core::snapshot::{CreateView, FieldControl, FieldRow, LineKind};
use j4m_core::{CoreHandle, Intent};

use crate::a11y;
use crate::strings;
use crate::views::create_fields::{FieldInput, LIST_ACTIONS, LIST_PREFIX, focus_id, picker_id};
use crate::views::highlight_scroll::HighlightScroll;
use crate::views::option_list;
use crate::views::shell::Shell;

const SUMMARY_ID: &str = "create-summary";
const DESCRIPTION_ID: &str = "create-description";

pub struct CreateInputs {
    pub inputs: HashMap<String, FieldInput>,
    pub search: Entity<InputState>,
    pub list_scroll: HighlightScroll,
    pub scroll: ScrollHandle,
    pub rows: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    subscriptions: HashMap<String, Subscription>,
    revision: Option<(u64, u64)>,
    list_field: Option<String>,
    focus_serial: u64,
    pending: RefCell<Option<String>>,
    revealed: RefCell<Option<String>>,
    _search: Subscription,
}

fn row_of(view: &CreateView, focused: &str) -> Option<usize> {
    let field = if option_list::holds(LIST_PREFIX, focused) {
        view.list.as_ref()?.field.as_str()
    } else {
        let rest = focused.strip_prefix("create-field-")?;
        view.fields
            .as_ref()?
            .rows
            .iter()
            .map(|row| row.id.as_str())
            .find(|id| {
                rest.strip_prefix(id)
                    .is_some_and(|tail| tail.starts_with('-'))
            })?
    };
    view.fields
        .as_ref()?
        .rows
        .iter()
        .position(|row| row.id == field)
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
        let subscription = option_list::wire_search(&search, &LIST_ACTIONS, handle, window, cx);
        Self {
            inputs: HashMap::new(),
            search,
            list_scroll: HighlightScroll::default(),
            scroll: ScrollHandle::new(),
            rows: Rc::new(RefCell::new(Vec::new())),
            subscriptions: HashMap::new(),
            revision: None,
            list_field: None,
            focus_serial: 0,
            pending: RefCell::new(None),
            revealed: RefCell::new(None),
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

    #[must_use]
    pub fn reveal(&self, window: &Window, view: &CreateView) -> bool {
        let Some(id) = a11y::focused_id(window) else {
            return false;
        };
        if self.revealed.borrow().as_deref() == Some(id.as_str()) {
            return false;
        }
        let viewport = self.scroll.bounds();
        let offset = self.scroll.offset();
        if viewport.size.height <= Pixels::ZERO {
            return false;
        }
        let delta = if id == SUMMARY_ID || id == DESCRIPTION_ID {
            -offset.y
        } else {
            let Some(row) = row_of(view, &id) else {
                return false;
            };
            let Some(bounds) = self.rows.borrow().get(row).copied() else {
                return false;
            };
            if bounds.size.height > viewport.size.height || bounds.top() < viewport.top() {
                viewport.top() - bounds.top()
            } else if bounds.bottom() > viewport.bottom() {
                viewport.bottom() - bounds.bottom()
            } else {
                Pixels::ZERO
            }
        };
        *self.revealed.borrow_mut() = Some(id);
        if delta == Pixels::ZERO {
            return false;
        }
        self.scroll.set_offset(point(offset.x, offset.y + delta));
        true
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

    fn ensure(&mut self, row: &FieldRow, window: &mut Window, cx: &mut Context<Shell>) {
        let id = row.id.as_str();
        if self.inputs.contains_key(id) {
            return;
        }
        let (input, subscription) = if matches!(row.control, FieldControl::Paragraph { .. }) {
            let hint = strings::markdown_hint(&row.name);
            let state = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(3, 8)
                    .placeholder(hint)
            });
            let subscription =
                Self::watch(&state, id, |state| state.value().to_string(), window, cx);
            (FieldInput::Area(state), subscription)
        } else {
            let dated = matches!(
                row.control,
                FieldControl::Line {
                    kind: LineKind::Date,
                    ..
                }
            );
            let state = cx.new(|cx| {
                let state = InputState::new(window, cx);
                if dated {
                    state.placeholder(strings::DATE_HINT)
                } else {
                    state
                }
            });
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
            let text = match &row.control {
                FieldControl::Line { text, .. } | FieldControl::Paragraph { text } => text.clone(),
                _ => continue,
            };
            self.ensure(&row, window, cx);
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
                    self.ask(option_list::search_id(LIST_PREFIX));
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
            self.ask(focus_id(view, target));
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
            *self.revealed.borrow_mut() = None;
            self.scroll.set_offset(point(Pixels::ZERO, Pixels::ZERO));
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
