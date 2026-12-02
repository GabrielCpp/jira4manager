use gpui::{
    AnyElement, App, Div, Hsla, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Pixels, Role, Stateful, Styled as _, div, px, relative,
};
use gpui_component::spinner::Spinner;
use gpui_component::{ActiveTheme as _, Sizable as _, Size, h_flex};
use j4m_core::copy;
use j4m_core::snapshot::ProgressView;

use crate::widgets::{accent_color, note, region};

const AMBER_ON_DARK: u32 = 0x00e5_a50a;
const AMBER_ON_LIGHT: u32 = 0x00a1_6207;
const TRACK_HEIGHT: f32 = 6.;

#[must_use]
pub fn track_color(selected: bool, cx: &App) -> Hsla {
    if selected {
        cx.theme().background
    } else {
        cx.theme().muted
    }
}

#[must_use]
pub fn done_color() -> Hsla {
    accent_color()
}

#[must_use]
pub fn in_progress_color(cx: &App) -> Hsla {
    if cx.theme().is_dark() {
        gpui::rgb(AMBER_ON_DARK).into()
    } else {
        gpui::rgb(AMBER_ON_LIGHT).into()
    }
}

#[allow(clippy::cast_precision_loss)]
fn share(part: usize, total: usize) -> f32 {
    if total == 0 {
        0.
    } else {
        part.min(total) as f32 / total as f32
    }
}

fn segment(id: String, width: f32, color: Hsla) -> Div {
    div()
        .debug_selector(move || id)
        .h_full()
        .w(relative(width))
        .bg(color)
}

fn track(id: &str, done: f32, in_progress: f32, selected: bool, cx: &App) -> Div {
    let selector = format!("{id}-track");
    h_flex()
        .debug_selector(move || selector)
        .flex_1()
        .min_w(px(40.))
        .h(px(TRACK_HEIGHT))
        .rounded_full()
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().border)
        .bg(track_color(selected, cx))
        .child(segment(format!("{id}-done"), done, done_color()))
        .child(segment(
            format!("{id}-in-progress"),
            in_progress,
            in_progress_color(cx),
        ))
}

fn words(id: &str, text: &str, color: Hsla) -> Stateful<Div> {
    note(&format!("{id}-text"), Role::Label, text)
        .min_w_0()
        .truncate()
        .text_xs()
        .text_color(color)
}

fn line(id: &str, label: &str, role: Role) -> Stateful<Div> {
    let selector = id.to_owned();
    region(id, label, role)
        .debug_selector(move || selector)
        .flex()
        .items_center()
        .gap_2()
}

pub struct Look {
    pub selected: bool,
    pub counted_text: bool,
    pub text: Hsla,
    pub text_width: Option<Pixels>,
}

impl Look {
    fn column(&self, words: Stateful<Div>) -> Stateful<Div> {
        match self.text_width {
            Some(width) => words.w(width).flex_none(),
            None => words,
        }
    }
}

pub fn render(prefix: &str, view: &ProgressView, look: &Look, cx: &App) -> AnyElement {
    let id = format!("{prefix}-progress");
    match view {
        ProgressView::Loading => line(&id, copy::PROGRESS_LOADING, Role::Status)
            .child(
                Spinner::new()
                    .with_size(Size::XSmall)
                    .color(cx.theme().muted_foreground),
            )
            .into_any_element(),
        ProgressView::Counted {
            done,
            in_progress,
            total,
            text,
        } => {
            let label = copy::progress_label(*done, *in_progress, *total);
            let mut bar = line(&id, &label, Role::ProgressIndicator).child(track(
                &id,
                share(*done, *total),
                share(*in_progress, *total),
                look.selected,
                cx,
            ));
            if look.counted_text {
                bar = bar.child(look.column(words(&id, text, look.text)));
            }
            bar.into_any_element()
        }
        ProgressView::NoIssues => line(&id, copy::NO_ISSUES, Role::ProgressIndicator)
            .child(track(&id, 0., 0., look.selected, cx))
            .child(look.column(words(&id, copy::NO_ISSUES, look.text)))
            .into_any_element(),
        ProgressView::CountUnavailable => line(&id, copy::COUNT_UNAVAILABLE, Role::Status)
            .child(words(&id, copy::COUNT_UNAVAILABLE, look.text))
            .into_any_element(),
        ProgressView::Failed => line(&id, copy::PROGRESS_UNAVAILABLE, Role::Status)
            .child(words(&id, copy::PROGRESS_UNAVAILABLE, look.text))
            .into_any_element(),
    }
}
