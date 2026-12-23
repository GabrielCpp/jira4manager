use gpui::Role;

use crate::a11y;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndrawnNode {
    pub role: Role,
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub selected: Option<bool>,
}

impl UndrawnNode {
    fn exposed(self) -> accesskit::Node {
        let mut node = accesskit::Node::new(self.role);
        node.set_author_id(self.id);
        if self.role == Role::Label {
            node.set_value(self.label.clone());
        }
        node.set_label(self.label);
        if let Some(description) = self.description {
            node.set_description(description);
        }
        if let Some(selected) = self.selected {
            node.set_selected(selected);
        }
        node
    }
}

#[must_use]
pub fn split(
    nodes: &[Option<UndrawnNode>],
    drawn: impl Fn(&str) -> bool,
) -> (Vec<UndrawnNode>, Vec<UndrawnNode>) {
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
    for (at, node) in nodes.iter().enumerate() {
        let Some(node) = node else { continue };
        if at < first {
            above.push(node.clone());
        } else if at > last || (shown.is_empty() && !drawn(&node.id)) {
            below.push(node.clone());
        }
    }
    (above, below)
}

pub fn expose(nodes: &[Option<UndrawnNode>], tree: &mut gpui::A11ySubtreeBuilder) {
    let (above, below) = split(nodes, a11y::drawn_in_frame);
    let real = tree.parent_node().children().to_vec();
    let pushed = |nodes: Vec<UndrawnNode>, tree: &mut gpui::A11ySubtreeBuilder| {
        nodes
            .into_iter()
            .filter_map(|held| {
                let id = tree.synthetic_node_id(&held.id);
                tree.push_child(id, held.exposed()).then_some(id)
            })
            .collect::<Vec<_>>()
    };
    let before = pushed(above, tree);
    let after = pushed(below, tree);
    let order: Vec<_> = before.into_iter().chain(real).chain(after).collect();
    tree.parent_node().set_children(order);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exposed(role: Role) -> accesskit::Node {
        UndrawnNode {
            role,
            id: "group-done".to_owned(),
            label: "Done, 100+ epics, expanded".to_owned(),
            description: None,
            selected: None,
        }
        .exposed()
    }

    #[test]
    fn a_heading_out_of_view_is_a_text_a_screen_reader_reads_by_its_value() {
        assert_eq!(
            exposed(Role::Label).value(),
            Some("Done, 100+ epics, expanded")
        );
    }

    #[test]
    fn a_row_out_of_view_is_read_by_its_label_and_has_no_value() {
        let row = exposed(Role::ListItem);

        assert_eq!(row.label(), Some("Done, 100+ epics, expanded"));
        assert_eq!(row.value(), None);
    }

    #[test]
    fn a_row_out_of_view_says_whether_it_is_selected_and_a_heading_does_not() {
        let told = |selected| {
            UndrawnNode {
                role: Role::ListItem,
                id: "issue-CASE-1".to_owned(),
                label: "CASE-1 Open issue 1 To Do".to_owned(),
                description: None,
                selected,
            }
            .exposed()
            .is_selected()
        };

        assert_eq!(told(Some(true)), Some(true));
        assert_eq!(told(Some(false)), Some(false));
        assert_eq!(told(None), None);
    }
}
