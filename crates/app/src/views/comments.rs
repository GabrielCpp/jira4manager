use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, FontWeight, IntoElement, ParentElement as _, Role, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{CommentRowView, CommentsView, PaneBody, PaneView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::strings;
use crate::views::description::{Reveal, palette, render_view};
use crate::views::send;
use crate::widgets::{button, danger_text, note, region};

const AVATAR_SIZE: f32 = 24.;
const SKELETON_WIDTHS: [f32; 3] = [240., 320., 180.];

pub(super) fn append(
    main: Div,
    pane: &PaneView,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    match &pane.body {
        PaneBody::Shown { comments, .. } => {
            main.child(render(&pane.key, comments, reveal, handle, cx))
        }
        PaneBody::Loading | PaneBody::Failed(_) => main,
    }
}

fn render(
    key: &str,
    view: &CommentsView,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let title = match view {
        CommentsView::Listed { header, .. } => header.as_str(),
        CommentsView::Loading | CommentsView::Empty | CommentsView::Failed { .. } => copy::COMMENTS,
    };
    let header = h_flex()
        .w_full()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            note("comments-header", Role::Heading, title)
                .text_base()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            button("comments-add-in-browser", copy::ADD_COMMENT_IN_BROWSER)
                .body(
                    div()
                        .whitespace_normal()
                        .text_sm()
                        .child(copy::ADD_COMMENT_IN_BROWSER),
                )
                .on_click(send(
                    handle,
                    Intent::OpenInBrowser {
                        key: key.to_owned(),
                    },
                )),
        );
    let section = region("comments-section", copy::COMMENTS, Role::Group)
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .min_w_0()
        .pt_3()
        .child(header);
    match view {
        CommentsView::Loading => section.child(skeleton(cx)),
        CommentsView::Empty => section.child(
            note("comments-empty", Role::Label, copy::NO_COMMENTS).text_color(palette(cx).muted),
        ),
        CommentsView::Failed { status } => section.child(failed(status, handle, cx)),
        CommentsView::Listed { rows, .. } => section.child(list(key, rows, reveal, handle, cx)),
    }
    .into_any_element()
}

fn skeleton(cx: &App) -> impl IntoElement {
    let muted = cx.theme().muted;
    region("comments-skeleton", copy::COMMENTS_LOADING, Role::Group)
        .flex()
        .flex_col()
        .gap_2()
        .children(SKELETON_WIDTHS.iter().map(|width| {
            div()
                .w(px(*width))
                .max_w_full()
                .h(px(12.))
                .rounded_sm()
                .bg(muted)
        }))
}

fn failed(status: &str, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    v_flex()
        .gap_1()
        .items_start()
        .child(
            note("comments-error", Role::Alert, copy::COMMENTS_FAILED).text_color(danger_text(cx)),
        )
        .child(note("comments-error-status", Role::Label, status).text_color(palette(cx).muted))
        .child(
            button("comments-retry", strings::TRY_AGAIN)
                .on_click(send(handle, Intent::RetryComments)),
        )
}

fn list(
    key: &str,
    rows: &[CommentRowView],
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    region("comments-list", copy::COMMENTS, Role::List)
        .flex()
        .flex_col()
        .gap_3()
        .children(
            rows.iter()
                .enumerate()
                .map(|(at, row)| entry(key, at + 1, row, reveal, handle, cx)),
        )
}

fn entry(
    key: &str,
    number: usize,
    row: &CommentRowView,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let muted = palette(cx).muted;
    let avatar = region(
        &format!("comment-avatar-{number}"),
        &row.author,
        Role::Image,
    )
    .size(px(AVATAR_SIZE))
    .flex_none()
    .flex()
    .items_center()
    .justify_center()
    .rounded_full()
    .bg(theme.primary)
    .text_color(theme.primary_foreground)
    .text_xs()
    .font_weight(FontWeight::SEMIBOLD)
    .child(row.initial.clone());
    let mut line = h_flex().gap_2().items_baseline().child(
        note(
            &format!("comment-author-{number}"),
            Role::Label,
            &row.author,
        )
        .font_weight(FontWeight::SEMIBOLD),
    );
    if let Some(age) = &row.age {
        line = line.child(
            note(&format!("comment-age-{number}"), Role::Label, age)
                .text_xs()
                .text_color(muted),
        );
    }
    if row.edited {
        line = line.child(
            note(
                &format!("comment-edited-{number}"),
                Role::Label,
                copy::EDITED,
            )
            .text_xs()
            .text_color(muted),
        );
    }
    let mut body = region(
        &format!("comment-body-{number}"),
        strings::COMMENT_BODY,
        Role::Group,
    )
    .w_full()
    .min_w_0();
    if let adf::DescriptionView::Shown(_) = &row.body {
        body = body.child(render_view(
            &format!("comment-body-{number}"),
            &row.body,
            "",
            key,
            reveal,
            handle,
            cx,
        ));
    }
    region(&format!("comment-row-{number}"), &row.label, Role::ListItem)
        .flex()
        .gap_2()
        .items_start()
        .w_full()
        .min_w_0()
        .child(avatar)
        .child(v_flex().flex_1().min_w_0().gap_1().child(line).child(body))
}
