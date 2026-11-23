use std::rc::Rc;

use adf::{Block, DescriptionView, Inline};
use gpui::{App, IntoElement, ParentElement as _, Role, Styled as _};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{CrumbView, PaneBody, PaneView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::{send, status_picker};
use crate::widgets::{button, note, region};
use crate::{a11y, strings};

fn inline_text(inlines: &[Inline]) -> String {
    let mut text = String::new();
    for inline in inlines {
        match inline {
            Inline::Text(value) => text.push_str(value),
            Inline::HardBreak => text.push('\n'),
            Inline::Unsupported => text.push_str(copy::UNSUPPORTED),
        }
    }
    text
}

fn block_lines(block: &Block, depth: usize, out: &mut Vec<String>) {
    match block {
        Block::Paragraph(inlines) | Block::Heading { inlines, .. } => {
            out.push(inline_text(inlines));
        }
        Block::List { ordered, items } => {
            for (index, item) in items.iter().enumerate() {
                let marker = if *ordered {
                    format!("{}.", index + 1)
                } else {
                    "-".to_owned()
                };
                let mut inner = Vec::new();
                for child in item {
                    block_lines(child, depth + 1, &mut inner);
                }
                let indent = " ".repeat(depth * 2);
                for (line_index, line) in inner.into_iter().enumerate() {
                    if line_index == 0 {
                        out.push(format!("{indent}{marker} {line}"));
                    } else {
                        out.push(format!("{indent}  {line}"));
                    }
                }
            }
        }
        Block::CodeBlock(code) => out.push(code.clone()),
        Block::Unsupported => out.push(copy::UNSUPPORTED.to_owned()),
    }
}

fn description(view: &DescriptionView, cx: &App) -> impl IntoElement {
    let mut column = v_flex().gap_2();
    match view {
        DescriptionView::Empty => {
            column = column.child(note(
                "description-empty",
                Role::Paragraph,
                copy::NO_DESCRIPTION,
            ));
        }
        DescriptionView::Blocks(blocks) => {
            let mut lines = Vec::new();
            for block in blocks {
                block_lines(block, 0, &mut lines);
            }
            for (index, line) in lines.iter().enumerate() {
                column = column.child(note(
                    &format!("description-line-{index}"),
                    Role::Paragraph,
                    line,
                ));
            }
        }
    }
    region("description", strings::DESCRIPTION, Role::Document)
        .text_color(cx.theme().foreground)
        .child(column)
}

fn crumb_text(crumb: &CrumbView) -> String {
    let mut parts = vec![crumb.project.as_str()];
    if let Some(kind) = &crumb.issue_type {
        parts.push(kind);
    }
    parts.push(&crumb.key);
    parts.join(" › ")
}

fn title(pane: &PaneView, cx: &App) -> gpui::AnyElement {
    match &pane.title {
        Some(text) => note("pane-title", Role::Heading, text)
            .text_lg()
            .into_any_element(),
        None => region("pane-title-loading", strings::LOADING_ISSUE, Role::Status)
            .h(gpui::px(20.))
            .w(gpui::px(260.))
            .rounded_sm()
            .bg(cx.theme().muted)
            .into_any_element(),
    }
}

pub fn render(pane: &PaneView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let _scope = a11y::enter("pane");
    let mut column = v_flex()
        .gap_3()
        .child(
            h_flex()
                .gap_2()
                .child(
                    note("pane-crumb", Role::Label, &crumb_text(&pane.crumb))
                        .flex_1()
                        .text_color(cx.theme().muted_foreground),
                )
                .child(
                    button("pane-open-in-browser", strings::OPEN_IN_BROWSER).on_click(send(
                        handle,
                        Intent::OpenInBrowser {
                            key: pane.key.clone(),
                        },
                    )),
                )
                .child(
                    button("pane-close", strings::CLOSE).on_click(send(handle, Intent::ClosePane)),
                ),
        )
        .child(title(pane, cx))
        .child(
            note("pane-status", Role::Label, &pane.status).text_color(cx.theme().muted_foreground),
        );
    if pane.saving {
        column = column.child(note("pane-saving", Role::Status, strings::SAVING));
    }
    match &pane.body {
        PaneBody::Loading => {}
        PaneBody::Failed(message) => {
            column = column
                .child(note("pane-error", Role::Alert, message).text_color(cx.theme().danger))
                .child(
                    button("pane-retry", strings::TRY_AGAIN)
                        .on_click(send(handle, Intent::RetryIssue)),
                );
        }
        PaneBody::Shown {
            description: view,
            picker,
        } => {
            column = column
                .child(description(view, cx))
                .child(status_picker::render(&pane.key, picker, handle, cx));
        }
    }
    region(
        "issue-pane",
        &format!("{} {}", strings::ISSUE_PANE, pane.key),
        Role::Complementary,
    )
    .w(gpui::px(420.))
    .h_full()
    .p_3()
    .border_l_1()
    .border_color(cx.theme().border)
    .child(column)
}
