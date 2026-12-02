use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role, Stateful,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{CrumbView, EpicChip, PaneBody, PaneView, TitleControl};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::content_editor::EditorParts;
use crate::views::description::Reveal;
use crate::views::inline_input::InlineInput;
use crate::views::layout::Columns;
use crate::views::property_controls::PropertyControls;
use crate::views::{comments, description, issue_properties, send, status_picker};
use crate::widgets::{
    Btn, button, chip_button, danger_text, focus_stop, note, region, region_of, ring_color,
    text_input,
};
use crate::{a11y, strings, widgets};

pub(super) const MAIN_MIN_WIDTH: f32 = 200.;
const PROPERTIES_WIDTH: f32 = 300.;
pub(super) const PROPERTIES_MIN_WIDTH: f32 = 240.;
const CHIP_MIN_WIDTH: f32 = 110.;
pub(super) const LEADING_SHRINK: f32 = 1000.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneFit<'a> {
    pub back: Option<&'a str>,
    pub width: Option<f32>,
    pub columns: Columns,
}

impl PaneFit<'_> {
    pub(super) fn size(&self, panel: Stateful<Div>, cx: &App) -> Stateful<Div> {
        match self.width {
            Some(width) => panel
                .w(px(width))
                .flex_none()
                .border_l_1()
                .border_color(cx.theme().border),
            None => panel.flex_1().min_w_0(),
        }
    }

    #[must_use]
    pub fn stacked(&self) -> bool {
        self.columns == Columns::Stacked
    }
}

pub(super) fn pane_body(
    main: impl IntoElement,
    side: Option<Stateful<Div>>,
    columns: Columns,
) -> Div {
    let stacked = columns == Columns::Stacked;
    let side = side.map(|side| {
        side.when(stacked, |side| {
            side.w_full().flex_1().min_h_0().border_l_0().border_t_1()
        })
    });
    h_flex()
        .flex_1()
        .min_h_0()
        .items_start()
        .when(stacked, gpui::Styled::flex_col)
        .child(main)
        .children(side)
}

pub struct PaneFields<'a> {
    pub title: &'a InlineInput<u64>,
    pub editor: EditorParts<'a>,
    pub properties: &'a PropertyControls,
}

fn crumb_text(crumb: &CrumbView) -> String {
    let mut parts = vec![crumb.project.as_str()];
    if let Some(kind) = &crumb.issue_type {
        parts.push(kind);
    }
    parts.push(&crumb.key);
    parts.join(" › ")
}

pub(super) fn header_crumb(
    stop_id: &str,
    crumb_id: &str,
    crumb: &CrumbView,
    cx: &App,
) -> [AnyElement; 2] {
    let text = crumb_text(crumb);
    let leading = text.strip_suffix(&crumb.key).unwrap_or_default();
    let selector = |part: &str| {
        let selector = format!("{crumb_id}{part}");
        move || selector
    };
    let quiet = cx.theme().muted_foreground;
    let line = region(crumb_id, &text, Role::Label)
        .debug_selector(selector(""))
        .min_w_0()
        .flex_shrink(LEADING_SHRINK)
        .truncate()
        .text_color(quiet)
        .child(leading.trim_end().to_owned());
    let stop = focus_stop(stop_id, &text, Role::Heading)
        .flex_none()
        .text_color(quiet)
        .child(
            div()
                .debug_selector(selector("-key"))
                .child(crumb.key.clone()),
        );
    [line.into_any_element(), stop.into_any_element()]
}

pub(super) fn browser_button(id: &str, key: &str, handle: &Rc<CoreHandle>) -> Btn {
    button(id, strings::OPEN_IN_BROWSER).on_click(send(
        handle,
        Intent::OpenInBrowser {
            key: key.to_owned(),
        },
    ))
}

pub(super) fn closing(prefix: &str, back: Option<&str>, handle: &Rc<CoreHandle>) -> Btn {
    let control = match back {
        Some(label) => button(&format!("{prefix}-back"), label),
        None => button(&format!("{prefix}-close"), strings::CLOSE).tooltip(strings::CLOSE_TIP),
    };
    control.on_click(send(handle, Intent::ClosePane))
}

fn heading(text: &str) -> Stateful<Div> {
    note("pane-title", Role::Heading, text).text_lg()
}

fn title(
    pane: &PaneView,
    field: &InlineInput<u64>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let text = pane.title.as_deref().unwrap_or_default();
    match &pane.title_control {
        TitleControl::Absent => region("pane-title-loading", strings::LOADING_ISSUE, Role::Status)
            .h(px(20.))
            .w(px(260.))
            .rounded_sm()
            .bg(cx.theme().muted)
            .into_any_element(),
        TitleControl::Held | TitleControl::Plain => heading(text).into_any_element(),
        TitleControl::Saving => h_flex()
            .gap_2()
            .items_start()
            .child(heading(text).flex_1().min_w_0())
            .child(note("pane-title-saving", Role::Status, strings::SAVING))
            .into_any_element(),
        TitleControl::Editable => button("pane-title", text)
            .role(Role::Heading)
            .title()
            .on_click(send(
                handle,
                Intent::StartTitleEdit {
                    key: pane.key.clone(),
                },
            ))
            .into_any_element(),
        TitleControl::Open { required, .. } => {
            title_field(&pane.key, required.as_deref(), field, handle, cx).into_any_element()
        }
    }
}

fn title_field(
    key: &str,
    required: Option<&str>,
    field: &InlineInput<u64>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let cancel = send(
        handle,
        Intent::CancelTitleEdit {
            key: key.to_owned(),
        },
    );
    let boxed = div()
        .id("pane-title-box")
        .border_1()
        .border_color(ring_color(cx))
        .rounded_md()
        .child(text_input(
            "pane-title-field",
            strings::TITLE_FIELD,
            &field.state,
        ));
    let mut column = v_flex()
        .gap_1()
        .child(field.leave_on_press_outside(boxed, cancel));
    if let Some(message) = required {
        column = column
            .child(note("pane-title-required", Role::Alert, message).text_color(danger_text(cx)));
    }
    column
}

fn epic_chip(epic: &EpicChip, handle: &Rc<CoreHandle>, cx: &App) -> AnyElement {
    let text = copy::epic_chip_text(&epic.key, &epic.summary);
    if epic.opens {
        let label = copy::open_epic_label(&epic.key);
        chip_button(
            "pane-epic",
            &label,
            &text,
            Some(&epic.key),
            &epic.summary,
            cx,
        )
        .on_click(send(
            handle,
            Intent::OpenPaneEpic {
                epic: epic.key.clone(),
            },
        ))
        .min_w_0()
        .max_w_full()
        .into_any_element()
    } else {
        let label = widgets::chip("pane-epic", &text, cx)
            .min_w_0()
            .max_w_full()
            .truncate();
        widgets::tip("pane-epic", label, &text).into_any_element()
    }
}

fn header(pane: &PaneView, back: Option<&str>, handle: &Rc<CoreHandle>, cx: &App) -> Div {
    let chip = pane.epic.as_ref().map(|epic| epic_chip(epic, handle, cx));
    let room = if chip.is_some() { CHIP_MIN_WIDTH } else { 0. };
    h_flex()
        .gap_2()
        .p_3()
        .items_center()
        .children(header_crumb("pane-header", "pane-crumb", &pane.crumb, cx))
        .child(h_flex().flex_grow(1.).min_w(px(room)).children(chip))
        .child(
            div()
                .flex_none()
                .child(browser_button("pane-open-in-browser", &pane.key, handle)),
        )
        .child(div().flex_none().child(closing("pane", back, handle)))
}

pub(super) fn title_block(
    mut main: Div,
    pane: &PaneView,
    fields: &PaneFields<'_>,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let untitled = matches!(pane.title_control, TitleControl::Absent)
        && matches!(pane.body, PaneBody::Failed(_));
    if !untitled {
        main = main.child(title(pane, fields.title, handle, cx));
    }
    for (at, line) in pane.failures.iter().enumerate() {
        main = main.child(
            note(&format!("pane-save-failure-{at}"), Role::Alert, line).text_color(danger_text(cx)),
        );
    }
    if let Some(text) = &pane.note {
        main = main.child(
            note("pane-title-note", Role::Status, text)
                .text_sm()
                .text_color(cx.theme().muted_foreground),
        );
    }
    if pane.saving {
        let text = if pane.epic_parts.is_some() {
            strings::SAVING_TO_JIRA
        } else {
            strings::SAVING
        };
        main = main.child(note("pane-saving", Role::Status, text));
    }
    for content in &pane.held {
        main = main.child(description::render_block(
            content,
            &pane.key,
            &fields.editor,
            reveal,
            handle,
            cx,
        ));
    }
    main
}

pub(super) fn content_blocks(
    mut main: Div,
    pane: &PaneView,
    fields: &PaneFields<'_>,
    reveal: &Reveal,
    with_picker: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    match &pane.body {
        PaneBody::Loading => {}
        PaneBody::Failed(message) => {
            main = main
                .child(note("pane-error", Role::Alert, message).text_color(cx.theme().danger))
                .child(
                    button("pane-retry", strings::TRY_AGAIN)
                        .on_click(send(handle, Intent::RetryIssue)),
                );
        }
        PaneBody::Shown {
            description: content,
            picker,
            paragraphs,
            ..
        } => {
            main = main.child(description::render_block(
                content,
                &pane.key,
                &fields.editor,
                reveal,
                handle,
                cx,
            ));
            if !paragraphs.is_empty() {
                main = main.child(issue_properties::paragraphs(
                    paragraphs,
                    &pane.key,
                    &fields.editor,
                    reveal,
                    handle,
                    cx,
                ));
            }
            if with_picker {
                main = main.child(status_picker::render(
                    &pane.key,
                    picker,
                    &fields.properties.status_focus,
                    reveal,
                    handle,
                    cx,
                ));
            }
        }
    }
    main
}

pub(super) fn properties_column(
    pane: &PaneView,
    fields: &PaneFields<'_>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Option<Stateful<Div>> {
    let PaneBody::Shown { properties, .. } = &pane.body else {
        return None;
    };
    let column = div()
        .id("pane-properties-scroll")
        .debug_selector(|| "pane-properties".to_owned())
        .w(px(PROPERTIES_WIDTH))
        .min_w(px(PROPERTIES_MIN_WIDTH))
        .h_full()
        .p_3()
        .border_l_1()
        .border_color(cx.theme().border)
        .overflow_y_scroll()
        .track_scroll(&fields.properties.reveal.scroll)
        .child(issue_properties::properties(
            properties,
            &pane.key,
            fields.properties,
            pane.epic_parts.as_ref(),
            handle,
            cx,
        ));
    Some(column)
}

pub fn render(
    pane: &PaneView,
    fields: &PaneFields<'_>,
    reveal: &Reveal,
    fit: PaneFit<'_>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("pane");
    let header = header(pane, fit.back, handle, cx);
    let main = title_block(v_flex().gap_3(), pane, fields, reveal, handle, cx);
    let main = content_blocks(main, pane, fields, reveal, true, handle, cx);
    let main = comments::append(main, pane, reveal, handle, cx);
    let stacked = fit.stacked();
    let main = main
        .flex_1()
        .min_h_0()
        .p_3()
        .when_else(stacked, gpui::Styled::w_full, |main| {
            main.min_w(px(MAIN_MIN_WIDTH)).h_full()
        });
    let main = region_of(main, "pane-main", strings::PANE_MAIN, Role::Group)
        .debug_selector(|| "pane-main".to_owned())
        .overflow_y_scroll()
        .track_scroll(&reveal.scroll);
    let side = properties_column(pane, fields, handle, cx);
    let body = pane_body(main, side, fit.columns);
    let panel = region(
        "issue-pane",
        &format!("{} {}", strings::ISSUE_PANE, pane.key),
        Role::Complementary,
    )
    .debug_selector(|| "issue-pane".to_owned());
    fit.size(panel, cx)
        .h_full()
        .flex()
        .flex_col()
        .child(header)
        .child(body)
}
