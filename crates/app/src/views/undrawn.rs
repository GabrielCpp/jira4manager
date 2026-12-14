use gpui::Role;

use crate::a11y;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndrawnNode {
    pub role: Role,
    pub id: String,
    pub label: String,
    pub description: Option<String>,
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
