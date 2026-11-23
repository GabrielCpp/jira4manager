use std::rc::Rc;

use gpui::{App, Div, IntoElement, ParentElement as _, Role, Stateful, Styled as _, div, px};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{IssuesState, IssuesView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::send;
use crate::widgets::{button, note, region, row, select};
use crate::{a11y, strings};

pub fn render(issues: &IssuesView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let _scope = a11y::enter("issues");
    let mut list = select("issue-list", strings::ISSUE_LIST).gap_1();
    match &issues.state {
        IssuesState::Loading => {
            list = list
                .child(note(
                    "issues-loading",
                    Role::Status,
                    &copy::loading_issues_in(&issues.project_name),
                ))
                .child(placeholders(cx));
        }
        IssuesState::Cleared => {}
        IssuesState::Rows {
            rows,
            cap_notice,
            loading_more,
            error,
        } => {
            for item in rows {
                let id = format!("issue-{}", item.key);
                let label = format!("{} {} {}", item.key, item.summary, item.status);
                let mut line = row(&id, &label)
                    .selected(item.selected)
                    .on_click(send(
                        handle,
                        Intent::SelectIssue {
                            key: item.key.clone(),
                        },
                    ))
                    .px_2()
                    .py_1()
                    .child(
                        gpui_component::h_flex()
                            .gap_3()
                            .child(div().w(gpui::px(90.)).child(item.key.clone()))
                            .child(div().flex_1().child(item.summary.clone()))
                            .child(
                                div()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(item.status.clone()),
                            ),
                    );
                if item.saving {
                    line = line.child(
                        note(
                            &format!("issue-{}-saving", item.key),
                            Role::Status,
                            strings::SAVING,
                        )
                        .text_xs()
                        .text_color(cx.theme().muted_foreground),
                    );
                }
                list = list.child(line);
            }
            if *loading_more {
                list = list.child(
                    note("issues-more", Role::Status, copy::LOADING_MORE_ISSUES)
                        .text_color(cx.theme().muted_foreground),
                );
            }
            if *cap_notice {
                list = list.child(note("issues-cap", Role::Status, copy::FIRST_1000));
            }
            if let Some(message) = error {
                list = failure(list, message, handle, cx);
            }
        }
        IssuesState::Empty => {
            list = list.child(empty(&issues.project_name, cx));
        }
        IssuesState::Failed(message) => {
            list = failure(list, message, handle, cx);
        }
    }
    v_flex().flex_1().p_3().gap_2().child(list)
}

fn glyph(mark: &'static str, color: gpui::Hsla) -> Div {
    div()
        .w(px(28.))
        .h(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(color)
        .text_color(color)
        .child(mark)
}

fn placeholders(cx: &App) -> Div {
    let mut bars = v_flex().gap_1();
    for _ in 0..9 {
        bars = bars.child(
            h_flex()
                .h(px(32.))
                .px_2()
                .gap_3()
                .items_center()
                .child(
                    div()
                        .w(px(90.))
                        .h(px(10.))
                        .rounded_sm()
                        .bg(cx.theme().muted),
                )
                .child(div().flex_1().h(px(10.)).rounded_sm().bg(cx.theme().muted)),
        );
    }
    bars
}

fn empty(name: &str, cx: &App) -> Stateful<Div> {
    let heading = copy::no_open_issues_in(name);
    let label = format!("{heading}. {}", copy::DONE_NOT_LISTED);
    region("issues-empty", &label, Role::Status)
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_6()
        .child(glyph("✓", cx.theme().muted_foreground))
        .child(
            note("issues-empty-heading", Role::Heading, &heading).text_color(cx.theme().foreground),
        )
        .child(
            note("issues-empty-line", Role::Paragraph, copy::DONE_NOT_LISTED)
                .text_color(cx.theme().muted_foreground),
        )
}

fn failure(list: Stateful<Div>, line: &str, handle: &Rc<CoreHandle>, cx: &App) -> Stateful<Div> {
    let label = format!("{}. {line}", copy::ISSUES_FAILED);
    let alert = region("issues-error", &label, Role::Alert)
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_6()
        .child(glyph("!", cx.theme().danger))
        .child(
            note("issues-error-heading", Role::Heading, copy::ISSUES_FAILED)
                .text_color(cx.theme().foreground),
        )
        .child(
            note("issues-error-line", Role::Paragraph, line)
                .text_color(cx.theme().muted_foreground),
        );
    list.child(alert).child(
        button("issues-retry", strings::TRY_AGAIN).on_click(send(handle, Intent::RetryIssues)),
    )
}
