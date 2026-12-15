use std::rc::Rc;

use gpui::{
    AnyElement, App, AvailableSpace, ContentMask, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, Styled as _, canvas, div, point, size,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{ListEnd, ListEndView, ListId, ListKind, SectionKey};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::strings;
use crate::views::list_states::{self, Failure};
use crate::views::send;
use crate::widget::{button, note};

const LISTS: [ListId; 9] = [
    ListId::Issues(ListKind::Open),
    ListId::Issues(ListKind::Done),
    ListId::Epics(ListKind::Open),
    ListId::Epics(ListKind::Done),
    ListId::Children,
    ListId::Board,
    ListId::Section(SectionKey::Backlog),
    ListId::KanbanBacklog,
    ListId::AddExisting,
];

#[must_use]
pub fn prefix(list: ListId) -> String {
    match list {
        ListId::Issues(kind) => format!("issues-{}", kind.slug()),
        ListId::Epics(kind) => format!("epics-{}", kind.slug()),
        ListId::Children => "epic-children".to_owned(),
        ListId::Board => "board".to_owned(),
        ListId::Section(SectionKey::Sprint(id)) => format!("backlog-sprint-{id}"),
        ListId::Section(SectionKey::Backlog) => "backlog-section".to_owned(),
        ListId::KanbanBacklog => "backlog-list".to_owned(),
        ListId::AddExisting => "epic-add-existing".to_owned(),
    }
}

#[must_use]
pub fn loading_id(list: ListId) -> String {
    match list {
        ListId::Epics(ListKind::Open) => "epics-loading".to_owned(),
        other => format!("{}-loading", prefix(other)),
    }
}

#[must_use]
pub fn loading_text(list: ListId) -> &'static str {
    match list {
        ListId::Issues(_) => copy::LOADING_MORE_ISSUES,
        ListId::AddExisting => copy::LOADING_ISSUES,
        ListId::Epics(ListKind::Open) => strings::LOADING_EPICS,
        ListId::Epics(ListKind::Done) => strings::LOADING_DONE_EPICS,
        ListId::Children => strings::LOADING_CHILDREN,
        ListId::Board | ListId::Section(_) | ListId::KanbanBacklog => copy::LOADING,
    }
}

#[must_use]
pub fn end_id(list: ListId) -> String {
    format!("{}-end", prefix(list))
}

#[must_use]
pub fn is_end_button(id: &str) -> bool {
    LISTS.iter().any(|list| more_id(*list) == id) || is_sprint_more(id)
}

fn is_sprint_more(id: &str) -> bool {
    id.strip_prefix("backlog-sprint-")
        .and_then(|rest| rest.strip_suffix("-more"))
        .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
}

fn is_board_list(list: ListId) -> bool {
    matches!(
        list,
        ListId::Board | ListId::Section(_) | ListId::KanbanBacklog
    )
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
        ListEnd::Loading if is_board_list(list) => end_line()
            .child(
                button(&more_id(list), loading_text(list))
                    .text(copy::LOADING)
                    .pending(true),
            )
            .into_any_element(),
        ListEnd::Loading if matches!(list, ListId::Issues(_)) => {
            note(&loading_id(list), Role::Status, loading_text(list))
                .pt_1()
                .text_color(muted)
                .into_any_element()
        }
        ListEnd::Loading => list_states::loading(&loading_id(list), loading_text(list), cx)
            .justify_center()
            .py_2()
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
    h_flex().pt_1().gap_2().flex_wrap().items_center()
}

pub fn has_button(end: &ListEndView) -> bool {
    match end.end {
        ListEnd::More { .. } | ListEnd::PageFailed { .. } => true,
        ListEnd::Loading => is_board_list(end.list),
        ListEnd::Unreadable { .. } => false,
    }
}

pub type Draw = Rc<dyn Fn(&App) -> AnyElement>;

#[derive(Clone)]
pub struct Piece {
    pub id: String,
    pub draw: Draw,
}

#[must_use]
pub fn end_pieces(ends: &[ListEndView], handle: &Rc<CoreHandle>) -> Vec<Piece> {
    ends.iter()
        .filter(|end| has_button(end))
        .map(|end| {
            let end = end.clone();
            let handle = Rc::clone(handle);
            Piece {
                id: more_id(end.list),
                draw: Rc::new(move |cx| render(&end, &handle, cx)),
            }
        })
        .collect()
}

pub fn layer(
    scope: &'static str,
    ends: &[ListEndView],
    handle: &Rc<CoreHandle>,
) -> impl IntoElement {
    layer_of(scope, end_pieces(ends, handle))
}

pub fn layer_of(scope: &'static str, wanted: Vec<Piece>) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let _scope = a11y::enter(scope);
            let mask = ContentMask { bounds };
            let below = point(bounds.origin.x, bounds.origin.y + bounds.size.height);
            let space = size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::MinContent,
            );
            let mut undrawn = Vec::new();
            window.with_content_mask(Some(mask), |window| {
                for piece in &wanted {
                    if a11y::drawn_in_frame(&piece.id) {
                        continue;
                    }
                    let mut element = (piece.draw)(cx);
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
