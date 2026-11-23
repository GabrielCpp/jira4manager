use std::rc::Rc;

use gpui::{AppContext as _, WindowOptions};
use gpui_component::Root;
use j4m_core::{Core, Ports};

use crate::views::shell::Shell;

pub fn run(ports: Ports) {
    let handle = Rc::new(Core::start(ports));
    gpui_platform::application()
        .with_assets(gpui_kit_assets::Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            cx.spawn(async move |cx| {
                let opened = cx.open_window(WindowOptions::default(), |window, cx| {
                    let shell = cx.new(|cx| Shell::new(handle, window, cx));
                    cx.new(|cx| Root::new(shell, window, cx))
                });
                if let Err(error) = opened {
                    tracing::error!(%error, "the window did not open");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}
