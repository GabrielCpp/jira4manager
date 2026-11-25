use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Canvas, DispatchPhase, Entity, FocusHandle, Focusable as _, InteractiveElement,
    MouseUpEvent, ParentElement, Styled as _, Window, canvas,
};
use gpui_component::input::InputState;

pub struct InlineInput<T> {
    pub state: Entity<InputState>,
    pressed_out: Rc<Cell<bool>>,
    shown: Option<T>,
}

impl<T: PartialEq> InlineInput<T> {
    pub fn new(state: Entity<InputState>) -> Self {
        Self {
            state,
            pressed_out: Rc::default(),
            shown: None,
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.read(cx).focus_handle(cx)
    }

    pub fn sync(
        &mut self,
        open: Option<(T, String)>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<T> {
        let Some((token, text)) = open else {
            self.pressed_out.set(false);
            return self.shown.take();
        };
        if self.shown.as_ref() != Some(&token) {
            self.shown = Some(token);
            self.pressed_out.set(false);
            self.state
                .update(cx, |state, cx| state.set_value(text, window, cx));
            let focus = self.focus_handle(cx);
            window.focus(&focus, cx);
        }
        None
    }

    pub fn was_left(&self, window: &Window, cx: &App) -> bool {
        !self.pressed_out.get() && !self.state.read(cx).has_selection_focus(window, cx)
    }

    pub fn leave_on_press_outside<E: InteractiveElement + ParentElement>(
        &self,
        wrapper: E,
        leave: impl Fn(&mut Window, &mut App) + 'static,
    ) -> E {
        let pressed_out = Rc::clone(&self.pressed_out);
        wrapper
            .on_mouse_down_out(move |_, _, _| pressed_out.set(true))
            .child(self.on_release_outside(leave))
    }

    fn on_release_outside(&self, leave: impl Fn(&mut Window, &mut App) + 'static) -> Canvas<()> {
        let state = self.state.clone();
        let pressed_out = Rc::clone(&self.pressed_out);
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture
                        && pressed_out.replace(false)
                        && !menu_focused(&state, window, cx)
                    {
                        leave(window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}

fn menu_focused(state: &Entity<InputState>, window: &Window, cx: &App) -> bool {
    let input = state.read(cx);
    input.has_selection_focus(window, cx) && !input.focus_handle(cx).is_focused(window)
}
