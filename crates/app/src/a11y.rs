use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use accesskit::Live;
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
    pub live: Option<Live>,
    pub expanded: Option<bool>,
    pub toggled: Option<bool>,
    pub level: Option<usize>,
    pub active_descendant: Option<String>,
    pub multiselectable: bool,
    pub target: Option<String>,
    pub description: Option<String>,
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
            live: None,
            expanded: None,
            toggled: None,
            level: None,
            active_descendant: None,
            multiselectable: false,
            target: None,
            description: None,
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
struct Frame {
    nodes: Vec<Node>,
    at: HashMap<String, usize>,
    items: HashMap<String, Range<usize>>,
}

impl Frame {
    fn add(&mut self, node: Node) {
        let known = *self.at.entry(node.id.clone()).or_insert(self.nodes.len());
        assert!(
            !(cfg!(debug_assertions) && known < self.nodes.len()),
            "duplicate accessible id {}",
            node.id
        );
        self.nodes.push(node);
    }

    fn forget(&mut self, item: &str) {
        let Some(gone) = self.items.remove(item) else {
            return;
        };
        self.nodes.drain(gone.clone());
        self.at.clear();
        for (at, node) in self.nodes.iter().enumerate() {
            self.at.entry(node.id.clone()).or_insert(at);
        }
        for held in self.items.values_mut() {
            if held.start >= gone.end {
                *held = held.start - gone.len()..held.end - gone.len();
            }
        }
    }

    fn get(&self, id: &str) -> Option<&Node> {
        self.at.get(id).and_then(|at| self.nodes.get(*at))
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.at.get(id).and_then(|at| self.nodes.get_mut(*at))
    }
}

#[derive(Default)]
struct State {
    frames: HashMap<WindowId, Frame>,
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
        state.frames.insert(id, Frame::default());
    });
}

pub fn register(mut node: Node) {
    STATE.with_borrow_mut(|state| {
        let Some(window) = state.current else {
            return;
        };
        node.scope.clone_from(&state.scopes);
        state.frames.entry(window).or_default().add(node);
    });
}

fn in_frame<T>(run: impl FnOnce(&mut Frame) -> T) -> Option<T> {
    STATE.with_borrow_mut(|state| {
        let window = state.current?;
        Some(run(state.frames.entry(window).or_default()))
    })
}

pub fn item<T>(key: &str, draw: impl FnOnce() -> T) -> T {
    let start = in_frame(|frame| {
        frame.forget(key);
        frame.nodes.len()
    });
    let drawn = draw();
    if let Some(start) = start {
        in_frame(|frame| {
            let held = start..frame.nodes.len();
            frame.items.insert(key.to_owned(), held);
        });
    }
    drawn
}

pub fn forget(item: &str) {
    in_frame(|frame| frame.forget(item));
}

pub fn update(id: &str, change: impl FnOnce(&mut Node)) {
    STATE.with_borrow_mut(|state| {
        let Some(window) = state.current else {
            return;
        };
        if let Some(node) = state
            .frames
            .get_mut(&window)
            .and_then(|frame| frame.get_mut(id))
        {
            change(node);
        }
    });
}

pub fn write_states(entry: &Node, node: &mut accesskit::Node) {
    if entry.pending {
        node.set_busy();
    }
    if let Some(live) = entry.live {
        node.set_live(live);
    }
}

pub fn focus(id: &str, window: &mut Window, cx: &mut App) -> bool {
    let window_id = window.window_handle().window_id();
    let handle = STATE.with_borrow(|state| {
        state
            .frames
            .get(&window_id)
            .and_then(|frame| frame.get(id))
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
            .frames
            .get(&window)
            .is_some_and(|frame| frame.get(id).is_some())
    })
}

#[must_use]
pub fn drawn_in_frame(id: &str) -> bool {
    STATE
        .with_borrow(|state| {
            let window = state.current?;
            Some(
                state
                    .frames
                    .get(&window)
                    .is_some_and(|frame| frame.get(id).is_some()),
            )
        })
        .unwrap_or(false)
}

#[must_use]
pub fn tab_stops(window: &Window, wanted: impl Fn(&str) -> bool) -> Vec<String> {
    let id = window.window_handle().window_id();
    STATE.with_borrow(|state| {
        state.frames.get(&id).map_or_else(Vec::new, |frame| {
            frame
                .nodes
                .iter()
                .filter(|node| !node.disabled && wanted(&node.id))
                .filter(|node| node.focus.as_ref().is_some_and(|focus| focus.tab_stop))
                .map(|node| node.id.clone())
                .collect()
        })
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
        state.frames.get(&id).and_then(|frame| {
            frame
                .nodes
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
        state.frames.get(&id).is_some_and(|frame| {
            frame.nodes.iter().any(|node| {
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
        STATE.with_borrow(|state| {
            state
                .frames
                .get(&window)
                .map_or_default(|frame| frame.nodes.clone())
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_writes_every_state_it_holds_on_the_platform_node() {
        let mut entry = Node::new("line", Role::Status, "Saving");
        let mut node = accesskit::Node::new(Role::Status);
        write_states(&entry, &mut node);
        assert_eq!((node.is_busy(), node.live()), (false, None));

        entry.pending = true;
        entry.live = Some(Live::Polite);
        write_states(&entry, &mut node);

        assert_eq!((node.is_busy(), node.live()), (true, Some(Live::Polite)));
    }

    fn frame(ids: &[&str]) -> Frame {
        let mut frame = Frame::default();
        for id in ids {
            frame.add(Node::new(id, Role::Button, id));
        }
        frame
    }

    #[test]
    fn a_lookup_by_id_reaches_that_node_and_keeps_the_drawing_order() {
        let mut frame = frame(&["first", "second", "third"]);

        frame.get_mut("second").unwrap().selected = true;

        let drawn: Vec<(&str, bool)> = frame
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node.selected))
            .collect();
        assert_eq!(
            drawn,
            [("first", false), ("second", true), ("third", false)]
        );
        assert!(frame.get("fourth").is_none());
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "duplicate accessible id first")]
    fn a_second_node_under_one_id_is_refused() {
        frame(&["first", "second", "first"]);
    }
}
