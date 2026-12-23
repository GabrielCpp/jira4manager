use std::time::{Duration, Instant};

use accesskit::Live;
use async_channel::Receiver;
use gpui::{Modifiers, Pixels, Point, Role, ScrollDelta, ScrollEvent, TestAppContext, point, px};
use j4m_app::a11y::{Node, query};
use j4m_app::strings;
use j4m_core::snapshot::BoardIntent;
use j4m_core::{Intent, Snapshot, copy};
use jira_api::local_jira::{Call, FakeJira, Held};
use jira_api::scenario;

use super::epics::assert_role;
use super::{Ui, none};

pub const BOARD_NODES: [&str; 3] = ["board-column-", "card-", "board-skeleton"];
pub const SERVER_ERROR: &str = "Jira answered with 500 Internal Server Error";
pub const LINE: &str = "Jira board CASE board \u{b7} Scrum \u{b7} Sprint 14, ends Nov 28";
pub const PLAIN_LINE: &str = "Jira board CASE board \u{b7} Scrum";
pub const CASE_URL: &str = "https://acme-labs.atlassian.net/browse/CASE";
pub const SPRINT_14: &str = "backlog-sprint-14";
pub const SPRINT_15: &str = "backlog-sprint-15";
pub const SPRINT_16: &str = "backlog-sprint-16";
pub const UNPLANNED: &str = "backlog-section";
const SCROLL_STEP: f32 = 300.;

impl Ui<'_> {
    pub fn drag_card(&mut self, key: &str, column: usize) {
        let body = column_body(column);
        self.drag_start(&card(key));
        self.drag_over(&body);
        self.release_over(&body);
    }

    pub fn drag_row(&mut self, key: &str, over: &str) {
        self.drag_start(&row_of(key));
        self.drag_over(over);
        self.release_over(over);
    }

    pub fn row_saving(&mut self, key: &str) -> bool {
        self.has(&format!("backlog-row-{key}-saving"))
    }

    pub fn await_move_of(&mut self, key: &str) {
        await_that(self, "the end of the move", |ui| !ui.row_saving(key));
    }

    pub fn row_in(&mut self, section: &str) -> Vec<String> {
        section_rows(self)
            .into_iter()
            .find(|(id, _)| id == section)
            .map_or_default(|(_, keys)| keys)
    }

    pub fn move_menu_items(&mut self) -> Vec<String> {
        self.nodes()
            .into_iter()
            .filter(|node| node.role == Role::MenuItem && node.id.starts_with("move-menu-"))
            .map(|node| node.label)
            .collect()
    }

    pub fn marked_slots(&mut self) -> Vec<usize> {
        (0..40)
            .filter(|at| self.shown(&format!("backlog-mark-{at}")))
            .collect()
    }

    pub fn section_marked(&mut self, section: &str) -> bool {
        self.label(section).ends_with(", drop target")
    }

    pub fn card_saving(&mut self, key: &str) -> bool {
        self.has(&format!("card-{key}-saving"))
    }

    pub fn drop_lines(&mut self) -> Vec<usize> {
        (0..column_headers(self).len())
            .filter(|at| self.has(&format!("board-column-{at}-drop")))
            .collect()
    }

    pub fn board_pane_status(&mut self) -> Option<String> {
        self.find("pane-status").map(|node| node.label)
    }

    pub fn show_board(&mut self, project: &str) {
        self.click(&format!("project-{project}-board"));
    }

    pub fn show_backlog(&mut self) {
        self.click("board-tab-backlog");
    }

    pub fn wheel(&mut self, over: &str, across: f32, down: f32) {
        let position = self.bounds(over).center();
        self.wheel_at(position, across, down);
    }

    pub fn wheel_at(&mut self, position: Point<Pixels>, across: f32, down: f32) {
        self.cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(-across), px(-down))),
            ..ScrollEvent::default()
        });
        self.redraw();
    }

    pub fn scrolled_through(
        &mut self,
        over: &str,
        read: impl Fn(&mut Ui<'_>) -> Vec<String>,
    ) -> Vec<String> {
        let mut shown = read(self);
        let mut seen = shown.clone();
        loop {
            self.wheel(over, 0., SCROLL_STEP);
            let next = read(self);
            if next == shown {
                return seen;
            }
            let new: Vec<String> = next
                .iter()
                .filter(|key| !seen.contains(key))
                .cloned()
                .collect();
            seen.extend(new);
            shown = next;
        }
    }
}

pub const SIGN_IN_TOAST: Duration = Duration::from_secs(5);
pub const FILTER: &str = "issues-filter-text";

pub fn opened_backlog<'c>(cx: &'c mut TestAppContext, fake: &FakeJira) -> Ui<'c> {
    let mut ui = signed_in_to_backlog(cx, fake, "CASE");
    ui.advance(SIGN_IN_TOAST);
    fake.clear_requests();
    ui
}

pub fn ticked(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::CheckBox && node.toggled == Some(true))
        .filter_map(|node| {
            let key = node.id.strip_prefix("backlog-row-")?;
            Some(key.strip_suffix("-select")?.to_owned())
        })
        .collect()
}

pub fn held_click(ui: &mut Ui<'_>, id: &str, held: Modifiers) {
    let at = ui.bounds(id).center();
    ui.cx.simulate_click(at, held);
    ui.settle();
}

pub fn bar(ui: &mut Ui<'_>) -> Option<String> {
    ui.find("backlog-selection-count").map(|node| node.label)
}

pub fn move_button(key: &str) -> String {
    format!("backlog-row-{key}-move")
}

pub fn menu_open(ui: &mut Ui<'_>) -> bool {
    ui.has("move-menu")
}

pub fn send(ui: &mut Ui<'_>, intent: BoardIntent) {
    ui.rig.handle.send(Intent::Board(intent));
    ui.settle();
}

pub fn marked_sections(ui: &mut Ui<'_>) -> Vec<&'static str> {
    [SPRINT_14, SPRINT_15, SPRINT_16, UNPLANNED]
        .into_iter()
        .filter(|section| ui.has(section) && ui.section_marked(section))
        .collect()
}

pub fn marks_nothing(ui: &mut Ui<'_>) {
    assert_eq!(ui.marked_slots(), Vec::<usize>::new());
    assert_eq!(marked_sections(ui), Vec::<&str>::new());
}

pub fn signed_in_to_backlog<'c>(
    cx: &'c mut TestAppContext,
    jira: &FakeJira,
    project: &str,
) -> Ui<'c> {
    let mut ui = signed_in_to_board(cx, jira, project);
    ui.show_backlog();
    await_backlog(&mut ui);
    ui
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
    scenario::board_rank(&fake);
    fake
}

pub fn site(settings: &[&str]) -> FakeJira {
    let fake = FakeJira::mockup_world();
    for setting in settings {
        scenario::apply(&fake, setting).unwrap();
    }
    fake
}

pub fn adopt(fake: &FakeJira, child: &str, parent: &str) {
    fake.with_world(|world| world.issue_mut(child).unwrap().parent = Some(parent.to_owned()));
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

pub fn counted(ui: &mut Ui<'_>) -> usize {
    column_headers(ui)
        .iter()
        .map(|(_, count)| count.parse::<usize>().unwrap())
        .sum()
}

pub fn headers(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(name, count)| ((*name).to_owned(), (*count).to_owned()))
        .collect()
}

pub fn card_keys(ui: &mut Ui<'_>, column: usize) -> Vec<String> {
    cards_in(&ui.within(&format!("board-column-{column}")))
}

pub fn four_columns(ui: &mut Ui<'_>) -> [Vec<String>; 4] {
    [0, 1, 2, 3].map(|at| card_keys(ui, at))
}

pub fn sprint_columns(keys: &[String]) -> [Vec<String>; 4] {
    [
        keys[..3].to_vec(),
        vec![keys[3].clone()],
        Vec::new(),
        vec![keys[4].clone()],
    ]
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
        .filter(|rest| {
            node.role == Role::Button && !rest.ends_with("-epic") && !rest.contains("-label-")
        })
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
    assert_eq!(ui.node("board-skeleton").live, Some(Live::Polite));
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

pub fn replay(ui: &mut Ui<'_>, snapshots: &Receiver<Snapshot>, mut each: impl FnMut(&mut Ui<'_>)) {
    let shell = ui.shell.clone();
    while let Ok(snapshot) = snapshots.try_recv() {
        ui.cx.update(|window, app| {
            shell.update(app, |shell, cx| shell.apply(snapshot, window, cx));
        });
        ui.redraw();
        each(ui);
    }
}

pub fn frames_after(ui: &mut Ui<'_>, id: &str) -> Vec<Vec<Node>> {
    let snapshots = ui.rig.handle.snapshots();
    assert!(query::click(ui.cx, id), "{id} cannot be clicked");
    ui.rig.quiet();
    let mut frames = Vec::new();
    replay(ui, &snapshots, |ui| frames.push(ui.nodes()));
    assert_ne!(frames.len(), 0, "{id} published no frame");
    ui.settle();
    frames
}

pub fn column_body(column: usize) -> String {
    format!("board-column-{column}-cards")
}

pub fn card(key: &str) -> String {
    format!("card-{key}")
}

pub fn chip_of(key: &str) -> String {
    format!("card-{key}-epic")
}

pub fn parts_of(ui: &mut Ui<'_>, key: &str) -> Vec<String> {
    let prefix = format!("card-{key}-");
    let mut parts: Vec<String> = ui
        .nodes()
        .into_iter()
        .filter_map(|node| node.id.strip_prefix(&prefix).map(str::to_owned))
        .collect();
    parts.sort();
    parts
}

pub fn calls_sent(ui: &Ui<'_>) -> Vec<Call> {
    ui.rig
        .jira
        .requests()
        .into_iter()
        .map(|request| request.call)
        .collect()
}

pub fn pane_reads(ui: &Ui<'_>) -> (Vec<String>, usize) {
    (ui.read_keys(), ui.rig.requests_of(Call::Transitions).len())
}

pub fn assert_issue_pane(ui: &mut Ui<'_>, key: &str) {
    assert_eq!(ui.pane_key().as_deref(), Some(key));
    none(ui.find("epic-pane"));
}

pub fn assert_epic_pane(ui: &mut Ui<'_>, key: &str) {
    assert_eq!(
        ui.label("epic-pane"),
        format!("{} {key}", strings::EPIC_PANE)
    );
    none(ui.find("issue-pane"));
}

pub fn assert_no_pane(ui: &mut Ui<'_>) {
    none(ui.find("issue-pane"));
    none(ui.find("epic-pane"));
}

pub fn assert_browser_button_opens(ui: &mut Ui<'_>, url: &str) {
    assert_button_opens(ui, "board-open-in-browser", url);
}

pub fn assert_button_opens(ui: &mut Ui<'_>, id: &str, url: &str) {
    let button = ui.node(id);
    assert_eq!(
        (button.role, button.label.as_str()),
        (Role::Button, strings::OPEN_IN_BROWSER)
    );
    assert_eq!(ui.opened_urls(), Vec::<String>::new());
    ui.advance(Duration::from_secs(5));

    ui.click(id);

    assert_eq!(ui.opened_urls(), [url]);
    assert_eq!(ui.message(), None);

    ui.rig.opener.refuse(true);
    ui.tab_to(id);
    ui.activate("enter");
    await_that(ui, "the browser failure toast", |ui| ui.message().is_some());

    assert_eq!(ui.rig.opener.attempts(), [url, url]);
    assert_eq!(ui.message(), Some(copy::browser_failed(url)));
}

pub fn retry_twice_with_the_board_list_held(
    ui: &mut Ui<'_>,
    fake: &FakeJira,
    failing: Call,
) -> Held {
    await_loaded(ui);
    assert_failed(ui, SERVER_ERROR);

    fake.refuse_next(failing, 500);
    ui.click("board-retry");
    await_loaded(ui);
    assert_failed(ui, SERVER_ERROR);

    ui.rig.jira.clear_requests();
    let list = fake.hold(Call::Boards);
    ui.tab_to("board-retry");
    ui.activate("enter");

    assert_loading(ui);
    none(ui.find("board-error"));
    none(ui.find("board-retry"));
    assert_eq!(calls_sent(ui), [Call::Boards]);
    list
}

pub fn assert_cards_and_chips_are_stops(ui: &mut Ui<'_>, keys: &[&str], epic: &str) {
    let opens = copy::open_epic_label(epic);
    for key in keys {
        assert_eq!(ui.node(&card(key)).role, Role::Button);
        assert_role(ui, &chip_of(key), Role::Button, &opens);
        for id in [card(key), chip_of(key)] {
            ui.tab_to(&id);
        }
    }
}

pub fn assert_kept_board_in_every_frame(
    ui: &mut Ui<'_>,
    entry: &str,
    cards: &[String],
    line: &str,
) {
    for frame in frames_after(ui, entry) {
        assert_eq!(cards_in(&frame), cards);
        assert!(!frame.iter().any(|node| node.id == "board-skeleton"));
        assert!(
            frame
                .iter()
                .any(|node| node.id == "board-line" && node.label == line)
        );
    }
}

pub fn await_backlog(ui: &mut Ui<'_>) {
    await_that(ui, "the end of the backlog load", |ui| {
        ui.has("backlog")
            && ui
                .find("refresh-status")
                .is_some_and(|node| node.label != copy::SYNC_REFRESHING)
    });
}

pub fn tab_label(ui: &mut Ui<'_>) -> String {
    ui.label("board-tab-backlog")
}

fn section_of(id: &str) -> bool {
    id == "backlog-section"
        || id
            .strip_prefix("backlog-sprint-")
            .is_some_and(|rest| rest.parse::<u32>().is_ok())
}

pub fn heads_in(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .filter(|node| node.role == Role::Button && section_of(&node.id))
        .map(|node| node.id.clone())
        .collect()
}

pub fn section_heads(ui: &mut Ui<'_>) -> Vec<String> {
    heads_in(&ui.nodes())
}

pub fn backlog_rows_in(nodes: &[Node]) -> Vec<(String, Vec<String>)> {
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    for node in nodes {
        if node.role == Role::Button && section_of(&node.id) {
            sections.push((node.id.clone(), Vec::new()));
        } else if node.role == Role::ListItem
            && let Some(key) = node.id.strip_prefix("backlog-row-")
            && let Some((_, keys)) = sections.last_mut()
        {
            keys.push(key.to_owned());
        }
    }
    sections
}

pub fn section_rows(ui: &mut Ui<'_>) -> Vec<(String, Vec<String>)> {
    backlog_rows_in(&ui.nodes())
}

pub fn section_counts(ui: &mut Ui<'_>, section: &str) -> [String; 4] {
    ["-count-todo", "-count-progress", "-count-done", "-count"]
        .map(|part| ui.label(&format!("{section}{part}")))
}

pub fn row_of(key: &str) -> String {
    format!("backlog-row-{key}")
}

pub fn mix_world() -> (FakeJira, scenario::BacklogMix) {
    let fake = FakeJira::mockup_world();
    let mix = scenario::backlog_mix(&fake);
    (fake, mix)
}

pub fn hold_section_reads(fake: &FakeJira) -> [Held; 2] {
    [Call::SprintIssues, Call::BoardBacklog].map(|call| fake.hold(call))
}

pub fn kanban_world() -> (FakeJira, scenario::KanbanRank) {
    let fake = FakeJira::mockup_world();
    let rank = scenario::kanban_rank(&fake);
    (fake, rank)
}

pub fn rows_and(ui: &mut Ui<'_>, line: &str) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| {
            node.id == line || (node.role == Role::ListItem && node.id.starts_with("backlog-row-"))
        })
        .map(|node| node.id)
        .collect()
}

pub fn listed_rows(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .filter(|node| node.role == Role::ListItem)
        .filter_map(|node| node.id.strip_prefix("backlog-row-").map(str::to_owned))
        .collect()
}

pub fn lands_on(ui: &mut Ui<'_>, id: &str, body: &str) {
    ui.redraw();
    assert_eq!(ui.focused_id().as_deref(), Some(id));
    let (drawn, around) = (ui.bounds(id), ui.bounds(body));
    assert!(
        drawn.top() >= around.top() && drawn.bottom() <= around.bottom(),
        "{id} spans {drawn:?}, outside {body} at {around:?}"
    );
}
