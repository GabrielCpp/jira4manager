use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, Bounds, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Role, ScrollHandle, Size, StatefulInteractiveElement as _,
    Styled as _, deferred, div, px,
};
use gpui_component::input::{InputState, TextareaState};
use gpui_component::{ActiveTheme as _, FocusTrapElement as _, Icon, h_flex, v_flex};
use j4m_core::snapshot::CreateView;
use j4m_core::{CoreHandle, Intent};

use crate::a11y;
use crate::strings;
use crate::views::CLOSE_ICON;
use crate::views::create_fields::{self, FieldControls, FieldInput};
use crate::views::send;
use crate::widget::{
    button, danger_text, note, project_dot, region, region_of, text_area, text_input,
};

pub struct DialogControls<'a> {
    pub focus: &'a FocusHandle,
    pub summary: &'a Entity<InputState>,
    pub description: &'a Entity<TextareaState>,
    pub inputs: &'a HashMap<String, FieldInput>,
    pub search: &'a Entity<InputState>,
    pub list_scroll: &'a ScrollHandle,
    pub scroll: &'a ScrollHandle,
    pub rows: &'a Rc<RefCell<Vec<Bounds<Pixels>>>>,
    pub viewport: Size<Pixels>,
}

const WIDTH: f32 = 680.;
const TOP_SHARE: f32 = 0.12;
const HEIGHT_SHARE: f32 = 0.84;
const ONE_COLUMN_MAX: f32 = 640.;
const DESCRIPTION_HEIGHT: f32 = 110.;
pub const WARNING_ICON: &str = "icons/triangle-alert.svg";

pub const TYPE_PREFIX: &str = "create-type-";

#[must_use]
pub fn type_choice_id(kind: &str) -> String {
    format!("{TYPE_PREFIX}{kind}")
}

fn type_choice(view: &CreateView, handle: &Rc<CoreHandle>) -> gpui::AnyElement {
    let label = format!("{} {}", view.project_key, strings::ISSUE_TYPE);
    let mut group = region("create-types", &label, Role::RadioGroup)
        .flex()
        .flex_row()
        .gap_1();
    for kind in &view.types {
        group = group.child(
            button(&type_choice_id(&kind.id), &kind.name)
                .role(Role::RadioButton)
                .selected(kind.selected)
                .toggled(kind.selected)
                .disabled(view.busy())
                .on_click(send(
                    handle,
                    Intent::ChooseCreateType {
                        id: kind.id.clone(),
                    },
                )),
        );
    }
    group.into_any_element()
}

fn head(view: &CreateView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    h_flex()
        .gap_2()
        .items_center()
        .text_size(px(12.5))
        .text_color(cx.theme().muted_foreground)
        .child(project_dot(&view.project_name, cx))
        .child(note("create-title", Role::Heading, &view.heading))
        .child(div().flex_1())
        .child(
            button("create-close", strings::CLOSE)
                .ghost()
                .icon_only(CLOSE_ICON)
                .height(26.)
                .tooltip(strings::CLOSE_TIP)
                .disabled(view.busy())
                .on_click(send(handle, Intent::CloseCreate)),
        )
}

fn field_rows(
    view: &CreateView,
    controls: &DialogControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Option<gpui::AnyElement> {
    let list = view.fields.as_ref()?;
    let field_controls = FieldControls {
        inputs: controls.inputs,
        search: controls.search,
        list_scroll: controls.list_scroll,
        busy: view.busy(),
    };
    let columns = if controls.viewport.width > px(ONE_COLUMN_MAX) {
        2
    } else {
        1
    };
    let seen = Rc::clone(controls.rows);
    let base = div().on_children_prepainted(move |bounds, _, _| *seen.borrow_mut() = bounds);
    let mut rows = region_of(base, "create-fields", &list.header, Role::List)
        .grid()
        .grid_cols(columns)
        .gap_x(px(18.))
        .gap_y(px(2.));
    for field in &list.rows {
        rows = rows.child(create_fields::row(
            view.list.as_ref(),
            field,
            &field_controls,
            handle,
            cx,
        ));
    }
    let disabled = !view.can_create();
    rows = rows.children(
        list.rows
            .iter()
            .filter_map(|field| create_fields::stop(field, disabled, handle, cx)),
    );
    Some(
        v_flex()
            .gap_1()
            .pt_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                note("create-fields-header", Role::Heading, &list.header)
                    .text_size(px(11.5))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(rows)
            .into_any_element(),
    )
}

fn body(
    view: &CreateView,
    controls: &DialogControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> gpui::AnyElement {
    let mut column = v_flex()
        .id("create-body")
        .track_scroll(controls.scroll)
        .gap(px(10.))
        .flex_initial()
        .min_h_0()
        .overflow_y_scroll();
    if let Some(none) = &view.none {
        return column
            .child(note("create-none", Role::Status, none))
            .into_any_element();
    }
    if !view.types.is_empty() {
        column = column.child(type_choice(view, handle));
    }
    let scope = a11y::enter("create-summary-field");
    let mut summary = region("create-summary-field", strings::SUMMARY, Role::Group)
        .flex()
        .flex_col()
        .flex_none()
        .gap_1()
        .child(
            text_input("create-summary", strings::SUMMARY, controls.summary)
                .heading()
                .invalid(view.mark.is_some())
                .readonly(view.busy()),
        );
    if let Some(mark) = &view.mark {
        summary = summary.child(mark_line("create-mark", mark, cx));
    }
    drop(scope);
    column = column.child(summary);
    if view.description_visible {
        let _scope = a11y::enter("create-description-field");
        let mut description = region(
            "create-description-field",
            strings::DESCRIPTION,
            Role::Group,
        )
        .flex()
        .flex_col()
        .flex_none()
        .gap_1()
        .child(
            text_area(
                "create-description",
                strings::DESCRIPTION,
                controls.description,
            )
            .open(DESCRIPTION_HEIGHT)
            .invalid(view.description_mark.is_some())
            .readonly(view.busy()),
        );
        if let Some(mark) = &view.description_mark {
            description = description.child(mark_line("create-description-mark", mark, cx));
        }
        column = column.child(description);
    }
    if let Some(fields) = field_rows(view, controls, handle, cx) {
        column = column.child(fields);
    }
    if view.loading {
        column = column.child(
            note("create-loading", Role::Status, strings::LOADING_CREATE)
                .text_color(cx.theme().muted_foreground),
        );
    }
    if let Some(error) = &view.load_error {
        let line = failure("create-load-error", error);
        let retry = button("create-retry", strings::TRY_AGAIN)
            .height(28.)
            .on_click(send(handle, Intent::RetryCreateRead));
        column = column.child(warning(
            v_flex().gap_2().items_start().child(line.child(retry)),
            cx,
        ));
    }
    column.into_any_element()
}

fn mark_line(id: &str, mark: &str, cx: &App) -> impl IntoElement {
    note(id, Role::Alert, mark)
        .text_size(px(11.5))
        .text_color(danger_text(cx))
}

fn warning(lines: Div, cx: &App) -> Div {
    h_flex()
        .debug_selector(|| "create-result".to_owned())
        .flex_none()
        .items_start()
        .gap(px(10.))
        .px_3()
        .py(px(10.))
        .rounded(px(8.))
        .bg(cx.theme().danger.opacity(0.12))
        .text_size(px(12.5))
        .child(
            Icon::empty()
                .path(WARNING_ICON)
                .mt(px(2.))
                .text_color(danger_text(cx)),
        )
        .child(lines.flex_1().min_w_0())
}

fn result_lines(view: &CreateView, cx: &App) -> Option<Div> {
    if view.error.is_none() && view.outcome.is_none() {
        return None;
    }
    let mut lines = v_flex().gap_1();
    if let Some(error) = &view.error {
        lines = lines.child(
            div()
                .id("create-error-scroll")
                .max_h(px(160.))
                .overflow_y_scroll()
                .child(failure("create-error", error)),
        );
    }
    if let Some(outcome) = &view.outcome {
        lines = lines.child(note("create-outcome", Role::Status, outcome));
    }
    Some(warning(lines, cx))
}

fn failure(id: &str, text: &str) -> gpui::Stateful<Div> {
    region(id, text, Role::Alert)
        .flex()
        .flex_col()
        .items_start()
        .gap_2()
        .child(div().child(text.to_owned()))
}

fn browser_note(view: &CreateView, cx: &App) -> Option<impl IntoElement> {
    let line = view.browser_note.as_ref()?;
    Some(
        note("create-browser-note", Role::Status, line)
            .flex_none()
            .text_size(px(12.5))
            .text_color(cx.theme().muted_foreground),
    )
}

fn footer(view: &CreateView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let mut hint = h_flex()
        .flex_1()
        .min_w_0()
        .flex_wrap()
        .gap_2()
        .text_size(px(11.5))
        .text_color(cx.theme().muted_foreground);
    if view.none.is_none() {
        hint = hint.child(note("create-line", Role::Status, &view.line).min_w_0());
    }
    if let Some(landing) = &view.landing {
        hint = hint.child(note("create-landing", Role::Status, landing).min_w_0());
    }
    let mut row = h_flex()
        .flex_none()
        .gap_2()
        .items_center()
        .pt(px(10.))
        .border_t_1()
        .border_color(cx.theme().border)
        .child(hint)
        .child(
            button("create-cancel", strings::CANCEL)
                .height(28.)
                .disabled(view.busy())
                .on_click(send(handle, Intent::CloseCreate)),
        );
    if view.none.is_none() {
        let action = if view.busy() {
            button("create-submit", strings::CREATING)
        } else if view.browser() {
            button("create-submit", strings::CREATE_IN_BROWSER)
        } else {
            button("create-submit", strings::CREATE).shortcut(strings::CTRL_ENTER)
        };
        row = row.child(
            action
                .primary()
                .height(30.)
                .pending(view.busy())
                .disabled(!view.can_create())
                .on_click(send(handle, Intent::SubmitCreate)),
        );
    }
    row
}

pub fn render(
    view: &CreateView,
    controls: &DialogControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let height = controls.viewport.height;
    let card = region("create-dialog", &view.heading, Role::Dialog)
        .flex()
        .flex_col()
        .w(px(WIDTH))
        .max_w_full()
        .max_h(height * HEIGHT_SHARE)
        .gap(px(10.))
        .px_4()
        .pt_3()
        .pb(px(14.))
        .rounded(px(12.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .text_size(px(13.))
        .shadow_lg()
        .child(head(view, handle, cx))
        .child(body(view, controls, handle, cx))
        .children(browser_note(view, cx))
        .children(result_lines(view, cx))
        .child(footer(view, handle, cx))
        .focus_trap("create-trap", controls.focus);
    deferred(
        div()
            .id("create-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_start()
            .justify_center()
            .px_4()
            .pt(height * TOP_SHARE)
            .bg(cx.theme().overlay)
            .child(card),
    )
    .with_priority(2)
}
