use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement as _,
    ScrollHandle, Styled as _, Window,
};
use gpui_component::input::InputState;
use gpui_component::{h_flex, v_flex};
use j4m_core::snapshot::{BoardPickerView, Pill, PillList, PillRead, PillView};
use j4m_core::{CoreHandle, Intent};

use crate::a11y;
use crate::views::value_panel;
use crate::views::{assignee_picker, board_picker, send, type_picker};
use crate::widget::{ListStep, button, list_keys, list_moves};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusTarget {
    Pill(Pill),
    Search(Pill),
    Retry(Pill),
    Highlighted(Pill),
    BoardLine,
    BoardFocused,
    FilterText,
    TypeButton,
    AssigneeButton,
}

pub type Pending = Rc<Cell<Option<FocusTarget>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    Issues,
    Board,
}

impl Bar {
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Issues => "issues",
            Self::Board => "board",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Press {
    #[default]
    Idle,
    Label,
    Armed,
}

pub type LabelPress = Rc<Cell<Press>>;

pub fn own_press(
    press: &LabelPress,
) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
    let press = Rc::clone(press);
    move |_, window, cx| {
        press.set(Press::Label);
        let press = Rc::clone(&press);
        window.defer(cx, move |window, cx| {
            window.defer(cx, move |_, _| {
                if press.get() == Press::Label {
                    press.set(Press::Idle);
                }
            });
        });
    }
}

pub fn close_on_click_outside<E: InteractiveElement>(
    element: E,
    press: &LabelPress,
    close: impl Fn(&mut Window) + 'static,
) -> E {
    let down_press = Rc::clone(press);
    let press = Rc::clone(press);
    element
        .on_mouse_down_out(move |_, window, cx| {
            let press = Rc::clone(&down_press);
            window.defer(cx, move |_, _| {
                if press.get() != Press::Label {
                    press.set(Press::Armed);
                }
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, window, _| {
            if press.get() == Press::Armed {
                press.set(Press::Idle);
                close(window);
            }
        })
}

#[derive(Clone, Copy)]
pub struct PillControls<'a> {
    pub bar: Bar,
    pub pending: &'a Pending,
    pub search: &'a Entity<InputState>,
    pub scroll: &'a ScrollHandle,
    pub label_press: &'a LabelPress,
}

const PILL_MAX: f32 = 260.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    Button,
    Remove,
    List,
    Value(&'a str),
    Search,
    Loading,
    Nothing,
    Empty,
    Reason,
    Retry,
    Footer,
    FooterClear,
    Heading,
    Mode,
    ModeAny,
    ModeAll,
    Hint,
    Group(&'a str),
    Count(&'a str),
}

#[must_use]
pub fn part_id(bar: Bar, pill: Pill, part: Part) -> String {
    let slug = pill.slug();
    let base = match bar {
        Bar::Issues => format!("issues-{slug}"),
        Bar::Board => format!("board-pill-{slug}"),
    };
    let issues = bar == Bar::Issues;
    let tail = match part {
        Part::Button => String::new(),
        Part::Remove if issues => "-clear".to_owned(),
        Part::Remove => "-remove".to_owned(),
        Part::List if issues => "-options".to_owned(),
        Part::List => "-list".to_owned(),
        Part::Value(token) if issues => format!("-option-{token}"),
        Part::Value(token) => format!("-value-{token}"),
        Part::Search if issues => "-find".to_owned(),
        Part::Search => "-search".to_owned(),
        Part::Loading => "-loading".to_owned(),
        Part::Nothing if issues => "-none".to_owned(),
        Part::Nothing => "-nothing".to_owned(),
        Part::Empty => "-empty".to_owned(),
        Part::Reason => "-reason".to_owned(),
        Part::Retry => "-retry".to_owned(),
        Part::Footer => "-footer".to_owned(),
        Part::FooterClear if issues => "-footer-clear".to_owned(),
        Part::FooterClear => "-clear".to_owned(),
        Part::Heading => "-heading".to_owned(),
        Part::Mode if issues => "-match".to_owned(),
        Part::Mode => "-mode".to_owned(),
        Part::ModeAny if issues => "-match-any".to_owned(),
        Part::ModeAny => "-mode-any".to_owned(),
        Part::ModeAll if issues => "-match-all".to_owned(),
        Part::ModeAll => "-mode-all".to_owned(),
        Part::Hint => "-hint".to_owned(),
        Part::Group(slug) => format!("-group-{slug}"),
        Part::Count(token) => format!("{}-count", part_id(bar, pill, Part::Value(token))),
    };
    format!("{base}{tail}")
}

#[must_use]
pub fn pill_id(bar: Bar, pill: Pill) -> String {
    part_id(bar, pill, Part::Button)
}

#[must_use]
pub fn search_id(bar: Bar, pill: Pill) -> String {
    part_id(bar, pill, Part::Search)
}

#[must_use]
pub fn value_prefix(bar: Bar, pill: Pill) -> String {
    part_id(bar, pill, Part::Value(""))
}

#[must_use]
pub fn value_id(bar: Bar, pill: Pill, token: &str) -> String {
    part_id(bar, pill, Part::Value(token))
}

#[must_use]
pub fn retry_id(bar: Bar, pill: Pill) -> String {
    part_id(bar, pill, Part::Retry)
}

#[must_use]
pub fn in_pill(bar: Bar, pill: Pill, held: &str) -> bool {
    let id = pill_id(bar, pill);
    held == id || held.starts_with(&format!("{id}-"))
}

fn failed(view: &PillView) -> bool {
    view.list
        .as_ref()
        .is_some_and(|list| matches!(list.read, PillRead::Failed { .. }))
}

#[must_use]
pub fn newly_failed(before: &[PillView], now: &[PillView]) -> Option<Pill> {
    now.iter().find_map(|view| {
        let loading = before.iter().any(|held| {
            held.pill == view.pill
                && held
                    .list
                    .as_ref()
                    .is_some_and(|list| matches!(list.read, PillRead::Loading { .. }))
        });
        (loading && failed(view)).then_some(view.pill)
    })
}

#[must_use]
pub fn drawn(target: FocusTarget, pills: &[PillView]) -> bool {
    match target {
        FocusTarget::Search(pill) | FocusTarget::Highlighted(pill) => pills
            .iter()
            .any(|view| view.pill == pill && view.list.is_some() && !failed(view)),
        FocusTarget::Retry(pill) => pills.iter().any(|view| view.pill == pill && failed(view)),
        FocusTarget::Pill(_)
        | FocusTarget::BoardLine
        | FocusTarget::BoardFocused
        | FocusTarget::FilterText
        | FocusTarget::TypeButton
        | FocusTarget::AssigneeButton => true,
    }
}

#[must_use]
pub fn abandoned(
    target: FocusTarget,
    before: Option<(Bar, &[PillView])>,
    now: Option<(Bar, &[PillView])>,
) -> bool {
    if !matches!(
        target,
        FocusTarget::Search(_) | FocusTarget::Retry(_) | FocusTarget::Highlighted(_)
    ) {
        return false;
    }
    let Some((bar, pills)) = now else {
        return true;
    };
    before.is_some_and(|(held, listed)| {
        held != bar || (drawn(target, listed) && !drawn(target, pills))
    })
}

#[must_use]
pub fn target_id(
    bar: Bar,
    target: FocusTarget,
    pills: &[PillView],
    picker: Option<&BoardPickerView>,
) -> String {
    match target {
        FocusTarget::BoardLine => board_picker::PICKER_ID.to_owned(),
        FocusTarget::BoardFocused => picker
            .and_then(board_picker::focused_row)
            .map_or_else(|| board_picker::PICKER_ID.to_owned(), |(id, _)| id),
        FocusTarget::FilterText => format!("{}-filter-text", bar.prefix()),
        FocusTarget::TypeButton => type_picker::BUTTON_ID.to_owned(),
        FocusTarget::AssigneeButton => assignee_picker::BUTTON_ID.to_owned(),
        FocusTarget::Pill(pill) => pill_id(bar, pill),
        FocusTarget::Search(pill) => search_id(bar, pill),
        FocusTarget::Retry(pill) => retry_id(bar, pill),
        FocusTarget::Highlighted(pill) => pills
            .iter()
            .find(|view| view.pill == pill)
            .and_then(|view| view.list.as_ref())
            .and_then(|list| list.highlight.as_ref())
            .map_or_else(|| search_id(bar, pill), |token| value_id(bar, pill, token)),
    }
}

#[must_use]
pub fn child_index(list: &PillList, token: &str) -> Option<usize> {
    let mut index = 0;
    let mut group = None;
    for value in &list.values {
        if value.group.is_some() && value.group != group {
            group = value.group;
            index += 1;
        }
        if value.token == token {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn can_step(list: &PillList, down: bool) -> bool {
    let at = list
        .highlight
        .as_ref()
        .and_then(|token| list.values.iter().position(|value| &value.token == token));
    match at {
        None => !list.values.is_empty(),
        Some(at) if down => at + 1 < list.values.len(),
        Some(at) => at > 0,
    }
}

fn remove_name(view: &PillView) -> String {
    format!("Remove {} filter", view.name)
}

fn step_from_value(
    pill: Pill,
    values: &str,
    list: &PillList,
    down: bool,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    window: &Window,
) {
    if can_step(list, down) && a11y::focused_id(window).is_some_and(|id| id.starts_with(values)) {
        pending.set(Some(FocusTarget::Highlighted(pill)));
    }
    handle.send(Intent::MoveValueHighlight { down });
}

fn close_to_pill(pill: Pill, handle: &Rc<CoreHandle>, pending: &Pending) {
    pending.set(Some(FocusTarget::Pill(pill)));
    handle.send(Intent::ClosePill);
}

fn wire_list_keys(
    wrapper: gpui::Stateful<gpui::Div>,
    pill: Pill,
    list: &PillList,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
) -> gpui::Stateful<gpui::Div> {
    let list_for_keys = list.clone();
    let values = value_prefix(controls.bar, pill);
    let key_handle = Rc::clone(handle);
    let key_pending = Rc::clone(controls.pending);
    let step_handle = Rc::clone(handle);
    let step: ListStep = Rc::new(move |down, _, _| {
        step_handle.send(Intent::MoveValueHighlight { down });
    });
    let esc_handle = Rc::clone(handle);
    let esc_pending = Rc::clone(controls.pending);
    let close: Rc<dyn Fn()> = Rc::new(move || close_to_pill(pill, &esc_handle, &esc_pending));
    let out_handle = Rc::clone(handle);
    let wrapper = close_on_click_outside(wrapper, controls.label_press, move |_| {
        out_handle.send(Intent::ClosePill);
    });
    list_keys(
        list_moves(wrapper, step, Rc::clone(&close)),
        move |down, window, _| {
            step_from_value(
                pill,
                &values,
                &list_for_keys,
                down,
                &key_handle,
                &key_pending,
                window,
            );
        },
        close,
        |key| matches!(key, "j" | "k" | "/"),
    )
}

pub fn render_pill(
    view: &PillView,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    cx: &App,
) -> AnyElement {
    let pill = view.pill;
    let id = pill_id(controls.bar, pill);
    let open = view.open;
    let toggle = send(handle, Intent::TogglePill { pill });
    let focus = Rc::clone(controls.pending);
    let mut head = h_flex()
        .gap_1()
        .items_center()
        .capture_any_mouse_down(own_press(controls.label_press))
        .child(
            button(&id, &view.label)
                .clipped(&view.label, PILL_MAX)
                .selected(view.applied)
                .disabled(!view.enabled)
                .expanded(open)
                .toggled(open)
                .on_click(move |window, app| {
                    if !open {
                        focus.set(Some(FocusTarget::Search(pill)));
                    }
                    toggle(window, app);
                }),
        );
    if view.applied {
        let focus = Rc::clone(controls.pending);
        let remove = send(handle, Intent::RemovePill { pill });
        head = head.child(
            button(
                &part_id(controls.bar, pill, Part::Remove),
                &remove_name(view),
            )
            .text("×")
            .disabled(!view.enabled)
            .on_click(move |window, app| {
                focus.set(Some(FocusTarget::Pill(pill)));
                remove(window, app);
            }),
        );
    }
    let mut wrapper = v_flex().id(format!("{id}-wrapper")).gap_1().child(head);
    if let Some(list) = &view.list {
        wrapper = wire_list_keys(wrapper, pill, list, handle, controls)
            .child(value_panel::open_list(view, list, handle, controls, cx));
    }
    wrapper.into_any_element()
}

pub fn render(
    pills: &[PillView],
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    cx: &App,
) -> Vec<AnyElement> {
    pills
        .iter()
        .map(|view| render_pill(view, handle, controls, cx))
        .collect()
}
