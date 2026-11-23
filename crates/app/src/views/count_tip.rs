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
