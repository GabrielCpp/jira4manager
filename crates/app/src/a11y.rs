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
struct Registry {
    nodes: Vec<Node>,
    places: HashMap<String, usize>,
}

impl State {
    fn nodes(&self, window: WindowId) -> &[Node] {
        self.windows
            .get(&window)
            .map_or(&[], |registry| &registry.nodes)
    }

    fn node(&self, window: WindowId, id: &str) -> Option<&Node> {
        self.windows
            .get(&window)
            .and_then(|registry| registry.node(id))
    }
}

impl Registry {
    fn add(&mut self, node: Node) {
        let known = self.places.contains_key(&node.id);
        assert!(
            !(cfg!(debug_assertions) && known),
            "duplicate accessible id {}",
            node.id
        );
        if !known {
            self.places.insert(node.id.clone(), self.nodes.len());
        }
        self.nodes.push(node);
    }

    fn node(&self, id: &str) -> Option<&Node> {
        self.places.get(id).and_then(|at| self.nodes.get(*at))
    }

    fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.places.get(id).and_then(|at| self.nodes.get_mut(*at))
    }
}

#[derive(Default)]
struct State {
    windows: HashMap<WindowId, Registry>,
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
        state.windows.insert(id, Registry::default());
    });
}

pub fn register(mut node: Node) {
    STATE.with_borrow_mut(|state| {
        let Some(window) = state.current else {
            return;
        };
        node.scope.clone_from(&state.scopes);
        state.windows.entry(window).or_default().add(node);
    });
}

pub fn update(id: &str, change: impl FnOnce(&mut Node)) {
    STATE.with_borrow_mut(|state| {
        let Some(window) = state.current else {
            return;
        };
        if let Some(node) = state
            .windows
            .get_mut(&window)
            .and_then(|registry| registry.node_mut(id))
        {
            change(node);
        }
    });
}

pub fn focus(id: &str, window: &mut Window, cx: &mut App) -> bool {
    let window_id = window.window_handle().window_id();
    let handle = STATE.with_borrow(|state| {
        state
            .node(window_id, id)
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
    STATE.with_borrow(|state| state.node(window, id).is_some())
}

#[must_use]
pub fn focused_id(window: &Window) -> Option<String> {
    let id = window.window_handle().window_id();
    STATE.with_borrow(|state| {
        state
            .nodes(id)
            .iter()
            .find(|node| {
                node.focus
                    .as_ref()
                    .is_some_and(|focus| focus.is_focused(window))
            })
            .map(|node| node.id.clone())
    })
}

#[must_use]
pub fn text_input_focused(window: &Window) -> bool {
    let id = window.window_handle().window_id();
    STATE.with_borrow(|state| {
        state.nodes(id).iter().any(|node| {
            matches!(node.role, Role::TextInput | Role::PasswordInput)
                && node
                    .focus
                    .as_ref()
                    .is_some_and(|focus| focus.is_focused(window))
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
        STATE.with_borrow(|state| state.nodes(window).to_vec())
    }

    #[must_use]
    pub fn find(window: WindowId, id: &str) -> Option<Node> {
        STATE.with_borrow(|state| state.node(window, id).cloned())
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
