use std::rc::Rc;

use gpui::App;
use gpui_component::theme::{Theme, ThemeConfig, ThemeMode};

pub const DIMMED: f32 = 0.6;

pub fn init(cx: &mut App) {
    gpui_component::init(cx);
    let theme = Theme::global_mut(cx);
    theme.light_theme = with_visible_ring(&theme.light_theme);
    theme.dark_theme = with_visible_ring(&theme.dark_theme);
    let mode = theme.mode;
    Theme::change(mode, None, cx);
}

fn with_visible_ring(config: &Rc<ThemeConfig>) -> Rc<ThemeConfig> {
    let mut config = ThemeConfig::clone(config);
    config.colors.ring.clone_from(&config.colors.foreground);
    Rc::new(config)
}

pub fn switch(cx: &mut App) {
    let next = if Theme::global(cx).mode == ThemeMode::Dark {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    Theme::change(next, None, cx);
    cx.refresh_windows();
}
