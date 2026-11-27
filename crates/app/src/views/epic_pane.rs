use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Role, Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{ChildRowView, ChildrenView, EpicBody, EpicPaneView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::description::{self, Reveal};
use crate::views::detail_pane::{PANE_WIDTH, closing, header_crumb};
use crate::views::issue_groups::category_icon;
use crate::views::list_states::loading;
use crate::views::progress_bar::Look;
use crate::views::{PLUS_ICON, progress_bar, send};
use crate::widgets::{
    Row, avatar, button, danger_text, focus_ring, note, pressable, region, region_of, ring_color,
};
use crate::{a11y, strings};

const MIN_WIDTH: f32 = 240.;
const SUMMARY_MIN_WIDTH: f32 = 120.;
const TITLE_MIN_WIDTH: f32 = SUMMARY_MIN_WIDTH + 30.;
const NEW_CHILD_ID: &str = "epic-new-child";

pub struct Controls<'a> {
    pub focus: &'a FocusHandle,
    pub focused: bool,
    pub main_focus: &'a FocusHandle,
    pub main_focused: bool,
    pub reveal: &'a Reveal,
    pub back: Option<&'a str>,
}

fn tracked(
    id: &str,
    label: &str,
    intent: Intent,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
) -> Div {
    controls.reveal.track(
        id.to_owned(),
        button(id, label).on_click(send(handle, intent)),
    )
}

fn header(pane: &EpicPaneView, controls: &Controls, handle: &Rc<CoreHandle>, cx: &App) -> Div {
    h_flex()
        .gap_2()
        .p_3()
        .items_center()
        .children(header_crumb(
            "epic-pane-header",
            "epic-crumb",
            &pane.crumb,
            cx,
        ))
        .child(div().flex_1())
        .child(closing("epic-pane", controls.back, handle))
}

fn sub_heading(id: &str, text: &str) -> Stateful<Div> {
    note(id, Role::Heading, text).font_weight(gpui::FontWeight::SEMIBOLD)
}

fn body(pane: &EpicPaneView, controls: &Controls, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    match &pane.body {
        EpicBody::Loading => loading("epic-loading", strings::LOADING_EPIC, cx).into_any_element(),
        EpicBody::Failed(line) => v_flex()
            .gap_2()
            .items_start()
            .child(note("epic-pane-error", Role::Alert, line).text_color(danger_text(cx)))
            .child(tracked(
                "epic-pane-retry",
                strings::TRY_AGAIN,
                Intent::RetryEpic,
                controls,
                handle,
            ))
            .into_any_element(),
        EpicBody::Shown(view) => v_flex()
            .gap_2()
            .child(sub_heading("epic-description-heading", copy::DESCRIPTION))
            .child(description::render_view(
                "epic-description",
                view,
                copy::NO_DESCRIPTION,
                &pane.key,
                controls.reveal,
                handle,
                cx,
            ))
            .into_any_element(),
    }
}

fn child_row(child: &ChildRowView, handle: &Rc<CoreHandle>, cx: &App) -> Row {
    let id = format!("epic-child-{}", child.key);
    let kind = child.issue_type.as_deref().unwrap_or_default();
    let quiet = cx.theme().muted_foreground;
    let identity = h_flex()
        .gap_2()
        .max_w_full()
        .items_center()
        .child(
            note(&format!("{id}-type"), Role::Label, kind)
                .w(px(44.))
                .min_w_0()
                .truncate()
                .text_color(quiet),
        )
        .child({
            let selector = format!("{id}-key");
            div()
                .debug_selector(move || selector)
                .w(px(72.))
                .flex_none()
                .child(child.key.clone())
        })
        .child(category_icon(&format!("{id}-icon"), child.category, cx))
        .child(
            note(&format!("{id}-status"), Role::Label, &child.status)
                .w(px(84.))
                .flex_none()
                .truncate()
                .text_color(quiet),
        );
    let title = h_flex()
        .flex_1()
        .min_w(px(TITLE_MIN_WIDTH))
        .gap_2()
        .items_center()
        .child({
            let selector = format!("{id}-summary");
            div()
                .debug_selector(move || selector)
                .flex_1()
                .min_w(px(SUMMARY_MIN_WIDTH))
                .truncate()
                .child(child.summary.clone())
        })
        .child(avatar(
            &format!("{id}-assignee"),
            child.assignee.as_deref(),
            copy::UNASSIGNED,
            cx,
        ));
    pressable(&id, &copy::open_child_label(&child.key))
        .on_click(send(
            handle,
            Intent::OpenChild {
                key: child.key.clone(),
            },
        ))
        .flex()
        .flex_wrap()
        .gap_2()
        .items_center()
        .py_1()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(identity)
        .child(title)
}

fn children_heading(offers_create: bool, controls: &Controls, handle: &Rc<CoreHandle>) -> Div {
    let new_child = offers_create.then(|| {
        controls.reveal.track(
            NEW_CHILD_ID.to_owned(),
            button(NEW_CHILD_ID, copy::NEW_CHILD_ISSUE)
                .mark(PLUS_ICON)
                .height(26.)
                .on_click(send(
                    handle,
                    Intent::OpenChildCreate {
                        opener: Some(NEW_CHILD_ID.to_owned()),
                    },
                )),
        )
    });
    h_flex()
        .flex_wrap()
        .gap_2()
        .items_center()
        .justify_between()
        .child(sub_heading("epic-children-heading", copy::CHILD_ISSUES))
        .children(new_child)
}

fn children(
    view: &ChildrenView,
    offers_create: bool,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let mut section = region("epic-children", copy::CHILD_ISSUES, Role::Group)
        .flex()
        .flex_col()
        .gap_2()
        .child(children_heading(offers_create, controls, handle));
    match view {
        ChildrenView::Loading => {
            section = section.child(loading(
                "epic-children-loading",
                strings::LOADING_CHILDREN,
                cx,
            ));
        }
        ChildrenView::Failed(line) => {
            let text = format!("{}. {line}", copy::CHILDREN_FAILED);
            section = section
                .child(note("epic-children-error", Role::Alert, &text).text_color(danger_text(cx)))
                .child(h_flex().child(tracked(
                    "epic-children-retry",
                    strings::TRY_AGAIN,
                    Intent::RetryEpicChildren,
                    controls,
                    handle,
                )));
        }
        ChildrenView::Empty(text) => {
            section = section.child(
                note("epic-children-empty", Role::Paragraph, text)
                    .text_color(cx.theme().muted_foreground),
            );
        }
        ChildrenView::Listed {
            progress,
            rows,
            notice,
        } => {
            if let Some(progress) = progress {
                let look = Look {
                    selected: false,
                    counted_text: true,
                    text: cx.theme().muted_foreground,
                    text_width: None,
                };
                section = section.child(div().max_w(px(360.)).child(progress_bar::render(
                    "epic-children",
                    progress,
                    &look,
                    cx,
                )));
            }
            if let Some(notice) = notice {
                section = section.child(
                    note("epic-children-notice", Role::Status, notice)
                        .text_color(cx.theme().muted_foreground),
                );
            }
            let mut list = region("epic-children-list", copy::CHILD_ISSUES, Role::List)
                .flex()
                .flex_col();
            for child in rows {
                list = list.child(controls.reveal.track(
                    format!("epic-child-{}", child.key),
                    child_row(child, handle, cx),
                ));
            }
            section = section.child(list);
        }
    }
    section
}

pub fn render(
    pane: &EpicPaneView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("epic-pane");
    let header = header(pane, controls, handle, cx);
    let summary = pane
        .summary
        .as_ref()
        .map(|summary| note("epic-summary", Role::Heading, summary).text_lg());
    let section = pane
        .children
        .as_ref()
        .map(|view| children(view, pane.new_child, controls, handle, cx));
    let main = v_flex()
        .gap_3()
        .children(summary)
        .child(body(pane, controls, handle, cx))
        .children(section);
    let focus = controls.focus.clone().tab_stop(false);
    let stored = focus.clone();
    let panel = region(
        "epic-pane",
        &format!("{} {}", strings::EPIC_PANE, pane.key),
        Role::Complementary,
    )
    .debug_selector(|| "epic-pane".to_owned())
    .relative()
    .track_focus(&focus);
    a11y::update("epic-pane", |node| node.focus = Some(stored));
    let main_focus = controls.main_focus.clone().tab_index(0).tab_stop(true);
    let stored = main_focus.clone();
    let main = region_of(
        main.flex_1().min_h_0().p_3(),
        "epic-pane-main",
        strings::PANE_EPIC_MAIN,
        Role::Group,
    )
    .debug_selector(|| "epic-pane-main".to_owned())
    .overflow_y_scroll()
    .track_scroll(&controls.reveal.scroll)
    .track_focus(&main_focus);
    a11y::update("epic-pane-main", |node| node.focus = Some(stored));
    let main_ring = controls.main_focused.then(|| {
        focus_ring(ring_color(cx))
            .debug_selector(|| "epic-pane-main-ring".to_owned())
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
    });
    let panel = if controls.back.is_some() {
        panel.flex_1().min_w_0()
    } else {
        panel
            .w(px(PANE_WIDTH))
            .min_w(px(MIN_WIDTH))
            .border_l_1()
            .border_color(cx.theme().border)
    };
    panel
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .child(header)
        .child(
            v_flex()
                .relative()
                .flex_1()
                .min_h_0()
                .child(main)
                .children(main_ring),
        )
        .children(controls.focused.then(|| focus_ring(ring_color(cx))))
}
