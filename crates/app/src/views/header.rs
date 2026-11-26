use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{App, IntoElement, ParentElement as _, Role, Styled as _, div};
use gpui_component::h_flex;
use j4m_core::snapshot::{HeaderView, ViewKind};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::sidebar::Chosen;
use crate::views::{issues_toolbar, send};
use crate::widgets::{button, note, region};
use crate::{a11y, strings};

pub const MENU_ID: &str = "sidebar-menu";

pub struct Menu {
    pub open: bool,
    pub toggle: Chosen,
}

pub fn render(
    header: Option<&HeaderView>,
    menu: Option<Menu>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("header");
    let view = header.map_or(ViewKind::Issues, |header| header.view);
    let mut bar = region("header", view.name(), Role::Banner)
        .flex()
        .flex_wrap()
        .gap_2()
        .items_center()
        .px_3()
        .py_2()
        .when_some(menu, |bar, menu| {
            bar.child(
                button(MENU_ID, strings::PROJECTS)
                    .selected(menu.open)
                    .expanded(menu.open)
                    .toggled(menu.open)
                    .on_click(move |window, cx| (menu.toggle)(window, cx)),
            )
        });
    if let Some(header) = header {
        bar = bar
            .child(note(
                "header-project",
                Role::Heading,
                &format!("{} {}", header.name, header.key),
            ))
            .child(note("header-view", Role::Heading, header.view.name()));
        if let Some(sync) = header.sync {
            bar = bar.child(div().flex_1()).child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(issues_toolbar::refresh_status(sync, cx))
                    .child(
                        button("refresh", copy::REFRESH).on_click(send(handle, Intent::Refresh)),
                    ),
            );
        }
    }
    bar
}
