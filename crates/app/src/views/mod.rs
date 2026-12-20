pub mod assignee_picker;
pub mod attach_picker;
pub mod backlog;
pub mod backlog_menu;
pub mod board;
pub mod board_bar;
pub mod board_picker;
pub mod body_walk;
pub mod card_selection;
pub mod child_row;
pub mod child_rows;
pub mod comment;
pub mod content_edit;
pub mod count_tip;
pub mod create;
pub mod create_fields;
pub mod create_inputs;
pub mod description;
pub mod detail_pane;
pub mod dimmed;
pub mod drawn_page;
pub mod due_focus;
pub mod edge_scroll;
pub mod end_focus;
pub mod epic_list;
pub mod epic_pane;
pub mod epics_screen;
pub mod filter;
pub mod header;
pub mod highlight_scroll;
pub mod inline_input;
pub mod issue_groups;
pub mod issue_list;
pub mod issue_properties;
pub mod issues_toolbar;
pub mod layout;
pub mod list_end;
pub mod list_states;
pub mod option_list;
pub mod palette;
pub mod pane_focus;
pub mod progress_bar;
pub mod property_edit;
pub mod refused_filter;
pub mod scroll_bar;
pub mod selection;
pub mod session;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod sign_out_prompt;
pub mod status_change;
pub mod tick_picker;
pub mod type_picker;
pub mod undrawn;
pub mod value_panel;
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
