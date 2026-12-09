use std::rc::Rc;

use gpui::{App, IntoElement, Role, Styled as _};
use j4m_core::snapshot::RefusedFilterView;
use j4m_core::{CoreHandle, Intent};

use crate::strings;
use crate::views::list_states::{banner_with, retry_button};
use crate::views::throttle_line::STOP_ID;
use crate::widgets::note;

pub const ID: &str = "issues-refused";
pub const RETRY_ID: &str = "issues-refused-retry";
const DEFAULT_RETURN: &str = "issues-filter-text";

#[must_use]
pub fn filter_control(held: &str) -> Option<String> {
    if held == DEFAULT_RETURN || held == "issues-clear-filters" || held.starts_with("issues-type-")
    {
        return Some(held.to_owned());
    }
    let pill = held.strip_prefix("issues-pill-")?;
    let slug = pill.split('-').next()?;
    Some(format!("issues-pill-{slug}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShownLines {
    pub refused: bool,
    pub throttle: bool,
}

#[must_use]
pub fn returns_to(held: &str, last: Option<&str>, shown: ShownLines) -> Option<String> {
    let gone = match held {
        RETRY_ID => !shown.refused,
        STOP_ID => !shown.throttle,
        _ => false,
    };
    gone.then(|| last.unwrap_or(DEFAULT_RETURN).to_owned())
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
    use super::{ShownLines, filter_control, returns_to};

    #[test]
    fn a_filter_bar_control_is_remembered_by_its_own_id_and_a_pill_by_its_button() {
        assert_eq!(
            filter_control("issues-filter-text").as_deref(),
            Some("issues-filter-text")
        );
        assert_eq!(
            filter_control("issues-type-10001").as_deref(),
            Some("issues-type-10001")
        );
        assert_eq!(
            filter_control("issues-clear-filters").as_deref(),
            Some("issues-clear-filters")
        );
        assert_eq!(
            filter_control("issues-pill-label-value-bug").as_deref(),
            Some("issues-pill-label")
        );
        assert_eq!(filter_control("issues-refused-retry"), None);
        assert_eq!(filter_control("todo-load-more"), None);
    }

    #[test]
    fn focus_returns_to_the_last_filter_control_only_when_the_button_that_held_it_is_gone() {
        let shown = ShownLines {
            refused: true,
            throttle: true,
        };
        let refused_gone = ShownLines {
            refused: false,
            ..shown
        };
        let throttle_gone = ShownLines {
            throttle: false,
            ..shown
        };
        assert_eq!(
            returns_to("issues-refused-retry", Some("issues-type-1"), refused_gone).as_deref(),
            Some("issues-type-1")
        );
        assert_eq!(
            returns_to("issues-refused-retry", None, refused_gone).as_deref(),
            Some("issues-filter-text")
        );
        assert_eq!(returns_to("issues-refused-retry", None, shown), None);
        assert_eq!(
            returns_to("issues-throttle-stop", Some("issues-type-1"), throttle_gone).as_deref(),
            Some("issues-type-1")
        );
        assert_eq!(
            returns_to("issues-throttle-stop", None, throttle_gone).as_deref(),
            Some("issues-filter-text")
        );
        assert_eq!(returns_to("issues-throttle-stop", None, shown), None);
        assert_eq!(returns_to("issues-throttle-stop", None, refused_gone), None);
        assert_eq!(returns_to("issues-filter-text", None, throttle_gone), None);
    }
}
