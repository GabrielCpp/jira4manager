use std::ops::Range;
use std::rc::Rc;

use accesskit::Live;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AccessibleAction, AnyElement, App, ClickEvent, Div, Entity, FocusHandle, Focusable as _,
    FontWeight, HighlightStyle, Hsla, InteractiveElement, Interactivity, IntoElement,
    KeyboardButton, Modifiers, ParentElement, Pixels, Point, Render, RenderOnce, Role,
    SharedString, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, StyledText,
    Window, div, px,
};
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::input::{
    Escape, Input, InputContentType, InputState, MoveDown, MoveUp, Textarea, TextareaState,
};
use gpui_component::spinner::Spinner;
use gpui_component::tooltip::Tooltip;
use gpui_component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, Size, h_flex, v_flex,
};

use crate::a11y::{self, Handler, Node};
use crate::strings;

pub const LABEL_MAX: f32 = 110.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Plain,
    Primary,
    Danger,
    Ghost,
    Link,
    InlineLink,
    Title,
    Value,
    Line,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Pointer,
    Keyboard,
}

type Pressed = Rc<dyn Fn(Press, &mut Window, &mut App)>;
type Ticked = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
#[allow(clippy::struct_excessive_bools)]
pub struct Btn {
    id: SharedString,
    label: SharedString,
    variant: Variant,
    role: Option<Role>,
    selected: bool,
    disabled: bool,
    pending: bool,
    muted: bool,
    toggled: Option<bool>,
    expanded: Option<bool>,
    text: Option<SharedString>,
    handler: Option<Handler>,
    press: Option<Pressed>,
    tick: Option<Ticked>,
    target: Option<SharedString>,
    tab_index: Option<isize>,
    tab_stop: bool,
    mark: Option<SharedString>,
    bare: bool,
    height: Option<Pixels>,
    place: Option<(usize, usize)>,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    body: Option<AnyElement>,
    suffix: Option<AnyElement>,
    tooltip: Option<SharedString>,
    assistive: bool,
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
        pending: false,
        muted: false,
        toggled: None,
        expanded: None,
        text: None,
        handler: None,
        press: None,
        tick: None,
        target: None,
        tab_index: None,
        tab_stop: true,
        mark: None,
        bare: false,
        height: None,
        place: None,
        highlights: Vec::new(),
        body: None,
        suffix: None,
        tooltip: None,
        assistive: false,
    }
}

macro_rules! disabled_builder {
    () => {
        #[must_use]
        pub fn disabled(mut self, disabled: bool) -> Self {
            self.disabled = disabled;
            a11y::update(&self.id, |node| node.disabled = disabled);
            self
        }
    };
}

macro_rules! activation_builders {
    () => {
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
    };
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
pub fn switch_colors(on: bool, cx: &App) -> (Hsla, Hsla) {
    let theme = cx.theme();
    let track = if on {
        theme.primary
    } else {
        theme.muted_foreground
    };
    (track, theme.background)
}

#[must_use]
pub fn switch_row(id: &str, label: &str, on: bool, busy: bool, cx: &App) -> Btn {
    let (track, thumb_color) = switch_colors(on, cx);
    let thumb = div().size(px(SWITCH_THUMB)).rounded_full().bg(thumb_color);
    let pill = h_flex()
        .flex_none()
        .w(px(SWITCH_TRACK))
        .p(px(2.))
        .rounded_full()
        .bg(track)
        .when(on, gpui::Styled::justify_end)
        .child(thumb);
    let body = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_3()
        .py_1()
        .child(
            div()
                .min_w_0()
                .whitespace_normal()
                .child(SharedString::from(label.to_owned())),
        )
        .child(pill);
    button(id, label)
        .role(Role::Switch)
        .toggled(on)
        .pending(busy)
        .body(body)
}

#[must_use]
pub fn link(id: &str, label: &str, url: &str) -> Btn {
    let mut btn = base_button(id, label, Variant::Link, Role::Link);
    btn.target = Some(SharedString::from(url.to_owned()));
    a11y::update(id, |node| node.target = Some(url.to_owned()));
    btn
}

#[must_use]
pub fn inline_link(id: &str, label: &str, href: &str) -> Btn {
    let mut btn = base_button(id, label, Variant::InlineLink, Role::Link);
    btn.role = Some(Role::Link);
    a11y::update(id, |node| node.target = Some(href.to_owned()));
    btn
}

#[must_use]
pub fn select_option(id: &str, label: &str) -> Btn {
    let mut btn = base_button(id, label, Variant::Ghost, Role::ListBoxOption);
    btn.role = Some(Role::ListBoxOption);
    btn
}

impl Btn {
    activation_builders!();

    #[must_use]
    pub fn on_assistive_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.assistive = true;
        self.on_click(handler)
    }

    #[must_use]
    pub fn on_press(mut self, handler: impl Fn(Press, &mut Window, &mut App) + 'static) -> Self {
        let handler: Pressed = Rc::new(handler);
        let assisted = handler.clone();
        register_handler(&self.id, move |window, app| {
            assisted(Press::Keyboard, window, app);
        });
        self.press = Some(handler);
        self
    }

    #[must_use]
    pub fn on_tick(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        let handler: Ticked = Rc::new(handler);
        let assisted = handler.clone();
        register_handler(&self.id, move |window, app| assisted(false, window, app));
        self.tick = Some(handler);
        self
    }

    #[must_use]
    pub fn role(mut self, role: Role) -> Self {
        self.role = Some(role);
        a11y::update(&self.id, |node| node.role = role);
        self
    }

    #[must_use]
    pub fn primary(mut self) -> Self {
        self.variant = Variant::Primary;
        self
    }

    #[must_use]
    pub fn danger(mut self) -> Self {
        self.variant = Variant::Danger;
        self
    }

    #[must_use]
    pub fn ghost(mut self) -> Self {
        self.variant = Variant::Ghost;
        self
    }

    #[must_use]
    pub fn linked(mut self) -> Self {
        self.variant = Variant::Link;
        self
    }

    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(px(height));
        self
    }

    #[must_use]
    pub fn title(mut self) -> Self {
        self.variant = Variant::Title;
        self
    }

    #[must_use]
    pub fn body(mut self, body: impl IntoElement) -> Self {
        self.variant = Variant::Value;
        self.body = Some(body.into_any_element());
        self
    }

    #[must_use]
    pub fn suffix(mut self, element: impl IntoElement) -> Self {
        self.suffix = Some(element.into_any_element());
        self
    }

    #[must_use]
    pub fn line(mut self, body: impl IntoElement) -> Self {
        self.variant = Variant::Line;
        self.body = Some(body.into_any_element());
        self
    }

    disabled_builder!();

    #[must_use]
    pub fn pending(mut self, pending: bool) -> Self {
        self.pending = pending;
        a11y::update(&self.id, |node| node.pending = pending);
        self
    }

    #[must_use]
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    #[must_use]
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        a11y::update(&self.id, |node| node.toggled = Some(toggled));
        self
    }

    #[must_use]
    pub fn invalid(self, invalid: bool) -> Self {
        a11y::update(&self.id, |node| node.invalid = invalid);
        self
    }

    #[must_use]
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        a11y::update(&self.id, |node| node.expanded = Some(expanded));
        self
    }

    #[must_use]
    pub fn text(mut self, text: &str) -> Self {
        self.text = Some(SharedString::from(text.to_owned()));
        self
    }

    #[must_use]
    pub fn shortcut(mut self, hint: &str) -> Self {
        self.text = Some(SharedString::from(format!("{}  {hint}", self.label)));
        a11y::update(&self.id, |node| node.shortcut = Some(hint.to_owned()));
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
    pub fn mark(mut self, icon: &str) -> Self {
        self.mark = Some(SharedString::from(icon.to_owned()));
        self
    }

    #[must_use]
    pub fn clipped(mut self, text: &str, max: f32) -> Self {
        self.bare = true;
        let shown = div().max_w(px(max)).truncate().child(text.to_owned());
        self.text(text).suffix(shown)
    }

    #[must_use]
    pub fn icon_only(mut self, icon: &str) -> Self {
        self.bare = true;
        self.mark(icon)
    }

    #[must_use]
    pub fn tooltip(mut self, text: &str) -> Self {
        self.tooltip = Some(SharedString::from(text.to_owned()));
        a11y::update(&self.id, |node| node.description = Some(text.to_owned()));
        self
    }

    #[must_use]
    pub fn place(mut self, position: usize, size: usize) -> Self {
        self.place = Some((position, size));
        self
    }

    #[must_use]
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    #[must_use]
    pub fn highlights(mut self, highlights: Vec<(Range<usize>, HighlightStyle)>) -> Self {
        self.highlights = highlights;
        self
    }
}

struct Aria(Button);

impl InteractiveElement for Aria {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.0.interactivity()
    }
}

impl StatefulInteractiveElement for Aria {}

impl Btn {
    fn control(self, window: &mut Window, cx: &mut App) -> Button {
        let focus = track_focus(
            &self.id,
            self.tab_index.unwrap_or(0),
            self.tab_stop,
            window,
            cx,
        );
        let shown = self.text.clone().unwrap_or_else(|| self.label.clone());
        let mut button = Button::new(self.id.clone())
            .track_focus(&focus)
            .accessibility_id(self.id.clone())
            .accessibility_label(self.label.clone())
            .debug_selector({
                let id = self.id.to_string();
                move || id
            })
            .disabled(self.disabled)
            .selected(self.selected)
            .tab_stop(self.tab_stop);
        let bare = self.bare;
        let labelled = |button: Button, shown: SharedString| {
            if bare { button } else { button.label(shown) }
        };
        button = match self.variant {
            Variant::Plain => labelled(button, shown),
            Variant::Primary => labelled(button, shown).primary(),
            Variant::Danger => labelled(button, shown).danger(),
            Variant::Ghost => labelled(button, shown).ghost(),
            Variant::Link => labelled(button, shown).link(),
            Variant::InlineLink => as_inline_link(button, shown, self.highlights, window, cx),
            Variant::Title => as_title(button, shown, cx),
            Variant::Value => as_value(button, self.body, cx),
            Variant::Line => as_line(button, self.body, cx),
        };
        if let Some(suffix) = self.suffix {
            button = button.child(suffix);
        }
        if let Some(height) = self.height {
            button = button.h(height);
            if bare && self.mark.is_some() {
                button = button.w(height);
            }
        }
        if self.muted {
            let theme = cx.theme();
            button = button.custom(
                ButtonCustomVariant::new(cx)
                    .foreground(quiet_text(true, cx))
                    .hover(theme.accent)
                    .active(theme.accent),
            );
        }
        if let Some(toggled) = self.toggled {
            button = button.toggled(toggled);
        }
        if self.pending {
            button = spinning(button);
        } else if let Some(path) = &self.mark {
            a11y::update(&self.id, |node| node.mark = Some(path.to_string()));
            button = button.icon(Icon::empty().path(path.clone()));
        }
        if let Some(expanded) = self.expanded {
            button = Aria(button).aria_expanded(expanded).0;
        }
        if let Some(role) = self.role {
            button = button.role(role);
        }
        if matches!(self.role, Some(Role::Tab | Role::ListBoxOption)) {
            button = Aria(button).aria_selected(self.selected).0;
        }
        if let Some(index) = self.tab_index {
            button = button.tab_index(index);
        }
        if let Some(text) = self.tooltip {
            button = Aria(button).aria_description(text.clone()).0.tooltip(text);
        }
        apply_handlers(button, self.assistive, self.handler, self.press, self.tick)
    }
}

fn apply_handlers(
    mut button: Button,
    assistive: bool,
    handler: Option<Handler>,
    press: Option<Pressed>,
    tick: Option<Ticked>,
) -> Button {
    if let Some(handler) = handler {
        if assistive {
            button = on_assistive(button, &handler);
        }
        button = button.on_click(move |_, window, app| handler(window, app));
    }
    if let Some(press) = press {
        button = button.on_click(move |event, window, app| {
            let by = if event.is_keyboard() {
                Press::Keyboard
            } else {
                Press::Pointer
            };
            press(by, window, app);
        });
    }
    if let Some(tick) = tick {
        button = button.on_click(move |event, window, app| {
            app.stop_propagation();
            if !entered(event) {
                tick(event.modifiers().shift, window, app);
            }
        });
    }
    button
}

fn spinning(button: Button) -> Button {
    Aria(button.icon(Spinner::new().with_size(Size::XSmall)))
        .a11y_synthetic_children(|tree| tree.parent_node().set_busy())
        .0
}

fn in_set(button: Button, place: Option<(usize, usize)>) -> Button {
    let Some((position, size)) = place else {
        return button;
    };
    Aria(button)
        .aria_position_in_set(position)
        .aria_size_of_set(size)
        .0
}

fn entered(event: &ClickEvent) -> bool {
    matches!(event, ClickEvent::Keyboard(key) if key.button == KeyboardButton::Enter)
}

impl RenderOnce for Btn {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let target = self.target.take();
        let place = self.place;
        let button = in_set(self.control(window, cx), place);
        match target {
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

fn on_assistive(button: Button, handler: &Handler) -> Button {
    let handler = Rc::clone(handler);
    Aria(button)
        .on_a11y_action(AccessibleAction::Click, move |_, window, app| {
            handler(window, app);
        })
        .0
}

fn as_inline_link(
    button: Button,
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    window: &Window,
    cx: &App,
) -> Button {
    let around = window.text_style();
    button.link().h_auto().p_0().max_w_full().child(
        div()
            .min_w_0()
            .max_w_full()
            .whitespace_normal()
            .text_size(around.font_size)
            .line_height(around.line_height)
            .text_color(link_text(cx))
            .underline()
            .child(StyledText::new(text).with_highlights(highlights)),
    )
}

fn plain_text_button(button: Button, cx: &App) -> Button {
    let theme = cx.theme();
    button.custom(
        ButtonCustomVariant::new(cx)
            .foreground(theme.foreground)
            .hover(theme.accent)
            .active(theme.accent),
    )
}

fn as_value(button: Button, body: Option<AnyElement>, cx: &App) -> Button {
    plain_text_button(button, cx)
        .w_full()
        .h_auto()
        .min_h(px(26.))
        .px_1()
        .py_0()
        .child(div().w_full().min_w_0().overflow_hidden().children(body))
}

fn as_line(button: Button, body: Option<AnyElement>, cx: &App) -> Button {
    let theme = cx.theme();
    button
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(quiet_text(true, cx))
                .hover(theme.accent)
                .active(theme.accent),
        )
        .h(px(24.))
        .min_w_0()
        .flex_shrink(1.)
        .px_1()
        .py_0()
        .children(body)
}

fn as_title(button: Button, text: SharedString, cx: &App) -> Button {
    plain_text_button(button, cx)
        .w_full()
        .h_auto()
        .p_0()
        .child(div().w_full().text_lg().whitespace_normal().child(text))
}

enum Entry {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

#[derive(IntoElement)]
#[allow(clippy::struct_excessive_bools)]
pub struct TextField {
    id: SharedString,
    label: SharedString,
    entry: Entry,
    invalid: bool,
    password: bool,
    disabled: bool,
    readonly: bool,
    tab_index: Option<isize>,
    look: Look,
}

#[derive(Clone, Copy)]
enum Look {
    Boxed,
    Compact,
    Heading,
    Open(Pixels),
}

#[must_use]
pub fn text_input(id: &str, label: &str, state: &Entity<InputState>) -> TextField {
    field(id, label, Entry::Line(state.clone()))
}

#[must_use]
pub fn text_area(id: &str, label: &str, state: &Entity<TextareaState>) -> TextField {
    field(id, label, Entry::Area(state.clone()))
}

fn field(id: &str, label: &str, entry: Entry) -> TextField {
    a11y::register(Node::new(id, Role::TextInput, label));
    TextField {
        id: SharedString::from(id.to_owned()),
        label: SharedString::from(label.to_owned()),
        entry,
        invalid: false,
        password: false,
        disabled: false,
        readonly: false,
        tab_index: None,
        look: Look::Boxed,
    }
}

impl TextField {
    disabled_builder!();

    #[must_use]
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        a11y::update(&self.id, |node| node.invalid = invalid);
        self
    }

    #[must_use]
    pub fn readonly(mut self, readonly: bool) -> Self {
        self.readonly = readonly;
        self
    }

    #[must_use]
    pub fn compact(mut self) -> Self {
        self.look = Look::Compact;
        self
    }

    #[must_use]
    pub fn heading(mut self) -> Self {
        self.look = Look::Heading;
        self
    }

    #[must_use]
    pub fn open(mut self, height: f32) -> Self {
        self.look = Look::Open(px(height));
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = match &self.entry {
            Entry::Line(state) => state.read(cx).focus_handle(cx),
            Entry::Area(state) => state.read(cx).focus_handle(cx),
        }
        .tab_stop(!self.disabled);
        let borderless = matches!(self.look, Look::Heading | Look::Open(_));
        let underline = (borderless && focus.is_focused(window)).then(|| {
            let selector = format!("{}-focus", self.id);
            div()
                .debug_selector(move || selector)
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(2.))
                .bg(cx.theme().ring)
        });
        let placeholder = match &self.entry {
            Entry::Line(state) => state.read(cx).presentation().placeholder().to_string(),
            Entry::Area(state) => state.read(cx).presentation().placeholder().to_string(),
        };
        a11y::update(&self.id, |node| {
            node.focus = Some(focus);
            node.placeholder = Some(placeholder).filter(|text| !text.is_empty());
        });
        let input = match &self.entry {
            Entry::Line(state) => {
                let mut input = Input::new(state)
                    .id(self.id.clone())
                    .accessibility_id(self.id.clone())
                    .aria_label(self.label.clone())
                    .disabled(self.disabled)
                    .readonly(self.readonly);
                if self.password {
                    input = input.content_type(InputContentType::Password);
                }
                if let Some(index) = self.tab_index {
                    input = input.tab_index(index);
                }
                match self.look {
                    Look::Compact => input.with_size(Size::Small),
                    Look::Heading => input
                        .appearance(false)
                        .px_0()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD),
                    Look::Boxed | Look::Open(_) => input,
                }
                .into_any_element()
            }
            Entry::Area(state) => {
                let mut input = Textarea::new(state)
                    .accessibility_id(self.id.clone())
                    .aria_label(self.label.clone())
                    .disabled(self.disabled)
                    .readonly(self.readonly);
                if let Some(index) = self.tab_index {
                    input = input.tab_index(index);
                }
                if let Look::Open(height) = self.look {
                    let selector = format!("{}-text", self.id);
                    div()
                        .debug_selector(move || selector)
                        .mx(-Size::default().input_px())
                        .child(input.appearance(false).min_h(height))
                        .into_any_element()
                } else {
                    input.into_any_element()
                }
            }
        };
        let danger = cx.theme().danger;
        let selector = self.id.to_string();
        div()
            .id(SharedString::from(format!("{}-group", self.id)))
            .debug_selector(move || selector)
            .role(Role::Group)
            .aria_label(self.label)
            .relative()
            .when(self.invalid && borderless, |this| this.px(px(6.)))
            .when(self.invalid, |this| {
                this.aria_description(strings::INVALID)
                    .border_1()
                    .border_color(danger)
                    .rounded_md()
            })
            .child(input)
            .children(underline)
    }
}

#[derive(IntoElement)]
pub struct Row {
    id: String,
    role: Role,
    base: Stateful<Div>,
    selected: bool,
    expanded: Option<bool>,
    handler: Option<Handler>,
    tab_stop: bool,
    press_focus: Option<FocusHandle>,
}

fn focusable(id: &str, label: &str, role: Role) -> Row {
    a11y::register(Node::new(id, role, label));
    Row {
        id: id.to_owned(),
        role,
        base: div()
            .id(SharedString::from(id.to_owned()))
            .accessibility_id(SharedString::from(id.to_owned()))
            .role(role)
            .aria_label(SharedString::from(label.to_owned())),
        selected: false,
        expanded: None,
        handler: None,
        tab_stop: true,
        press_focus: None,
    }
}

#[must_use]
pub fn row(id: &str, label: &str) -> Row {
    focusable(id, label, Role::ListItem)
}

#[must_use]
pub fn pressable(id: &str, label: &str) -> Row {
    focusable(id, label, Role::Button)
}

#[must_use]
pub fn focus_stop(id: &str, label: &str, role: Role) -> Row {
    focusable(id, label, role)
}

#[must_use]
pub fn chip_button(
    id: &str,
    label: &str,
    tooltip: &str,
    key: Option<&str>,
    summary: &str,
    cx: &App,
) -> Row {
    let part = |name: &str| {
        let selector = format!("{id}-{name}");
        div().debug_selector(move || selector)
    };
    pressable(id, label)
        .tip(tooltip)
        .flex()
        .gap_1()
        .px_2()
        .rounded_full()
        .bg(cx.theme().muted)
        .text_color(cx.theme().foreground)
        .text_xs()
        .when_some(key, |chip, key| {
            chip.child(part("key").flex_none().child(key.to_owned()))
        })
        .child(
            part("summary")
                .min_w_0()
                .truncate()
                .child(summary.to_owned()),
        )
}

#[must_use]
pub fn header(id: &str, label: &str, expanded: bool) -> Row {
    let mut header = focusable(id, label, Role::Button);
    header.expanded = Some(expanded);
    a11y::update(id, |node| node.expanded = Some(expanded));
    header
}

impl Row {
    activation_builders!();

    #[must_use]
    pub fn tip(mut self, text: &str) -> Self {
        self.base = tip(&self.id, self.base, text);
        self
    }

    #[must_use]
    pub fn skip_tab(mut self) -> Self {
        self.tab_stop = false;
        self
    }

    #[must_use]
    pub fn draggable<T: 'static, W: Render>(
        mut self,
        value: T,
        preview: impl Fn(&T, Point<Pixels>, &mut Window, &mut App) -> Entity<W> + 'static,
    ) -> Self {
        self.base = self.base.on_drag(value, preview);
        self
    }

    #[must_use]
    pub fn press_focuses(mut self, holder: &FocusHandle) -> Self {
        self.press_focus = Some(holder.clone());
        let holder = holder.clone();
        self.base = self.base.on_any_mouse_down(move |_, window, cx| {
            window.prevent_default();
            window.focus(&holder, cx);
        });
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
        let tint = selected_tint(cx);
        let focus = track_focus(&self.id, 0, self.tab_stop, window, cx);
        let focused = focus.is_focused(window);
        let is_row = self.role == Role::ListItem;
        let selector = self.id.clone();
        self.base
            .debug_selector(move || selector)
            .relative()
            .track_focus(&focus)
            .when(focused, |this| this.child(focus_ring(ring_color(cx))))
            .when(is_row, |this| this.aria_selected(self.selected))
            .when_some(
                self.expanded,
                gpui::StatefulInteractiveElement::aria_expanded,
            )
            .when(self.handler.is_some(), gpui::Styled::cursor_pointer)
            .when(self.selected, |this| this.bg(tint))
            .when(self.selected && is_row, |this| this.child(mark_bar(cx)))
            .when_some(self.handler, |this, handler| {
                let assistive = Rc::clone(&handler);
                let holder = self.press_focus.unwrap_or(focus);
                this.on_click(move |_, window, app| handler(window, app))
                    .on_a11y_action(AccessibleAction::Click, move |_, window, app| {
                        window.focus(&holder, app);
                        assistive(window, app);
                    })
            })
    }
}

const ACCENT: u32 = 0x007c_6cf0;
const POPOVER_MARGIN: f32 = 96.;
const SWITCH_TRACK: f32 = 36.;
const SWITCH_THUMB: f32 = 16.;

#[must_use]
pub fn accent_color() -> Hsla {
    gpui::rgb(ACCENT).into()
}

#[must_use]
pub fn selected_tint(cx: &App) -> Hsla {
    if cx.theme().is_dark() {
        gpui::rgb(0x0024_242b).into()
    } else {
        gpui::rgb(0x00ec_ecf0).into()
    }
}

#[must_use]
pub fn quiet_text(selected: bool, cx: &App) -> Hsla {
    let theme = cx.theme();
    if selected {
        theme.muted_foreground.blend(theme.foreground.opacity(0.3))
    } else {
        theme.muted_foreground
    }
}

#[must_use]
pub fn mark_color(cx: &App) -> Hsla {
    accent_color().blend(cx.theme().foreground.opacity(0.25))
}

#[must_use]
pub fn mark_bar(cx: &App) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .w(px(2.))
        .bg(mark_color(cx))
}

#[must_use]
pub fn link_text(cx: &App) -> Hsla {
    cx.theme().link
}

#[must_use]
pub fn danger_text(cx: &App) -> Hsla {
    let theme = cx.theme();
    theme.danger.blend(theme.foreground.opacity(0.25))
}

#[must_use]
pub fn success_text(cx: &App) -> Hsla {
    let theme = cx.theme();
    theme.success.blend(theme.foreground.opacity(0.4))
}

#[must_use]
pub fn ring_color(cx: &App) -> Hsla {
    cx.theme().foreground
}

#[must_use]
pub fn highlight_ring(cx: &App) -> Hsla {
    ring_color(cx)
}

#[must_use]
pub fn tick_glyph(ticked: bool) -> &'static str {
    if ticked { "☑" } else { "☐" }
}

#[must_use]
pub fn drag_preview(
    selector: &'static str,
    summary: &str,
    foot: impl IntoElement,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    v_flex()
        .debug_selector(move || selector.to_owned())
        .gap_1()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .shadow_lg()
        .text_sm()
        .text_color(theme.foreground)
        .child(div().min_w_0().truncate().child(summary.to_owned()))
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(foot),
        )
}

#[must_use]
pub fn popover_list_height(window: &Window) -> Pixels {
    (window.viewport_size().height - px(POPOVER_MARGIN)).max(px(0.))
}

#[must_use]
pub fn popover_panel(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .gap_1()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
}

#[must_use]
pub fn highlight_frame(row: Div, highlighted: bool, cx: &App) -> Div {
    let theme = cx.theme();
    let row = row.rounded_md().border_2().border_color(if highlighted {
        highlight_ring(cx)
    } else {
        theme.transparent
    });
    if highlighted {
        row.bg(theme.accent)
    } else {
        row
    }
}

pub fn focus_ring(color: Hsla) -> Div {
    div()
        .absolute()
        .top(px(-2.))
        .left(px(-2.))
        .right(px(-2.))
        .bottom(px(-2.))
        .border_2()
        .border_color(color)
        .rounded_md()
}

#[must_use]
pub fn select(id: &str, label: &str) -> Stateful<Div> {
    region(id, label, Role::ListBox)
}

#[must_use]
pub fn region(id: &str, label: &str, role: Role) -> Stateful<Div> {
    region_of(div(), id, label, role)
}

#[must_use]
pub fn region_of(base: Div, id: &str, label: &str, role: Role) -> Stateful<Div> {
    let live = (role == Role::Alert).then_some(Live::Assertive);
    a11y::register(Node {
        live,
        ..Node::new(id, role, label)
    });
    let selector = id.to_owned();
    let element = base
        .id(SharedString::from(id.to_owned()))
        .debug_selector(move || selector)
        .accessibility_id(SharedString::from(id.to_owned()))
        .role(role)
        .aria_label(SharedString::from(label.to_owned()))
        .when(role == Role::Label, |element| {
            element.aria_value(SharedString::from(label.to_owned()))
        });
    if live.is_some() {
        claim_states(element, id)
    } else {
        element
    }
}

#[must_use]
pub fn busy(element: Stateful<Div>, id: &str, on: bool) -> Stateful<Div> {
    a11y::update(id, |node| node.pending = on);
    claim_states(element, id)
}

fn claim_states(element: Stateful<Div>, id: &str) -> Stateful<Div> {
    let id = id.to_owned();
    element.a11y_synthetic_children(move |tree| {
        a11y::update(&id, |entry| a11y::write_states(entry, tree.parent_node()));
    })
}

#[must_use]
pub fn note(id: &str, role: Role, text: &str) -> Stateful<Div> {
    let element = region(id, text, role).child(SharedString::from(text.to_owned()));
    if role != Role::Status {
        return element;
    }
    spoken(element, id)
}

#[must_use]
pub fn spoken(element: Stateful<Div>, id: &str) -> Stateful<Div> {
    a11y::update(id, |node| node.live = Some(Live::Polite));
    claim_states(element, id)
}

#[must_use]
pub fn silent_note(id: &str, role: Role, text: &str) -> Stateful<Div> {
    let element = note(id, role, text);
    a11y::update(id, |node| node.live = None);
    element
}

#[must_use]
pub fn tally(id: &str, text: &str, quiet: bool) -> Stateful<Div> {
    let role = if quiet { Role::Label } else { Role::Status };
    note(id, role, text)
}

#[must_use]
pub fn field_label(field_id: &str, text: &str) -> Div {
    let selector = format!("{field_id}-label");
    div()
        .debug_selector(move || selector)
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .child(SharedString::from(text.to_owned()))
}

#[must_use]
pub fn saving_mark(row_id: &str, color: Hsla) -> Stateful<Div> {
    saving_note(note, row_id, color)
}

#[must_use]
pub fn silent_saving_mark(row_id: &str, color: Hsla) -> Stateful<Div> {
    saving_note(silent_note, row_id, color)
}

fn saving_note(
    drawn: fn(&str, Role, &str) -> Stateful<Div>,
    row_id: &str,
    color: Hsla,
) -> Stateful<Div> {
    drawn(&format!("{row_id}-saving"), Role::Status, strings::SAVING)
        .text_xs()
        .text_color(color)
}

#[must_use]
pub fn project_dot(name: &str, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .size(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(theme.primary)
        .text_color(theme.primary_foreground)
        .text_size(px(9.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(initial(name))
}

fn initial(name: &str) -> String {
    name.chars()
        .next()
        .map_or_default(|c| c.to_uppercase().collect())
}

#[must_use]
pub fn chip(id: &str, text: &str, cx: &App) -> Stateful<Div> {
    note(id, Role::Label, text)
        .px_2()
        .rounded_full()
        .bg(cx.theme().muted)
        .text_color(cx.theme().foreground)
        .text_xs()
}

#[must_use]
pub fn label_tag(id: &str, text: &str, cx: &App) -> Stateful<Div> {
    chip(id, text, cx).max_w(px(LABEL_MAX)).truncate()
}

#[must_use]
pub fn quiet_line(id: &str, text: &str, cx: &App) -> Stateful<Div> {
    note(id, Role::Status, text)
        .flex_none()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
}

#[must_use]
pub fn avatar(id: &str, name: Option<&str>, empty: &str, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let round = |element: Stateful<Div>| element.w(px(22.)).h(px(22.)).flex_none().rounded_full();
    let Some(name) = name else {
        return round(region(id, empty, Role::Label))
            .border_1()
            .border_color(theme.muted_foreground)
            .bg(theme.muted);
    };
    let circle = round(note(id, Role::Label, &initial(name)))
        .flex()
        .items_center()
        .justify_center()
        .bg(theme.muted)
        .text_color(theme.foreground)
        .text_xs();
    tip(id, circle, name)
}

#[must_use]
pub fn tip(id: &str, element: Stateful<Div>, text: &str) -> Stateful<Div> {
    let shown = SharedString::from(text.to_owned());
    described(id, element, text)
        .tooltip(move |window, cx| Tooltip::new(shown.clone()).build(window, cx))
}

#[must_use]
pub fn described(id: &str, element: Stateful<Div>, text: &str) -> Stateful<Div> {
    a11y::update(id, |node| node.description = Some(text.to_owned()));
    element.aria_description(SharedString::from(text.to_owned()))
}

pub type ListStep = Rc<dyn Fn(bool, &mut Window, &mut App)>;

pub fn list_moves(wrapper: Stateful<Div>, step: ListStep, close: Rc<dyn Fn()>) -> Stateful<Div> {
    let down = Rc::clone(&step);
    wrapper
        .capture_action(move |_: &MoveDown, window, cx| {
            down(true, window, cx);
            cx.stop_propagation();
        })
        .capture_action(move |_: &MoveUp, window, cx| {
            step(false, window, cx);
            cx.stop_propagation();
        })
        .capture_action(move |_: &Escape, _, cx| {
            close();
            cx.stop_propagation();
        })
}

pub fn list_keys(
    wrapper: Stateful<Div>,
    step: impl Fn(bool, &mut Window, &mut App) + 'static,
    close: Rc<dyn Fn()>,
    swallows: impl Fn(&str) -> bool + 'static,
) -> Stateful<Div> {
    wrapper.on_key_down(move |event, window, cx| {
        if a11y::text_input_focused(window) {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.modified() {
            let shifted = modifiers == Modifiers::shift();
            let arrow = matches!(
                event.keystroke.key.as_str(),
                "up" | "down" | "left" | "right"
            );
            if shifted && arrow {
                cx.stop_propagation();
            }
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => step(true, window, cx),
            "up" => step(false, window, cx),
            "escape" => close(),
            "h" | "l" | "x" | "m" => {}
            key if swallows(key) => {}
            _ => return,
        }
        cx.stop_propagation();
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui::{Context, Element as _, Render, TestAppContext, accesskit, canvas};

    use super::*;

    type Written = Arc<Mutex<Vec<Option<bool>>>>;

    type Kind = fn(&str, bool) -> Btn;
    type Read = fn(&accesskit::Node) -> Option<bool>;

    struct Pair(Kind, Read, Written);

    impl Render for Pair {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let Pair(kind, read, written) = self;
            let (kind, read, written) = (*kind, *read, written.clone());
            canvas(
                move |_, window, cx| {
                    *written.lock().unwrap() = [("first", true), ("second", false)]
                        .map(|(id, on)| {
                            let drawn = kind(id, on);
                            let mut control = drawn.control(window, cx);
                            let mut element = div();
                            std::mem::swap(element.interactivity(), control.interactivity());
                            let mut node = accesskit::Node::new(Role::Tab);
                            element.write_a11y_info(&mut node);
                            read(&node)
                        })
                        .to_vec();
                },
                |_, (), _, _| {},
            )
        }
    }

    fn written_states(cx: &mut TestAppContext, kind: Kind, read: Read) -> Vec<Option<bool>> {
        cx.update(gpui_component::init);
        let written = Written::default();
        let pair = written.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Pair(kind, read, pair));
        cx.update(|window, app| window.draw(app).clear(app));
        written.lock().unwrap().clone()
    }

    #[gpui::test]
    fn a_tab_tells_assistive_technology_whether_it_is_selected(cx: &mut TestAppContext) {
        let written = written_states(
            cx,
            |id, on| button(id, id).role(Role::Tab).ghost().selected(on),
            accesskit::Node::is_selected,
        );

        assert_eq!(written, [Some(true), Some(false)]);
    }

    #[gpui::test]
    fn a_list_box_option_tells_assistive_technology_whether_it_is_selected(
        cx: &mut TestAppContext,
    ) {
        let written = written_states(
            cx,
            |id, on| select_option(id, id).selected(on),
            accesskit::Node::is_selected,
        );

        assert_eq!(written, [Some(true), Some(false)]);
    }

    struct Described(Arc<Mutex<Option<String>>>);

    impl Render for Described {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let written = self.0.clone();
            canvas(
                move |_, _, _| {
                    let mut element = div();
                    let mut drawn =
                        described("count", region("count", "", Role::Status), "Counting…");
                    std::mem::swap(element.interactivity(), drawn.interactivity());
                    let mut node = accesskit::Node::new(Role::Status);
                    element.write_a11y_info(&mut node);
                    *written.lock().unwrap() = node.description().map(str::to_owned);
                },
                |_, (), _, _| {},
            )
        }
    }

    #[gpui::test]
    fn a_described_element_gives_assistive_technology_its_description(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let written = Arc::new(Mutex::new(None));
        let shared = written.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Described(shared));
        cx.update(|window, app| window.draw(app).clear(app));

        assert_eq!(written.lock().unwrap().as_deref(), Some("Counting…"));
    }

    #[gpui::test]
    fn a_disclosure_tells_assistive_technology_whether_it_is_open(cx: &mut TestAppContext) {
        let written = written_states(
            cx,
            |id, on| button(id, id).expanded(on),
            accesskit::Node::is_expanded,
        );

        assert_eq!(written, [Some(true), Some(false)]);
    }
}
