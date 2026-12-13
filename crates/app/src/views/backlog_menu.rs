use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _,
    Pixels, Role, ScrollHandle, StatefulInteractiveElement as _, Styled as _, actions, anchored,
    deferred, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{BoardIntent, MenuSubject, MoveItemView, MoveMenuView, SectionKey};
use j4m_core::{CoreHandle, Intent};

use crate::a11y;
use crate::views::backlog::{Follow, MoveFollow};
use crate::widget::{
    Press, button, highlight_frame, list_keys, note, popover_panel, quiet_text, region,
};

pub const MENU_ID: &str = "move-menu";
pub const ITEM_PREFIX: &str = "move-menu-";
const CONTEXT: &str = "MoveMenu";
const WIDTH: f32 = 290.;

actions!(move_menu, [Leave]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", Leave, Some(CONTEXT)),
        KeyBinding::new("shift-tab", Leave, Some(CONTEXT)),
    ]);
}

#[derive(Clone)]
pub struct MenuControls {
    pub scroll: ScrollHandle,
    pub max_height: Pixels,
}

#[must_use]
pub fn highlighted_item(menu: &MoveMenuView) -> Option<(String, usize)> {
    menu.items
        .iter()
        .enumerate()
        .find(|(_, item)| item.highlighted)
        .map(|(at, item)| (item.id.clone(), at))
}

#[must_use]
pub fn opens_rightward(menu: &MoveMenuView) -> bool {
    menu.by_key || menu.subject == MenuSubject::Selection { row: None }
}

#[must_use]
pub fn opens_upward(menu: &MoveMenuView) -> bool {
    menu.subject == MenuSubject::Selection { row: None }
}

fn send(handle: &Rc<CoreHandle>, intent: BoardIntent) {
    handle.send(Intent::Board(intent));
}

fn item(
    subject: &MenuSubject,
    held: &MoveItemView,
    planned: Option<MoveFollow>,
    follow: &Follow,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let body = h_flex()
        .w_full()
        .gap_3()
        .justify_between()
        .items_center()
        .child(div().min_w_0().truncate().child(held.name.clone()))
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(quiet_text(held.highlighted, cx))
                .child(held.detail.clone()),
        );
    let id = held.id.clone();
    let subject = subject.clone();
    let to = held.to;
    let follow = Rc::clone(follow);
    let handle = Rc::clone(handle);
    let label = format!("{}, {}", held.name, held.detail);
    let option = button(&held.id, &label)
        .role(Role::MenuItem)
        .body(body)
        .on_press(move |by, window, _| {
            let on_focused =
                by == Press::Keyboard && a11y::focused_id(window).as_deref() == Some(id.as_str());
            follow.replace(planned.clone());
            let intent = match &subject {
                _ if on_focused => BoardIntent::ChooseMoveHighlight,
                MenuSubject::Row(key) => BoardIntent::MoveRow {
                    key: key.clone(),
                    to,
                },
                MenuSubject::Selection { .. } => BoardIntent::MoveSelection { to },
            };
            send(&handle, intent);
        });
    highlight_frame(h_flex(), held.highlighted, cx)
        .child(div().flex_1().child(option))
        .into_any_element()
}

pub fn render(
    menu: &MoveMenuView,
    controls: &MenuControls,
    follow: &Follow,
    planned: impl Fn(SectionKey) -> Option<MoveFollow>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    let items = menu
        .items
        .iter()
        .map(|held| item(&menu.subject, held, planned(held.to), follow, handle, cx));
    let list = region(MENU_ID, &menu.title, Role::Menu)
        .flex()
        .flex_col()
        .max_h(controls.max_height)
        .overflow_y_scroll()
        .track_scroll(&controls.scroll)
        .children(items);
    let out_handle = Rc::clone(handle);
    let panel = popover_panel(cx)
        .id("move-menu-panel")
        .occlude()
        .w(px(WIDTH))
        .shadow_lg()
        .text_size(px(13.))
        .child(
            note("move-menu-title", Role::Label, &menu.title)
                .text_xs()
                .text_color(cx.theme().muted_foreground),
        )
        .child(list)
        .on_mouse_down_out(move |_, _, cx| {
            send(&out_handle, BoardIntent::CloseMoveMenu);
            cx.stop_propagation();
        });
    let step_handle = Rc::clone(handle);
    let close_handle = Rc::clone(handle);
    let leave_handle = Rc::clone(handle);
    let keys = list_keys(
        div()
            .id("move-menu-anchor")
            .key_context(CONTEXT)
            .child(panel),
        move |down, _, _| send(&step_handle, BoardIntent::StepMoveMenu { down }),
        Rc::new(move || send(&close_handle, BoardIntent::CloseMoveMenu)),
        |_| true,
    )
    .on_action(move |_: &Leave, _, _| send(&leave_handle, BoardIntent::CloseMoveMenu));
    let corner = match (opens_upward(menu), opens_rightward(menu)) {
        (true, _) => Anchor::BottomLeft,
        (false, true) => Anchor::TopLeft,
        (false, false) => Anchor::TopRight,
    };
    deferred(anchored().anchor(corner).snap_to_window().child(keys))
        .with_priority(1)
        .into_any_element()
}
