use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, px,
};
use gpui_component::h_flex;
use j4m_core::snapshot::{
    EpicGroup, LabelMode, Pill, PillFooter, PillList, PillRead, PillView, ValueView,
};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::strings;
use crate::views::issue_groups::category_dot;
use crate::views::send;
use crate::views::value_pills::{
    Bar, FocusTarget, Part, PillControls, part_id, search_id, value_id,
};
use crate::widget::{
    busy, button, highlight_frame, note, popover_panel, quiet_text, region, select_option,
    text_input, tick_glyph,
};

fn group_header(bar: Bar, pill: Pill, group: EpicGroup, cx: &App) -> AnyElement {
    let (slug, text) = match group {
        EpicGroup::Open => ("open", copy::OPEN_EPICS),
        EpicGroup::Done => ("done", copy::DONE_EPICS),
    };
    note(&part_id(bar, pill, Part::Group(slug)), Role::Heading, text)
        .px_2()
        .pt_1()
        .text_xs()
        .text_color(quiet_text(false, cx))
        .into_any_element()
}

fn option_name(value: &ValueView) -> String {
    match &value.tag {
        Some(tag) => format!("{} {tag}", value.label),
        None => value.label.clone(),
    }
}

fn value_row(
    bar: Bar,
    pill: Pill,
    value: &ValueView,
    highlighted: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let id = value_id(bar, pill, &value.token);
    let text = format!("{} {}", tick_glyph(value.ticked), value.text);
    let zero = value.count == Some(0);
    let click = send(
        handle,
        Intent::ToggleValue {
            pill,
            token: value.token.clone(),
        },
    );
    let mut option = select_option(&id, &option_name(value))
        .text(&text)
        .selected(value.ticked)
        .muted(zero);
    if bar == Bar::Issues {
        option = option.on_assistive_click(click);
        if value.category.is_some() || value.tag.is_some() {
            let mut marks = h_flex().gap_1().items_center();
            if let Some(category) = value.category {
                marks = marks.child(category_dot(category, cx));
            }
            if let Some(tag) = &value.tag {
                marks = marks.child(
                    gpui::div()
                        .text_xs()
                        .text_color(quiet_text(highlighted, cx))
                        .child(tag.clone()),
                );
            }
            option = option.suffix(marks);
        }
    } else {
        option = option
            .role(Role::CheckBox)
            .toggled(value.ticked)
            .on_click(click);
    }
    let count = value.count.map(|count| {
        let shown = note(
            &part_id(bar, pill, Part::Count(&value.token)),
            Role::Label,
            &count.to_string(),
        )
        .px_2()
        .text_xs();
        if zero {
            shown.text_color(quiet_text(highlighted, cx))
        } else {
            shown
        }
    });
    highlight_frame(h_flex().items_center().justify_between(), highlighted, cx)
        .child(gpui::div().flex_1().child(option))
        .children(count)
        .into_any_element()
}

fn mode_choice(
    bar: Bar,
    mode: LabelMode,
    current: LabelMode,
    handle: &Rc<CoreHandle>,
) -> AnyElement {
    let (part, label) = match mode {
        LabelMode::Any => (Part::ModeAny, copy::HAS_ANY_OF),
        LabelMode::All => (Part::ModeAll, copy::HAS_ALL_OF),
    };
    select_option(&part_id(bar, Pill::Label, part), label)
        .role(Role::RadioButton)
        .selected(mode == current)
        .toggled(mode == current)
        .on_click(send(handle, Intent::SetLabelMode { mode }))
        .into_any_element()
}

fn mode_group(bar: Bar, current: LabelMode, handle: &Rc<CoreHandle>) -> impl gpui::IntoElement {
    let other = match current {
        LabelMode::Any => LabelMode::All,
        LabelMode::All => LabelMode::Any,
    };
    let other_part = match other {
        LabelMode::Any => Part::ModeAny,
        LabelMode::All => Part::ModeAll,
    };
    let other_id = part_id(bar, Pill::Label, other_part);
    let keys = Rc::clone(handle);
    region(
        &part_id(bar, Pill::Label, Part::Mode),
        strings::LABEL_MODE,
        Role::RadioGroup,
    )
    .flex()
    .flex_row()
    .on_key_down(move |event, window, cx| {
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.modified() || !matches!(key, "up" | "down" | "left" | "right")
        {
            return;
        }
        a11y::focus(&other_id, window, cx);
        keys.send(Intent::SetLabelMode { mode: other });
        cx.stop_propagation();
    })
    .child(mode_choice(bar, LabelMode::Any, current, handle))
    .child(mode_choice(bar, LabelMode::All, current, handle))
}

fn footer(
    pill: Pill,
    list: &PillList,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    cx: &App,
) -> AnyElement {
    let bar = controls.bar;
    let text = match list.footer {
        PillFooter::Pick => copy::PICK_ONE_OR_MORE.to_owned(),
        PillFooter::Selected(count) => copy::selected_count(count),
    };
    let mut line = h_flex().gap_2().items_center().child(
        note(&part_id(bar, pill, Part::Footer), Role::Status, &text)
            .text_xs()
            .text_color(quiet_text(false, cx)),
    );
    if matches!(list.footer, PillFooter::Selected(_)) {
        let pending = Rc::clone(controls.pending);
        let clear = send(handle, Intent::ClearPill { pill });
        line = line.child(
            button(&part_id(bar, pill, Part::FooterClear), copy::CLEAR_PILL)
                .ghost()
                .role(Role::Link)
                .on_click(move |window, app| {
                    pending.set(Some(FocusTarget::Search(pill)));
                    clear(window, app);
                }),
        );
    }
    line.into_any_element()
}

fn values_region(
    view: &PillView,
    list: &PillList,
    lines: Vec<AnyElement>,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    cx: &App,
) -> AnyElement {
    let pill = view.pill;
    let bar = controls.bar;
    let list_id = part_id(bar, pill, Part::List);
    let role = if bar == Bar::Issues {
        Role::ListBox
    } else {
        Role::List
    };
    let loading = matches!(list.read, PillRead::Loading { .. });
    let mut body = region(&list_id, &view.name, role)
        .flex()
        .flex_col()
        .debug_selector({
            let list_id = list_id.clone();
            move || list_id
        })
        .max_h(px(240.))
        .overflow_y_scroll()
        .track_scroll(controls.scroll);
    let active = list
        .highlight
        .as_deref()
        .map(|token| value_id(bar, pill, token));
    a11y::update(&list_id, |node| {
        node.active_descendant = active;
        node.multiselectable = true;
    });
    body = body.children(lines);
    let mut group = None;
    for value in &list.values {
        if value.group.is_some() && value.group != group {
            group = value.group;
            if let Some(group) = group {
                body = body.child(group_header(bar, pill, group, cx));
            }
        }
        let highlighted = list.highlight.as_deref() == Some(value.token.as_str());
        body = body.child(value_row(bar, pill, value, highlighted, handle, cx));
    }
    if bar == Bar::Issues {
        busy(body, &list_id, loading).into_any_element()
    } else {
        body.into_any_element()
    }
}

fn failed_panel(
    view: &PillView,
    reason: &str,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    panel: gpui::Div,
) -> AnyElement {
    let pill = view.pill;
    let bar = controls.bar;
    let pending = Rc::clone(controls.pending);
    let again = send(handle, Intent::TryPillAgain { pill });
    panel
        .child(note(
            &part_id(bar, pill, Part::Reason),
            Role::Status,
            reason,
        ))
        .child(
            button(&part_id(bar, pill, Part::Retry), copy::TRY_AGAIN).on_click(
                move |window, app| {
                    pending.set(Some(FocusTarget::Search(pill)));
                    again(window, app);
                },
            ),
        )
        .into_any_element()
}

pub fn open_list(
    view: &PillView,
    list: &PillList,
    handle: &Rc<CoreHandle>,
    controls: PillControls,
    cx: &App,
) -> AnyElement {
    let pill = view.pill;
    let bar = controls.bar;
    let mut panel = popover_panel(cx);
    if let Some(heading) = &list.heading {
        panel = panel.child(
            note(&part_id(bar, pill, Part::Heading), Role::Heading, heading)
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM),
        );
    }
    if let PillRead::Failed { reason } = &list.read {
        return failed_panel(view, reason, handle, controls, panel);
    }
    panel = panel.child(text_input(
        &search_id(bar, pill),
        &list.search.label,
        controls.search,
    ));
    let ready = matches!(list.read, PillRead::Ready);
    if let (Some(current), true) = (list.mode, ready) {
        panel = panel.child(mode_group(bar, current, handle));
    }
    let mut lines: Vec<AnyElement> = Vec::new();
    match &list.read {
        PillRead::Loading { line } => lines
            .push(note(&part_id(bar, pill, Part::Loading), Role::Status, line).into_any_element()),
        PillRead::Failed { .. } | PillRead::Ready => {}
    }
    if bar == Bar::Issues {
        if let Some(empty) = &list.empty {
            lines.push(
                note(&part_id(bar, pill, Part::Empty), Role::Status, empty).into_any_element(),
            );
        }
        if let Some(nothing) = &list.nothing {
            lines.push(
                note(&part_id(bar, pill, Part::Nothing), Role::Status, nothing).into_any_element(),
            );
        }
        panel = panel.child(values_region(view, list, lines, handle, controls, cx));
    } else {
        if let Some(empty) = &list.empty {
            return panel
                .child(note(&part_id(bar, pill, Part::Empty), Role::Status, empty))
                .into_any_element();
        }
        if let Some(nothing) = &list.nothing {
            panel = panel.child(note(
                &part_id(bar, pill, Part::Nothing),
                Role::Status,
                nothing,
            ));
        } else {
            panel = panel.child(values_region(view, list, lines, handle, controls, cx));
        }
    }
    panel
        .child(footer(pill, list, handle, controls, cx))
        .child(
            note(&part_id(bar, pill, Part::Hint), Role::Label, list.hint)
                .text_xs()
                .text_color(quiet_text(false, cx)),
        )
        .into_any_element()
}
