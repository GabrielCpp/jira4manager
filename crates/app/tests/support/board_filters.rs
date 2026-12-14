use j4m_core::snapshot::Screen;

use super::{Ui, none, open_pill_in, pill_in, value_in};

pub const CASE_TYPES: [&str; 3] = ["10100", "10101", "10102"];
pub const CASE1_TYPES: [&str; 3] = ["10105", "10106", "10107"];
pub const SLUGS: [&str; 5] = ["epic", "label", "assignee", "priority", "status"];

pub fn bar_stops(types: &[&str]) -> Vec<String> {
    let mut stops = vec!["board-type-all".to_owned()];
    stops.extend(types.iter().map(|id| format!("board-type-{id}")));
    stops.extend(SLUGS.map(pill_id));
    stops.push("board-filter-text".to_owned());
    stops
}

pub fn pill_id(slug: &str) -> String {
    pill_in("board", slug)
}

pub fn open_pill(ui: &mut Ui<'_>, slug: &str) {
    open_pill_in(ui, "board", slug);
}

pub fn value_id(ui: &mut Ui<'_>, slug: &str, text: &str) -> String {
    value_in(ui, "board", slug, text)
}

pub fn tick(ui: &mut Ui<'_>, slug: &str, text: &str) {
    open_pill(ui, slug);
    let id = value_id(ui, slug, text);
    ui.click(&id);
    ui.press("escape");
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
    let id = ui
        .within("board-filters")
        .into_iter()
        .find(|node| node.id.starts_with("board-type-") && node.label == name)
        .unwrap_or_else(|| panic!("expected a type named {name}"))
        .id;
    ui.click(&id);
}

pub fn pill_label(ui: &mut Ui<'_>, slug: &str) -> String {
    ui.label(&pill_id(slug))
}

pub fn pill_labels(ui: &mut Ui<'_>) -> [String; 5] {
    SLUGS.map(|slug| pill_label(ui, slug))
}

pub fn bar_controls(ui: &mut Ui<'_>) -> Vec<(String, String)> {
    ui.within("board-filters")
        .into_iter()
        .filter(|node| node.id != "board-filters" && !node.id.starts_with("board-letter-"))
        .map(|node| (node.id, node.label))
        .collect()
}

pub fn assert_no_bar(ui: &mut Ui<'_>) {
    let parts = [
        "board-filter",
        "board-letter-",
        "board-type-",
        "board-pill-",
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
        .map(|bar| bar.filters.text)
        .unwrap_or_default()
}
