use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, Bounds, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Role, ScrollHandle, StatefulInteractiveElement as _, Styled as _, deferred, div, px,
};
use gpui_component::input::{InputState, TextareaState};
use gpui_component::{ActiveTheme as _, FocusTrapElement as _, h_flex, v_flex};
use j4m_core::snapshot::CreateView;
use j4m_core::{CoreHandle, Intent};

use crate::a11y;
use crate::strings;
use crate::views::create_fields::{self, FieldControls, FieldInput};
use crate::views::send;
use crate::widgets::{button, note, region, region_of, text_area, text_input};

pub struct DialogControls<'a> {
    pub focus: &'a FocusHandle,
    pub summary: &'a Entity<InputState>,
    pub description: &'a Entity<TextareaState>,
    pub inputs: &'a HashMap<String, FieldInput>,
    pub search: &'a Entity<InputState>,
    pub list_scroll: &'a ScrollHandle,
    pub scroll: &'a ScrollHandle,
    pub rows: &'a Rc<RefCell<Vec<Bounds<Pixels>>>>,
}

fn type_choice(view: &CreateView, handle: &Rc<CoreHandle>) -> gpui::AnyElement {
    let label = format!("{} {}", view.project_key, strings::ISSUE_TYPE);
    let mut group = region("create-types", &label, Role::RadioGroup)
        .flex()
        .flex_row()
        .gap_1();
    for kind in &view.types {
        group = group.child(
            button(&format!("create-type-{}", kind.id), &kind.name)
                .role(Role::RadioButton)
                .selected(kind.selected)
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
    let seen = Rc::clone(controls.rows);
    let base = div().on_children_prepainted(move |bounds, _, _| *seen.borrow_mut() = bounds);
    let mut rows = region_of(base, "create-fields", &list.header, Role::List)
        .flex()
        .flex_col()
        .gap_2();
    for field in &list.rows {
        rows = rows.child(create_fields::row(
            view.list.as_ref(),
            field,
            &field_controls,
            handle,
            cx,
        ));
    }
    Some(
        v_flex()
            .gap_1()
            .child(
                note("create-fields-header", Role::Heading, &list.header)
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
        .gap_3()
        .flex_1()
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
        .gap_1()
        .child(
            text_input("create-summary", strings::SUMMARY, controls.summary)
                .invalid(view.mark.is_some())
                .readonly(view.busy()),
        );
    if let Some(mark) = &view.mark {
        summary =
            summary.child(note("create-mark", Role::Alert, mark).text_color(cx.theme().danger));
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
        .gap_1()
        .child(
            text_area(
                "create-description",
                strings::DESCRIPTION,
                controls.description,
            )
            .invalid(view.description_mark.is_some())
            .readonly(view.busy()),
        );
        if let Some(mark) = &view.description_mark {
            description = description.child(
                note("create-description-mark", Role::Alert, mark).text_color(cx.theme().danger),
            );
        }
        column = column.child(description);
    }
    column = column.child(
        note("create-line", Role::Status, &view.line).text_color(cx.theme().muted_foreground),
    );
    if let Some(fields) = field_rows(view, controls, handle, cx) {
        column = column.child(fields);
    }
    if view.loading {
        column = column.child(note(
            "create-loading",
            Role::Status,
            strings::LOADING_CREATE,
        ));
    }
    if let Some(error) = &view.load_error {
        column = column.child(
            failure("create-load-error", error, cx).child(
                button("create-retry", strings::TRY_AGAIN)
                    .on_click(send(handle, Intent::RetryCreateRead)),
            ),
        );
    }
    column.into_any_element()
}

fn result_lines(view: &CreateView, cx: &App) -> Option<gpui::AnyElement> {
    if view.error.is_none() && view.outcome.is_none() {
        return None;
    }
    let mut lines = v_flex().gap_2().flex_none();
    if let Some(error) = &view.error {
        lines = lines.child(
            div()
                .id("create-error-scroll")
                .max_h(px(160.))
                .overflow_y_scroll()
                .child(failure("create-error", error, cx)),
        );
    }
    if let Some(outcome) = &view.outcome {
        lines = lines.child(note("create-outcome", Role::Status, outcome));
    }
    Some(lines.into_any_element())
}

fn failure(id: &str, text: &str, cx: &App) -> gpui::Stateful<gpui::Div> {
    let selector = id.to_owned();
    region(id, text, Role::Alert)
        .debug_selector(move || selector)
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_color(cx.theme().danger).child(text.to_owned()))
}

fn footer(view: &CreateView, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let mut row = h_flex().gap_2().items_center();
    if let Some(landing) = &view.landing {
        row = row.child(
            note("create-landing", Role::Status, landing).text_color(cx.theme().muted_foreground),
        );
    }
    row = row.child(div().flex_1()).child(
        button("create-cancel", strings::CANCEL)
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
    let card = region("create-dialog", &view.heading, Role::Dialog)
        .debug_selector(|| "create-dialog".to_owned())
        .flex()
        .flex_col()
        .w(px(680.))
        .max_h(px(560.))
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .shadow_lg()
        .child(note("create-title", Role::Heading, &view.heading).text_lg())
        .child(body(view, controls, handle, cx))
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
            .items_center()
            .justify_center()
            .bg(cx.theme().overlay)
            .child(card),
    )
    .with_priority(2)
}
