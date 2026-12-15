use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Role, ScrollHandle, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::spinner::Spinner;
use gpui_component::{ActiveTheme as _, Sizable as _, Size, h_flex, v_flex};
use j4m_core::snapshot::{
    IssueOption, ListNote, ListRowView, ListView, NoteKind, RowGroup, Trailing,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::strings;
use crate::views::shell::Shell;
use crate::views::{SUMMARY_MIN_WIDTH, send};
use crate::widget::{
    self, ListStep, button, danger_text, highlight_frame, list_moves, note, popover_panel,
    quiet_text, region, select_option, text_input, tick_glyph,
};

pub struct ListActions {
    pub search: fn(String) -> Intent,
    pub choose_highlighted: Intent,
    pub choose: fn(String) -> Intent,
    pub step: fn(bool) -> Intent,
    pub retry: Option<Intent>,
    pub close: Intent,
    pub clear: Option<Intent>,
    pub loading: Loading,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Loading {
    Line,
    InBox,
}

const SLOT: f32 = 16.;

fn loading_line(id: &str, label: &str) -> Stateful<Div> {
    note(id, Role::Status, label)
}

fn loading_slot(id: &str, label: &str, on: bool, cx: &App) -> Div {
    let slot = div().flex_none().w(px(SLOT)).h(px(SLOT));
    if !on {
        return slot;
    }
    slot.child(
        region(id, label, Role::ProgressIndicator).child(
            Spinner::new()
                .with_size(Size::XSmall)
                .color(cx.theme().muted_foreground),
        ),
    )
}

#[must_use]
pub fn search_id(prefix: &str) -> String {
    format!("{prefix}-search")
}

fn option_id(prefix: &str, token: &str) -> String {
    format!("{prefix}-option-{token}")
}

fn retry_id(prefix: &str) -> String {
    format!("{prefix}-retry")
}

fn clear_id(prefix: &str) -> String {
    format!("{prefix}-clear")
}

#[must_use]
pub fn holds(prefix: &str, id: &str) -> bool {
    id == search_id(prefix)
        || id == retry_id(prefix)
        || id == clear_id(prefix)
        || id.starts_with(&option_id(prefix, ""))
}

#[must_use]
pub fn keeps_keyboard(
    prefix: &str,
    search: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if search.read(cx).has_selection_focus(window, cx) {
        return true;
    }
    if let Some(id) = a11y::focused_id(window) {
        return holds(prefix, &id);
    }
    let field = search.focus_handle(cx);
    window.focus(&field, cx);
    true
}

fn opened_group<'a>(before: Option<&ListRowView>, row: &'a ListRowView) -> Option<&'a RowGroup> {
    row.group
        .as_ref()
        .filter(|group| before.is_none_or(|before| before.group.as_ref() != Some(*group)))
}

#[must_use]
pub fn highlight(list: Option<&ListView>) -> Option<(String, usize)> {
    let list = list?;
    let mut headers = 0;
    let mut before = None;
    for (at, row) in list.rows.iter().enumerate() {
        headers += usize::from(opened_group(before, row).is_some());
        if row.highlighted {
            return Some((format!("{} {}", list.field, row.token), at + headers));
        }
        before = Some(row);
    }
    None
}

pub fn wire_search(
    search: &Entity<InputState>,
    actions: &'static ListActions,
    handle: &Rc<CoreHandle>,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Subscription {
    wire_search_with(
        search,
        actions.choose_highlighted.clone(),
        handle,
        window,
        cx,
        move |_, text| (actions.search)(text),
    )
}

pub fn search_box(
    placeholder: &'static str,
    actions: &'static ListActions,
    subscriptions: &mut Vec<Subscription>,
    handle: &Rc<CoreHandle>,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Entity<InputState> {
    search_box_with(
        placeholder,
        actions.choose_highlighted.clone(),
        subscriptions,
        handle,
        window,
        cx,
        move |_, text| (actions.search)(text),
    )
}

pub fn search_box_with(
    placeholder: &'static str,
    choose_highlighted: Intent,
    subscriptions: &mut Vec<Subscription>,
    handle: &Rc<CoreHandle>,
    window: &mut Window,
    cx: &mut Context<Shell>,
    typed: impl Fn(&Shell, String) -> Intent + 'static,
) -> Entity<InputState> {
    let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
    subscriptions.push(wire_search_with(
        &search,
        choose_highlighted,
        handle,
        window,
        cx,
        typed,
    ));
    search
}

pub fn wire_search_with(
    search: &Entity<InputState>,
    choose_highlighted: Intent,
    handle: &Rc<CoreHandle>,
    window: &mut Window,
    cx: &mut Context<Shell>,
    typed: impl Fn(&Shell, String) -> Intent + 'static,
) -> Subscription {
    let handle = Rc::clone(handle);
    cx.subscribe_in(
        search,
        window,
        move |shell, state, event: &InputEvent, _, cx| match event {
            InputEvent::Change => {
                handle.send(typed(shell, state.read(cx).value().to_string()));
            }
            InputEvent::PressEnter {
                secondary: false, ..
            } => handle.send(choose_highlighted.clone()),
            _ => {}
        },
    )
}

fn option_row(
    list: &ListView,
    option: &ListRowView,
    prefix: &str,
    actions: &'static ListActions,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let text = if list.multi {
        format!("{} {}", tick_glyph(option.chosen), option.label)
    } else if option.chosen {
        format!("✓ {}", option.label)
    } else {
        option.label.clone()
    };
    let role = if list.radio {
        Role::RadioButton
    } else if list.multi {
        Role::CheckBox
    } else {
        Role::ListBoxOption
    };
    let id = option_id(prefix, &option.token);
    let label = match (&option.detail, &option.trailing) {
        (Some(detail), _) => format!("{}, {detail}", option.label),
        (None, Some(Trailing::Key(key))) => format!("{} {key}", option.label),
        (None, _) => option.label.clone(),
    };
    let choose = (actions.choose)(option.token.clone());
    let choice = select_option(&id, &label).role(role);
    let spacer = list
        .rows
        .iter()
        .any(|row| row.trailing.is_some())
        .then(|| Trailing::Key(String::new()));
    let drawn = option.trailing.as_ref().or(spacer.as_ref());
    let mut choice = match (&option.issue, drawn) {
        (Some(issue), _) => choice.body(issue_line(&id, issue, option.highlighted, cx)),
        (None, Some(trailing)) => {
            let body = trailing_line(&text, trailing, option.highlighted, cx);
            a11y::update(&id, |node| {
                if let Trailing::Shortcut(hint) = trailing {
                    node.shortcut = Some(hint.clone());
                }
            });
            choice.body(body)
        }
        (None, None) => choice.text(&text),
    }
    .selected(option.chosen || (list.selects_highlight && option.highlighted))
    .tab_stop(false)
    .on_click(send(handle, choose.clone()));
    if role != Role::ListBoxOption {
        choice = choice.toggled(option.chosen);
    }
    if option.busy {
        a11y::update(&id, |node| node.pending = true);
    }
    let mut body = v_flex().child(choice);
    if let Some(detail) = &option.detail {
        let click = Rc::clone(handle);
        let selector = format!("{id}-detail");
        body = body.child(
            div()
                .id(format!("{id}-detail"))
                .debug_selector(move || selector)
                .text_center()
                .pb_1()
                .text_xs()
                .cursor_pointer()
                .text_color(quiet_text(option.highlighted, cx))
                .on_click(move |_, _, _| click.send(choose.clone()))
                .child(detail.clone()),
        );
    }
    highlight_frame(div(), option.highlighted, cx)
        .child(body)
        .into_any_element()
}

fn trailing_line(text: &str, trailing: &Trailing, highlighted: bool, cx: &App) -> Div {
    let (Trailing::Shortcut(hint) | Trailing::Key(hint)) = trailing;
    h_flex()
        .w_full()
        .py_1()
        .gap_3()
        .justify_between()
        .items_center()
        .child(div().min_w_0().truncate().child(text.to_owned()))
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(quiet_text(highlighted, cx))
                .child(hint.clone()),
        )
}

fn issue_line(id: &str, issue: &IssueOption, highlighted: bool, cx: &App) -> Div {
    let quiet = quiet_text(highlighted, cx);
    let part = |name: &str, text: &str| {
        let selector = format!("{id}-{name}");
        div()
            .debug_selector(move || selector)
            .flex_none()
            .child(text.to_owned())
    };
    let summary = format!("{id}-summary");
    let status = issue
        .status
        .as_deref()
        .map(|text| part("status", text).text_color(quiet));
    h_flex()
        .w_full()
        .py_1()
        .flex_wrap()
        .gap_x_2()
        .items_center()
        .children(
            issue
                .issue_type
                .as_deref()
                .map(|kind| part("type", kind).text_color(quiet)),
        )
        .child(part("key", &issue.key))
        .children(status)
        .child(
            div()
                .debug_selector(move || summary)
                .flex_1()
                .min_w(px(SUMMARY_MIN_WIDTH))
                .truncate()
                .child(issue.summary.clone()),
        )
        .children(issue.from.as_deref().map(|from| {
            note(&format!("{id}-from"), Role::Label, from)
                .flex_none()
                .text_xs()
                .text_color(quiet)
        }))
}

fn note_line(prefix: &str, list_note: &ListNote, cx: &App) -> Stateful<Div> {
    let id = format!("{prefix}-{}", list_note.id);
    match list_note.kind {
        NoteKind::Busy => widget::busy(note(&id, Role::Status, &list_note.text), &id, true)
            .text_color(cx.theme().muted_foreground),
        NoteKind::Failed => note(&id, Role::Alert, &list_note.text).text_color(danger_text(cx)),
    }
}

fn group_header(prefix: &str, group: &RowGroup, cx: &App) -> Stateful<Div> {
    note(
        &format!("{prefix}-group-{}", group.id),
        Role::Heading,
        &group.name,
    )
    .flex_none()
    .px_2()
    .text_xs()
    .text_color(cx.theme().muted_foreground)
}

fn rows(
    list: &ListView,
    prefix: &str,
    actions: &'static ListActions,
    scroll: &ScrollHandle,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let id = format!("{prefix}-options");
    let role = if list.radio {
        Role::RadioGroup
    } else {
        Role::ListBox
    };
    let selector = id.clone();
    let mut options = region(&id, &list.name, role)
        .debug_selector(move || selector)
        .flex()
        .flex_col()
        .max_h(px(240.))
        .overflow_y_scroll()
        .track_scroll(scroll);
    let active = list
        .rows
        .iter()
        .find(|row| row.highlighted)
        .map(|row| option_id(prefix, &row.token));
    a11y::update(&id, |node| {
        node.active_descendant = active;
        node.multiselectable = list.multi;
    });
    let mut before = None;
    for option in &list.rows {
        if let Some(group) = opened_group(before, option) {
            options = options.child(group_header(prefix, group, cx));
        }
        options = options.child(option_row(list, option, prefix, actions, handle, cx));
        before = Some(option);
    }
    options.into_any_element()
}

pub fn panel(
    list: &ListView,
    prefix: &'static str,
    actions: &'static ListActions,
    search: &Entity<InputState>,
    scroll: &ScrollHandle,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let mut panel = popover_panel(cx)
        .id(prefix)
        .debug_selector(move || prefix.to_owned())
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .children(list.title.as_deref().map(|title| {
            note(&format!("{prefix}-title"), Role::Heading, title).font_weight(FontWeight::SEMIBOLD)
        }));
    let loading_id = format!("{prefix}-loading");
    let field = text_input(&search_id(prefix), &list.search_label, search);
    panel = match actions.loading {
        Loading::InBox => panel.child(
            h_flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().child(field))
                .child(loading_slot(
                    &loading_id,
                    list.loading_label,
                    list.loading,
                    cx,
                )),
        ),
        Loading::Line => {
            let panel = panel.child(field);
            if list.loading {
                panel.child(loading_line(&loading_id, list.loading_label))
            } else {
                panel
            }
        }
    };
    for list_note in &list.notes {
        panel = panel.child(note_line(prefix, list_note, cx));
    }
    if let Some(error) = &list.error {
        panel = panel.child(
            note(&format!("{prefix}-error"), Role::Alert, error).text_color(danger_text(cx)),
        );
        if let Some(retry) = actions.retry.clone() {
            panel = panel
                .child(button(&retry_id(prefix), strings::TRY_AGAIN).on_click(send(handle, retry)));
        }
    }
    if !list.rows.is_empty() {
        panel = panel.child(rows(list, prefix, actions, scroll, handle, cx));
    }
    if let Some(nothing) = &list.nothing {
        panel = panel.child(note(&format!("{prefix}-nothing"), Role::Status, nothing));
    }
    if let Some(spaces) = &list.spaces {
        panel = panel.child(note(&format!("{prefix}-spaces"), Role::Note, spaces));
    }
    if let Some(footer) = &list.footer {
        let text = note(&format!("{prefix}-footer"), Role::Status, &footer.text).min_w_0();
        let mut line = h_flex().gap_2().child(text);
        if let Some(clear) = actions.clear.clone().filter(|_| footer.clear) {
            line = line
                .child(button(&clear_id(prefix), copy::CLEAR_LIST).on_click(send(handle, clear)));
        }
        panel = panel.child(line);
    }
    panel = panel.child(
        note(&format!("{prefix}-hint"), Role::Note, &list.hint)
            .text_xs()
            .text_color(cx.theme().muted_foreground),
    );
    let step_handle = Rc::clone(handle);
    let step: ListStep = Rc::new(move |down, _, _| step_handle.send((actions.step)(down)));
    let close_handle = Rc::clone(handle);
    let close: Rc<dyn Fn()> = Rc::new(move || close_handle.send(actions.close.clone()));
    list_moves(panel, step, close)
}
