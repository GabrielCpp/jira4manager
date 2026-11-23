use std::rc::Rc;

use gpui::App;
use gpui::{IntoElement, ParentElement as _, Role, Styled as _, div};
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::ProjectsView;
use j4m_core::{CoreHandle, Intent};

use crate::views::send;
use crate::widgets::{button, note, region, row, select};
use crate::{a11y, strings};

pub fn render(projects: &ProjectsView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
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
                let item = row(&id, &entry.name)
                    .selected(entry.current)
                    .on_click(send(
                        handle,
                        Intent::SelectProject {
                            key: entry.key.clone(),
                        },
                    ))
                    .px_2()
                    .py_1()
                    .child(entry.name.clone());
                list = list.child(item);
            }
        }
        ProjectsView::Failed(_) | ProjectsView::NoProject => {}
    }
    v_flex()
        .w(gpui::px(240.))
        .h_full()
        .p_3()
        .gap_2()
        .border_r_1()
        .border_color(cx.theme().border)
        .child(div().text_sm().child(strings::PROJECTS))
        .child(region("sidebar-list", strings::PROJECTS, Role::Navigation).child(list))
        .child(div().flex_1())
        .child(button("sign-out", strings::SIGN_OUT).on_click(send(handle, Intent::SignOut)))
}
