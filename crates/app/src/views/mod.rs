pub mod attach_picker;
pub mod backlog;
pub mod backlog_menu;
pub mod board;
pub mod board_bar;
pub mod board_picker;
pub mod body_walk;
pub mod card_selection;
pub mod child_row;
pub mod comments;
pub mod content_editor;
pub mod count_tip;
pub mod create_dialog;
pub mod create_fields;
pub mod create_inputs;
pub mod description;
pub mod detail_pane;
pub mod drawn_page;
pub mod due_focus;
pub mod edge_scroll;
pub mod epic_pane;
pub mod epics_list;
pub mod epics_screen;
pub mod group_foot;
pub mod header;
pub mod highlight_scroll;
pub mod inline_input;
pub mod issue_filters;
pub mod issue_groups;
pub mod issue_properties;
pub mod issues_list;
pub mod issues_toolbar;
pub mod layout;
pub mod list_states;
pub mod option_list;
pub mod palette;
pub mod pane_focus;
pub mod progress_bar;
pub mod property_controls;
pub mod refused_filter;
pub mod scroll_bar;
pub mod selection_bar;
pub mod shell;
pub mod sidebar;
pub mod sign_in;
pub mod status_picker;
pub mod throttle_line;
pub mod value_pills;
pub mod windowed;

use std::rc::Rc;

use gpui::{App, Window};
use j4m_core::{CoreHandle, Intent};

pub const PLUS_ICON: &str = "icons/plus.svg";
pub const CLOSE_ICON: &str = "icons/close.svg";
pub const SUMMARY_MIN_WIDTH: f32 = 120.;

pub fn send(handle: &Rc<CoreHandle>, intent: Intent) -> impl Fn(&mut Window, &mut App) + 'static {
    let handle = Rc::clone(handle);
    move |_, _| handle.send(intent.clone())
}
