use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{Bounds, Canvas, Pixels, Role, ScrollHandle, Styled as _, canvas, px};
use j4m_core::copy;
use j4m_core::snapshot::{ChildRowView, ChildrenView, MainView};

use crate::views::undrawn::UndrawnNode;

pub const WINDOW_FROM: usize = 60;
const FIRST_FRAME_ROWS: usize = 40;
const ROW_PREFIX: &str = "epic-child-";
const REMOVE_SUFFIX: &str = "-remove";

#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn drawn_rows(
    count: usize,
    height: f32,
    top: f32,
    view: Range<f32>,
    kept: &[usize],
) -> Vec<Range<usize>> {
    if count == 0 {
        return Vec::new();
    }
    if count <= WINDOW_FROM || height <= 0. {
        return whole(count);
    }
    let span = view.end - view.start;
    let from = view.start - span;
    let to = view.end + span;
    let first = ((from - top) / height).floor().max(0.) as usize;
    let last = (((to - top) / height).ceil().max(0.) as usize).min(count);
    let mut ranges = vec![0..1, count - 1..count];
    if first < last {
        ranges.push(first..last);
    }
    ranges.extend(kept.iter().filter(|at| **at < count).map(|at| *at..*at + 1));
    merge(ranges)
}

#[must_use]
pub fn gap_nodes(rows: &[ChildRowView]) -> Vec<Option<UndrawnNode>> {
    rows.iter()
        .map(|row| {
            Some(UndrawnNode {
                role: Role::ListItem,
                id: format!("{ROW_PREFIX}{}", row.key),
                label: copy::open_child_label(&row.key),
                description: Some(row.summary.clone()),
                selected: Some(false),
            })
        })
        .collect()
}

#[must_use]
pub fn key_of(id: &str) -> Option<&str> {
    let rest = id.strip_prefix(ROW_PREFIX)?;
    Some(rest.strip_suffix(REMOVE_SUFFIX).unwrap_or(rest))
}

#[must_use]
pub fn keys(main: &MainView) -> Vec<String> {
    let Some(ChildrenView::Listed { rows, .. }) = main
        .pane
        .as_ref()
        .and_then(|pane| pane.epic_parts.as_ref())
        .and_then(|parts| parts.children.as_ref())
    else {
        return Vec::new();
    };
    rows.iter().map(|row| row.key.clone()).collect()
}

#[derive(Default)]
struct Geometry {
    height: Option<f32>,
    list: Option<Bounds<Pixels>>,
}

#[derive(Default)]
struct Plan {
    count: usize,
    kept: Vec<usize>,
    used: Vec<Range<usize>>,
}

#[derive(Clone, Default)]
pub struct ChildRows {
    geometry: Rc<RefCell<Geometry>>,
    plan: Rc<RefCell<Plan>>,
    wanted: Rc<RefCell<Option<String>>>,
    seen: Rc<Cell<bool>>,
}

fn probe(on: impl Fn(Bounds<Pixels>) + 'static) -> Canvas<()> {
    canvas(move |bounds, _, _| on(bounds), |_, (), _, _| {})
}

impl ChildRows {
    pub fn want(&self, key: &str) {
        *self.wanted.borrow_mut() = Some(key.to_owned());
    }

    pub fn forget(&self) {
        *self.wanted.borrow_mut() = None;
        *self.geometry.borrow_mut() = Geometry::default();
        *self.plan.borrow_mut() = Plan::default();
    }

    #[must_use]
    pub fn row_probe(&self) -> impl gpui::IntoElement + use<> {
        let geometry = Rc::clone(&self.geometry);
        probe(move |bounds| {
            geometry.borrow_mut().height = Some(f32::from(bounds.size.height));
        })
        .absolute()
        .size_full()
    }

    #[must_use]
    pub fn list_probe(&self) -> impl gpui::IntoElement + use<> {
        let geometry = Rc::clone(&self.geometry);
        probe(move |bounds| {
            geometry.borrow_mut().list = Some(bounds);
        })
        .absolute()
        .size_full()
    }

    #[must_use]
    pub fn height(&self) -> Option<f32> {
        self.geometry.borrow().height
    }

    fn ranges(&self, scroll: &ScrollHandle, count: usize, kept: &[usize]) -> Vec<Range<usize>> {
        let geometry = self.geometry.borrow();
        let (Some(height), Some(list)) = (geometry.height, geometry.list) else {
            let first = FIRST_FRAME_ROWS.min(count);
            let mut ranges: Vec<Range<usize>> = whole(first);
            if count > first {
                ranges.push(count - 1..count);
            }
            ranges.extend(kept.iter().filter(|at| **at < count).map(|at| *at..*at + 1));
            return if count <= WINDOW_FROM {
                whole(count)
            } else {
                merge(ranges)
            };
        };
        let view = scroll.bounds();
        drawn_rows(
            count,
            height,
            f32::from(list.origin.y),
            f32::from(view.top())..f32::from(view.bottom()),
            kept,
        )
    }

    pub fn plan(
        &self,
        scroll: &ScrollHandle,
        rows: &[ChildRowView],
        held: Option<&str>,
    ) -> Vec<Range<usize>> {
        let wanted = self.wanted.borrow().clone();
        let kept: Vec<usize> = [held.and_then(key_of).map(str::to_owned), wanted]
            .into_iter()
            .flatten()
            .filter_map(|key| rows.iter().position(|row| row.key == key))
            .collect();
        let used = self.ranges(scroll, rows.len(), &kept);
        *self.plan.borrow_mut() = Plan {
            count: rows.len(),
            kept,
            used: used.clone(),
        };
        used
    }

    #[must_use]
    pub fn stale(&self, scroll: &ScrollHandle) -> bool {
        let plan = self.plan.borrow();
        if plan.count == 0 {
            return false;
        }
        let now = self.ranges(scroll, plan.count, &plan.kept);
        let stale = now != plan.used;
        self.seen.set(stale);
        stale
    }

    #[must_use]
    pub fn top_row(&self, scroll: &ScrollHandle) -> Option<usize> {
        let (height, list) = self.measured()?;
        let view = scroll.bounds();
        let above = f32::from(view.top()) - f32::from(list.origin.y);
        if above < 0. {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some((above / height).floor().max(0.) as usize)
    }

    fn measured(&self) -> Option<(f32, Bounds<Pixels>)> {
        let geometry = self.geometry.borrow();
        let height = geometry.height.filter(|height| *height > 0.)?;
        Some((height, geometry.list?))
    }

    pub fn keep_top(&self, scroll: &ScrollHandle, moved_by: isize) {
        let Some((height, _)) = self.measured() else {
            return;
        };
        #[allow(clippy::cast_precision_loss)]
        let shift = px(height * moved_by as f32);
        let offset = scroll.offset();
        scroll.set_offset(gpui::point(offset.x, offset.y - shift));
    }

    pub fn reveal(&self, scroll: &ScrollHandle, index: usize) -> bool {
        let Some((height, list)) = self.measured() else {
            return false;
        };
        let view = scroll.bounds();
        #[allow(clippy::cast_precision_loss)]
        let top = f32::from(list.origin.y) + height * index as f32;
        let bottom = top + height;
        let shift = if top < f32::from(view.top()) {
            f32::from(view.top()) - top
        } else if bottom > f32::from(view.bottom()) {
            f32::from(view.bottom()) - bottom
        } else {
            return false;
        };
        let offset = scroll.offset();
        scroll.set_offset(gpui::point(offset.x, offset.y + px(shift)));
        true
    }
}

fn whole(count: usize) -> Vec<Range<usize>> {
    std::iter::once(0..count).collect()
}

fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(from: f32, to: f32) -> Range<f32> {
        from..to
    }

    #[test]
    fn a_short_list_draws_every_row() {
        assert_eq!(drawn_rows(60, 30., 0., view(0., 300.), &[]), vec![0..60]);
        assert_eq!(
            drawn_rows(0, 30., 0., view(0., 300.), &[]),
            Vec::<Range<usize>>::new()
        );
    }

    #[test]
    fn a_long_list_draws_the_view_a_view_above_and_below_and_both_ends() {
        let ranges = drawn_rows(1000, 30., 100., view(3100., 3400.), &[]);

        assert_eq!(ranges, vec![0..1, 90..120, 999..1000]);
    }

    #[test]
    fn rows_that_hold_focus_stay_drawn_and_join_a_nearby_range() {
        let ranges = drawn_rows(1000, 30., 0., view(0., 300.), &[500, 12]);

        assert_eq!(ranges, vec![0..20, 500..501, 999..1000]);
    }

    #[test]
    fn a_view_scrolled_past_the_list_still_draws_the_last_rows() {
        let ranges = drawn_rows(100, 30., 0., view(9000., 9300.), &[]);

        assert_eq!(ranges, vec![0..1, 99..100]);
    }

    #[test]
    fn a_kept_row_out_of_the_list_is_ignored() {
        assert_eq!(
            drawn_rows(100, 30., 0., view(0., 300.), &[400]),
            vec![0..20, 99..100]
        );
    }

    #[test]
    fn a_row_out_of_view_is_one_node_with_its_name_and_its_summary() {
        let row = ChildRowView {
            key: "CASE-9".to_owned(),
            issue_type: None,
            summary: "Map the channels".to_owned(),
            status: "To Do".to_owned(),
            category: j4m_core::snapshot::Category::ToDo,
            assignee: None,
            saving: false,
            remove: None,
        };

        let nodes = gap_nodes(&[row]);

        assert_eq!(
            nodes,
            vec![Some(UndrawnNode {
                role: Role::ListItem,
                id: "epic-child-CASE-9".to_owned(),
                label: copy::open_child_label("CASE-9"),
                description: Some("Map the channels".to_owned()),
                selected: Some(false),
            })]
        );
    }

    #[test]
    fn a_row_or_its_remove_button_names_the_same_key() {
        assert_eq!(key_of("epic-child-CASE-9"), Some("CASE-9"));
        assert_eq!(key_of("epic-child-CASE-9-remove"), Some("CASE-9"));
        assert_eq!(key_of("epic-children-heading"), None);
    }
}
