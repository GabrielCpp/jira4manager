use gpui::{App, FocusHandle, Window};

use crate::a11y;

struct Owed {
    target: String,
    holder: Option<FocusHandle>,
}

#[derive(Default)]
pub struct DueFocus {
    owed: Option<Owed>,
}

impl DueFocus {
    pub fn owe(&mut self, target: String, window: &Window, cx: &App) {
        self.owed = Some(Owed {
            target,
            holder: window.focused(cx),
        });
    }

    pub fn forget(&mut self) {
        self.owed = None;
    }

    #[must_use]
    pub fn target(&self) -> Option<&str> {
        self.owed.as_ref().map(|owed| owed.target.as_str())
    }

    #[must_use]
    pub fn is_due(&self) -> bool {
        self.owed.is_some()
    }

    pub fn pay(
        &mut self,
        nowhere: &FocusHandle,
        fallback: &FocusHandle,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(owed) = self.owed.take()
            && window
                .focused(cx)
                .is_none_or(|now| now == *nowhere || Some(&now) == owed.holder.as_ref())
            && !a11y::focus(&owed.target, window, cx)
        {
            window.focus(fallback, cx);
        }
    }
}
