use std::rc::Rc;

use gpui::{App, Div, Entity, IntoElement as _, ParentElement as _, Styled as _, div};
use gpui_component::h_flex;
use gpui_component::input::InputState;
use j4m_core::CoreHandle;
use j4m_core::snapshot::BoardBarView;

use crate::views::count_tip::{CountControls, Opens, Query, count_anchor};
use crate::views::issue_filters;
use crate::views::value_pills::PillControls;

pub struct BarControls<'a> {
    pub input: &'a Entity<InputState>,
    pub pills: PillControls<'a>,
    pub count: CountControls<'a>,
}

pub fn render(
    bar: &BoardBarView,
    controls: &BarControls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let filters = issue_filters::render(&bar.filters, controls.input, controls.pills, handle, cx);
    let query = Query {
        jql: bar.filters.jql.as_deref(),
        note: bar.filters.jql_note.as_deref(),
    };
    let prefix = controls.pills.bar.prefix();
    h_flex()
        .flex_none()
        .items_start()
        .gap_2()
        .px_3()
        .pt_3()
        .child(div().flex_1().min_w_0().child(filters.into_any_element()))
        .children(bar.count.as_deref().map(|text| {
            count_anchor(
                prefix,
                text,
                false,
                &query,
                Opens::Leftward,
                &controls.count,
                cx,
            )
            .flex_none()
        }))
}
