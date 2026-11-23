#![allow(clippy::unwrap_used)]

mod support;

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AppContext as _, HeadlessAppContext, px, size};
use gpui_component::theme::{Theme, ThemeMode};
use gpui_component::{Root, init};
use image::RgbaImage;
use j4m_app::views::shell::Shell;
use j4m_core::snapshot::{IssuesState, PaneBody, PickerView, Screen};
use j4m_core::{Intent, Snapshot};
use jira_api::fake::{Call, Held};
use support::{EMAIL, SITE, Setup, TOKEN};

const STATES: [&str; 3] = ["sign-in", "issues-with-pane", "status-saving"];
const THEMES: [(&str, ThemeMode); 2] = [("light", ThemeMode::Light), ("dark", ThemeMode::Dark)];

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/screens/connect_and_change_first_issue");
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn first_row(snapshot: &Snapshot) -> String {
    let Screen::Main(main) = &snapshot.screen else {
        panic!("expected the main screen");
    };
    match &main.issues.as_ref().unwrap().state {
        IssuesState::Rows { rows, .. } => rows[0].key.clone(),
        other => panic!("expected rows, got {other:?}"),
    }
}

fn first_option(snapshot: &Snapshot) -> String {
    let Screen::Main(main) = &snapshot.screen else {
        panic!("expected the main screen");
    };
    match &main.pane.as_ref().unwrap().body {
        PaneBody::Shown {
            picker: PickerView::Ready { options, .. },
            ..
        } => options[0].status_id.clone(),
        other => panic!("expected a ready picker, got {other:?}"),
    }
}

fn draw(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle) -> RgbaImage {
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    cx.update_window(window, |_, window, app| window.draw(app).clear(app))
        .unwrap();
    cx.capture_screenshot(window).unwrap()
}

fn reach(rig: &support::Rig, state: &str) -> Option<Held> {
    if state == "sign-in" {
        return None;
    }
    rig.handle.send(Intent::SignIn {
        site: SITE.to_string(),
        email: EMAIL.to_string(),
        token: TOKEN.to_string(),
    });
    rig.quiet();
    let key = first_row(&rig.handle.latest());
    rig.handle.send(Intent::SelectIssue { key: key.clone() });
    rig.quiet();
    if state != "status-saving" {
        return None;
    }
    let status_id = first_option(&rig.handle.latest());
    let held = rig.hold(Call::RunTransition);
    rig.handle.send(Intent::PickStatus { key, status_id });
    rig.quiet();
    Some(held)
}

fn capture(state: &str, theme: (&str, ThemeMode)) -> RgbaImage {
    let rig = Setup::new().start();
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    cx.allow_parking();
    cx.update(init);
    cx.update(|app| {
        Theme::change(theme.1, None, app);
    });
    let handle = Rc::clone(&rig.handle);
    let window = cx
        .open_window(size(px(1100.0), px(720.0)), |window, app| {
            let shell = app.new(|cx| Shell::new(handle, window, cx));
            app.new(|cx| Root::new(shell, window, cx))
        })
        .unwrap();
    let held = reach(&rig, state);
    let image = draw(&mut cx, window.into());
    drop(held);
    image
}

#[test]
fn screens_are_written_in_both_themes() {
    let dir = out_dir();
    let mut backgrounds = Vec::new();
    for state in STATES {
        for theme in THEMES {
            let image = capture(state, theme);
            assert!(image.width() > 0 && image.height() > 0);
            image
                .save(dir.join(format!("{state}-{}.png", theme.0)))
                .unwrap();
            backgrounds.push((
                theme.0,
                state,
                *image.get_pixel(image.width() - 2, image.height() - 2),
            ));
        }
    }
    for (theme, state, pixel) in &backgrounds {
        let other = backgrounds
            .iter()
            .find(|(t, s, _)| s == state && t != theme)
            .unwrap();
        assert_ne!(pixel, &other.2, "{state} looks the same in both themes");
    }
}
