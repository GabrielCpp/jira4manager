use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, FocusHandle, InteractiveElement as _, IntoElement, ListState,
    ParentElement as _, Role, Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::{IssuesState, IssuesView, ListEndView, ListId, ListKind};
use j4m_core::{CoreHandle, Intent, copy};

use crate::theme::DIMMED;
use crate::views::count_tip::CountControls;
use crate::views::issue_groups::{self, Entry as GroupEntry};
use crate::views::issues_toolbar::Inputs;
use crate::views::layout::RowFit;
use crate::views::list_states::{self, Failure, centered, glyph, placeholders, retry_button};
use crate::views::tick_picker::PickerControls;
use crate::views::value_pills::{FocusTarget, Pending};
use crate::views::{filter, issues_toolbar, list_end, refused_filter, send};
use crate::widget::{busy, button, focus_ring, note, region, ring_color, select};
use crate::{a11y, strings};

#[must_use]
pub fn highlighted(issues: &IssuesView) -> Option<String> {
    issues.highlighted().map(str::to_owned)
}

#[must_use]
pub fn row_index(issues: &IssuesView, key: &str) -> Option<usize> {
    entries(&issues.state).iter().position(|entry| {
        matches!(entry, Entry::Group(entry) if matches!(entry.as_ref(), GroupEntry::Row(row) if row.key == key))
    })
}

#[must_use]
pub fn head_index(issues: &IssuesView, id: &str) -> Option<usize> {
    entries(&issues.state).iter().position(|entry| {
        matches!(entry, Entry::Group(entry) if matches!(entry.as_ref(), GroupEntry::Header { head, .. } if head.id == id))
    })
}

#[must_use]
pub fn entry_id(issues: &IssuesView, at: usize) -> Option<String> {
    match entries(&issues.state).get(at)? {
        Entry::Group(entry) => match entry.as_ref() {
            GroupEntry::Header { head, .. } => Some(head.id.clone()),
            GroupEntry::Row(row) => Some(format!("issue-{}", row.key)),
        },
        Entry::End(end) => Some(list_end::more_id(end.list)),
        Entry::Banner(_) => None,
    }
}

#[must_use]
pub fn index_of(issues: &IssuesView, id: &str) -> Option<usize> {
    head_index(issues, id)
        .or_else(|| end_index(issues, id))
        .or_else(|| row_index(issues, id.strip_prefix("issue-")?))
}

#[must_use]
pub fn end_index(issues: &IssuesView, id: &str) -> Option<usize> {
    entries(&issues.state)
        .iter()
        .position(|entry| matches!(entry, Entry::End(end) if list_end::more_id(end.list) == id))
}

const LISTS_ID: &str = "issues-lists";

pub const ROW_HINT: gpui::Pixels = px(32.);
pub const OVERDRAW: gpui::Pixels = px(200.);

#[derive(Clone)]
enum Entry {
    Banner(String),
    Group(Box<GroupEntry>),
    End(Box<ListEndView>),
}

fn entries(state: &IssuesState) -> Vec<Entry> {
    let IssuesState::Groups {
        groups,
        ends,
        banner,
    } = state
    else {
        return Vec::new();
    };
    let end_of = |kind: ListKind| {
        ends.iter()
            .find(|end| end.list == ListId::Issues(kind))
            .map(|end| Entry::End(Box::new(end.clone())))
    };
    let mut out: Vec<Entry> = banner.clone().map(Entry::Banner).into_iter().collect();
    let mut open_end = end_of(ListKind::Open);
    for (at, group) in groups.iter().enumerate() {
        if group.list == ListId::Issues(ListKind::Done) {
            out.extend(open_end.take());
        }
        out.push(Entry::Group(Box::new(GroupEntry::Header {
            head: group.head.clone(),
            spaced: at > 0,
        })));
        out.extend(
            group
                .rows
                .iter()
                .map(|row| Entry::Group(Box::new(GroupEntry::Row(row.clone())))),
        );
    }
    out.extend(open_end);
    out.extend(end_of(ListKind::Done));
    out
}

#[must_use]
pub fn entry_count(issues: &IssuesView) -> usize {
    entries(&issues.state).len()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndrawnNode {
    pub role: Role,
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

fn node_of(entry: &Entry) -> Option<UndrawnNode> {
    let Entry::Group(entry) = entry else {
        return None;
    };
    Some(match entry.as_ref() {
        GroupEntry::Header { head, .. } => UndrawnNode {
            role: Role::Label,
            id: head.id.clone(),
            label: issue_groups::header_label(head),
            description: None,
        },
        GroupEntry::Row(row) => UndrawnNode {
            role: Role::ListItem,
            id: format!("issue-{}", row.key),
            label: issue_groups::row_label(row, false),
            description: Some(row.summary.clone()),
        },
    })
}

fn undrawn(
    entries: &[Entry],
    drawn: impl Fn(&str) -> bool,
) -> (Vec<UndrawnNode>, Vec<UndrawnNode>) {
    let nodes: Vec<Option<UndrawnNode>> = entries.iter().map(node_of).collect();
    let shown: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.as_ref().is_some_and(|node| drawn(&node.id)))
        .map(|(at, _)| at)
        .collect();
    let (first, last) = match (shown.first(), shown.last()) {
        (Some(first), Some(last)) => (*first, *last),
        _ => (nodes.len(), nodes.len()),
    };
    let mut above = Vec::new();
    let mut below = Vec::new();
    for (at, node) in nodes.into_iter().enumerate() {
        let Some(node) = node else { continue };
        if at < first {
            above.push(node);
        } else if at > last || (shown.is_empty() && !drawn(&node.id)) {
            below.push(node);
        }
    }
    (above, below)
}

fn expose(entries: &[Entry], tree: &mut gpui::A11ySubtreeBuilder) {
    let (above, below) = undrawn(entries, a11y::drawn_in_frame);
    let real = tree.parent_node().children().to_vec();
    let pushed = |nodes: Vec<UndrawnNode>, tree: &mut gpui::A11ySubtreeBuilder| {
        nodes
            .into_iter()
            .filter_map(|held| {
                let id = tree.synthetic_node_id(&held.id);
                let mut node = accesskit::Node::new(held.role);
                node.set_author_id(held.id);
                node.set_label(held.label);
                if let Some(description) = held.description {
                    node.set_description(description);
                }
                tree.push_child(id, node).then_some(id)
            })
            .collect::<Vec<_>>()
    };
    let before = pushed(above, tree);
    let after = pushed(below, tree);
    let order: Vec<_> = before.into_iter().chain(real).chain(after).collect();
    tree.parent_node().set_children(order);
}

struct EntryControls {
    handle: Rc<CoreHandle>,
    fit: RowFit,
}

fn render_entry(entry: &Entry, controls: &EntryControls, cx: &App) -> AnyElement {
    let EntryControls { handle, fit } = controls;
    match entry {
        Entry::Banner(message) => div()
            .pb_1()
            .child(banner_line(message, handle, cx))
            .into_any_element(),
        Entry::Group(entry) => issue_groups::render(entry, handle, *fit, cx),
        Entry::End(end) => list_end::render(end, handle, cx),
    }
}

pub struct Controls<'a> {
    pub rows: &'a ListState,
    pub list_focus: &'a FocusHandle,
    pub pickers: PickerControls<'a>,
    pub inputs: Inputs<'a>,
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
        controls.pickers,
        controls.inputs,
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
        IssuesState::Groups { ends, .. } => {
            let all = entries(&issues.state);
            list = list
                .a11y_synthetic_children(move |tree| expose(&all, tree))
                .child(windowed_rows(&issues.state, controls, handle))
                .child(list_end::layer(ends, handle));
        }
        IssuesState::Empty { banner } => {
            if let Some(message) = banner {
                list = list.child(banner_line(message, handle, cx));
            }
            list = list.child(empty(&issues.project_name, handle, cx));
        }
        IssuesState::NoMatch { line, banner } => {
            if let Some(message) = banner {
                list = list.child(banner_line(message, handle, cx).mb_1());
            }
            list = list.child(no_match(line, controls.pickers.pending, handle, cx));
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
    let dimmed = issues.dimmed;
    let lists = region(LISTS_ID, strings::ISSUE_LISTS, Role::Group)
        .relative()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .when(dimmed, |lists| lists.opacity(DIMMED))
        .child(list)
        .children(ring);
    let lists = busy(lists, LISTS_ID, dimmed);
    v_flex()
        .flex_1()
        .min_h_0()
        .p_3()
        .gap_2()
        .child(toolbar)
        .children(
            issues
                .refused
                .as_ref()
                .map(|line| refused_filter::render(line, controls.pickers.pending, handle, cx)),
        )
        .child(lists)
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

fn no_match(line: &str, pending: &Pending, handle: &Rc<CoreHandle>, cx: &App) -> Stateful<Div> {
    centered("issues-empty", line)
        .child(glyph("∅", cx.theme().muted_foreground))
        .child(note("issues-no-match-line", Role::Heading, line).text_color(cx.theme().foreground))
        .child(
            note("issues-no-match-hint", Role::Paragraph, copy::NO_MATCH_HINT)
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            button("issues-clear-filters", copy::CLEAR_FILTERS).on_click(filter::send_and_focus(
                handle,
                pending,
                FocusTarget::FilterText,
                Intent::ClearFilters,
            )),
        )
}

#[cfg(test)]
mod tests {
    use j4m_core::snapshot::{Category, GroupHead, MoveControl, RowView};

    use super::*;

    fn head(id: &str) -> Entry {
        Entry::Group(Box::new(GroupEntry::Header {
            head: GroupHead {
                id: id.to_owned(),
                name: "In Progress".to_owned(),
                category: Category::InProgress,
                count_text: "2".to_owned(),
                count_label: "2 issues".to_owned(),
                expanded: true,
                busy: false,
            },
            spaced: false,
        }))
    }

    fn row(key: &str) -> Entry {
        Entry::Group(Box::new(GroupEntry::Row(RowView {
            key: key.to_owned(),
            summary: format!("summary of {key}"),
            status: "To Do".to_owned(),
            selected: false,
            saving: false,
            priority: None,
            issue_type: None,
            labels: Vec::new(),
            more_labels: None,
            epic: None,
            assignee: None,
            age: String::new(),
            move_to: MoveControl::Hidden,
            targets: Vec::new(),
            checkbox: None,
        })))
    }

    fn ids(nodes: &[UndrawnNode]) -> Vec<&str> {
        nodes.iter().map(|node| node.id.as_str()).collect()
    }

    fn entries_of(keys: &[&str]) -> Vec<Entry> {
        let mut all = vec![head("group-a")];
        all.extend(keys.iter().map(|key| row(key)));
        all
    }

    #[test]
    fn every_row_and_heading_out_of_view_is_exposed_once_in_order() {
        let all = entries_of(&["A-1", "A-2", "A-3", "A-4", "A-5"]);

        let (above, below) = undrawn(&all, |id| id == "issue-A-3" || id == "issue-A-4");

        assert_eq!(ids(&above), ["group-a", "issue-A-1", "issue-A-2"]);
        assert_eq!(ids(&below), ["issue-A-5"]);
    }

    #[test]
    fn a_row_gives_its_label_and_its_summary_as_the_description() {
        let all = entries_of(&["A-1"]);

        let (above, below) = undrawn(&all, |_| false);

        assert_eq!(below, Vec::new());
        assert_eq!(
            above[1],
            UndrawnNode {
                role: Role::ListItem,
                id: "issue-A-1".to_owned(),
                label: "A-1 summary of A-1 To Do".to_owned(),
                description: Some("summary of A-1".to_owned()),
            }
        );
        assert_eq!(above[0].role, Role::Label);
        assert_eq!(above[0].label, "In Progress, 2 issues, expanded");
    }

    #[test]
    fn a_fully_drawn_list_exposes_nothing() {
        let all = entries_of(&["A-1", "A-2"]);

        let (above, below) = undrawn(&all, |_| true);

        assert_eq!((above, below), (Vec::new(), Vec::new()));
    }

    #[test]
    fn an_end_is_not_a_node() {
        let all = vec![Entry::Banner("lost".to_owned())];

        assert_eq!(undrawn(&all, |_| false), (Vec::new(), Vec::new()));
    }
}
