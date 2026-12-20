use std::rc::Rc;

use gpui::{
    App, Div, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex};
use j4m_core::snapshot::{ChildFocus, ChildFocusMove, ChildRowView, MainView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::a11y;
use crate::views::child_rows::ChildRows;
use crate::views::description::Reveal;
use crate::views::issue_groups::category_icon;
use crate::views::layout::Band;
use crate::views::{CLOSE_ICON, SUMMARY_MIN_WIDTH, send};
use crate::widget::{Press, Row, avatar, button, note, pressable, saving_mark};

pub const HEADING_ID: &str = "epic-children-heading";
const TITLE_MIN_WIDTH: f32 = SUMMARY_MIN_WIDTH + 30.;
const ACTION_SIZE: f32 = 26.;

fn row_id(key: &str) -> String {
    format!("epic-child-{key}")
}

pub fn remove_id(key: &str) -> String {
    format!("{}-remove", row_id(key))
}

#[derive(IntoElement)]
pub struct ChildRow {
    key: String,
    row: Div,
    action: Option<Div>,
    holds_focus: bool,
    probe: Option<gpui::AnyElement>,
}

impl ChildRow {
    pub(super) fn new(
        child: &ChildRowView,
        focused: Option<&str>,
        reveal: &Reveal,
        measure: Option<&ChildRows>,
        handle: &Rc<CoreHandle>,
        cx: &App,
    ) -> Self {
        let id = row_id(&child.key);
        let action_id = remove_id(&child.key);
        let holds_focus = focused.is_some_and(|held| held == id || held == action_id);
        let row = reveal.track(id.clone(), row(&id, child, handle, cx));
        let action = child.remove.as_ref().map(|remove| {
            let handle = Rc::clone(handle);
            let key = child.key.clone();
            let action = button(&action_id, &remove.label)
                .icon_only(CLOSE_ICON)
                .ghost()
                .height(ACTION_SIZE)
                .tooltip(&remove.label)
                .disabled(!remove.enabled)
                .on_press(move |press, _, _| {
                    handle.send(Intent::RemoveChild {
                        key: key.clone(),
                        keyboard: press == Press::Keyboard,
                    });
                });
            reveal.track(action_id.clone(), action)
        });
        Self {
            key: child.key.clone(),
            row,
            action,
            holds_focus,
            probe: measure.map(|rows| rows.row_probe().into_any_element()),
        }
    }
}

impl RenderOnce for ChildRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = format!("{}-line", row_id(&self.key));
        let hover = window.use_keyed_state(
            SharedString::from(format!("{}-hover", row_id(&self.key))),
            cx,
            |_, _| false,
        );
        let drawn = self.holds_focus
            || *hover.read(cx)
            || !Band::of(window.viewport_size().width).pane_beside();
        let action = self.action.map(|action| {
            let slot = div().flex_none().child(action);
            if drawn {
                let selector = format!("{}-drawn", remove_id(&self.key));
                slot.debug_selector(move || selector)
            } else {
                slot.opacity(0.)
            }
        });
        let selector = line.clone();
        h_flex()
            .id(SharedString::from(line))
            .debug_selector(move || selector)
            .relative()
            .w_full()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(cx.theme().border)
            .on_hover(move |over, _, cx| {
                hover.update(cx, |hovered, cx| {
                    *hovered = *over;
                    cx.notify();
                });
            })
            .child(self.row.flex_1())
            .children(action)
            .children(self.probe)
    }
}

fn row(id: &str, child: &ChildRowView, handle: &Rc<CoreHandle>, cx: &App) -> Row {
    let kind = child.issue_type.as_deref().unwrap_or_default();
    let quiet = cx.theme().muted_foreground;
    let identity = h_flex()
        .flex_wrap()
        .gap_2()
        .max_w_full()
        .items_center()
        .child(
            note(&format!("{id}-type"), Role::Label, kind)
                .w(px(44.))
                .min_w_0()
                .truncate()
                .text_color(quiet),
        )
        .child({
            let selector = format!("{id}-key");
            div()
                .debug_selector(move || selector)
                .w(px(72.))
                .flex_none()
                .child(child.key.clone())
        })
        .child(category_icon(&format!("{id}-icon"), child.category, cx))
        .child(
            note(&format!("{id}-status"), Role::Label, &child.status)
                .w(px(84.))
                .flex_none()
                .truncate()
                .text_color(quiet),
        )
        .children(child.saving.then(|| saving_mark(id, quiet).flex_none()));
    let title = h_flex()
        .flex_1()
        .min_w(px(TITLE_MIN_WIDTH))
        .gap_2()
        .items_center()
        .child({
            let selector = format!("{id}-summary");
            div()
                .debug_selector(move || selector)
                .flex_1()
                .min_w(px(SUMMARY_MIN_WIDTH))
                .truncate()
                .child(child.summary.clone())
        })
        .child(avatar(
            &format!("{id}-assignee"),
            child.assignee.as_deref(),
            copy::UNASSIGNED,
            cx,
        ));
    pressable(id, &copy::open_child_label(&child.key))
        .on_click(send(
            handle,
            Intent::OpenChild {
                key: child.key.clone(),
            },
        ))
        .flex()
        .flex_wrap()
        .gap_2()
        .items_center()
        .py_1()
        .child(identity)
        .child(title)
}

fn place_id(place: &ChildFocus) -> String {
    match place {
        ChildFocus::Remove(key) => remove_id(key),
        ChildFocus::Heading => HEADING_ID.to_owned(),
    }
}

#[derive(Default)]
pub struct ChildRowFocus {
    held: Option<String>,
    seen: Option<u64>,
    due: Option<ChildFocusMove>,
}

impl ChildRowFocus {
    pub fn hold(&mut self, window: &Window) {
        self.held = a11y::focused_id(window);
    }

    #[must_use]
    pub fn held(&self) -> Option<&str> {
        self.held.as_deref()
    }

    pub fn apply(&mut self, main: Option<&MainView>, suppress_focus: bool) {
        let asked = main
            .and_then(|main| main.pane.as_ref())
            .and_then(|pane| pane.epic_parts.as_ref())
            .and_then(|parts| parts.focus.as_ref());
        if suppress_focus {
            if let Some(asked) = asked {
                self.seen = Some(asked.serial);
            }
            self.due = None;
            return;
        }
        if let Some(asked) = asked
            && self.seen.replace(asked.serial) != Some(asked.serial)
        {
            self.due = Some(asked.clone());
        }
    }

    #[must_use]
    pub fn is_due(&self) -> bool {
        self.due.is_some()
    }

    #[must_use]
    pub fn due_key(&self) -> Option<String> {
        match &self.due.as_ref()?.to {
            ChildFocus::Remove(key) => Some(key.clone()),
            ChildFocus::Heading => None,
        }
    }

    pub fn pay(&mut self, window: &mut Window, cx: &mut App) {
        let Some(asked) = self.due.take() else {
            return;
        };
        let still_there = asked
            .only_from
            .as_ref()
            .is_none_or(|from| a11y::focused_id(window) == Some(place_id(from)));
        if still_there {
            a11y::focus(&place_id(&asked.to), window, cx);
        }
    }
}
