use std::rc::Rc;

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, Styled as _, Subscription, Window, div,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{MainView, MessageKind, ProjectsView, Screen};
use j4m_core::{CoreEvent, CoreHandle, Intent, Snapshot, copy};

use crate::views::sign_in::Form;
use crate::views::{detail_pane, header, issues_list, send, sidebar, sign_in};
use crate::widgets::{button, note, region};
use crate::{a11y, strings};

pub struct Shell {
    handle: Rc<CoreHandle>,
    snapshot: Snapshot,
    form: Form,
    form_revision: Option<u64>,
    token_reset: Option<u64>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(handle: Rc<CoreHandle>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let site = cx.new(|cx| InputState::new(window, cx).placeholder(strings::SITE_PLACEHOLDER));
        let email = cx.new(|cx| InputState::new(window, cx));
        let token = cx.new(|cx| InputState::new(window, cx).masked(true));
        let form = Form { site, email, token };
        let mut subscriptions = Vec::new();
        for state in [&form.site, &form.email, &form.token] {
            subscriptions.push(Self::subscribe_enter(state, &form, &handle, window, cx));
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut shell = Self {
            snapshot: handle.latest(),
            handle,
            form,
            form_revision: None,
            token_reset: None,
            focus,
            _subscriptions: subscriptions,
        };
        shell.sync_form(window, cx);
        Self::watch(&shell.handle, window, cx);
        shell
    }

    fn subscribe_enter(
        state: &Entity<InputState>,
        form: &Form,
        handle: &Rc<CoreHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let form = form.clone();
        let handle = Rc::clone(handle);
        cx.subscribe_in(state, window, move |_, _, event: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                handle.send(form.intent(cx));
            }
        })
    }

    fn watch(handle: &Rc<CoreHandle>, window: &mut Window, cx: &mut Context<Self>) {
        let snapshots = handle.snapshots();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(snapshot) = snapshots.recv().await {
                let applied = this.update_in(cx, |shell, window, cx| {
                    shell.apply(snapshot, window, cx);
                });
                if applied.is_err() {
                    break;
                }
            }
        })
        .detach();
        let events = handle.events();
        cx.spawn(async move |this, cx| {
            while let Ok(CoreEvent::OpenUrl(url)) = events.recv().await {
                if this.update(cx, |_, cx| cx.open_url(&url)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    #[must_use]
    pub fn form(&self) -> &Form {
        &self.form
    }

    fn sync_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Screen::SignIn(view) = self.snapshot.screen.clone() else {
            return;
        };
        if self.form_revision != Some(view.form_revision) {
            self.form_revision = Some(view.form_revision);
            self.form
                .site
                .update(cx, |state, cx| state.set_value(view.site, window, cx));
            self.form
                .email
                .update(cx, |state, cx| state.set_value(view.email, window, cx));
        }
        if self.token_reset != Some(view.token_reset) {
            self.token_reset = Some(view.token_reset);
            self.form
                .token
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
    }

    fn apply(&mut self, snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        self.snapshot = snapshot;
        self.sync_form(window, cx);
        cx.notify();
    }

    fn pane_open(&self) -> bool {
        matches!(&self.snapshot.screen, Screen::Main(main) if main.pane.is_some())
    }

    fn main_area(&self, main: &MainView, cx: &gpui::App) -> impl IntoElement {
        let mut area = v_flex().flex_1().h_full().min_h_0();
        match &main.projects {
            ProjectsView::Failed(message) => {
                area = area.child(div().p_3().child(
                    note("projects-error", Role::Alert, message).text_color(cx.theme().danger),
                ));
            }
            ProjectsView::NoProject => {
                area = area.child(div().p_3().child(note(
                    "no-project",
                    Role::Status,
                    copy::NO_PROJECT,
                )));
            }
            ProjectsView::Loading => {
                area = area.child(div().p_3().child(note(
                    "main-loading",
                    Role::Status,
                    strings::LOADING_PROJECTS,
                )));
            }
            ProjectsView::Loaded(_) => {
                if let Some(issues) = &main.issues {
                    area = area.child(issues_list::render(issues, &self.handle, cx));
                }
            }
        }
        area
    }

    fn main(&self, main: &MainView, cx: &gpui::App) -> impl IntoElement {
        let mut layout = h_flex()
            .flex_1()
            .w_full()
            .child(sidebar::render(
                &main.projects,
                main.signing_out,
                &self.handle,
                cx,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_h_0()
                    .child(header::render(main.header.as_ref()))
                    .child(self.main_area(main, cx)),
            );
        if let Some(pane) = &main.pane {
            layout = layout.child(detail_pane::render(pane, &self.handle, cx));
        }
        layout
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        a11y::begin_frame(window);
        let message = match &self.snapshot.message {
            Some(message) => {
                let role = match message.kind {
                    MessageKind::Confirmation => Role::Status,
                    MessageKind::Failure => Role::Alert,
                };
                let color = match message.kind {
                    MessageKind::Confirmation => cx.theme().success,
                    MessageKind::Failure => cx.theme().danger,
                };
                let text = note("message", role, &message.text)
                    .px_3()
                    .py_1()
                    .text_color(color);
                match &message.browse {
                    Some(key) => h_flex()
                        .child(text)
                        .child(
                            button("message-open-in-browser", strings::OPEN_IN_BROWSER).on_click(
                                send(&self.handle, Intent::OpenInBrowser { key: key.clone() }),
                            ),
                        )
                        .child(
                            button("message-dismiss", strings::DISMISS)
                                .on_click(send(&self.handle, Intent::DismissMessage)),
                        )
                        .into_any_element(),
                    None => text.into_any_element(),
                }
            }
            None => region("message", strings::MESSAGE_SLOT, Role::Status).into_any_element(),
        };
        let body = match &self.snapshot.screen {
            Screen::Checking => v_flex()
                .flex_1()
                .p_6()
                .child(note("checking", Role::Status, strings::CHECKING_SESSION))
                .into_any_element(),
            Screen::SignIn(view) => v_flex()
                .flex_1()
                .items_center()
                .child(sign_in::render(view, &self.form, &self.handle, cx))
                .into_any_element(),
            Screen::Main(main) => self.main(main, cx).into_any_element(),
        };
        let handle = Rc::clone(&self.handle);
        let pane_open = self.pane_open();
        v_flex()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_key_down(move |event, _, _| {
                if pane_open && event.keystroke.key == "escape" {
                    handle.send(Intent::ClosePane);
                }
            })
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(message)
            .child(body)
    }
}
