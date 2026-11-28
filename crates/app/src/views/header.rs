use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{App, FontWeight, IntoElement, ParentElement as _, Role, Styled as _, div, px};
use gpui_component::ActiveTheme as _;
use j4m_core::snapshot::{HeaderView, NewEpic, ViewKind};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::sidebar::Chosen;
use crate::views::{epics_list, issues_toolbar, send};
use crate::widgets::{button, note, project_dot, region};
use crate::{a11y, strings};

pub const MENU_ID: &str = "sidebar-menu";
const HEIGHT: f32 = 44.;
const REFRESH_ICON: &str = "icons/refresh-cw.svg";

pub struct Menu {
    pub open: bool,
    pub toggle: Chosen,
}

pub fn render(
    header: Option<&HeaderView>,
    menu: Option<Menu>,
    narrow: bool,
    new_epic: Option<NewEpic>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("header");
    let view = header.map_or(ViewKind::Issues, |header| header.view);
    let muted = cx.theme().muted_foreground;
    let mut bar = region("header", view.name(), Role::Banner)
        .flex()
        .flex_none()
        .h(px(HEIGHT))
        .gap(px(10.))
        .items_center()
        .pl(px(14.))
        .pr(px(10.))
        .border_b_1()
        .border_color(cx.theme().border)
        .text_size(px(13.))
        .when_some(menu, |bar, menu| {
            bar.child(
                button(MENU_ID, strings::PROJECTS)
                    .height(28.)
                    .selected(menu.open)
                    .expanded(menu.open)
                    .toggled(menu.open)
                    .on_click(move |window, cx| (menu.toggle)(window, cx)),
            )
        });
    if let Some(header) = header {
        let project = region(
            "header-project",
            &format!("{} {}", header.name, header.key),
            Role::Heading,
        )
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .font_weight(FontWeight::MEDIUM)
        .child(project_dot(&header.name, cx))
        .child(div().min_w_0().truncate().child(header.name.clone()))
        .child(
            div()
                .flex_none()
                .px(px(5.))
                .rounded(px(4.))
                .border_1()
                .border_color(cx.theme().border)
                .text_size(px(11.))
                .text_color(muted)
                .child(header.key.clone()),
        );
        bar = bar
            .child(project)
            .child(div().flex_none().text_color(muted).child("›"))
            .child(
                note("header-view", Role::Heading, header.view.name())
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM),
            )
            .children(header.board_line.as_deref().map(|line| {
                note("board-line", Role::Label, line)
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(muted)
            }))
            .child(div().flex_1());
        if let Some(sync) = header.sync {
            bar = bar
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.))
                        .child(issues_toolbar::refresh_status(sync, cx)),
                )
                .child(
                    button("refresh", copy::REFRESH)
                        .ghost()
                        .icon_only(REFRESH_ICON)
                        .height(26.)
                        .tooltip(copy::REFRESH)
                        .on_click(send(handle, Intent::Refresh)),
                );
        }
    }
    bar.children(new_epic.and_then(|state| epics_list::top_bar_new_epic(state, narrow, handle)))
}
