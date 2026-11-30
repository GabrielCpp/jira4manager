use std::rc::Rc;

use gpui::{
    App, Div, FocusHandle, InteractiveElement as _, ParentElement as _, Role, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, deferred, div, px,
};
use gpui_component::ActiveTheme as _;

use crate::a11y;
use crate::widgets::{focus_ring, region, ring_color};

pub type HoverFn = Rc<dyn Fn(bool, &mut Window, &mut App)>;

pub struct CountControls<'a> {
    pub focus: &'a FocusHandle,
    pub focused: bool,
    pub shown: bool,
    pub hover: HoverFn,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Opens {
    Rightward,
    Leftward,
}

pub fn count_anchor(
    prefix: &str,
    text: &str,
    jql: Option<&str>,
    opens: Opens,
    count: &CountControls,
    cx: &App,
) -> Div {
    let id = format!("{prefix}-count");
    let mut anchor = div().relative().child(count_stop(&id, text, count, cx));
    if let (true, Some(jql)) = (count.shown, jql) {
        let line = query_line(&format!("{id}-jql"), jql, opens, cx);
        anchor = anchor.child(deferred(line).with_priority(1));
    }
    anchor
}

fn count_stop(id: &str, text: &str, count: &CountControls, cx: &App) -> Stateful<Div> {
    let focus = count.focus.clone().tab_index(1).tab_stop(true);
    let stored = focus.clone();
    let hover = Rc::clone(&count.hover);
    let mut stop = region(id, text, Role::Status)
        .relative()
        .px_1()
        .rounded_md()
        .track_focus(&focus)
        .on_hover(move |over, window, cx| hover(*over, window, cx))
        .child(text.to_owned());
    a11y::update(id, |node| node.focus = Some(stored));
    if count.focused {
        stop = stop.child(focus_ring(ring_color(cx)));
    }
    stop
}

fn query_line(id: &str, jql: &str, opens: Opens, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let line = region(id, jql, Role::Tooltip)
        .absolute()
        .top(px(30.))
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .text_xs()
        .whitespace_nowrap()
        .child(jql.to_owned());
    match opens {
        Opens::Rightward => line.left_0(),
        Opens::Leftward => line.right_0(),
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CountTip {
    hovered: bool,
    focused: bool,
    dismissed: bool,
}

impl CountTip {
    #[must_use]
    pub fn shown(&self) -> bool {
        (self.hovered || self.focused) && !self.dismissed
    }

    pub fn hover(&mut self, over: bool) {
        if over && !self.hovered {
            self.dismissed = false;
        }
        self.hovered = over;
    }

    pub fn focus(&mut self, on: bool) {
        if on && !self.focused {
            self.dismissed = false;
        }
        self.focused = on;
    }

    pub fn dismiss(&mut self) {
        self.dismissed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::CountTip;

    #[test]
    fn the_pointer_opens_it_and_leaving_closes_it() {
        let mut tip = CountTip::default();
        assert!(!tip.shown());

        tip.hover(true);
        assert!(tip.shown());

        tip.hover(false);
        assert!(!tip.shown());
    }

    #[test]
    fn leaving_with_focus_on_the_count_keeps_it_open() {
        let mut tip = CountTip::default();
        tip.focus(true);
        tip.hover(true);

        tip.hover(false);

        assert!(tip.shown());
    }

    #[test]
    fn leaving_the_count_while_the_pointer_is_over_it_keeps_it_open() {
        let mut tip = CountTip::default();
        tip.hover(true);
        tip.focus(true);

        tip.focus(false);

        assert!(tip.shown());
    }

    #[test]
    fn escape_closes_it_until_the_next_enter() {
        let mut tip = CountTip::default();
        tip.focus(true);

        tip.dismiss();
        assert!(!tip.shown());
        tip.focus(true);
        assert!(!tip.shown());

        tip.focus(false);
        tip.focus(true);
        assert!(tip.shown());
    }

    #[test]
    fn a_new_pointer_enter_reopens_a_dismissed_tip() {
        let mut tip = CountTip::default();
        tip.hover(true);
        tip.dismiss();
        assert!(!tip.shown());

        tip.hover(false);
        tip.hover(true);

        assert!(tip.shown());
    }
}
