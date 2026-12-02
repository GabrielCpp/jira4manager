use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, WindowOptions};
use gpui_component::Root;
use j4m_core::{Core, Ports};

use crate::opener::Opener;
use crate::views::shell::Shell;

pub fn init(cx: &mut App) {
    crate::theme::init(cx);
    crate::views::backlog_menu::bind_keys(cx);
    crate::views::board_picker::bind_keys(cx);
    crate::views::body_walk::bind_keys(cx);
    crate::views::palette::bind_keys(cx);
}

pub fn run(ports: Ports, opener: Arc<dyn Opener>) {
    let handle = Rc::new(Core::start(ports));
    gpui_platform::application()
        .with_assets(crate::assets::AppAssets)
        .run(move |cx| {
            init(cx);
            cx.spawn(async move |cx| {
                let window = cx.open_window(WindowOptions::default(), |window, cx| {
                    let shell = cx.new(|cx| Shell::new(handle, opener, window, cx));
                    cx.new(|cx| Root::new(shell, window, cx))
                });
                if let Err(error) = window {
                    tracing::error!(%error, "the window did not open");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}
