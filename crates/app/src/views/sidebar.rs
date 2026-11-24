use std::rc::Rc;

use gpui::App;
use gpui::{IntoElement, ParentElement as _, Role, Styled as _, div};
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::ProjectsView;
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::send;
use crate::widgets::{button, note, region, row, select};
use crate::{a11y, strings};

pub const WIDTH: f32 = 240.;

pub fn render(
    projects: &ProjectsView,
    signing_out: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("sidebar");
    let mut list = select("project-list", strings::PROJECT_LIST).gap_1();
    match projects {
        ProjectsView::Loading => {
            list = list.child(note(
                "projects-loading",
                Role::Status,
                strings::LOADING_PROJECTS,
            ));
        }
        ProjectsView::Loaded(entries) => {
            for entry in entries {
                let id = format!("project-{}", entry.key);
                let label = format!("{} {}", entry.name, entry.key);
                let item = row(&id, &label)
                    .selected(entry.current)
                    .on_click(send(
                        handle,
                        Intent::SelectProject {
                            key: entry.key.clone(),
                        },
                    ))
                    .px_2()
                    .py_1()
                    .flex()
                    .gap_2()
                    .child(entry.name.clone())
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(entry.key.clone()),
                    );
                list = list.child(item);
            }
        }
        ProjectsView::Failed(message) => {
            list = list
                .child(
                    note("projects-list-error", Role::Alert, message).text_color(cx.theme().danger),
                )
                .child(
                    button("projects-retry", strings::TRY_AGAIN)
                        .on_click(send(handle, Intent::RetryProjects)),
                );
        }
        ProjectsView::NoProject => {
            list = list.child(note("projects-none", Role::Status, copy::NO_PROJECT));
        }
    }
    v_flex()
        .w(gpui::px(WIDTH))
        .flex_none()
        .h_full()
        .p_3()
        .gap_2()
        .border_r_1()
        .border_color(cx.theme().border)
        .child(div().text_sm().child(strings::PROJECTS))
        .child(region("sidebar-list", strings::PROJECTS, Role::Navigation).child(list))
        .child(div().flex_1())
        .child(
            button("sign-out", strings::SIGN_OUT)
                .label(if signing_out {
                    strings::SIGNING_OUT
                } else {
                    strings::SIGN_OUT
                })
                .disabled(signing_out)
                .on_click(send(handle, Intent::SignOut)),
        )
}
