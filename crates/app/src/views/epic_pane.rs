use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Div, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{
    ChildRowView, ChildrenView, EpicParts, ListView, PaneBody, PaneView, PickerView, PropertiesView,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::attach_picker::{ADD_ID, ATTACH_ACTIONS, ATTACH_PREFIX, AttachControls};
use crate::views::description::Reveal;
use crate::views::detail_pane::{
    BORDER_WIDTH, MAIN_MIN_WIDTH, PANE_MIN_WIDTH, PANE_WIDTH, PROPERTIES_MIN_WIDTH, PaneFields,
    browser_button, closing, content_blocks, header_crumb, properties_column, title_block,
};
use crate::views::issue_groups::category_icon;
use crate::views::list_states::loading;
use crate::views::progress_bar::Look;
use crate::views::{PLUS_ICON, issue_properties, option_list, progress_bar, send, status_picker};
use crate::widgets::{
    Btn, Row, avatar, button, danger_text, focus_ring, note, pressable, region, region_of,
    ring_color, saving_mark,
};
use crate::{a11y, strings};

const CONTROL_MIN_WIDTH: f32 = 180.;
const SUMMARY_MIN_WIDTH: f32 = 120.;
const TITLE_MIN_WIDTH: f32 = SUMMARY_MIN_WIDTH + 30.;
const NEW_CHILD_ID: &str = "epic-new-child";
const PICKER_MAX_WIDTH: f32 = 480.;
const STACKED_MIN_WIDTH: f32 = PROPERTIES_MIN_WIDTH + BORDER_WIDTH;

pub struct Controls<'a> {
    pub focus: &'a FocusHandle,
    pub focused: bool,
    pub main_focus: &'a FocusHandle,
    pub main_focused: bool,
    pub reveal: &'a Reveal,
    pub attach: &'a AttachControls,
    pub back: Option<&'a str>,
    pub columns: Columns,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Columns {
    Beside,
    Stacked,
    Hidden,
}

fn tracked(
    id: &str,
    label: &str,
    intent: Intent,
    dress: fn(Btn) -> Btn,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
) -> Div {
    controls.reveal.track(
        id.to_owned(),
        dress(button(id, label)).on_click(send(handle, intent)),
    )
}

fn heading_action(button: Btn) -> Btn {
    button.mark(PLUS_ICON).height(26.)
}

fn header(pane: &PaneView, back: Option<&str>, handle: &Rc<CoreHandle>, cx: &App) -> Div {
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
        .child(div().flex_none().child(browser_button(
            "epic-pane-open-in-browser",
            &pane.key,
            handle,
        )))
        .child(div().flex_none().child(closing("epic-pane", back, handle)))
}

fn sub_heading(id: &str, text: &str) -> Stateful<Div> {
    note(id, Role::Heading, text).font_weight(gpui::FontWeight::SEMIBOLD)
}

fn narrow_controls(
    key: &str,
    picker: &PickerView,
    view: &PropertiesView,
    fields: &PaneFields<'_>,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let _scope = a11y::enter("epic-controls");
    let control = |field: &str| {
        view.rows.iter().find(|row| row.id == field).map(|row| {
            let drawn_in = (fields.properties, reveal);
            issue_properties::row_with_list(row, view, key, drawn_in, handle, cx)
        })
    };
    let cell = || v_flex().flex_1().min_w(px(CONTROL_MIN_WIDTH)).gap_2();
    let status = cell()
        .children(control("status"))
        .child(status_picker::render(
            key,
            picker,
            &fields.properties.status_focus,
            reveal,
            handle,
            cx,
        ));
    let others = ["assignee", "priority"]
        .into_iter()
        .filter_map(control)
        .map(|row| cell().child(row));
    region("epic-controls", strings::PROPERTIES, Role::Group)
        .debug_selector(|| "epic-controls".to_owned())
        .flex()
        .flex_wrap()
        .items_start()
        .gap_3()
        .text_sm()
        .child(status)
        .children(others)
}

fn child_row(child: &ChildRowView, handle: &Rc<CoreHandle>, cx: &App) -> Row {
    let id = format!("epic-child-{}", child.key);
    let kind = child.issue_type.as_deref().unwrap_or_default();
    let quiet = cx.theme().muted_foreground;
    let identity = h_flex()
        .flex_wrap()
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
        )
        .children(child.saving.then(|| saving_mark(&id, quiet).flex_none()));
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

fn children_heading(offers_actions: bool, controls: &Controls, handle: &Rc<CoreHandle>) -> Div {
    let actions = offers_actions.then(|| {
        h_flex()
            .flex_wrap()
            .gap_2()
            .child(tracked(
                ADD_ID,
                copy::ADD_EXISTING,
                Intent::OpenAttachPicker,
                heading_action,
                controls,
                handle,
            ))
            .child(tracked(
                NEW_CHILD_ID,
                copy::NEW_CHILD_ISSUE,
                Intent::OpenChildCreate {
                    opener: Some(NEW_CHILD_ID.to_owned()),
                },
                heading_action,
                controls,
                handle,
            ))
    });
    h_flex()
        .flex_wrap()
        .gap_2()
        .items_center()
        .justify_between()
        .child(sub_heading("epic-children-heading", copy::CHILD_ISSUES))
        .children(actions)
}

fn picker(list: &ListView, controls: &Controls, handle: &Rc<CoreHandle>, cx: &App) -> Div {
    let attach = controls.attach;
    let panel = option_list::panel(
        list,
        ATTACH_PREFIX,
        &ATTACH_ACTIONS,
        &attach.search.state,
        &attach.scroll.handle,
        handle,
        cx,
    )
    .w_full();
    let boxed = div()
        .id("epic-add-existing-box")
        .w_full()
        .max_w(px(PICKER_MAX_WIDTH))
        .child(panel);
    controls.reveal.track(
        option_list::search_id(ATTACH_PREFIX),
        attach
            .search
            .leave_on_press_outside(boxed, send(handle, Intent::CloseAttachPicker)),
    )
}

fn children(
    view: &ChildrenView,
    parts: &EpicParts,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let mut section = region("epic-children", copy::CHILD_ISSUES, Role::Group)
        .flex()
        .flex_col()
        .gap_2()
        .child(children_heading(parts.child_actions, controls, handle))
        .children(
            parts
                .picker
                .as_deref()
                .map(|list| picker(list, controls, handle, cx)),
        );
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
                    std::convert::identity,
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

fn main_column(
    pane: &PaneView,
    parts: &EpicParts,
    fields: &PaneFields<'_>,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let reveal = controls.reveal;
    let mut main = title_block(v_flex().gap_3(), pane, fields, reveal, handle, cx);
    let hidden = controls.columns == Columns::Hidden;
    if hidden
        && let PaneBody::Shown {
            picker, properties, ..
        } = &pane.body
    {
        main = main.child(narrow_controls(
            &pane.key, picker, properties, fields, reveal, handle, cx,
        ));
    }
    if pane.body == PaneBody::Loading {
        main = main.child(loading("epic-loading", strings::LOADING_EPIC, cx));
    }
    main = content_blocks(main, pane, fields, reveal, !hidden, handle, cx);
    main.children(
        parts
            .children
            .as_ref()
            .map(|view| children(view, parts, controls, handle, cx)),
    )
}

pub fn render(
    pane: &PaneView,
    parts: &EpicParts,
    fields: &PaneFields<'_>,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("epic-pane");
    let hidden = controls.columns == Columns::Hidden;
    let stacked = controls.columns == Columns::Stacked;
    let squeezed = controls.back.is_none() && controls.columns != Columns::Beside;
    let header = header(pane, controls.back, handle, cx).when(squeezed, gpui::Styled::flex_wrap);
    let main = main_column(pane, parts, fields, controls, handle, cx);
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
    let side = (!hidden)
        .then(|| properties_column(pane, fields, handle, cx))
        .flatten()
        .map(|side| {
            side.when(stacked, |side| {
                side.w_full().flex_1().min_h_0().border_l_0().border_t_1()
            })
        });
    let min_width = if squeezed {
        STACKED_MIN_WIDTH
    } else {
        PANE_MIN_WIDTH
    };
    let panel = if controls.back.is_some() {
        panel.flex_1().min_w_0()
    } else {
        panel
            .w(px(PANE_WIDTH))
            .min_w(px(min_width))
            .border_l_1()
            .border_color(cx.theme().border)
    };
    let main = v_flex()
        .relative()
        .flex_1()
        .when(!hidden, |column| column.min_w(px(MAIN_MIN_WIDTH)))
        .when(hidden, gpui::Styled::min_w_0)
        .h_full()
        .min_h_0()
        .child(main)
        .children(main_ring);
    panel
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .child(header)
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .items_start()
                .when(stacked, gpui::Styled::flex_col)
                .child(main.when(stacked, gpui::Styled::w_full))
                .children(side),
        )
        .children(controls.focused.then(|| focus_ring(ring_color(cx))))
}
