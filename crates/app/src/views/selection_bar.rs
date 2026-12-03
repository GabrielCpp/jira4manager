use std::rc::Rc;

use gpui::{App, FontWeight, IntoElement, ParentElement as _, Role, Styled as _, div, px};
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::{BacklogView, BoardIntent, MenuSubject, SelectionView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::backlog::{self, Controls};
use crate::views::layout::BarFit;
use crate::views::send;
use crate::widgets::{button, note, region};

pub const BAR_ID: &str = "backlog-selection";
pub const BAR_PREFIX: &str = "backlog-selection-";
pub const MOVE_ID: &str = "backlog-selection-move";
const COUNT_ID: &str = "backlog-selection-count";
const CLEAR_ID: &str = "backlog-selection-clear";
pub const BAR_HEIGHT: f32 = 40.;
pub const BAR_GAP: f32 = 12.;

pub fn render(
    selection: &SelectionView,
    shown: &BacklogView,
    controls: &Controls,
    fit: BarFit,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let move_to = if selection.to_board {
        let run = Intent::Board(BoardIntent::MoveSelectionToBoard);
        selection.can_move.then(|| {
            button(MOVE_ID, copy::MOVE_TO_BOARD)
                .text(copy::MOVE_TO_BOARD)
                .height(26.)
                .on_click(send(handle, run))
        })
    } else {
        let open = Intent::Board(BoardIntent::OpenSelectionMenu { by_key: false });
        Some(
            button(MOVE_ID, copy::MOVE_SELECTION_LABEL)
                .text(copy::MOVE_TO)
                .height(26.)
                .disabled(!selection.can_move)
                .on_click(send(handle, open)),
        )
    };
    let clear = button(CLEAR_ID, copy::CLEAR_LIST);
    let clear = if fit.hint {
        clear.shortcut(copy::ESC_HINT)
    } else {
        clear
    };
    let clear = clear
        .height(26.)
        .on_click(send(handle, Intent::Board(BoardIntent::ClearSelection)));
    let anchor = shown
        .menu
        .as_ref()
        .filter(|menu| menu.subject == MenuSubject::Selection { row: None })
        .map(|menu| {
            let follow = controls.scroll.follow();
            backlog::anchored_menu(shown, menu, &controls.menu, follow, handle, cx)
        });
    let theme = cx.theme();
    region(BAR_ID, copy::SELECTION_BAR, Role::Region)
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .px_3()
        .w(px(fit.width))
        .h(px(BAR_HEIGHT))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .shadow_lg()
        .child(
            note(COUNT_ID, Role::Status, &selection.text)
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(v_flex().flex_none().children(anchor).children(move_to))
        .child(div().flex_none().child(clear))
}
