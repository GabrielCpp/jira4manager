use std::time::{Duration, Instant};

use gpui::{Role, TestAppContext};
use j4m_app::a11y::{Node, query};
use j4m_core::copy;
use jira_api::fake::{BoardDef, FakeJira, scenarios};

use super::Ui;

pub const BOARD_NODES: [&str; 3] = ["board-column-", "card-", "board-skeleton"];

impl Ui<'_> {
    pub fn show_board(&mut self, project: &str) {
        self.click(&format!("project-{project}-board"));
    }
}

pub fn signed_in_to_board<'c>(
    cx: &'c mut TestAppContext,
    jira: &FakeJira,
    project: &str,
) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, jira);
    ui.click(&format!("project-{project}"));
    ui.show_board(project);
    await_loaded(&mut ui);
    ui
}

pub fn rank_world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    scenarios::board_rank(&fake);
    fake
}

pub fn add(fake: &FakeJira, project: &str, kind: &str, summary: &str, status: &str) -> String {
    fake.with_world(|world| world.add_issue(project, kind, summary, status, "Medium"))
}

pub fn place(fake: &FakeJira, key: &str, status: &str) {
    fake.with_world(|world| status.clone_into(&mut world.issue_mut(key).unwrap().status));
}

pub fn adopt(fake: &FakeJira, child: &str, parent: &str) {
    fake.with_world(|world| world.issue_mut(child).unwrap().parent = Some(parent.to_owned()));
}

pub fn set_boards(fake: &FakeJira, project: &str, boards: Vec<BoardDef>) {
    fake.with_world(|world| world.set_boards(project, boards));
}

pub fn await_that(ui: &mut Ui<'_>, what: &str, reached: impl Fn(&mut Ui<'_>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !reached(ui) && Instant::now() < deadline {
        ui.settle();
    }
    assert!(reached(ui), "{what} never happened");
    ui.settle();
}

pub fn await_loaded(ui: &mut Ui<'_>) {
    await_that(ui, "the end of the board load", |ui| {
        ui.find("refresh-status")
            .is_some_and(|node| node.label != copy::SYNC_REFRESHING)
    });
}

pub fn refresh(ui: &mut Ui<'_>) {
    ui.click("refresh");
    await_loaded(ui);
}

pub fn column_headers(ui: &mut Ui<'_>) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    for at in 0.. {
        let id = format!("board-column-{at}");
        let Some(name) = ui.find(&format!("{id}-header")) else {
            break;
        };
        headers.push((name.label, ui.label(&format!("{id}-count"))));
    }
    headers
}

pub fn headers(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(name, count)| ((*name).to_owned(), (*count).to_owned()))
        .collect()
}

pub fn card_keys(ui: &mut Ui<'_>, column: usize) -> Vec<String> {
    let wanted = format!("board-column-{column}");
    let mut keys = Vec::new();
    for node in ui.within("board") {
        if node.id == wanted {
            return keys;
        }
        if node.role == Role::List {
            keys.clear();
        } else if let Some(key) = card_of(&node) {
            keys.push(key);
        }
    }
    Vec::new()
}

pub fn cards_in(nodes: &[Node]) -> Vec<String> {
    nodes.iter().filter_map(card_of).collect()
}

pub fn drawn_cards(ui: &mut Ui<'_>) -> Vec<String> {
    cards_in(&ui.nodes())
}

fn card_of(node: &Node) -> Option<String> {
    node.id
        .strip_prefix("card-")
        .filter(|rest| node.role == Role::Button && !rest.ends_with("-epic"))
        .map(str::to_owned)
}

pub fn board_content(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .filter(|node| BOARD_NODES.iter().any(|prefix| node.id.starts_with(prefix)))
        .map(|node| node.id.clone())
        .collect()
}

pub fn assert_loading(ui: &mut Ui<'_>) {
    assert_eq!(board_content(&ui.nodes()), ["board-skeleton"]);
    assert_eq!(ui.node("board-skeleton").role, Role::Status);
    assert_eq!(ui.label("board-skeleton"), copy::BOARD_LOADING);
    assert_eq!(ui.label("refresh-status"), copy::SYNC_REFRESHING);
}

pub fn assert_failed(ui: &mut Ui<'_>, line: &str) {
    assert_eq!(
        ui.label("board-error"),
        format!("{}. {line}", copy::BOARD_FAILED)
    );
    assert_eq!(ui.label("board-error-heading"), copy::BOARD_FAILED);
    assert_eq!(ui.label("board-error-line"), line);
    assert!(ui.has("board-retry"));
    assert_eq!(ui.label("refresh-status"), copy::REFRESH_FAILED);
    assert_eq!(board_content(&ui.nodes()), Vec::<String>::new());
}

pub fn frames_after(ui: &mut Ui<'_>, id: &str) -> Vec<Vec<Node>> {
    let snapshots = ui.rig.handle.snapshots();
    assert!(query::click(ui.cx, id), "{id} cannot be clicked");
    ui.rig.quiet();
    let shell = ui.shell.clone();
    let mut frames = Vec::new();
    while let Ok(snapshot) = snapshots.try_recv() {
        ui.cx.update(|window, app| {
            shell.update(app, |shell, cx| shell.apply(snapshot, window, cx));
        });
        ui.redraw();
        frames.push(ui.nodes());
    }
    assert_ne!(frames.len(), 0, "{id} published no frame");
    ui.settle();
    frames
}
