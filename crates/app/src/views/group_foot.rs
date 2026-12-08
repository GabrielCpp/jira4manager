use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Role, Styled as _,
    div,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{GroupFoot, ListId};
use j4m_core::{CoreHandle, Intent, copy};

use crate::strings;
use crate::views::issues_list::no_match;
use crate::views::list_states::{self, Failure};
use crate::views::send;
use crate::views::value_pills::Pending;
use crate::widgets::{button, note};

const LIST: ListId = ListId::IssuesToDo;

pub fn render(
    foot: &GroupFoot,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    match foot {
        GroupFoot::Loading => note("todo-loading", Role::Status, copy::LOADING_MORE_ISSUES)
            .pt_1()
            .text_color(muted)
            .into_any_element(),
        GroupFoot::More { line, button: more } => end_line()
            .child(note("todo-end", Role::Label, line).text_color(muted))
            .child(
                button("todo-load-more", &more.name)
                    .text(&more.label)
                    .disabled(!more.enabled)
                    .on_click(send(handle, Intent::LoadMore { list: LIST })),
            )
            .into_any_element(),
        GroupFoot::PageFailed { line, enabled } => end_line()
            .child(note("todo-end", Role::Alert, line).text_color(cx.theme().foreground))
            .child(
                button("todo-page-retry", strings::TRY_AGAIN)
                    .disabled(!enabled)
                    .on_click(send(handle, Intent::RetryListPage { list: LIST })),
            )
            .into_any_element(),
        GroupFoot::Failed { line } => {
            let failed = Failure {
                prefix: "todo",
                heading: copy::ISSUES_FAILED,
                line,
                retry: Intent::RetryList { list: LIST },
            };
            let held = div()
                .id("todo-failure")
                .w_full()
                .flex()
                .flex_col()
                .items_center();
            list_states::failure(held, failed, handle, cx).into_any_element()
        }
        GroupFoot::NoMatch { line } => no_match("todo", line, pending, handle, cx)
            .w_full()
            .into_any_element(),
    }
}

fn end_line() -> gpui::Div {
    h_flex().pt_1().gap_2().items_center()
}
