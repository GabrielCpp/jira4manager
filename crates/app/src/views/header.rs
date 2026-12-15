use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Role, Styled as _, canvas, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{
    BoardIntent, BoardLineView, BoardPickerView, BoardTab, HeaderView, NewEpic, TabsView, ViewKind,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::attach_picker::RefreshBounds;
use crate::views::board_picker::{self, PickerControls};
use crate::views::detail_pane::LEADING_SHRINK;
use crate::views::layout::Band;
use crate::views::sidebar::Chosen;
use crate::views::{epic_list, issues_toolbar, send};
use crate::widget::{button, note, project_dot, quiet_text, region, region_of, tally};
use crate::{a11y, strings};

pub const MENU_ID: &str = "sidebar-menu";
pub const HEIGHT: f32 = 44.;
const GAP: f32 = 10.;
const FIRST_TO_GIVE_WAY: f32 = LEADING_SHRINK * LEADING_SHRINK;
const REFRESH_ICON: &str = "icons/refresh-cw.svg";

pub struct Menu {
    pub open: bool,
    pub toggle: Chosen,
}

const SPRINT_MIN: f32 = 60.;

fn sprint_part(
    prefix: &str,
    line: &BoardLineView,
    controls: PickerControls,
    cx: &App,
) -> Option<(Div, Pixels)> {
    let sprint = line.sprint.clone()?;
    let ends = line.ends.clone().unwrap_or_default();
    let name_min = board_picker::text_width(&sprint, controls, cx).min(px(SPRINT_MIN));
    let kept = name_min + board_picker::text_width(&ends, controls, cx);
    let selector = |name: &str| {
        let selector = format!("{prefix}{name}");
        move || selector
    };
    let part = h_flex()
        .debug_selector(selector("-sprint"))
        .min_w(kept)
        .child(
            div()
                .debug_selector(selector("-sprint-name"))
                .min_w(name_min)
                .truncate()
                .child(sprint),
        )
        .child(
            div()
                .debug_selector(selector("-ends"))
                .flex_none()
                .whitespace_nowrap()
                .child(ends),
        );
    Some((part, kept))
}

fn picker_line(
    line: &BoardLineView,
    picker: &BoardPickerView,
    color: Hsla,
    handle: &Rc<CoreHandle>,
    controls: PickerControls,
    cx: &App,
) -> AnyElement {
    let name = div()
        .debug_selector(|| "board-picker-name".to_owned())
        .min_w_0()
        .flex_shrink(FIRST_TO_GIVE_WAY)
        .truncate()
        .child(line.board.clone());
    let kind = div()
        .debug_selector(|| "board-picker-kind".to_owned())
        .min_w_0()
        .flex_shrink(LEADING_SHRINK)
        .truncate()
        .child(line.kind.clone());
    let sprint = sprint_part("board-picker", line, controls, cx);
    let kept = sprint.as_ref().map_or(px(0.), |(_, kept)| *kept);
    let floor = board_picker::floor_width(kept, controls, cx);
    let body = h_flex()
        .min_w_0()
        .text_color(color)
        .child(name)
        .child(kind)
        .children(sprint.map(|(part, _)| part));
    div()
        .flex()
        .flex_1()
        .flex_basis(floor)
        .min_w(floor)
        .child(board_picker::render(
            line, picker, body, handle, controls, cx,
        ))
        .into_any_element()
}

fn board_line(
    line: &BoardLineView,
    color: Hsla,
    controls: PickerControls,
    cx: &App,
) -> impl Iterator<Item = AnyElement> {
    let part = |element: Div| {
        element
            .min_w_0()
            .truncate()
            .text_size(px(12.))
            .text_color(color)
    };
    let name = region_of(part(div()), "board-line", &line.text(), Role::Label)
        .child([line.board.as_str(), line.kind.as_str()].concat());
    let sprint = sprint_part("board-line", line, controls, cx);
    let name = name.when(sprint.is_some(), |name| name.flex_shrink(FIRST_TO_GIVE_WAY));
    let sprint = sprint.map(|(part, _)| {
        part.ml(px(-GAP))
            .text_size(px(12.))
            .text_color(color)
            .into_any_element()
    });
    std::iter::once(name.into_any_element()).chain(sprint)
}

fn tabs(view: &TabsView, handle: &Rc<CoreHandle>) -> impl IntoElement {
    let tab = |id: &str, label: &str, shows: BoardTab| {
        button(id, label)
            .role(Role::Tab)
            .ghost()
            .height(26.)
            .selected(view.selected == shows)
            .on_click(send(
                handle,
                Intent::Board(BoardIntent::ShowTab { tab: shows }),
            ))
    };
    let backlog = view.backlog.as_ref().map(|held| {
        let backlog = tab("board-tab-backlog", &held.label, BoardTab::Backlog);
        match &held.count {
            Some(count) => {
                let count = tally("board-tab-backlog-count", count, held.count_quiet);
                backlog.text(copy::BACKLOG).suffix(count)
            }
            None => backlog,
        }
    });
    region("board-tabs", strings::BOARD_VIEWS, Role::TabList)
        .flex()
        .flex_none()
        .gap_1()
        .child(tab("board-tab-board", copy::BOARD, BoardTab::Board))
        .children(backlog)
}

pub fn tab_row(
    header: Option<&HeaderView>,
    handle: &Rc<CoreHandle>,
    controls: PickerControls,
    cx: &App,
) -> Option<Div> {
    let header = header?;
    let view = header.tabs.as_ref()?;
    let muted = cx.theme().muted_foreground;
    let line = header.board_line.iter().flat_map(|line| {
        line.picker.as_ref().map_or_else(
            || board_line(line, muted, controls, cx).collect(),
            |picker| {
                let color = quiet_text(true, cx);
                vec![picker_line(line, picker, color, handle, controls, cx)]
            },
        )
    });
    let row = h_flex()
        .flex_none()
        .min_w_0()
        .gap(px(GAP))
        .items_center()
        .px(px(10.))
        .py_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .text_size(px(13.))
        .child(tabs(view, handle))
        .children(line);
    Some(row)
}

pub fn render(
    header: Option<&HeaderView>,
    menu: Option<Menu>,
    band: Band,
    new_epic: Option<NewEpic>,
    refresh_bounds: &RefreshBounds,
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
        .gap(px(GAP))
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
            .child(div().flex_1());
        if let Some(sync) = header.sync {
            bar = bar.child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(12.))
                    .child(issues_toolbar::refresh_status(sync, cx)),
            );
        }
        if header.refresh {
            let bounds = Rc::clone(refresh_bounds);
            bar = bar.child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        button("refresh", copy::REFRESH)
                            .ghost()
                            .icon_only(REFRESH_ICON)
                            .height(26.)
                            .tooltip(copy::REFRESH)
                            .on_click(send(handle, Intent::Refresh)),
                    )
                    .child(
                        canvas(move |drawn, _, _| bounds.set(Some(drawn)), |_, (), _, _| {})
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                    ),
            );
        }
    }
    bar.children(
        new_epic.and_then(|state| epic_list::top_bar_new_epic(state, band == Band::Narrow, handle)),
    )
}
