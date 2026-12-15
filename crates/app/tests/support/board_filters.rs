use j4m_core::snapshot::Screen;

use super::{Ui, none, open_pill_in, pill_in, value_in};

pub const SLUGS: [&str; 5] = ["epic", "label", "assignee", "priority", "status"];

pub fn bar_stops() -> Vec<String> {
    let mut stops = vec!["issues-filter-text".to_owned(), "issues-type".to_owned()];
    stops.extend(SLUGS.map(pill_id));
    stops
}

pub fn pill_id(slug: &str) -> String {
    pill_in("issues", slug)
}

pub fn open_pill(ui: &mut Ui<'_>, slug: &str) {
    open_pill_in(ui, "issues", slug);
}

pub fn value_id(ui: &mut Ui<'_>, slug: &str, text: &str) -> String {
    value_in(ui, "issues", slug, text)
}

pub fn tick(ui: &mut Ui<'_>, slug: &str, text: &str) {
    open_pill(ui, slug);
    let id = value_id(ui, slug, text);
    ui.click(&id);
    ui.press("escape");
    ui.advance(j4m_core::PAUSE);
    ui.settle();
}

pub fn count_id(ui: &mut Ui<'_>) -> &'static str {
    if ui.has("backlog-count") {
        "backlog-count"
    } else {
        "board-count"
    }
}

pub fn count_text(ui: &mut Ui<'_>) -> String {
    let id = count_id(ui);
    ui.label(id)
}

pub fn jql_text(ui: &mut Ui<'_>) -> String {
    let id = format!("{}-jql", count_id(ui));
    ui.label(&id)
}

pub fn choose(ui: &mut Ui<'_>, name: &str) {
    ui.tick_type(name);
}

pub fn pill_label(ui: &mut Ui<'_>, slug: &str) -> String {
    ui.label(&pill_id(slug))
}

pub fn pill_labels(ui: &mut Ui<'_>) -> [String; 5] {
    SLUGS.map(|slug| pill_label(ui, slug))
}

pub fn bar_controls(ui: &mut Ui<'_>) -> Vec<(String, String)> {
    ui.within("issues-filters")
        .into_iter()
        .filter(|node| node.id != "issues-filters")
        .map(|node| (node.id, node.label))
        .collect()
}

pub fn assert_no_bar(ui: &mut Ui<'_>) {
    let parts = [
        "issues-filter",
        "issues-type",
        "board-clear-filters",
        "board-count",
        "backlog-count",
    ];
    none(
        ui.nodes()
            .into_iter()
            .filter(|node| parts.iter().any(|part| node.id.starts_with(part))),
    );
}

pub fn bar_text_in_snapshot(ui: &Ui<'_>) -> String {
    let Screen::Main(main) = ui.rig.handle.latest().screen else {
        return String::new();
    };
    let board = main.board.and_then(|board| board.bar);
    let backlog = main.backlog.and_then(|backlog| backlog.bar);
    board
        .or(backlog)
        .map(|bar| bar.filters.text.text)
        .unwrap_or_default()
}
