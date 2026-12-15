use std::rc::Rc;

use gpui::{App, Div, IntoElement as _, ParentElement as _, Styled as _, div};
use gpui_component::{h_flex, v_flex};
use j4m_core::CoreHandle;
use j4m_core::snapshot::BoardBarView;

use crate::views::count_tip::{CountControls, Opens, Query, count_anchor};
use crate::views::issues_toolbar::{self, Inputs};
use crate::views::refused_filter;
use crate::views::tick_picker::PickerControls;

pub struct BarControls<'a> {
    pub inputs: Inputs<'a>,
    pub pickers: PickerControls<'a>,
    pub count: CountControls<'a>,
}

pub fn render(
    bar: &BoardBarView,
    controls: &BarControls,
    count_prefix: &str,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let filters = issues_toolbar::filters(
        &bar.filters,
        controls.pickers,
        controls.inputs,
        None,
        (handle, cx),
    );
    let query = Query {
        jql: bar.jql.as_deref(),
        note: None,
    };
    let line = h_flex()
        .flex_none()
        .items_start()
        .gap_2()
        .child(div().flex_1().min_w_0().child(filters.into_any_element()))
        .children(bar.count.as_deref().map(|text| {
            count_anchor(
                count_prefix,
                text,
                bar.count_quiet,
                &query,
                Opens::Leftward,
                &controls.count,
                cx,
            )
            .flex_none()
        }));
    v_flex()
        .flex_none()
        .gap_2()
        .px_3()
        .pt_3()
        .child(line)
        .children(
            bar.refused
                .as_ref()
                .map(|line| refused_filter::render(line, controls.pickers.pending, handle, cx)),
        )
}
