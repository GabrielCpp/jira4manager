use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Div, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, Role, ScrollHandle, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, div, point, px,
};
use gpui_component::ActiveTheme as _;

use crate::widgets::region;

pub const HEIGHT: f32 = 12.;
const THUMB_HEIGHT: f32 = 8.;
const THUMB_MIN: f32 = 24.;

#[must_use]
pub fn thumb(viewport: f32, max: f32, offset: f32) -> (f32, f32) {
    if viewport <= 0. || max <= 0. {
        return (0., viewport.max(0.));
    }
    let width = (viewport * viewport / (viewport + max)).clamp(THUMB_MIN.min(viewport), viewport);
    let left = (viewport - width) * offset.clamp(0., max) / max;
    (left, width)
}

#[must_use]
pub fn page(offset: f32, viewport: f32, max: f32, toward_end: bool) -> f32 {
    let step = if toward_end { viewport } else { -viewport };
    (offset + step).clamp(0., max.max(0.))
}

#[must_use]
pub fn dragged(start: f32, moved: f32, viewport: f32, max: f32) -> f32 {
    let (_, width) = thumb(viewport, max, start);
    let room = viewport - width;
    if room <= 0. {
        return start;
    }
    (start + moved * max / room).clamp(0., max.max(0.))
}

#[derive(Clone, Default)]
struct ThumbDrag {
    grab: Rc<Cell<(f32, f32)>>,
}

struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

struct Geometry {
    left: f32,
    viewport: f32,
    max: f32,
    offset: f32,
}

fn geometry(handle: &ScrollHandle) -> Geometry {
    let bounds = handle.bounds();
    Geometry {
        left: f32::from(bounds.left()),
        viewport: f32::from(bounds.size.width),
        max: f32::from(handle.max_offset().x).max(0.),
        offset: -f32::from(handle.offset().x),
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Shown {
    viewport: f32,
    max: f32,
    offset: f32,
}

impl Shown {
    #[must_use]
    pub fn of(handle: &ScrollHandle) -> Self {
        let at = geometry(handle);
        Self {
            viewport: at.viewport,
            max: at.max,
            offset: at.offset,
        }
    }

    #[must_use]
    pub fn overflows(self) -> bool {
        self.max > 0.
    }
}

pub fn follower(handle: ScrollHandle, drawn: Rc<Cell<Shown>>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, (), window, cx| {
            let live = Shown::of(&handle);
            if live != drawn.get() {
                drawn.set(live);
                window.defer(cx, |window, _| window.refresh());
            }
        },
    )
    .absolute()
    .size_0()
}

fn set_across(handle: &ScrollHandle, to: f32) {
    let held = handle.offset();
    handle.set_offset(point(px(-to), held.y));
}

pub fn across(id: &str, label: &str, handle: &ScrollHandle, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let shown = geometry(handle);
    let (left, width) = thumb(shown.viewport, shown.max, shown.offset);
    let drag = ThumbDrag::default();
    let grabbed = handle.clone();
    let knob = div()
        .id(gpui::SharedString::from(format!("{id}-thumb")))
        .debug_selector({
            let selector = format!("{id}-thumb");
            move || selector
        })
        .absolute()
        .top(px((HEIGHT - THUMB_HEIGHT) / 2.))
        .left(px(left))
        .w(px(width))
        .h(px(THUMB_HEIGHT))
        .rounded_full()
        .bg(theme.scrollbar_thumb)
        .on_drag(drag, move |drag, _, window, cx| {
            let at = geometry(&grabbed);
            drag.grab
                .set((f32::from(window.mouse_position().x), at.offset));
            cx.new(|_| NoPreview)
        });
    let moved = handle.clone();
    let pressed = handle.clone();
    region(id, label, Role::ScrollBar)
        .relative()
        .flex_none()
        .w_full()
        .h(px(HEIGHT))
        .bg(theme.scrollbar)
        .on_drag_move::<ThumbDrag>(move |event, window, cx| {
            let (grab, start) = event.drag(cx).grab.get();
            let at = geometry(&moved);
            let x = f32::from(event.event.position.x);
            set_across(&moved, dragged(start, x - grab, at.viewport, at.max));
            window.refresh();
        })
        .on_mouse_down(MouseButton::Left, move |event, window, _| {
            let at = geometry(&pressed);
            let (left, width) = thumb(at.viewport, at.max, at.offset);
            let x = f32::from(event.position.x) - at.left;
            if x >= left && x <= left + width {
                return;
            }
            set_across(&pressed, page(at.offset, at.viewport, at.max, x > left));
            window.refresh();
        })
        .child(knob)
}

#[cfg(test)]
mod tests {
    use super::{dragged, page, thumb};

    #[test]
    fn the_thumb_is_the_shown_share_of_the_track_and_sits_at_the_offset() {
        assert_eq!(thumb(720., 388., 0.), (0., 720. * 720. / 1108.));
        let (left, width) = thumb(720., 388., 388.);
        assert!((left + width - 720.).abs() < 0.01, "{left} {width}");
        assert_eq!(thumb(200., 10_000., 0.).1, 24.);
        assert_eq!(thumb(720., 0., 0.), (0., 720.));
    }

    #[test]
    fn a_press_on_the_track_pages_one_area_toward_it() {
        assert!((page(0., 720., 388., true) - 388.).abs() < f32::EPSILON);
        assert!((page(300., 200., 388., false) - 100.).abs() < f32::EPSILON);
        assert!(page(100., 200., 388., false).abs() < f32::EPSILON);
    }

    #[test]
    fn dragging_the_thumb_moves_the_offset_by_content_over_area() {
        let moved = dragged(0., 50., 720., 388.);
        assert!((moved - 50. * 1108. / 720.).abs() < 0.01, "{moved}");
        assert!((dragged(300., 500., 720., 388.) - 388.).abs() < f32::EPSILON);
    }
}
