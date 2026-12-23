use std::rc::Rc;

use gpui::{
    App, AppContext as _, Entity, IntoElement, ParentElement as _, Role, Styled as _, Window, div,
};
use gpui_component::input::InputState;
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::SignInView;
use j4m_core::{CoreHandle, Intent, copy, shows_atlassian_suffix};

use crate::views::send;
use crate::widget::{button, danger_text, field_label, link, note, region, text_input};
use crate::{a11y, strings};

#[derive(Clone)]
pub struct Form {
    pub site: Entity<InputState>,
    pub email: Entity<InputState>,
    pub token: Entity<InputState>,
}

impl Form {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            site: cx.new(|cx| InputState::new(window, cx).placeholder(strings::SITE_PLACEHOLDER)),
            email: cx.new(|cx| InputState::new(window, cx)),
            token: cx.new(|cx| InputState::new(window, cx).masked(true)),
        }
    }

    #[must_use]
    pub fn intent(&self, cx: &App) -> Intent {
        Intent::SignIn {
            site: self.site.read(cx).value().to_string(),
            email: self.email.read(cx).value().to_string(),
            token: self.token.read(cx).value().to_string(),
        }
    }
}

fn site_row(view: &SignInView, form: &Form, cx: &App) -> impl IntoElement {
    let field = div().flex_1().child(
        text_input("site", strings::SITE, &form.site)
            .invalid(view.site_marked)
            .tab_index(1),
    );
    let row = h_flex().gap_2().items_center().w_full().child(field);
    let row = if shows_atlassian_suffix(&form.site.read(cx).value()) {
        row.child(
            note("site-suffix", Role::Paragraph, strings::SITE_SUFFIX)
                .text_color(cx.theme().muted_foreground),
        )
    } else {
        row
    };
    labelled("site", strings::SITE, row)
}

fn labelled(id: &str, label: &str, field: impl IntoElement) -> impl IntoElement {
    v_flex().gap_1().child(field_label(id, label)).child(field)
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
        .child(site_row(view, form, cx))
        .child(
            note("site-hint", Role::Paragraph, strings::SITE_HINT)
                .text_sm()
                .text_color(cx.theme().muted_foreground),
        )
        .child(labelled(
            "email",
            strings::EMAIL,
            text_input("email", strings::EMAIL, &form.email).tab_index(2),
        ))
        .child(labelled(
            "token",
            strings::API_TOKEN,
            text_input("token", strings::API_TOKEN, &form.token)
                .password()
                .invalid(view.token_marked)
                .tab_index(3),
        ))
        .child(
            link("token-link", strings::TOKEN_LINK, copy::TOKEN_URL)
                .tab_index(5)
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
            column.child(note("sign-in-error", Role::Alert, error).text_color(danger_text(cx)));
    }
    region("sign-in-form", strings::SIGN_IN_TITLE, Role::Form).child(column)
}
