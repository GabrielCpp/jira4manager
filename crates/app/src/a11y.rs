use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{App, FocusHandle, Role, Window, WindowId};

pub type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct Node {
    pub id: String,
    pub role: Role,
    pub label: String,
    pub disabled: bool,
    pub selected: bool,
    pub invalid: bool,
    pub pending: bool,
    pub expanded: Option<bool>,
    pub toggled: Option<bool>,
    pub level: Option<usize>,
    pub active_descendant: Option<String>,
    pub multiselectable: bool,
    pub target: Option<String>,
    pub tooltip: Option<String>,
    pub shortcut: Option<String>,
    pub mark: Option<String>,
    pub placeholder: Option<String>,
    pub scope: Vec<String>,
    pub handler: Option<Handler>,
    pub focus: Option<FocusHandle>,
}

impl Node {
    #[must_use]
    pub fn new(id: &str, role: Role, label: &str) -> Self {
        Self {
            id: id.to_owned(),
            role,
            label: label.to_owned(),
            disabled: false,
            selected: false,
            invalid: false,
            pending: false,
            expanded: None,
            toggled: None,
            level: None,
            active_descendant: None,
            multiselectable: false,
            target: None,
            tooltip: None,
            shortcut: None,
            mark: None,
            placeholder: None,
            scope: Vec::new(),
            handler: None,
            focus: None,
        }
    }
}

#[derive(Default)]
struct State {
    nodes: HashMap<WindowId, Vec<Node>>,
    current: Option<WindowId>,
    scopes: Vec<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

pub fn begin_frame(window: &Window) {
    let id = window.window_handle().window_id();
    STATE.with_borrow_mut(|state| {
        state.current = Some(id);
        state.scopes.clear();
        state.nodes.insert(id, Vec::new());
    });
}

pub fn register(mut node: Node) {
    STATE.with_borrow_mut(|state| {
        let Some(window) = state.current else {
            return;
        };
        node.scope.clone_from(&state.scopes);
        let nodes = state.nodes.entry(window).or_default();
        assert!(
            !(cfg!(debug_assertions) && nodes.iter().any(|known| known.id == node.id)),
            "duplicate accessible id {}",
            node.id
        );
        nodes.push(node);
    });
}

pub fn update(id: &str, change: impl FnOnce(&mut Node)) {
    STATE.with_borrow_mut(|state| {
        let Some(window) = state.current else {
            return;
        };
        if let Some(node) = state
            .nodes
            .get_mut(&window)
            .and_then(|nodes| nodes.iter_mut().find(|node| node.id == id))
        {
            change(node);
        }
    });
}

pub fn focus(id: &str, window: &mut Window, cx: &mut App) -> bool {
    let window_id = window.window_handle().window_id();
    let handle = STATE.with_borrow(|state| {
        state
            .nodes
            .get(&window_id)
            .and_then(|nodes| nodes.iter().find(|node| node.id == id))
            .and_then(|node| node.focus.clone())
    });
    handle.is_some_and(|handle| {
        window.focus(&handle, cx);
        true
    })
}

#[must_use]
pub fn drawn(id: &str, window: &Window) -> bool {
    let window = window.window_handle().window_id();
    STATE.with_borrow(|state| {
        state
            .nodes
            .get(&window)
            .is_some_and(|nodes| nodes.iter().any(|node| node.id == id))
    })
}

#[must_use]
pub fn focused_id(window: &Window) -> Option<String> {
    on_focused(window, |node| node.id.clone())
}

#[must_use]
pub fn focused_role(window: &Window) -> Option<Role> {
    on_focused(window, |node| node.role)
}

fn on_focused<T>(window: &Window, read: impl FnOnce(&Node) -> T) -> Option<T> {
    let id = window.window_handle().window_id();
    STATE.with_borrow(|state| {
        state.nodes.get(&id).and_then(|nodes| {
            nodes
                .iter()
                .find(|node| {
                    node.focus
                        .as_ref()
                        .is_some_and(|focus| focus.is_focused(window))
                })
                .map(read)
        })
    })
}

#[must_use]
pub fn text_input_focused(window: &Window) -> bool {
    let id = window.window_handle().window_id();
    STATE.with_borrow(|state| {
        state.nodes.get(&id).is_some_and(|nodes| {
            nodes.iter().any(|node| {
                matches!(node.role, Role::TextInput | Role::PasswordInput)
                    && node
                        .focus
                        .as_ref()
                        .is_some_and(|focus| focus.is_focused(window))
            })
        })
    })
}

pub struct Scope;

#[must_use]
pub fn enter(id: &str) -> Scope {
    STATE.with_borrow_mut(|state| state.scopes.push(id.to_owned()));
    Scope
}

impl Drop for Scope {
    fn drop(&mut self) {
        STATE.with_borrow_mut(|state| {
            state.scopes.pop();
        });
    }
}

#[cfg(feature = "test-support")]
pub mod query {
    use gpui::{Role, VisualTestContext, WindowId};

    use super::{Node, STATE};

    #[must_use]
    pub fn window_id(cx: &mut VisualTestContext) -> WindowId {
        cx.update(|window, _| window.window_handle().window_id())
    }

    #[must_use]
    pub fn all(window: WindowId) -> Vec<Node> {
        STATE.with_borrow(|state| state.nodes.get(&window).cloned().unwrap_or_default())
    }

    #[must_use]
    pub fn find(window: WindowId, id: &str) -> Option<Node> {
        all(window).into_iter().find(|node| node.id == id)
    }

    #[must_use]
    pub fn find_by_label(window: WindowId, label: &str) -> Option<Node> {
        all(window).into_iter().find(|node| node.label == label)
    }

    #[must_use]
    pub fn find_all_by_role(window: WindowId, role: Role) -> Vec<Node> {
        all(window)
            .into_iter()
            .filter(|node| node.role == role)
            .collect()
    }

    #[must_use]
    pub fn within(window: WindowId, scope: &str) -> Vec<Node> {
        all(window)
            .into_iter()
            .filter(|node| node.scope.iter().any(|entry| entry == scope))
            .collect()
    }

    pub fn click(cx: &mut VisualTestContext, id: &str) -> bool {
        let window = window_id(cx);
        let Some(node) = find(window, id) else {
            return false;
        };
        let Some(handler) = node.handler else {
            return false;
        };
        if node.disabled {
            return false;
        }
        cx.update(|window, app| handler(window, app));
        true
    }
}
