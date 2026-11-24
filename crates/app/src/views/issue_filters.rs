use std::rc::Rc;

use gpui::{
    App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Role, Styled as _,
    Window, div, px,
};
use gpui_component::input::InputState;
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{FilterBarView, TypeChip};
use j4m_core::{CoreHandle, Intent, copy};

use crate::strings;
use crate::views::send;
use crate::views::value_pills::{self, FocusTarget, Pending, PillControls};
use crate::widgets::{button, note, region, text_input};

const TEXT_FILTER_WIDTH: f32 = 232.;
const TEXT_FILTER_MIN_WIDTH: f32 = 172.;

pub fn clear_and_focus(
    handle: &Rc<CoreHandle>,
    pending: &Pending,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let handle = Rc::clone(handle);
    let pending = Rc::clone(pending);
    move |_, _| {
        pending.set(Some(FocusTarget::Pill(j4m_core::snapshot::Pill::Epic)));
        handle.send(Intent::ClearFilters);
    }
}

fn chip_id(chip: &TypeChip) -> String {
    match &chip.id {
        None => "issues-type-all".to_string(),
        Some(id) => format!("issues-type-{id}"),
    }
}

fn letter(chip: &TypeChip, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let id = format!("issues-letter-{}", chip_id(chip));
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
    chip: &TypeChip,
    enabled: bool,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .gap_1()
        .items_center()
        .child(letter(chip, cx))
        .child(
            button(&chip_id(chip), &chip.name)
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
    let _scope = crate::a11y::enter("issues-filters");
    let mut bar = region("issues-filters", strings::FILTERS, Role::Group)
        .debug_selector(|| "issues-filters".to_owned())
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2();
    for chip in &filters.types {
        bar = bar.child(type_chip(chip, filters.enabled, handle, cx));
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
                    text_input("issues-filter-text", copy::FILTER_PLACEHOLDER, input)
                        .disabled(!filters.enabled),
                ),
            )
            .child(
                note("issues-filter-hint", Role::Label, strings::FILTER_KEY_HINT)
                    .text_xs()
                    .text_color(crate::widgets::quiet_text(false, cx)),
            ),
    );
    if let Some(clear) = filters.clear {
        bar = bar.child(
            button("issues-clear-filters", copy::CLEAR_FILTERS)
                .disabled(!clear.enabled)
                .on_click(clear_and_focus(handle, pills.pending)),
        );
    }
    bar
}
