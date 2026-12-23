use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, FocusHandle, InteractiveElement as _, IntoElement, ListState,
    ParentElement as _, Role, Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::{IssuesState, IssuesView, ListEndView, ListId, ListKind};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::count_tip::CountControls;
use crate::views::dimmed;
use crate::views::issue_groups::{self, Entry as GroupEntry, Wrap};
use crate::views::issues_toolbar::Inputs;
use crate::views::layout::RowFit;
use crate::views::list_states::{self, Failure, centered, glyph, placeholders, retry_button};
use crate::views::tick_picker::PickerControls;
use crate::views::undrawn::{self, UndrawnNode};
use crate::views::value_pills::{FocusTarget, Pending};
use crate::views::windowed;
use crate::views::{filter, issues_toolbar, list_end, refused_filter, send};
use crate::widget::{button, focus_ring, note, region, ring_color, select};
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
    entries(&issues.state)
        .iter()
        .position(|entry| matches!(entry, Entry::Group(entry) if entry.head_id() == Some(id)))
}

#[must_use]
pub fn entry_id(issues: &IssuesView, at: usize) -> Option<String> {
    match entries(&issues.state).get(at)? {
        Entry::Group(entry) => Some(entry.control_id(|row| format!("issue-{}", row.key))),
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
        ..
    } = state
    else {
        return Vec::new();
    };
    issue_groups::with_ends(
        banner.clone().map(Entry::Banner),
        groups
            .iter()
            .map(|group| (group.list, &group.head, group.rows.as_slice())),
        (
            ListId::Issues(ListKind::Open),
            ListId::Issues(ListKind::Done),
        ),
        ends,
        &Wrap {
            group: Entry::Group,
            end: |end| Entry::End(Box::new(end)),
        },
    )
}

#[must_use]
pub fn entry_count(issues: &IssuesView) -> usize {
    entries(&issues.state).len()
}

fn node_of(entry: &Entry) -> Option<UndrawnNode> {
    let Entry::Group(entry) = entry else {
        return None;
    };
    Some(entry.node(|row| UndrawnNode {
        role: Role::ListItem,
        id: format!("issue-{}", row.key),
        label: issue_groups::row_label(row, false),
        description: Some(row.summary.clone()),
        selected: Some(row.selected),
    }))
}

fn nodes(entries: &[Entry]) -> Vec<Option<UndrawnNode>> {
    entries.iter().map(node_of).collect()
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
        a11y::item(&windowed::entry_key("issues", at), || {
            render_entry(&shown[at], &drawn, cx)
        })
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
            let all = nodes(&entries(&issues.state));
            list = list
                .a11y_synthetic_children(move |tree| undrawn::expose(&all, tree))
                .child(windowed_rows(&issues.state, controls, handle))
                .child(windowed::forget_measured(
                    controls.rows.clone(),
                    |at, _, _| Some(windowed::entry_key("issues", at)),
                ))
                .child(list_end::layer("issues", ends, handle));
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
        .child(list)
        .children(ring);
    let lists = dimmed::dimmed(lists, dimmed, LISTS_ID);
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
            open_in_pane: false,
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

        let (above, below) =
            undrawn::split(&nodes(&all), |id| id == "issue-A-3" || id == "issue-A-4");

        assert_eq!(ids(&above), ["group-a", "issue-A-1", "issue-A-2"]);
        assert_eq!(ids(&below), ["issue-A-5"]);
    }

    #[test]
    fn a_row_gives_its_label_and_its_summary_as_the_description() {
        let all = entries_of(&["A-1"]);

        let (above, below) = undrawn::split(&nodes(&all), |_| false);

        assert_eq!(below, Vec::new());
        assert_eq!(
            above[1],
            UndrawnNode {
                role: Role::ListItem,
                id: "issue-A-1".to_owned(),
                label: "A-1 summary of A-1 To Do".to_owned(),
                description: Some("summary of A-1".to_owned()),
                selected: Some(false),
            }
        );
        assert_eq!(above[0].role, Role::Label);
        assert_eq!(above[0].label, "In Progress, 2 issues, expanded");
    }

    #[test]
    fn a_selected_row_out_of_view_is_told_selected() {
        let mut all = entries_of(&["A-1", "A-2"]);
        for entry in &mut all {
            if let Entry::Group(group) = entry
                && let GroupEntry::Row(row) = group.as_mut()
            {
                row.selected = row.key == "A-2";
            }
        }

        let (above, _) = undrawn::split(&nodes(&all), |_| false);

        let told: Vec<_> = above.iter().map(|node| node.selected).collect();
        assert_eq!(told, [None, Some(false), Some(true)]);
    }

    #[test]
    fn a_fully_drawn_list_exposes_nothing() {
        let all = entries_of(&["A-1", "A-2"]);

        let (above, below) = undrawn::split(&nodes(&all), |_| true);

        assert_eq!((above, below), (Vec::new(), Vec::new()));
    }

    #[test]
    fn an_end_is_not_a_node() {
        let all = vec![Entry::Banner("lost".to_owned())];

        assert_eq!(
            undrawn::split(&nodes(&all), |_| false),
            (Vec::new(), Vec::new())
        );
    }
}
