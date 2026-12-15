use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Div, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{
    CandidatesView, ChildRowView, ChildrenView, EpicParts, ListId, PaneBody, PaneView, ProgressView,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::attach_picker::{self, ADD_ID, AttachControls};
use crate::views::child_row::{ChildRow, HEADING_ID};
use crate::views::child_rows::{self, ChildRows};
use crate::views::description::Reveal;
use crate::views::detail_pane::{
    MAIN_MIN_WIDTH, PaneFields, PaneFit, browser_button, closing, content_blocks, header_crumb,
    pane_body, properties_column, title_block,
};
use crate::views::list_states::loading;
use crate::views::progress_bar::Look;
use crate::views::undrawn;
use crate::views::{PLUS_ICON, comment, list_end, progress_bar, send};
use crate::widget::{
    Btn, Row, button, focus_ring, focus_stop, note, region, region_of, ring_color,
};
use crate::{a11y, strings};

const NEW_CHILD_ID: &str = "epic-new-child";
const PICKER_MAX_WIDTH: f32 = 480.;

pub struct Controls<'a> {
    pub focus: &'a FocusHandle,
    pub focused: bool,
    pub main_focus: &'a FocusHandle,
    pub main_focused: bool,
    pub reveal: &'a Reveal,
    pub attach: &'a AttachControls,
    pub fit: PaneFit<'a>,
    pub held: Option<&'a str>,
    pub child_rows: &'a ChildRows,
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

fn children_title(holder: &FocusHandle) -> Row {
    focus_stop(HEADING_ID, copy::CHILD_ISSUES, Role::Heading)
        .skip_tab()
        .press_focuses(holder)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(copy::CHILD_ISSUES)
}

fn children_label(label: &str, cx: &App) -> Stateful<Div> {
    note("epic-children-label", Role::Label, label)
        .text_xs()
        .text_color(cx.theme().muted_foreground)
}

fn children_heading(
    offers_actions: bool,
    label: Option<&str>,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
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
        .child(
            h_flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .child(
                    controls
                        .reveal
                        .track(HEADING_ID.to_owned(), children_title(controls.main_focus)),
                )
                .children(label.map(|label| children_label(label, cx))),
        )
        .children(actions)
}

fn picker(view: &CandidatesView, controls: &Controls, handle: &Rc<CoreHandle>, cx: &App) -> Div {
    let boxed = div()
        .id("epic-add-existing-box")
        .w_full()
        .max_w(px(PICKER_MAX_WIDTH))
        .child(attach_picker::render(view, controls.attach, handle, cx).w_full());
    let mut shown = controls
        .reveal
        .track(attach_picker::PICKER_ID.to_owned(), boxed);
    for id in [
        attach_picker::SEARCH_ID.to_owned(),
        attach_picker::OPTIONS_ID.to_owned(),
        attach_picker::REFUSED_RETRY_ID.to_owned(),
        attach_picker::CLEAR_ID.to_owned(),
        list_end::more_id(ListId::AddExisting),
    ] {
        shown = controls.reveal.track(id, shown);
    }
    shown
}

fn bar(view: &ProgressView, track_only: bool, cx: &App) -> Div {
    let look = Look {
        selected: false,
        counted_text: false,
        track_only,
        text: cx.theme().muted_foreground,
        text_width: None,
    };
    div()
        .max_w(px(360.))
        .child(progress_bar::render("epic-children", view, &look, cx))
}

fn child_list(
    rows: &[ChildRowView],
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let mut list = region("epic-children-list", copy::CHILD_ISSUES, Role::List)
        .relative()
        .flex()
        .flex_col()
        .child(controls.child_rows.list_probe());
    let ranges = controls
        .child_rows
        .plan(&controls.reveal.scroll, rows, controls.held);
    let height = controls.child_rows.height().unwrap_or_default();
    let mut next = 0;
    for range in ranges {
        if range.start > next {
            list = list.child(gap(&rows[next..range.start], next, height));
        }
        for (at, child) in rows[range.clone()].iter().enumerate() {
            let measured = (range.start + at == 0).then_some(controls.child_rows);
            list = list.child(ChildRow::new(
                child,
                controls.held,
                controls.reveal,
                measured,
                handle,
                cx,
            ));
        }
        next = range.end;
    }
    list
}

fn gap(rows: &[ChildRowView], first: usize, height: f32) -> Stateful<Div> {
    #[allow(clippy::cast_precision_loss)]
    let block = px(height * rows.len() as f32);
    let nodes = child_rows::gap_nodes(rows);
    region(
        &format!("epic-children-gap-{first}"),
        copy::CHILD_ISSUES,
        Role::Group,
    )
    .w_full()
    .h(block)
    .flex_none()
    .a11y_synthetic_children(move |tree| undrawn::expose(&nodes, tree))
}

fn children(
    view: &ChildrenView,
    parts: &EpicParts,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let label = match view {
        ChildrenView::Loading => Some(copy::PROGRESS_LOADING),
        ChildrenView::Empty(_) => None,
        ChildrenView::Listed { label, .. } => Some(label.as_str()),
    };
    let mut section = region("epic-children", copy::CHILD_ISSUES, Role::Group)
        .flex()
        .flex_col()
        .gap_2()
        .child(children_heading(
            parts.child_actions,
            label,
            controls,
            handle,
            cx,
        ))
        .children(
            parts
                .picker
                .as_deref()
                .map(|view| picker(view, controls, handle, cx)),
        );
    match view {
        ChildrenView::Loading => {
            section = section
                .child(bar(&ProgressView::Loading, true, cx))
                .child(loading(
                    "epic-children-loading",
                    strings::LOADING_CHILDREN,
                    cx,
                ));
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
            end,
            ..
        } => {
            section = section.child(bar(progress, matches!(progress, ProgressView::Failed), cx));
            section = section.child(child_list(rows, controls, handle, cx));
            if let Some(end) = end {
                section = section.child(list_end::render(end, handle, cx));
            }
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
    if pane.body == PaneBody::Loading {
        main = main.child(loading("epic-loading", strings::LOADING_EPIC, cx));
    }
    main = content_blocks(main, pane, fields, reveal, true, handle, cx);
    let main = main.children(
        parts
            .children
            .as_ref()
            .map(|view| children(view, parts, controls, handle, cx)),
    );
    comment::append(main, pane, reveal, handle, cx)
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
    let fit = controls.fit;
    let stacked = fit.stacked();
    let squeezed = fit.back.is_none() && stacked;
    let header = header(pane, fit.back, handle, cx).when(squeezed, gpui::Styled::flex_wrap);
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
    let side = properties_column(pane, fields, handle, cx);
    let main = v_flex()
        .relative()
        .flex_1()
        .when_else(stacked, gpui::Styled::w_full, |column| {
            column.min_w(px(MAIN_MIN_WIDTH))
        })
        .h_full()
        .min_h_0()
        .child(main)
        .children(main_ring);
    fit.size(panel, cx)
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .child(header)
        .child(pane_body(main, side, fit.columns))
        .children(controls.focused.then(|| focus_ring(ring_color(cx))))
}
