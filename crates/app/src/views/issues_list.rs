use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement, ListState,
    ParentElement as _, Role, Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::input::InputState;
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{IssuesState, IssuesView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::issue_groups::{self, Entry as GroupEntry};
use crate::views::issues_toolbar::CountControls;
use crate::views::value_pills::{LabelPress, Pending, PillControls};
use crate::views::{issue_filters, issues_toolbar, send};
use crate::widgets::{button, focus_ring, note, region, ring_color, select};
use crate::{a11y, strings};

#[must_use]
pub fn highlighted(issues: &IssuesView) -> Option<String> {
    let IssuesState::Groups { groups, .. } = &issues.state else {
        return None;
    };
    groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.selected)
        .map(|row| row.key.clone())
}

#[must_use]
pub fn row_index(issues: &IssuesView) -> Option<usize> {
    let IssuesState::Groups {
        groups,
        cap_notice,
        banner,
        ..
    } = &issues.state
    else {
        return None;
    };
    let mut at = usize::from(*cap_notice) + usize::from(banner.is_some());
    for group in groups {
        at += 1;
        for row in &group.rows {
            if row.selected {
                return Some(at);
            }
            at += 1;
        }
    }
    None
}

pub const ROW_HINT: gpui::Pixels = px(32.);
pub const OVERDRAW: gpui::Pixels = px(200.);

#[derive(Clone)]
enum Entry {
    Cap,
    Banner(String),
    Group(Box<GroupEntry>),
    More,
}

fn entries(state: &IssuesState) -> Vec<Entry> {
    let IssuesState::Groups {
        groups,
        cap_notice,
        loading_more,
        banner,
    } = state
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if *cap_notice {
        out.push(Entry::Cap);
    }
    if let Some(message) = banner {
        out.push(Entry::Banner(message.clone()));
    }
    out.extend(
        issue_groups::entries(
            groups
                .iter()
                .map(|group| (&group.head, group.rows.as_slice())),
        )
        .into_iter()
        .map(|entry| Entry::Group(Box::new(entry))),
    );
    if *loading_more {
        out.push(Entry::More);
    }
    out
}

#[must_use]
pub fn entry_count(issues: &IssuesView) -> usize {
    let IssuesState::Groups {
        groups,
        cap_notice,
        loading_more,
        banner,
    } = &issues.state
    else {
        return 0;
    };
    usize::from(*cap_notice)
        + usize::from(banner.is_some())
        + groups
            .iter()
            .map(|group| 1 + group.rows.len())
            .sum::<usize>()
        + usize::from(*loading_more)
}

fn render_entry(
    entry: &Entry,
    handle: &Rc<CoreHandle>,
    press: &LabelPress,
    compact: bool,
    cx: &App,
) -> AnyElement {
    match entry {
        Entry::Cap => note("issues-cap", Role::Status, copy::CAP_NOTICE)
            .pb_1()
            .into_any_element(),
        Entry::Banner(message) => div()
            .pb_1()
            .child(banner_line(message, handle, cx))
            .into_any_element(),
        Entry::Group(entry) => issue_groups::render(entry, handle, press, compact, cx),
        Entry::More => note("issues-more", Role::Status, copy::LOADING_MORE_ISSUES)
            .pt_1()
            .text_color(cx.theme().muted_foreground)
            .into_any_element(),
    }
}

pub struct Controls<'a> {
    pub rows: &'a ListState,
    pub filter: &'a Entity<InputState>,
    pub list_focus: &'a FocusHandle,
    pub pills: PillControls<'a>,
    pub list_focused: bool,
    pub compact_rows: bool,
    pub count: CountControls<'a>,
}

pub fn render(
    issues: &IssuesView,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let _scope = a11y::enter("issues");
    let toolbar = issues_toolbar::render(
        &issues.toolbar,
        controls.filter,
        controls.pills,
        &controls.count,
        handle,
        cx,
    );
    let list_focus = controls.list_focus.clone().tab_index(0).tab_stop(true);
    let windowed = matches!(issues.state, IssuesState::Groups { .. });
    let mut list = select("issue-list", strings::ISSUE_LIST)
        .relative()
        .flex_1()
        .min_h_0()
        .track_focus(&list_focus);
    if !windowed {
        list = list.overflow_y_scroll();
    }
    let stored = list_focus.clone();
    a11y::update("issue-list", |node| node.focus = Some(stored));
    match &issues.state {
        IssuesState::Loading => {
            list = list
                .child(note(
                    "issues-loading",
                    Role::Status,
                    &copy::loading_issues_in(&issues.project_name),
                ))
                .child(placeholders(cx));
        }
        IssuesState::Groups { .. } => {
            let shown = Rc::new(entries(&issues.state));
            let handle = Rc::clone(handle);
            let press = Rc::clone(controls.pills.label_press);
            let compact = controls.compact_rows;
            list = list.child(
                gpui::list(controls.rows.clone(), move |at, _, cx| {
                    let _scope = a11y::enter("issues");
                    render_entry(&shown[at], &handle, &press, compact, cx)
                })
                .size_full(),
            );
        }
        IssuesState::Empty { banner } => {
            if let Some(message) = banner {
                list = list.child(banner_line(message, handle, cx));
            }
            list = list.child(empty(&issues.project_name, handle, cx));
        }
        IssuesState::NoMatch {
            line,
            cap_notice,
            loading_more,
            banner,
        } => {
            if *cap_notice {
                list = list.child(note("issues-cap", Role::Status, copy::CAP_NOTICE).pb_1());
            }
            if let Some(message) = banner {
                list = list.child(banner_line(message, handle, cx).mb_1());
            }
            list = list.child(no_match(line, controls.pills.pending, handle, cx));
            if *loading_more {
                list = list.child(
                    note("issues-more", Role::Status, copy::LOADING_MORE_ISSUES)
                        .pt_1()
                        .text_color(cx.theme().muted_foreground),
                );
            }
        }
        IssuesState::Failed(message) => {
            list = failure(list, message, handle, cx);
        }
    }
    let ring = controls.list_focused.then(|| focus_ring(ring_color(cx)));
    v_flex()
        .flex_1()
        .min_h_0()
        .p_3()
        .gap_2()
        .child(toolbar)
        .child(
            v_flex()
                .relative()
                .flex_1()
                .min_h_0()
                .child(list)
                .children(ring),
        )
}

fn banner_line(message: &str, handle: &Rc<CoreHandle>, cx: &App) -> Stateful<Div> {
    region("issues-banner", message, Role::Alert)
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .border_1()
        .border_color(cx.theme().danger)
        .rounded_md()
        .text_color(cx.theme().foreground)
        .child(message.to_owned())
        .child(
            button("issues-retry", strings::TRY_AGAIN).on_click(send(handle, Intent::RetryIssues)),
        )
}

fn glyph(mark: &'static str, color: gpui::Hsla) -> Div {
    div()
        .w(px(28.))
        .h(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(color)
        .text_color(color)
        .child(mark)
}

fn placeholders(cx: &App) -> Div {
    let mut bars = v_flex().gap_1();
    for _ in 0..9 {
        bars = bars.child(
            h_flex()
                .h(px(32.))
                .px_2()
                .gap_3()
                .items_center()
                .child(
                    div()
                        .w(px(90.))
                        .h(px(10.))
                        .rounded_sm()
                        .bg(cx.theme().muted),
                )
                .child(div().flex_1().h(px(10.)).rounded_sm().bg(cx.theme().muted)),
        );
    }
    bars
}

fn empty(name: &str, handle: &Rc<CoreHandle>, cx: &App) -> Stateful<Div> {
    let heading = copy::no_open_issues_in(name);
    region("issues-empty", &heading, Role::Status)
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_6()
        .child(glyph("✓", cx.theme().muted_foreground))
        .child(
            note("issues-empty-heading", Role::Heading, &heading).text_color(cx.theme().foreground),
        )
        .child(button("issues-new", copy::NEW_ISSUE).on_click(send(handle, Intent::OpenCreate)))
}

fn no_match(line: &str, pending: &Pending, handle: &Rc<CoreHandle>, cx: &App) -> Stateful<Div> {
    region("issues-no-match", line, Role::Status)
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_6()
        .child(glyph("∅", cx.theme().muted_foreground))
        .child(note("issues-no-match-line", Role::Heading, line).text_color(cx.theme().foreground))
        .child(
            note("issues-no-match-hint", Role::Paragraph, copy::NO_MATCH_HINT)
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            button("issues-no-match-clear", copy::CLEAR_FILTERS)
                .on_click(issue_filters::clear_and_focus(handle, pending)),
        )
}

fn failure(list: Stateful<Div>, line: &str, handle: &Rc<CoreHandle>, cx: &App) -> Stateful<Div> {
    let label = format!("{}. {line}", copy::ISSUES_FAILED);
    let alert = region("issues-error", &label, Role::Alert)
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_6()
        .child(glyph("!", cx.theme().danger))
        .child(
            note("issues-error-heading", Role::Heading, copy::ISSUES_FAILED)
                .text_color(cx.theme().foreground),
        )
        .child(
            note("issues-error-line", Role::Paragraph, line)
                .text_color(cx.theme().muted_foreground),
        );
    list.child(alert).child(
        button("issues-retry", strings::TRY_AGAIN).on_click(send(handle, Intent::RetryIssues)),
    )
}
