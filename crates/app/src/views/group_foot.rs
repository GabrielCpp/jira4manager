use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Role, Styled as _,
    div,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{GroupFoot, ListId};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::issues_list::no_match;
use crate::views::list_states::{self, Failure};
use crate::views::send;
use crate::views::value_pills::Pending;
use crate::widgets::{button, note};
use crate::{a11y, strings};

#[must_use]
pub fn slug(list: ListId) -> &'static str {
    match list {
        ListId::Issues(kind) => kind.slug(),
    }
}

#[must_use]
pub fn load_more_id(list: ListId) -> String {
    format!("{}-load-more", slug(list))
}

#[must_use]
pub fn page_retry_id(list: ListId) -> String {
    format!("{}-page-retry", slug(list))
}

#[must_use]
pub fn clear_filters_id(list: ListId) -> String {
    format!("{}-no-match-clear", slug(list))
}

pub fn render(
    list: ListId,
    foot: &GroupFoot,
    busy: bool,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let prefix = slug(list);
    let id = |part: &str| format!("{prefix}-{part}");
    match foot {
        GroupFoot::Loading => note(&id("loading"), Role::Status, copy::LOADING_MORE_ISSUES)
            .pt_1()
            .text_color(muted)
            .into_any_element(),
        GroupFoot::More { line, button: more } => end_line()
            .child(note(&id("end"), Role::Label, line).text_color(muted))
            .child(
                button(&load_more_id(list), &more.name)
                    .text(&more.label)
                    .disabled(!more.enabled)
                    .on_click(send(handle, Intent::LoadMore { list })),
            )
            .into_any_element(),
        GroupFoot::PageFailed {
            line,
            enabled,
            retry_name,
        } => end_line()
            .child(note(&id("end"), Role::Alert, line).text_color(cx.theme().foreground))
            .child(
                button(&page_retry_id(list), retry_name)
                    .text(strings::TRY_AGAIN)
                    .disabled(!enabled)
                    .on_click(send(handle, Intent::RetryListPage { list })),
            )
            .into_any_element(),
        GroupFoot::Failed { line, retry_name } => {
            let failed = Failure {
                prefix,
                heading: copy::ISSUES_FAILED,
                line,
                retry: Intent::RetryList { list },
                retry_name,
            };
            let held = div()
                .id(id("failure"))
                .w_full()
                .flex()
                .flex_col()
                .items_center();
            list_states::failure(held, failed, handle, cx).into_any_element()
        }
        GroupFoot::NoMatch { line } => {
            let held = no_match(prefix, line, false, pending, handle, cx).w_full();
            a11y::update(&id("no-match"), |node| node.pending = busy);
            held.into_any_element()
        }
        GroupFoot::Empty { line } => note(&id("empty"), Role::Status, line)
            .pt_1()
            .text_color(muted)
            .into_any_element(),
    }
}

fn end_line() -> gpui::Div {
    h_flex().pt_1().gap_2().items_center()
}
