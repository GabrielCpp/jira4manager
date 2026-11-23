use std::rc::Rc;

use gpui::{App, Entity, IntoElement, ParentElement as _, Role, Styled as _, div};
use gpui_component::input::InputState;
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::SignInView;
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::send;
use crate::widgets::{button, link, note, region, text_input};
use crate::{a11y, strings};

#[derive(Clone)]
pub struct Form {
    pub site: Entity<InputState>,
    pub email: Entity<InputState>,
    pub token: Entity<InputState>,
}

impl Form {
    #[must_use]
    pub fn intent(&self, cx: &App) -> Intent {
        Intent::SignIn {
            site: self.site.read(cx).value().to_string(),
            email: self.email.read(cx).value().to_string(),
            token: self.token.read(cx).value().to_string(),
        }
    }
}

pub fn render(
    view: &SignInView,
    form: &Form,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("sign-in");
    let submit = {
        let handle = Rc::clone(handle);
        let form = form.clone();
        move |_: &mut gpui::Window, app: &mut App| handle.send(form.intent(app))
    };
    let label = if view.checking {
        strings::SIGN_IN_CHECKING
    } else {
        strings::SIGN_IN
    };
    let mut column = v_flex()
        .gap_3()
        .p_6()
        .w_full()
        .max_w(gpui::px(480.))
        .child(div().text_xl().child(strings::SIGN_IN_TITLE))
        .child(text_input("site", strings::SITE, &form.site).tab_index(1))
        .child(text_input("email", strings::EMAIL, &form.email).tab_index(2))
        .child(
            text_input("token", strings::API_TOKEN, &form.token)
                .password()
                .invalid(view.token_marked)
                .tab_index(3),
        )
        .child(
            link("token-link", strings::TOKEN_LINK, copy::TOKEN_URL)
                .tab_stop(false)
                .on_click(send(handle, Intent::OpenTokenLink)),
        )
        .child(
            note("token-expiry", Role::Paragraph, strings::TOKEN_EXPIRY_NOTE)
                .text_sm()
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            button("sign-in", label)
                .primary()
                .disabled(view.checking)
                .tab_index(4)
                .on_click(submit),
        );
    if let Some(error) = &view.error {
        column =
            column.child(note("sign-in-error", Role::Alert, error).text_color(cx.theme().danger));
    }
    region("sign-in-form", strings::SIGN_IN_TITLE, Role::Form).child(column)
}
