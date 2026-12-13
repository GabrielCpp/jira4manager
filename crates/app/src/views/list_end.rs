use std::rc::Rc;

use gpui::{
    AnyElement, App, AvailableSpace, ContentMask, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, Styled as _, canvas, div, point, size,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{ListEnd, ListEndView, ListId};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::list_states::{self, Failure};
use crate::views::send;
use crate::widget::{button, note};

#[must_use]
pub fn prefix(list: ListId) -> String {
    match list {
        ListId::Issues(kind) => format!("issues-{}", kind.slug()),
    }
}

#[must_use]
pub fn end_id(list: ListId) -> String {
    format!("{}-end", prefix(list))
}

#[must_use]
pub fn is_end_button(id: &str) -> bool {
    id.strip_prefix("issues-")
        .is_some_and(|rest| rest.ends_with("-more"))
}

#[must_use]
pub fn more_id(list: ListId) -> String {
    format!("{}-more", prefix(list))
}

pub fn render(end: &ListEndView, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let list = end.list;
    let prefix = prefix(list);
    match &end.end {
        ListEnd::Loading => note(
            &format!("{prefix}-loading"),
            Role::Status,
            copy::LOADING_MORE_ISSUES,
        )
        .pt_1()
        .text_color(muted)
        .into_any_element(),
        ListEnd::More { line, name, busy } => {
            let text = if *busy {
                copy::LOADING
            } else {
                copy::LOAD_MORE
            };
            end_line()
                .child(note(&end_id(list), Role::Label, line).text_color(muted))
                .child(
                    button(&more_id(list), name)
                        .text(text)
                        .pending(*busy)
                        .on_assistive_click(send(handle, Intent::LoadMore { list })),
                )
                .into_any_element()
        }
        ListEnd::PageFailed { line, name } => end_line()
            .child(note(&end_id(list), Role::Alert, line).text_color(cx.theme().foreground))
            .child(
                button(&more_id(list), name)
                    .text(copy::TRY_AGAIN)
                    .on_assistive_click(send(handle, Intent::LoadMore { list })),
            )
            .into_any_element(),
        ListEnd::Unreadable { line, name } => {
            let failed = Failure {
                prefix: &prefix,
                heading: copy::ISSUES_FAILED,
                line,
                retry: Intent::RetryList { list },
                retry_name: name,
            };
            let held = div()
                .id(format!("{prefix}-failure"))
                .w_full()
                .flex()
                .flex_col()
                .items_center();
            list_states::failure(held, failed, handle, cx).into_any_element()
        }
    }
}

fn end_line() -> gpui::Div {
    h_flex().pt_1().gap_2().items_center()
}

fn has_button(end: &ListEndView) -> bool {
    matches!(end.end, ListEnd::More { .. } | ListEnd::PageFailed { .. })
}

pub fn layer(ends: &[ListEndView], handle: &Rc<CoreHandle>) -> impl IntoElement {
    let wanted: Vec<ListEndView> = ends.iter().filter(|end| has_button(end)).cloned().collect();
    let handle = Rc::clone(handle);
    canvas(
        move |bounds, window, cx| {
            let _scope = a11y::enter("issues");
            let mask = ContentMask { bounds };
            let below = point(bounds.origin.x, bounds.origin.y + bounds.size.height);
            let space = size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::MinContent,
            );
            let mut undrawn = Vec::new();
            window.with_content_mask(Some(mask), |window| {
                for end in &wanted {
                    if a11y::drawn_in_frame(&more_id(end.list)) {
                        continue;
                    }
                    let mut element = render(end, &handle, cx);
                    element.prepaint_as_root(below, space, window, cx);
                    undrawn.push(element);
                }
            });
            (mask, undrawn)
        },
        |_, (mask, mut undrawn), window, cx| {
            window.with_content_mask(Some(mask), |window| {
                for element in &mut undrawn {
                    element.paint(window, cx);
                }
            });
        },
    )
    .absolute()
    .size_full()
}
