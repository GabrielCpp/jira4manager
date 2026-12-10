use std::rc::Rc;

use gpui::{App, Div, Entity, IntoElement, ParentElement as _, Role, Styled as _, Window, div, px};
use gpui_component::input::InputState;
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{FilterBarView, TypeChip};
use j4m_core::{CoreHandle, Intent, copy};

use crate::strings;
use crate::views::send;
use crate::views::value_pills::{self, Bar, FocusTarget, Pending, PillControls};
use crate::widgets::{button, note, quiet_line, region, text_input};

const TEXT_FILTER_WIDTH: f32 = 232.;
const TEXT_FILTER_MIN_WIDTH: f32 = 172.;

fn send_and_focus(
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    target: FocusTarget,
    intent: Intent,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let handle = Rc::clone(handle);
    let pending = Rc::clone(pending);
    move |_, _| {
        pending.set(Some(target));
        handle.send(intent.clone());
    }
}

pub fn clear_and_focus(
    handle: &Rc<CoreHandle>,
    pending: &Pending,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let target = FocusTarget::Pill(j4m_core::snapshot::Pill::Epic);
    send_and_focus(handle, pending, target, Intent::ClearFilters)
}

pub fn search_whole_and_focus(
    handle: &Rc<CoreHandle>,
    pending: &Pending,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let target = FocusTarget::FilterText;
    send_and_focus(handle, pending, target, Intent::SearchWholeProject)
}

pub fn no_match_line(
    id: &str,
    text: &str,
    handle: &Rc<CoreHandle>,
    pending: &Pending,
    cx: &App,
) -> Div {
    h_flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(quiet_line(id, text, cx))
        .child(
            button(&format!("{id}-clear"), copy::CLEAR_FILTERS)
                .on_click(clear_and_focus(handle, pending)),
        )
}

fn chip_id(prefix: &str, chip: &TypeChip) -> String {
    match &chip.id {
        None => format!("{prefix}-type-all"),
        Some(id) => format!("{prefix}-type-{id}"),
    }
}

fn letter(prefix: &str, chip: &TypeChip, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let id = format!("{prefix}-letter-{}", chip_id(prefix, chip));
    note(&id, Role::Label, &chip.letter)
        .w(px(20.))
        .h(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .text_xs()
        .bg(theme.muted)
        .text_color(theme.foreground)
}

fn type_chip(
    prefix: &str,
    chip: &TypeChip,
    enabled: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .gap_1()
        .items_center()
        .child(letter(prefix, chip, cx))
        .child(
            button(&chip_id(prefix, chip), &chip.name)
                .selected(chip.selected)
                .disabled(!enabled)
                .on_click(send(
                    handle,
                    Intent::ChooseType {
                        id: chip.id.clone(),
                    },
                )),
        )
}

pub fn render(
    filters: &FilterBarView,
    input: &Entity<InputState>,
    pills: PillControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let prefix = pills.bar.prefix();
    let id = format!("{prefix}-filters");
    let _scope = crate::a11y::enter(&id);
    let label = match pills.bar {
        Bar::Board if !filters.enabled => strings::FILTERS_UNAVAILABLE,
        Bar::Board | Bar::Issues => strings::FILTERS,
    };
    let mut bar = region(&id, label, Role::Group)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2();
    for chip in &filters.types {
        bar = bar.child(type_chip(prefix, chip, filters.enabled, handle, cx));
    }
    for pill in value_pills::render(&filters.pills, handle, pills, cx) {
        bar = bar.child(pill);
    }
    bar = bar.child(
        h_flex()
            .flex_1()
            .min_w(px(TEXT_FILTER_MIN_WIDTH))
            .max_w(px(TEXT_FILTER_WIDTH))
            .gap_1()
            .items_center()
            .child(
                div().flex_1().min_w_0().child(
                    text_input(
                        &format!("{prefix}-filter-text"),
                        copy::FILTER_PLACEHOLDER,
                        input,
                    )
                    .disabled(!filters.enabled),
                ),
            )
            .child(
                note(
                    &format!("{prefix}-filter-hint"),
                    Role::Label,
                    strings::FILTER_KEY_HINT,
                )
                .text_xs()
                .text_color(crate::widgets::quiet_text(false, cx)),
            ),
    );
    if let Some(clear) = filters.clear {
        bar = bar.child(
            button(&format!("{prefix}-clear-filters"), copy::CLEAR_FILTERS)
                .disabled(!clear.enabled)
                .on_click(clear_and_focus(handle, pills.pending)),
        );
    }
    bar
}
