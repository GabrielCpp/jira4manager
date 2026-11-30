use gpui::{ListAlignment, ListOffset, ListState, Pixels, px};

use crate::views::issues_list::OVERDRAW;

const SLIVER: Pixels = px(8.);

#[must_use]
pub fn list() -> ListState {
    ListState::new(0, ListAlignment::Top, OVERDRAW)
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

pub fn reveal_between_neighbours(rows: &ListState, [before, at, after]: [usize; 3]) {
    for shown in [before, at, after] {
        rows.scroll_to_reveal_item(shown);
    }
    if rows.logical_scroll_top().item_ix >= at {
        scroll_to_item(rows, at);
        if before < at {
            rows.scroll_by(-SLIVER);
        }
    }
}

pub fn to_top(rows: &ListState) {
    scroll_to_item(rows, 0);
}

fn scroll_to_item(rows: &ListState, item_ix: usize) {
    rows.scroll_to(ListOffset {
        item_ix,
        offset_in_item: px(0.),
    });
}
