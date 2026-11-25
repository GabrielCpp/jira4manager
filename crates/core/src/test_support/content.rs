use crate::snapshot::{ContentView, PaneBody, PaneView};

#[must_use]
pub fn content_blocks(pane: PaneView) -> Vec<ContentView> {
    match pane.body {
        PaneBody::Shown {
            description,
            paragraphs,
            ..
        } => std::iter::once(*description).chain(paragraphs).collect(),
        PaneBody::Loading | PaneBody::Failed(_) => pane.held,
    }
}
