use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Bounds, ListState, Pixels, Point, ScrollHandle, Window, point, px};

pub const BAND: f32 = 40.;
const SLOWEST: f32 = 100.;
const FASTEST: f32 = 1600.;
const TICK: Duration = Duration::from_millis(16);

#[must_use]
pub fn speed(inside: f32) -> f32 {
    if inside > BAND {
        0.
    } else if inside <= 0. {
        FASTEST
    } else {
        SLOWEST + (FASTEST - SLOWEST) * (BAND - inside) / BAND
    }
}

#[derive(Clone)]
pub enum Target {
    Across(ScrollHandle),
    Down(ListState),
}

impl Target {
    fn viewport(&self) -> Bounds<Pixels> {
        match self {
            Self::Across(handle) => handle.bounds(),
            Self::Down(rows) => rows.viewport_bounds(),
        }
    }

    fn offset(&self) -> f32 {
        match self {
            Self::Across(handle) => -f32::from(handle.offset().x),
            Self::Down(rows) => -f32::from(rows.scroll_px_offset_for_scrollbar().y),
        }
    }

    fn scroll(&self, by: f32) {
        match self {
            Self::Across(handle) => {
                let max = f32::from(handle.max_offset().x).max(0.);
                let to = (self.offset() + by).clamp(0., max);
                let held = handle.offset();
                handle.set_offset(point(px(-to), held.y));
            }
            Self::Down(rows) => rows.scroll_by(px(by)),
        }
    }

    #[must_use]
    pub fn velocity(&self, pointer: Point<Pixels>) -> f32 {
        let viewport = self.viewport();
        if viewport.size.width <= px(0.) || viewport.size.height <= px(0.) {
            return 0.;
        }
        let (at, start, end) = match self {
            Self::Across(_) => (pointer.x, viewport.left(), viewport.right()),
            Self::Down(_) => (pointer.y, viewport.top(), viewport.bottom()),
        };
        let from_start = f32::from(at - start);
        let from_end = f32::from(end - at);
        if from_start < from_end {
            -speed(from_start)
        } else {
            speed(from_end)
        }
    }
}

#[derive(Clone, Default)]
pub struct EdgeScroll {
    pointer: Rc<Cell<Option<Point<Pixels>>>>,
    running: Rc<Cell<bool>>,
}

impl EdgeScroll {
    pub fn follow(&self, target: Target, pointer: Point<Pixels>, window: &Window, cx: &App) {
        self.pointer.set(Some(pointer));
        if self.running.get() || target.velocity(pointer) == 0. {
            return;
        }
        self.running.set(true);
        let held = self.clone();
        window
            .spawn(cx, async move |cx| {
                let executor = cx.background_executor().clone();
                let mut last = executor.now();
                let mut stalled_at: Option<f32> = None;
                loop {
                    executor.timer(TICK).await;
                    let now = executor.now();
                    let elapsed = now.duration_since(last).as_secs_f32();
                    last = now;
                    let step = cx.update(|window, cx| {
                        held.step(&target, elapsed, &mut stalled_at, window, cx)
                    });
                    if !step.unwrap_or(false) {
                        break;
                    }
                }
                held.running.set(false);
            })
            .detach();
    }

    fn step(
        &self,
        target: &Target,
        elapsed: f32,
        stalled_at: &mut Option<f32>,
        window: &mut Window,
        cx: &App,
    ) -> bool {
        if !cx.has_active_drag() {
            return false;
        }
        let Some(pointer) = self.pointer.get() else {
            return false;
        };
        let velocity = target.velocity(pointer);
        if velocity == 0. {
            return false;
        }
        let offset = target.offset();
        if stalled_at.is_some_and(|before| (before - offset).abs() < f32::EPSILON) {
            return false;
        }
        *stalled_at = Some(offset);
        target.scroll(velocity * elapsed);
        window.refresh();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::speed;

    #[test]
    fn the_speed_rises_from_100_at_40_px_to_1600_at_the_edge_and_past_it() {
        let speeds: Vec<f32> = [41., 40., 20., 0., -5.].into_iter().map(speed).collect();
        assert_eq!(speeds, [0., 100., 850., 1600., 1600.]);
    }
}
