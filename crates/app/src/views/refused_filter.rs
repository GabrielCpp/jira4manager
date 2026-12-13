use std::rc::Rc;

use gpui::{App, IntoElement, Role, Styled as _};
use j4m_core::snapshot::RefusedFilterView;
use j4m_core::{CoreHandle, Intent};

use crate::strings;
use crate::views::list_states::{banner_with, retry_button};
use crate::views::type_picker;
use crate::widget::note;

pub const ID: &str = "issues-refused";
pub const RETRY_ID: &str = "issues-refused-retry";
const DEFAULT_RETURN: &str = type_picker::BUTTON_ID;

#[must_use]
pub fn returns_to(held: &str, shown: bool) -> Option<&'static str> {
    (held == RETRY_ID && !shown).then_some(DEFAULT_RETURN)
}

pub fn render(line: &RefusedFilterView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let retry = retry_button(ID, strings::TRY_AGAIN, Intent::TryFilterAgain, handle)
        .disabled(!line.retry_enabled);
    let message = note(
        &format!("{ID}-text-{}", line.announcement),
        Role::Label,
        &line.message,
    )
    .flex_1()
    .min_w_0();
    banner_with(ID, &line.message, Role::Status, message, retry, cx)
}

#[cfg(test)]
mod tests {
    use super::returns_to;

    #[test]
    fn focus_returns_to_the_type_button_only_when_the_line_that_held_it_is_gone() {
        assert_eq!(
            returns_to("issues-refused-retry", false),
            Some("issues-type")
        );
        assert_eq!(returns_to("issues-refused-retry", true), None);
        assert_eq!(returns_to("issues-type", false), None);
    }
}
