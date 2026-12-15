use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Canvas, DispatchPhase, Entity, FocusHandle, Focusable as _,
    FontWeight, InteractiveElement as _, IntoElement, ListOffset, ListState, Modifiers,
    MouseButton, MouseUpEvent, ParentElement as _, Pixels, Point, Role, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, px,
};
use gpui_component::input::InputState;
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{CandidateRow, CandidatesView, ListId, PaneView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::due_focus::DueFocus;
use crate::views::value_pills::Pending;
use crate::views::{dimmed, filter, list_end, refused_filter, send, windowed};
use crate::widget::{
    button, highlight_frame, note, popover_panel, quiet_line, quiet_text, region_of, select,
    select_option, tally,
};

pub const ATTACH_PREFIX: &str = "epic-add-existing";
pub const ADD_ID: &str = "epic-add-existing";
pub const PICKER_ID: &str = "epic-add-existing-picker";
pub const OPTIONS_ID: &str = "epic-add-existing-options";
pub const SEARCH_ID: &str = "epic-add-existing-search";
pub const REFUSED_ID: &str = "epic-add-existing-refused";
pub const REFUSED_RETRY_ID: &str = "epic-add-existing-refused-retry";
pub const EMPTY_ID: &str = "epic-add-existing-empty";
pub const CLEAR_ID: &str = "epic-add-existing-clear";
const ROW_PX: u8 = 36;
const LISTBOX_MAX_PX: u8 = 234;
const LISTBOX_ROWS: usize = 7;
pub const ROW_HEIGHT: Pixels = px(ROW_PX as f32);
const FROM_MAX_WIDTH: f32 = 128.;
const REFRESH_ID: &str = "refresh";

#[must_use]
pub fn open_view(pane: Option<&PaneView>) -> Option<&CandidatesView> {
    pane?.epic_parts.as_ref()?.picker.as_deref()
}

#[must_use]
pub fn holds(id: &str) -> bool {
    id.starts_with("epic-add-existing-")
}

fn option_id(key: &str) -> String {
    format!("{ATTACH_PREFIX}-option-{key}")
}

pub type RefreshBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

pub struct AttachControls {
    pub rows: ListState,
    pub focus: FocusHandle,
    pub button_focus: DueFocus,
    pub refresh_bounds: RefreshBounds,
    pub search: Entity<InputState>,
    handle: Rc<CoreHandle>,
    entered: bool,
    pressed_out: Rc<Cell<bool>>,
    opened: Option<(String, u64)>,
    landed: u64,
    revealed: RefCell<Option<String>>,
    typed: Option<u64>,
    refused_shown: bool,
}

impl AttachControls {
    pub fn new(handle: &Rc<CoreHandle>, search: Entity<InputState>, cx: &App) -> Self {
        Self {
            rows: windowed::list_with(px(0.)),
            focus: cx.focus_handle(),
            button_focus: DueFocus::default(),
            refresh_bounds: Rc::default(),
            search,
            handle: Rc::clone(handle),
            entered: false,
            pressed_out: Rc::default(),
            opened: None,
            landed: 0,
            revealed: RefCell::new(None),
            typed: None,
            refused_shown: false,
        }
    }

    fn focus_search(&self, window: &mut Window, cx: &mut App) {
        let focus = self.search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    #[must_use]
    pub fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    #[must_use]
    pub fn was_left(&self, window: &Window) -> bool {
        self.entered
            && !self.pressed_out.get()
            && a11y::focused_id(window).is_some_and(|id| !(holds(&id) || id == REFRESH_ID))
    }

    #[must_use]
    pub fn lost_focus(&self, window: &Window) -> bool {
        self.entered && !self.pressed_out.get() && a11y::focused_id(window).is_none()
    }

    pub fn sync(
        &mut self,
        pane: Option<&PaneView>,
        homes: &[&FocusHandle],
        window: &mut Window,
        cx: &mut App,
    ) {
        let held = a11y::focused_id(window);
        let Some(view) = open_view(pane) else {
            self.close(pane, held.as_deref(), homes, window, cx);
            return;
        };
        self.button_focus.forget();
        let token = (view.epic.clone(), view.opened);
        if self.opened.as_ref() != Some(&token) {
            self.opened = Some(token);
            self.pressed_out.set(false);
            self.landed = view.landed;
            self.revealed.replace(None);
            self.typed = None;
            self.refused_shown = false;
            self.entered = true;
            self.focus_search(window, cx);
        }
        if self.typed != Some(view.text.revision) {
            let first = self.typed.is_none();
            self.typed = Some(view.text.revision);
            let text = view.text.text.clone();
            self.search
                .update(cx, |state, cx| state.set_value(text, window, cx));
            if !first {
                self.focus_search(window, cx);
            }
        }
        let retry_held = held.as_deref() == Some(REFUSED_RETRY_ID);
        if retry_held && view.refused.is_none() {
            self.focus_search(window, cx);
        }
        self.refused_shown = view.refused.is_some();
        let ended = held.as_deref() == Some(list_end::more_id(ListId::AddExisting).as_str())
            && view
                .end
                .as_ref()
                .is_none_or(|end| !list_end::has_button(end));
        if ended {
            if view.rows.is_empty() {
                self.focus_search(window, cx);
            } else {
                window.focus(&self.focus, cx);
            }
            if let Some(added) = &view.added {
                self.handle.send(Intent::HighlightCandidate {
                    key: added.key.clone(),
                });
            }
        }
        windowed::sync(&self.rows, view.rows.len(), ROW_HEIGHT);
        if self.landed != view.landed {
            self.landed = view.landed;
            windowed::scroll_to_item(&self.rows, 0);
        }
        let highlighted = view
            .rows
            .iter()
            .position(|row| row.highlighted)
            .map(|at| (at, view.rows[at].key.clone()));
        let before = self
            .revealed
            .replace(highlighted.as_ref().map(|(_, key)| key.clone()));
        if let Some((at, key)) = highlighted
            && before.as_deref() != Some(key.as_str())
        {
            reveal(&self.rows, at, view.rows.len());
        }
    }

    fn close(
        &mut self,
        pane: Option<&PaneView>,
        held: Option<&str>,
        homes: &[&FocusHandle],
        window: &mut Window,
        cx: &mut App,
    ) {
        self.entered = false;
        self.pressed_out.set(false);
        self.landed = 0;
        self.revealed.replace(None);
        let Some((key, _)) = self.opened.take() else {
            return;
        };
        let at_home = held.is_some_and(holds)
            || self.focus.is_focused(window)
            || window
                .focused(cx)
                .is_none_or(|focused| homes.contains(&&focused));
        if at_home && pane.is_some_and(|pane| pane.key == key) {
            self.button_focus.owe(ADD_ID.to_owned(), window, cx);
        }
    }

    pub fn refocus(&self, window: &mut Window, cx: &mut App) {
        self.focus_search(window, cx);
    }
}

fn box_px(rows: usize) -> usize {
    (rows.min(LISTBOX_ROWS) * usize::from(ROW_PX)).min(usize::from(LISTBOX_MAX_PX))
}

fn reveal(rows: &ListState, at: usize, count: usize) {
    let top = rows.logical_scroll_top();
    if at < top.item_ix || (at == top.item_ix && top.offset_in_item > px(0.)) {
        windowed::scroll_to_item(rows, at);
        return;
    }
    let row = usize::from(ROW_PX);
    let Some(goal) = ((at + 1) * row).checked_sub(box_px(count)) else {
        return;
    };
    let item_ix = goal / row;
    let offset_in_item = px(f32::from(u8::try_from(goal % row).unwrap_or(0)));
    if (item_ix, offset_in_item) <= (top.item_ix, top.offset_in_item) {
        return;
    }
    rows.scroll_to(ListOffset {
        item_ix,
        offset_in_item,
    });
}

fn prevent_default(window: &mut Window) {
    window.prevent_default();
}

fn part(id: &str, name: &str, text: &str) -> gpui::Div {
    let selector = format!("{id}-{name}");
    div()
        .debug_selector(move || selector)
        .flex_none()
        .child(text.to_owned())
}

fn candidate_line(id: &str, row: &CandidateRow, cx: &App) -> gpui::Div {
    let quiet = quiet_text(row.highlighted, cx);
    let summary = format!("{id}-summary");
    let from = row.from.as_deref().map(|from| {
        let selector = format!("{id}-from");
        div()
            .debug_selector(move || selector)
            .flex_none()
            .max_w(px(FROM_MAX_WIDTH))
            .truncate()
            .text_xs()
            .text_color(quiet)
            .child(from.to_owned())
    });
    h_flex()
        .w_full()
        .gap_x_2()
        .items_center()
        .child(part(id, "type", &row.kind).text_color(quiet))
        .child(part(id, "key", &row.key).font_family(cx.theme().mono_font_family.clone()))
        .child(
            div()
                .debug_selector(move || summary)
                .flex_1()
                .min_w_0()
                .truncate()
                .child(row.summary.clone()),
        )
        .children(from)
}

fn candidate_row(
    at: usize,
    total: usize,
    row: &CandidateRow,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let id = option_id(&row.key);
    let choice = select_option(&id, &row.label)
        .body(candidate_line(&id, row, cx))
        .place(at + 1, total)
        .height(32.)
        .tab_stop(false)
        .on_click(send(
            handle,
            Intent::ChooseAttachRow {
                token: row.key.clone(),
            },
        ));
    if row.highlighted {
        a11y::update(OPTIONS_ID, |node| node.active_descendant = Some(id.clone()));
    }
    highlight_frame(div().w_full().h(ROW_HEIGHT), row.highlighted, cx)
        .child(choice)
        .into_any_element()
}

fn listbox(
    view: &CandidatesView,
    attach: &AttachControls,
    handle: &Rc<CoreHandle>,
) -> Stateful<gpui::Div> {
    let height = px(f32::from(
        u8::try_from(box_px(view.rows.len())).unwrap_or(LISTBOX_MAX_PX),
    ));
    let focus = attach.focus.clone().tab_index(0).tab_stop(true);
    let stored = focus.clone();
    let pressed = focus.clone();
    let rows: Rc<Vec<CandidateRow>> = Rc::new(view.rows.clone());
    let total = rows.len();
    let drawn = Rc::clone(handle);
    let options = gpui::list(attach.rows.clone(), move |at, _, cx| {
        candidate_row(at, total, &rows[at], &drawn, cx)
    })
    .size_full();
    let held = select(OPTIONS_ID, copy::ADD_EXISTING_OPTIONS)
        .h(height)
        .w_full()
        .overflow_hidden()
        .track_focus(&focus)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.focus(&pressed, cx);
            prevent_default(window);
        })
        .child(options);
    a11y::update(OPTIONS_ID, |node| node.focus = Some(stored));
    held
}

fn release_outside(
    pressed_out: &Rc<Cell<bool>>,
    leave: impl Fn(&mut Window, &mut App) + 'static,
) -> Canvas<()> {
    let pressed_out = Rc::clone(pressed_out);
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let pressed_out = Rc::clone(&pressed_out);
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && pressed_out.replace(false) {
                    leave(window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

fn inside(bounds: Option<Bounds<Pixels>>, at: Point<Pixels>) -> bool {
    bounds.is_some_and(|bounds| bounds.contains(&at))
}

fn search_parts(
    view: &CandidatesView,
    attach: &AttachControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Vec<AnyElement> {
    let mut parts = vec![
        filter::boxed(filter::text_box(
            SEARCH_ID,
            copy::SEARCH_ISSUES,
            &attach.search,
            true,
        ))
        .into_any_element(),
    ];
    if let Some(line) = &view.refused {
        parts.push(
            refused_filter::render_as(
                REFUSED_ID,
                Intent::TryCandidatesAgain,
                line,
                &Pending::default(),
                handle,
                cx,
            )
            .into_any_element(),
        );
    }
    if let Some(text) = &view.no_match {
        parts.push(
            h_flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(quiet_line(EMPTY_ID, text, cx))
                .child(
                    button(CLEAR_ID, copy::CLEAR_FILTERS)
                        .on_click(send(handle, Intent::ClearCandidateText)),
                )
                .into_any_element(),
        );
    }
    parts
}

pub fn render(
    view: &CandidatesView,
    attach: &AttachControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<gpui::Div> {
    let theme = cx.theme();
    let header = h_flex()
        .justify_between()
        .items_center()
        .gap_2()
        .on_any_mouse_down(|_, window, _| prevent_default(window))
        .child(
            note(
                &format!("{ATTACH_PREFIX}-title"),
                Role::Heading,
                &view.title,
            )
            .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            tally(
                &format!("{ATTACH_PREFIX}-count"),
                &view.count,
                view.count_quiet,
            )
            .flex_none()
            .text_xs()
            .text_color(theme.muted_foreground),
        );
    let mut panel = region_of(popover_panel(cx), PICKER_ID, &view.dialog, Role::Dialog)
        .role(Role::Dialog)
        .child(header);
    if view.rows.is_empty() {
        let focus = attach.focus.clone().tab_stop(false);
        let stored = focus.clone();
        panel = panel.track_focus(&focus);
        a11y::update(PICKER_ID, |node| node.focus = Some(stored));
    }
    for part in search_parts(view, attach, handle, cx) {
        panel = panel.child(part);
    }
    if let Some(nothing) = &view.nothing {
        panel = panel.child(note(
            &format!("{ATTACH_PREFIX}-none"),
            Role::Status,
            nothing,
        ));
    }
    if !view.rows.is_empty() {
        panel = panel.child(dimmed::dimmed(
            listbox(view, attach, handle),
            view.dimmed,
            OPTIONS_ID,
        ));
    }
    if let Some(end) = &view.end {
        panel = panel.child(
            div()
                .w_full()
                .border_t_1()
                .border_color(theme.border)
                .child(list_end::render(end, handle, cx)),
        );
    }
    let step_handle = Rc::clone(handle);
    let close_handle = Rc::clone(handle);
    let leave_handle = Rc::clone(handle);
    let choose_handle = Rc::clone(handle);
    let listbox_focus = attach.focus.clone();
    let search_focus = attach.search.read(cx).focus_handle(cx);
    let refresh = Rc::clone(&attach.refresh_bounds);
    let pressed_out = Rc::clone(&attach.pressed_out);
    let marks = Rc::clone(&attach.pressed_out);
    let panel = panel
        .on_key_down(move |event, window, cx| {
            let modifiers = event.keystroke.modifiers;
            if modifiers.modified() {
                let arrow = matches!(
                    event.keystroke.key.as_str(),
                    "up" | "down" | "left" | "right"
                );
                if modifiers == Modifiers::shift() && arrow {
                    cx.stop_propagation();
                }
                return;
            }
            match event.keystroke.key.as_str() {
                "down" => step_handle.send(Intent::MoveAttachHighlight { down: true }),
                "up" => step_handle.send(Intent::MoveAttachHighlight { down: false }),
                "escape" => close_handle.send(Intent::CloseAttachPicker),
                "enter" if listbox_focus.is_focused(window) || search_focus.is_focused(window) => {
                    choose_handle.send(Intent::ChooseAttachHighlight);
                }
                _ => return,
            }
            cx.stop_propagation();
        })
        .on_mouse_down_out(move |event, _, _| {
            if !inside(refresh.get(), event.position) {
                pressed_out.set(true);
            }
        });
    panel.child(release_outside(&marks, move |_, _| {
        leave_handle.send(Intent::CloseAttachPicker);
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows_of(count: usize) -> ListState {
        let rows = windowed::list_with(px(0.));
        rows.reset_with_uniform_height(count, ROW_HEIGHT);
        rows
    }

    #[test]
    fn a_row_past_the_u16_range_is_brought_into_the_box_at_its_own_offset() {
        let rows = rows_of(70_000);

        reveal(&rows, 69_999, 70_000);

        let top = rows.logical_scroll_top();
        assert_eq!(top.item_ix, 69_993);
        assert_eq!(top.offset_in_item, px(18.));
    }

    #[test]
    fn a_row_inside_the_box_leaves_the_scroll_where_it_is() {
        let rows = rows_of(70_000);

        reveal(&rows, 3, 70_000);

        let top = rows.logical_scroll_top();
        assert_eq!((top.item_ix, top.offset_in_item), (0, px(0.)));
    }

    #[test]
    fn a_row_below_the_box_scrolls_just_far_enough_to_end_on_the_box_floor() {
        let rows = rows_of(100);

        reveal(&rows, 7, 100);

        let top = rows.logical_scroll_top();
        assert_eq!((top.item_ix, top.offset_in_item), (1, px(18.)));
    }

    #[test]
    fn a_row_above_the_box_scrolls_to_its_own_top() {
        let rows = rows_of(100);
        rows.scroll_to(ListOffset {
            item_ix: 40,
            offset_in_item: px(10.),
        });

        reveal(&rows, 38, 100);

        let top = rows.logical_scroll_top();
        assert_eq!((top.item_ix, top.offset_in_item), (38, px(0.)));
    }
}
