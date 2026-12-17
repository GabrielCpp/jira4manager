use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, Bounds};
use gpui_component::Root;
use j4m_core::{Core, Ports};

use crate::folder_picker::FolderPicker;
use crate::opener::Opener;
use crate::views::layout;
use crate::views::shell::Shell;

pub fn init(cx: &mut App) {
    cx.set_app_identity(crate::APP_NAME, crate::APP_NAME);
    crate::theme::init(cx);
    crate::views::backlog_menu::bind_keys(cx);
    crate::views::board_picker::bind_keys(cx);
    crate::views::body_walk::bind_keys(cx);
    crate::views::palette::bind_keys(cx);
}

pub fn run(ports: Ports, opener: Arc<dyn Opener>, picker: Arc<dyn FolderPicker>) {
    let handle = Rc::new(Core::start(ports));
    gpui_platform::application()
        .with_assets(crate::assets::AppAssets)
        .run(move |cx| {
            init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.spawn(async move |cx| {
                let options = cx.update(|cx| {
                    let area = cx
                        .primary_display()
                        .map(|display| display.visible_bounds().size);
                    layout::window_options(Bounds::centered(None, layout::launch_size(area), cx))
                });
                let window = cx.open_window(options, |window, cx| {
                    let shell = cx.new(|cx| Shell::new(handle, opener, picker, window, cx));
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
