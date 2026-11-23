use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, Stateful, StatefulInteractiveElement as _, StyleRefinement,
    Styled, Window, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputContentType, InputState};
use gpui_component::{ActiveTheme as _, Disableable as _, Selectable as _, v_flex};

use crate::a11y::{self, Handler, Node};
use crate::strings;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Plain,
    Primary,
    Ghost,
    Link,
}

#[derive(IntoElement)]
pub struct Btn {
    id: SharedString,
    label: SharedString,
    variant: Variant,
    role: Option<Role>,
    selected: bool,
    disabled: bool,
    handler: Option<Handler>,
    target: Option<SharedString>,
    tab_index: Option<isize>,
    tab_stop: bool,
}

fn base_button(id: &str, label: &str, variant: Variant, role: Role) -> Btn {
    a11y::register(Node::new(id, role, label));
    Btn {
        id: SharedString::from(id.to_owned()),
        label: SharedString::from(label.to_owned()),
        variant,
        role: None,
        selected: false,
        disabled: false,
        handler: None,
        target: None,
        tab_index: None,
        tab_stop: true,
    }
}

fn mark_selected(id: &str, selected: bool) -> bool {
    a11y::update(id, |node| node.selected = selected);
    selected
}

fn register_handler(id: &str, handler: impl Fn(&mut Window, &mut App) + 'static) -> Handler {
    let handler: Handler = Rc::new(handler);
    let stored = handler.clone();
    a11y::update(id, |node| node.handler = Some(stored));
    handler
}

fn track_focus(
    id: &str,
    tab_index: isize,
    tab_stop: bool,
    window: &mut Window,
    cx: &mut App,
) -> FocusHandle {
    let handle = window
        .use_keyed_state(SharedString::from(id.to_owned()), cx, |_, cx| {
            cx.focus_handle()
        })
        .read(cx)
        .clone()
        .tab_index(tab_index)
        .tab_stop(tab_stop);
    let stored = handle.clone();
    a11y::update(id, |node| node.focus = Some(stored));
    handle
}

#[must_use]
pub fn button(id: &str, label: &str) -> Btn {
    base_button(id, label, Variant::Plain, Role::Button)
}

#[must_use]
pub fn link(id: &str, label: &str, url: &str) -> Btn {
    let mut btn = base_button(id, label, Variant::Link, Role::Link);
    btn.target = Some(SharedString::from(url.to_owned()));
    a11y::update(id, |node| node.target = Some(url.to_owned()));
    btn
}

#[must_use]
pub fn select_option(id: &str, label: &str) -> Btn {
    let mut btn = base_button(id, label, Variant::Ghost, Role::ListBoxOption);
    btn.role = Some(Role::ListBoxOption);
    btn
}

impl Btn {
    #[must_use]
    pub fn primary(mut self) -> Self {
        self.variant = Variant::Primary;
        self
    }

    #[must_use]
    pub fn ghost(mut self) -> Self {
        self.variant = Variant::Ghost;
        self
    }

    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        a11y::update(&self.id, |node| node.disabled = disabled);
        self
    }

    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = mark_selected(&self.id, selected);
        self
    }

    #[must_use]
    pub fn label(mut self, label: &str) -> Self {
        self.label = SharedString::from(label.to_owned());
        a11y::update(&self.id, |node| label.clone_into(&mut node.label));
        self
    }

    #[must_use]
    pub fn tab_index(mut self, index: isize) -> Self {
        self.tab_index = Some(index);
        self
    }

    #[must_use]
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.handler = Some(register_handler(&self.id, handler));
        self
    }
}

impl RenderOnce for Btn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = track_focus(
            &self.id,
            self.tab_index.unwrap_or(0),
            self.tab_stop,
            window,
            cx,
        );
        let mut button = Button::new(self.id.clone())
            .track_focus(&focus)
            .label(self.label.clone())
            .accessibility_id(self.id.clone())
            .accessibility_label(self.label.clone())
            .disabled(self.disabled)
            .selected(self.selected)
            .tab_stop(self.tab_stop);
        button = match self.variant {
            Variant::Plain => button,
            Variant::Primary => button.primary(),
            Variant::Ghost => button.ghost(),
            Variant::Link => button.link(),
        };
        if let Some(role) = self.role {
            button = button.role(role);
        }
        if let Some(index) = self.tab_index {
            button = button.tab_index(index);
        }
        if let Some(handler) = self.handler {
            button = button.on_click(move |_, window, app| handler(window, app));
        }
        match self.target {
            Some(url) => v_flex()
                .child(button)
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(url),
                )
                .into_any_element(),
            None => button.into_any_element(),
        }
    }
}

#[derive(IntoElement)]
pub struct TextField {
    id: SharedString,
    label: SharedString,
    state: Entity<InputState>,
    invalid: bool,
    password: bool,
    tab_index: Option<isize>,
}

#[must_use]
pub fn text_input(id: &str, label: &str, state: &Entity<InputState>) -> TextField {
    a11y::register(Node::new(id, Role::TextInput, label));
    TextField {
        id: SharedString::from(id.to_owned()),
        label: SharedString::from(label.to_owned()),
        state: state.clone(),
        invalid: false,
        password: false,
        tab_index: None,
    }
}

impl TextField {
    #[must_use]
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        a11y::update(&self.id, |node| node.invalid = invalid);
        self
    }

    #[must_use]
    pub fn password(mut self) -> Self {
        self.password = true;
        a11y::update(&self.id, |node| node.role = Role::PasswordInput);
        self
    }

    #[must_use]
    pub fn tab_index(mut self, index: isize) -> Self {
        self.tab_index = Some(index);
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut input = Input::new(&self.state)
            .id(self.id.clone())
            .accessibility_id(self.id.clone())
            .aria_label(self.label.clone());
        if self.password {
            input = input.content_type(InputContentType::Password);
        }
        if let Some(index) = self.tab_index {
            input = input.tab_index(index);
        }
        let danger = cx.theme().danger;
        div()
            .id(SharedString::from(format!("{}-group", self.id)))
            .role(Role::Group)
            .aria_label(self.label)
            .when(self.invalid, |this| {
                this.aria_description(strings::INVALID)
                    .border_1()
                    .border_color(danger)
                    .rounded_md()
            })
            .child(input)
    }
}

#[derive(IntoElement)]
pub struct Row {
    id: String,
    base: Stateful<Div>,
    selected: bool,
    handler: Option<Handler>,
}

#[must_use]
pub fn row(id: &str, label: &str) -> Row {
    a11y::register(Node::new(id, Role::ListItem, label));
    Row {
        id: id.to_owned(),
        base: div()
            .id(SharedString::from(id.to_owned()))
            .role(Role::ListItem)
            .aria_label(SharedString::from(label.to_owned())),
        selected: false,
        handler: None,
    }
}

impl Row {
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = mark_selected(&self.id, selected);
        self
    }

    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.handler = Some(register_handler(&self.id, handler));
        self
    }
}

impl ParentElement for Row {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(elements);
    }
}

impl Styled for Row {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let accent = cx.theme().accent;
        let focus = track_focus(&self.id, 0, true, window, cx);
        self.base
            .track_focus(&focus)
            .aria_selected(self.selected)
            .cursor_pointer()
            .when(self.selected, |this| this.bg(accent))
            .when_some(self.handler, |this, handler| {
                this.on_click(move |_, window, app| handler(window, app))
            })
    }
}

#[must_use]
pub fn select(id: &str, label: &str) -> Stateful<Div> {
    region(id, label, Role::ListBox)
}

#[must_use]
pub fn region(id: &str, label: &str, role: Role) -> Stateful<Div> {
    a11y::register(Node::new(id, role, label));
    div()
        .id(SharedString::from(id.to_owned()))
        .role(role)
        .aria_label(SharedString::from(label.to_owned()))
}

#[must_use]
pub fn note(id: &str, role: Role, text: &str) -> Stateful<Div> {
    region(id, text, role).child(SharedString::from(text.to_owned()))
}
