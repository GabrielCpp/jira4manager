use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement, ListState,
    ParentElement as _, Role, Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::input::InputState;
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::{GroupFoot, IssuesState, IssuesView, ListId};
use j4m_core::{CoreHandle, Intent, copy};

use crate::theme::DIMMED;
use crate::views::count_tip::CountControls;
use crate::views::issue_groups::{self, Entry as GroupEntry};
use crate::views::layout::RowFit;
use crate::views::list_states::{self, Failure, centered, glyph, placeholders, retry_button};
use crate::views::value_pills::{LabelPress, Pending, PillControls};
use crate::views::{
    group_foot, issue_filters, issues_toolbar, refused_filter, send, throttle_line,
};
use crate::widgets::{button, focus_ring, note, ring_color, select};
use crate::{a11y, strings};

#[must_use]
pub fn highlighted(issues: &IssuesView) -> Option<String> {
    issues.highlighted().map(str::to_owned)
}

#[must_use]
pub fn row_index(issues: &IssuesView, key: &str) -> Option<usize> {
    entries(&issues.state).iter().position(|entry| {
        matches!(entry, Entry::Group { entry, .. } if matches!(entry.as_ref(), GroupEntry::Row(row) if row.key == key))
    })
}

#[must_use]
pub fn head_index(issues: &IssuesView, id: &str) -> Option<usize> {
    entries(&issues.state).iter().position(|entry| {
        matches!(entry, Entry::Group { entry, .. } if matches!(entry.as_ref(), GroupEntry::Header { head, .. } if head.id == id))
    })
}

#[must_use]
pub fn foot_index(issues: &IssuesView, id: &str) -> Option<usize> {
    entries(&issues.state).iter().position(|entry| {
        matches!(entry, Entry::Foot(list, ..) if [
            group_foot::load_more_id(*list),
            group_foot::page_retry_id(*list),
            group_foot::clear_filters_id(*list),
        ]
        .iter()
        .any(|control| control == id))
    })
}

pub const ROW_HINT: gpui::Pixels = px(32.);
pub const OVERDRAW: gpui::Pixels = px(200.);

#[derive(Clone)]
enum Entry {
    Banner(String),
    Group {
        entry: Box<GroupEntry>,
        dimmed: bool,
    },
    Foot(ListId, Box<GroupFoot>, bool),
}

fn entries(state: &IssuesState) -> Vec<Entry> {
    let IssuesState::Groups { groups, banner } = state else {
        return Vec::new();
    };
    let mut out: Vec<Entry> = banner.clone().map(Entry::Banner).into_iter().collect();
    for (at, group) in groups.iter().enumerate() {
        if group.headed() {
            out.push(Entry::Group {
                entry: Box::new(GroupEntry::Header {
                    head: group.head.clone(),
                    spaced: at > 0,
                }),
                dimmed: false,
            });
        }
        out.extend(group.rows.iter().map(|row| Entry::Group {
            entry: Box::new(GroupEntry::Row(row.clone())),
            dimmed: group.dimmed,
        }));
        if let Some(foot) = &group.foot {
            out.push(Entry::Foot(
                group.list,
                Box::new(foot.clone()),
                group.dimmed,
            ));
        }
    }
    out
}

#[must_use]
pub fn entry_count(issues: &IssuesView) -> usize {
    entries(&issues.state).len()
}

fn dim(element: AnyElement, dimmed: bool) -> AnyElement {
    if dimmed {
        div().opacity(DIMMED).child(element).into_any_element()
    } else {
        element
    }
}

struct EntryControls {
    handle: Rc<CoreHandle>,
    press: LabelPress,
    pending: Pending,
    fit: RowFit,
}

fn render_entry(entry: &Entry, controls: &EntryControls, cx: &App) -> AnyElement {
    let EntryControls {
        handle,
        press,
        pending,
        fit,
    } = controls;
    match entry {
        Entry::Banner(message) => div()
            .pb_1()
            .child(banner_line(message, handle, cx))
            .into_any_element(),
        Entry::Group { entry, dimmed } => dim(
            issue_groups::render(entry, handle, press, *fit, cx),
            *dimmed,
        ),
        Entry::Foot(list, foot, dimmed) => dim(
            group_foot::render(*list, foot, *dimmed, handle, pending, cx),
            *dimmed,
        ),
    }
}

pub struct Controls<'a> {
    pub rows: &'a ListState,
    pub filter: &'a Entity<InputState>,
    pub list_focus: &'a FocusHandle,
    pub pills: PillControls<'a>,
    pub list_focused: bool,
    pub row_fit: RowFit,
    pub count: CountControls<'a>,
}

fn windowed_rows(
    state: &IssuesState,
    controls: &Controls,
    handle: &Rc<CoreHandle>,
) -> impl IntoElement {
    let shown = Rc::new(entries(state));
    let drawn = EntryControls {
        handle: Rc::clone(handle),
        press: Rc::clone(controls.pills.label_press),
        pending: Rc::clone(controls.pills.pending),
        fit: controls.row_fit,
    };
    gpui::list(controls.rows.clone(), move |at, _, cx| {
        let _scope = a11y::enter("issues");
        render_entry(&shown[at], &drawn, cx)
    })
    .size_full()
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
            list = list.child(windowed_rows(&issues.state, controls, handle));
        }
        IssuesState::Empty { banner } => {
            if let Some(message) = banner {
                list = list.child(banner_line(message, handle, cx));
            }
            list = list.child(empty(&issues.project_name, handle, cx));
        }
        IssuesState::NoMatch {
            line,
            banner,
            search_whole,
        } => {
            if let Some(message) = banner {
                list = list.child(banner_line(message, handle, cx).mb_1());
            }
            let pending = controls.pills.pending;
            list = list.child(no_match("issues", line, *search_whole, pending, handle, cx));
        }
        IssuesState::Failed(message) => {
            let failed = Failure {
                prefix: "issues",
                heading: copy::ISSUES_FAILED,
                line: message,
                retry: Intent::RetryIssues,
                retry_name: strings::TRY_AGAIN,
            };
            list = list_states::failure(list, failed, handle, cx);
        }
    }
    let ring = controls.list_focused.then(|| focus_ring(ring_color(cx)));
    v_flex()
        .flex_1()
        .min_h_0()
        .p_3()
        .gap_2()
        .child(toolbar)
        .children(
            issues
                .throttle
                .as_ref()
                .map(|throttle| throttle_line::render(throttle, handle, cx)),
        )
        .children(
            issues
                .refused
                .as_ref()
                .map(|line| refused_filter::render(line, handle, cx)),
        )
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
    let retry = retry_button("issues", strings::TRY_AGAIN, Intent::RetryIssues, handle);
    list_states::banner("issues-banner", message, retry, cx)
}

fn empty(name: &str, handle: &Rc<CoreHandle>, cx: &App) -> Stateful<Div> {
    let heading = copy::no_open_issues_in(name);
    centered("issues-empty", &heading)
        .child(glyph("✓", cx.theme().muted_foreground))
        .child(
            note("issues-empty-heading", Role::Heading, &heading).text_color(cx.theme().foreground),
        )
        .child(button("issues-new", copy::NEW_ISSUE).on_click(send(handle, Intent::OpenCreate)))
}

pub(crate) fn no_match(
    prefix: &str,
    line: &str,
    search_whole: bool,
    pending: &Pending,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Stateful<Div> {
    let search = search_whole.then(|| {
        button(
            &format!("{prefix}-no-match-search"),
            copy::SEARCH_WHOLE_PROJECT,
        )
        .on_click(issue_filters::search_whole_and_focus(handle, pending))
    });
    centered(&format!("{prefix}-no-match"), line)
        .child(glyph("∅", cx.theme().muted_foreground))
        .child(
            note(&format!("{prefix}-no-match-line"), Role::Heading, line)
                .text_color(cx.theme().foreground),
        )
        .child(
            note(
                &format!("{prefix}-no-match-hint"),
                Role::Paragraph,
                copy::NO_MATCH_HINT,
            )
            .text_color(cx.theme().muted_foreground),
        )
        .children(search)
        .child(
            button(&format!("{prefix}-no-match-clear"), copy::CLEAR_FILTERS)
                .on_click(issue_filters::clear_and_focus(handle, pending)),
        )
}
