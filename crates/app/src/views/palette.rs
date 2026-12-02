use std::rc::Rc;

use gpui::{
    App, Entity, InteractiveElement as _, IntoElement, KeyBinding, Keystroke, MouseButton,
    ParentElement as _, Role, ScrollHandle, Styled as _, actions, deferred, div, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::input::InputState;
use j4m_core::snapshot::{PaletteIntent, PaletteView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::option_list::{self, ListActions};
use crate::widgets::region;

pub const PREFIX: &str = "palette";
pub const DIALOG_ID: &str = "command-palette";
const CONTEXT: &str = "Palette";
const WIDTH: f32 = 560.;
const TOP: f32 = 96.;
const PRIORITY: usize = 4;

actions!(palette, [Stay]);

pub const ACTIONS: ListActions = ListActions {
    search: |text| Intent::Palette(PaletteIntent::Search { text, revision: 0 }),
    choose_highlighted: Intent::Palette(PaletteIntent::ChooseHighlighted),
    choose: |token| Intent::Palette(PaletteIntent::Choose { token }),
    step: |down| Intent::Palette(PaletteIntent::Step { down }),
    retry: Intent::Palette(PaletteIntent::Close),
    close: Intent::Palette(PaletteIntent::Close),
    clear: None,
    loading: option_list::loading_line,
};

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", Stay, Some(CONTEXT)),
        KeyBinding::new("shift-tab", Stay, Some(CONTEXT)),
    ]);
}

#[must_use]
pub fn chord(keystroke: &Keystroke, mac: bool) -> bool {
    let held = keystroke.modifiers;
    let secondary = if mac {
        held.platform && !held.control
    } else {
        held.control && !held.platform
    };
    keystroke.key == "k" && secondary && !held.shift && !held.alt && !held.function
}

pub fn render(
    view: &PaletteView,
    search: &Entity<InputState>,
    scroll: &ScrollHandle,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let scope = a11y::enter(DIALOG_ID);
    let panel = option_list::panel(&view.list, PREFIX, &ACTIONS, search, scroll, handle, cx);
    drop(scope);
    let card = region(DIALOG_ID, copy::PALETTE, Role::Dialog)
        .key_context(CONTEXT)
        .occlude()
        .w(px(WIDTH))
        .max_w_full()
        .on_action(|_: &Stay, _, cx| cx.stop_propagation())
        .child(panel);
    let close = Rc::clone(handle);
    deferred(
        div()
            .id("palette-scrim")
            .debug_selector(|| "palette-scrim".to_owned())
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_start()
            .justify_center()
            .px_4()
            .pt(px(TOP))
            .bg(cx.theme().overlay)
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                close.send(Intent::Palette(PaletteIntent::Close));
                cx.stop_propagation();
            })
            .child(card),
    )
    .with_priority(PRIORITY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord_of(text: &'static str, mac: bool) -> bool {
        chord(&Keystroke::parse(text).unwrap(), mac)
    }

    #[test]
    fn the_platforms_secondary_modifier_alone_with_k_is_the_chord() {
        assert!(chord_of("ctrl-k", false));
        assert!(chord_of("cmd-k", true));
    }

    #[test]
    fn the_other_modifier_or_an_extra_one_is_not_the_chord() {
        assert!(!chord_of("cmd-k", false));
        assert!(!chord_of("ctrl-k", true));
        assert!(!chord_of("ctrl-shift-k", false));
        assert!(!chord_of("ctrl-alt-k", false));
        assert!(!chord_of("cmd-shift-k", true));
        assert!(!chord_of("k", false));
        assert!(!chord_of("ctrl-j", false));
        assert!(!chord_of("ctrl-cmd-k", false));
    }
}
