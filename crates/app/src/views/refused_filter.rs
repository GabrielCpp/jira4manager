use std::rc::Rc;

use gpui::{App, IntoElement, Role, Styled as _};
use j4m_core::snapshot::RefusedFilterView;
use j4m_core::{CoreHandle, Intent, LineSource};

use crate::strings;
use crate::views::list_states::{banner_with, retry_button};
use crate::views::value_pills::{FocusTarget, Pending};
use crate::views::{assignee_picker, type_picker};
use crate::widget::note;

pub const ID: &str = "issues-refused";
pub const RETRY_ID: &str = "issues-refused-retry";

#[must_use]
pub fn returns_to(held: &str, shown: bool, source: Option<LineSource>) -> Option<&'static str> {
    if held != RETRY_ID || shown {
        return None;
    }
    source.map(|source| match source {
        LineSource::People => assignee_picker::BUTTON_ID,
        LineSource::Filters => type_picker::BUTTON_ID,
    })
}

pub fn render(
    line: &RefusedFilterView,
    pending: &Pending,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    render_as(ID, Intent::TryFilterAgain, line, pending, handle, cx)
}

pub fn render_as(
    prefix: &str,
    again_intent: Intent,
    line: &RefusedFilterView,
    pending: &Pending,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let again = Rc::clone(pending);
    let source = line.source;
    let mut retry = retry_button(prefix, strings::TRY_AGAIN, again_intent.clone(), handle)
        .disabled(!line.retry_enabled);
    if source == LineSource::People {
        let handle = Rc::clone(handle);
        retry = retry.on_click(move |_, _| {
            again.set(Some(FocusTarget::AssigneeButton));
            handle.send(again_intent.clone());
        });
    }
    let message = note(
        &format!("{prefix}-text-{}", line.announcement),
        Role::Status,
        &line.message,
    )
    .flex_1()
    .min_w_0();
    banner_with(prefix, &line.message, Role::Status, message, retry, cx)
}

#[cfg(test)]
mod tests {
    use j4m_core::LineSource;

    use super::returns_to;

    #[test]
    fn focus_returns_to_the_button_of_the_line_that_went_only_when_it_is_gone() {
        let retry = "issues-refused-retry";
        assert_eq!(
            returns_to(retry, false, Some(LineSource::Filters)),
            Some("issues-type")
        );
        assert_eq!(
            returns_to(retry, false, Some(LineSource::People)),
            Some("issues-assignee")
        );
        assert_eq!(returns_to(retry, true, Some(LineSource::Filters)), None);
        assert_eq!(
            returns_to("issues-type", false, Some(LineSource::Filters)),
            None
        );
        assert_eq!(returns_to(retry, false, None), None);
    }
}
