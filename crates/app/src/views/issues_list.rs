use std::rc::Rc;

use gpui::{App, IntoElement, ParentElement as _, Role, Styled as _, div};
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::{IssuesState, IssuesView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::send;
use crate::widgets::{button, note, row, select};
use crate::{a11y, strings};

pub fn render(issues: &IssuesView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let _scope = a11y::enter("issues");
    let mut list = select("issue-list", strings::ISSUE_LIST).gap_1();
    match &issues.state {
        IssuesState::Loading => {
            list = list.child(note(
                "issues-loading",
                Role::Status,
                strings::LOADING_ISSUES,
            ));
        }
        IssuesState::Rows {
            rows,
            more_than_page,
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
            if *more_than_page {
                list = list.child(note("issues-first-page", Role::Status, copy::FIRST_100));
            }
        }
        IssuesState::Empty => {
            list = list.child(note("issues-empty", Role::Status, copy::NO_OPEN_ISSUES));
        }
        IssuesState::Failed(message) => {
            list = list
                .child(note("issues-error", Role::Alert, message).text_color(cx.theme().danger))
                .child(
                    button("issues-retry", strings::TRY_AGAIN)
                        .on_click(send(handle, Intent::RetryIssues)),
                );
        }
    }
    v_flex().flex_1().p_3().gap_2().child(list)
}
