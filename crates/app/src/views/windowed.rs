use std::collections::HashMap;

use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement as _, IntoElement, ListAlignment, ListOffset,
    ListState, MouseButton, ParentElement as _, Pixels, Styled as _, Window, canvas, div, px,
};

use crate::a11y;
use crate::views::issue_list::OVERDRAW;

#[must_use]
pub fn list() -> ListState {
    list_with(OVERDRAW)
}

#[must_use]
pub fn list_with(overdraw: Pixels) -> ListState {
    ListState::new(0, ListAlignment::Top, overdraw)
}

pub fn sync(rows: &ListState, count: usize, hint: Pixels) {
    if count == rows.item_count() {
        rows.remeasure_items(0..count);
    } else {
        let top = rows.logical_scroll_top();
        rows.reset_with_uniform_height(count, hint);
        rows.scroll_to(top);
    }
}

#[must_use]
pub fn scrolled(top: ListOffset) -> bool {
    top.item_ix > 0 || top.offset_in_item > px(0.)
}

pub fn scroll_to_item(rows: &ListState, item_ix: usize) {
    rows.scroll_to(ListOffset {
        item_ix,
        offset_in_item: px(0.),
    });
}

#[derive(Clone)]
pub struct Holder {
    key: String,
    focus: FocusHandle,
}

pub struct Items {
    pub rows: ListState,
    holders: Vec<Option<Holder>>,
}

impl Default for Items {
    fn default() -> Self {
        Self {
            rows: list(),
            holders: Vec::new(),
        }
    }
}

impl Items {
    pub fn sync(&mut self, keys: Vec<Option<String>>, hint: Pixels, cx: &App) {
        let held = self.holders.iter().map(|held| held.as_ref().map(key_of));
        if keys.len() == self.rows.item_count() && held.eq(keys.iter().map(Option::as_deref)) {
            self.rows.remeasure_items(0..keys.len());
            return;
        }
        let top = self.rows.logical_scroll_top();
        let top_key = self
            .holders
            .get(top.item_ix)
            .and_then(Option::as_ref)
            .filter(|_| scrolled(top))
            .map(|held| held.key.clone());
        let mut kept: HashMap<String, FocusHandle> = self
            .holders
            .drain(..)
            .flatten()
            .map(|held| (held.key, held.focus))
            .collect();
        self.holders = keys
            .into_iter()
            .map(|key| {
                key.map(|key| {
                    let focus = kept.remove(&key).unwrap_or_else(|| cx.focus_handle());
                    Holder { key, focus }
                })
            })
            .collect();
        let top = ListOffset {
            item_ix: top_key
                .and_then(|key| {
                    self.holders
                        .iter()
                        .position(|held| held.as_ref().is_some_and(|held| held.key == key))
                })
                .unwrap_or(top.item_ix),
            offset_in_item: top.offset_in_item,
        };
        let handles = self
            .holders
            .iter()
            .map(|held| held.as_ref().map(|held| held.focus.clone()));
        self.rows
            .splice_focusable(0..self.rows.item_count(), handles);
        let _ = self.rows.clone().with_uniform_item_height(hint);
        self.rows.scroll_to(top);
    }

    #[must_use]
    pub fn holders(&self) -> Vec<Option<Holder>> {
        self.holders.clone()
    }
}

#[must_use]
pub fn entry_key(scope: &str, at: usize) -> String {
    format!("{scope}-entry-{at}")
}

fn in_view(rows: &ListState, at: usize) -> bool {
    rows.bounds_for_item(at)
        .is_some_and(|item| item.top() < rows.viewport_bounds().bottom())
}

pub fn forget_measured(
    rows: ListState,
    key: impl Fn(usize, &Window, &App) -> Option<String> + 'static,
) -> impl IntoElement {
    canvas(
        move |_, window, cx| {
            for at in 0..rows.item_count() {
                if !in_view(&rows, at)
                    && let Some(key) = key(at, window, cx)
                {
                    a11y::forget(&key);
                }
            }
        },
        |_, (), _, _| (),
    )
    .absolute()
    .size_0()
}

#[must_use]
pub fn unfocused_key(holder: Option<&Holder>, window: &Window, cx: &App) -> Option<String> {
    holder
        .filter(|held| !held.focus.contains_focused(window, cx))
        .map(|held| held.key.clone())
}

fn key_of(held: &Holder) -> &str {
    &held.key
}

pub fn item(
    holder: Option<&Holder>,
    body: &FocusHandle,
    draw: impl FnOnce() -> Option<AnyElement>,
) -> AnyElement {
    let Some(holder) = holder else {
        return div().w_full().children(draw()).into_any_element();
    };
    let drawn = a11y::item(&holder.key, draw);
    let body = body.clone();
    div()
        .flex()
        .flex_col()
        .w_full()
        .track_focus(&holder.focus)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !window.default_prevented() {
                window.focus(&body, cx);
                window.prevent_default();
            }
        })
        .children(drawn)
        .into_any_element()
}
