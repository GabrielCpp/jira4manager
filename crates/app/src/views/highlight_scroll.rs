use gpui::{Bounds, Pixels, ScrollHandle, point};

#[derive(Default)]
pub struct HighlightScroll {
    pub handle: ScrollHandle,
    followed: Option<(String, usize)>,
}

impl HighlightScroll {
    pub fn follow(&mut self, highlight: Option<(String, usize)>) -> bool {
        if highlight == self.followed {
            return false;
        }
        self.followed = highlight;
        let Some(row) = self
            .followed
            .as_ref()
            .and_then(|(_, at)| self.handle.bounds_for_item(*at))
        else {
            return false;
        };
        let drawn = Bounds::new(row.origin + self.handle.offset(), row.size);
        bring_into_view(&self.handle, drawn)
    }

    #[must_use]
    pub fn is_following(&self) -> bool {
        self.followed.is_some()
    }
}

pub fn bring_into_view(scroll: &ScrollHandle, control: Bounds<Pixels>) -> bool {
    let view = scroll.bounds();
    let tall = control.size.height > view.size.height;
    if tall && control.intersects(&view) {
        return false;
    }
    let shift = if tall || control.top() < view.top() {
        view.top() - control.top()
    } else if control.bottom() > view.bottom() {
        view.bottom() - control.bottom()
    } else {
        return false;
    };
    let offset = scroll.offset();
    scroll.set_offset(point(offset.x, offset.y + shift));
    true
}
