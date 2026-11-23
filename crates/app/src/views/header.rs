use gpui::{IntoElement, ParentElement as _, Role, Styled as _};
use j4m_core::snapshot::HeaderView;

use crate::widgets::{note, region};
use crate::{a11y, strings};

pub fn render(header: Option<&HeaderView>) -> impl IntoElement {
    let _scope = a11y::enter("header");
    let mut bar = region("header", strings::ISSUES, Role::Banner)
        .flex()
        .gap_2()
        .px_3()
        .py_2();
    if let Some(header) = header {
        bar = bar
            .child(note(
                "header-project",
                Role::Heading,
                &format!("{} {}", header.name, header.key),
            ))
            .child(note("header-view", Role::Heading, strings::ISSUES));
    }
    bar
}
