#![allow(dead_code)]

pub mod board;
pub mod board_filters;
pub mod content;
pub mod epics;
pub mod kept_copy;
pub mod large;
pub mod people;
pub mod picker;
pub mod screen_fields;
pub mod values;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use gpui::{
    App, AppContext as _, Entity, Focusable as _, KeyDownEvent, KeyUpEvent, Keystroke, Role, Task,
    TestAppContext, VisualTestContext,
};
use gpui_component::Root;
use gpui_component::input::{InputState, TextareaState};
use gpui_component::theme::{Theme, ThemeMode};
use j4m_app::a11y::{Node, query};
use j4m_app::folder_picker::FolderPicker;
use j4m_app::opener::{OpenFailed, Opener};
use j4m_app::strings;
use j4m_app::views::shell::Shell;
use j4m_core::test_support::{
    FakeConnector, FakeCredentialStore, KeychainMode, MachineTime, ManualClock, MemoryConfig,
    MemoryCopyFolder, StoreHold, StoreOp, TEST_EMAIL, TEST_SITE, TEST_TOKEN, arranged_stores,
    jira_with_open_issues, requests_of, settle_core, start_core,
};
use j4m_core::{Config, CoreHandle, Intent, Snapshot, View};
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira, Held, Recorded, descriptions};
use jira_api::scenario;
use serde_json::{Value, json};

pub const REDRAW_BUDGET: Duration = if cfg!(debug_assertions) {
    Duration::from_millis(1000)
} else {
    Duration::from_millis(100)
};
pub const SITE: &str = TEST_SITE;
pub const EMAIL: &str = TEST_EMAIL;
pub const TOKEN: &str = TEST_TOKEN;
pub const ROW_LINE: f32 = 36.;
pub const SECTION_LINE: f32 = 40.;

#[derive(Default)]
pub struct FakePicker {
    calls: AtomicUsize,
    waiting: Mutex<Vec<Sender<Option<PathBuf>>>>,
}

impl FakePicker {
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn answer(&self, folder: Option<&str>) {
        let waiting = self
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop();
        waiting
            .unwrap()
            .send_blocking(folder.map(PathBuf::from))
            .unwrap();
    }
}

impl FolderPicker for FakePicker {
    fn pick(&self, cx: &mut App) -> Task<Option<PathBuf>> {
        let (sender, answer) = async_channel::bounded(1);
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(sender);
        cx.background_executor()
            .spawn(async move { answer.recv().await.ok().flatten() })
    }
}

#[derive(Default)]
pub struct RecordingOpener {
    opened: Mutex<Vec<String>>,
    attempts: Mutex<Vec<String>>,
    refusing: AtomicBool,
}

impl RecordingOpener {
    pub fn opened(&self) -> Vec<String> {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn attempts(&self) -> Vec<String> {
        self.attempts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn refuse(&self, refusing: bool) {
        self.refusing.store(refusing, Ordering::SeqCst);
    }
}

impl Opener for RecordingOpener {
    fn open(&self, url: &str) -> Result<(), OpenFailed> {
        self.attempts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url.to_owned());
        if self.refusing.load(Ordering::SeqCst) {
            return Err(OpenFailed);
        }
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url.to_owned());
        Ok(())
    }
}

pub struct Rig {
    pub handle: Rc<CoreHandle>,
    pub opener: Arc<RecordingOpener>,
    pub picker: Arc<FakePicker>,
    pub jira: FakeJira,
    pub keychain: Arc<FakeCredentialStore>,
    pub config: Arc<MemoryConfig>,
    pub folder: Arc<MemoryCopyFolder>,
    pub clock: Arc<ManualClock>,
    pub connector: Arc<FakeConnector>,
    holds: Vec<StoreHold>,
}

pub struct Setup {
    jira: FakeJira,
    mode: KeychainMode,
    token: Option<String>,
    config: Option<Config>,
    unreadable: bool,
    unwritable: bool,
    other_sites: Vec<(String, FakeJira)>,
    holds: Vec<StoreOp>,
}

pub fn failed_second_page(cx: &mut TestAppContext) -> (FakeJira, Ui<'_>) {
    let fake = jira_with_open_issues("CASE", 250);
    let first = fake.hold(Call::SearchOpen);
    let mut ui = Ui::signed_in_with(cx, &fake);
    fake.refuse_next(Call::SearchOpen, 503);
    first.release();
    ui.await_rows(100);
    (fake, ui)
}

pub fn none<T>(items: impl IntoIterator<Item = T>) {
    let count = items.into_iter().count();
    assert_eq!(count, 0, "expected nothing, found {count} items");
}

pub fn some<T>(items: impl IntoIterator<Item = T>) {
    assert_ne!(items.into_iter().count(), 0, "expected at least one item");
}

pub fn http_error(code: u16) -> JiraError {
    JiraError::status(code, Vec::new())
}

pub fn saved_config(project: Option<&str>) -> Config {
    Config {
        site: SITE.to_string(),
        email: EMAIL.to_string(),
        last_project: project.map(str::to_string),
        last_view: project.map(|_| View::Issues),
        copy_folder: None,
        boards: std::collections::BTreeMap::new(),
    }
}

impl Setup {
    pub fn new() -> Self {
        Self {
            jira: FakeJira::mockup_world(),
            mode: KeychainMode::Works,
            token: None,
            config: None,
            unreadable: false,
            unwritable: false,
            other_sites: Vec::new(),
            holds: Vec::new(),
        }
    }

    pub fn jira(mut self, jira: &FakeJira) -> Self {
        self.jira = jira.clone();
        self
    }

    pub fn keychain(mut self, mode: KeychainMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn stored_token(mut self, token: &str) -> Self {
        self.token = Some(token.to_string());
        self
    }

    pub fn other_site(mut self, site: &str, jira: &FakeJira) -> Self {
        self.other_sites.push((site.to_string(), jira.clone()));
        self
    }

    pub fn config_unreadable(mut self) -> Self {
        self.unreadable = true;
        self
    }

    pub fn config_unwritable(mut self) -> Self {
        self.unwritable = true;
        self
    }

    pub fn hold_keychain(mut self, op: StoreOp) -> Self {
        self.holds.push(op);
        self
    }

    pub fn saved_session(mut self, project: Option<&str>) -> Self {
        self.token = Some(TOKEN.to_string());
        self.config = Some(saved_config(project));
        self
    }

    pub fn saved_config_only(mut self) -> Self {
        self.config = Some(saved_config(None));
        self
    }

    pub fn start(self) -> Rig {
        let (keychain, config, holds) = arranged_stores(
            self.mode,
            self.token.as_deref(),
            self.config,
            self.unreadable,
            self.unwritable,
            &self.holds,
        );
        let connector = Arc::new(FakeConnector::with_sites(
            self.jira.clone(),
            self.other_sites,
        ));
        let folder = Arc::new(MemoryCopyFolder::new());
        let clock = Arc::new(ManualClock::new());
        let rig = Rig {
            handle: Rc::new(start_core(
                &keychain, &config, &folder, &clock, &connector, None,
            )),
            opener: Arc::new(RecordingOpener::default()),
            picker: Arc::new(FakePicker::default()),
            jira: self.jira,
            keychain,
            config,
            folder,
            clock,
            connector,
            holds,
        };
        rig.quiet();
        rig
    }

    pub fn open(self, cx: &mut TestAppContext) -> Ui<'_> {
        self.start().open(cx)
    }
}

impl Rig {
    pub fn quiet(&self) {
        settle_core(&self.handle, || {
            self.keychain.held_calls() + self.config.held_calls() + self.folder.held_calls()
        });
    }

    pub fn quiet_until(&self, reached: impl Fn(&Snapshot) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !reached(&self.handle.latest()) && Instant::now() < deadline {
            self.quiet();
        }
    }

    pub fn open(self, cx: &mut TestAppContext) -> Ui<'_> {
        cx.executor().allow_parking();
        cx.update(j4m_app::app::init);
        let handle = Rc::clone(&self.handle);
        let opener = Arc::clone(&self.opener);
        let picker = Arc::clone(&self.picker);
        let mut shell = None;
        let (_, window) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Shell::new(handle, opener, picker, window, cx));
            shell = Some(view.clone());
            Root::new(view, window, cx)
        });
        let mut ui = Ui {
            cx: window,
            rig: self,
            shell: shell.unwrap(),
        };
        ui.settle();
        ui
    }

    pub fn requests_of(&self, call: Call) -> Vec<Recorded> {
        requests_of(&self.jira, call)
    }

    pub fn request_total(&self) -> usize {
        self.jira.requests().len()
    }

    pub fn hold(&self, call: Call) -> Held {
        self.jira.hold(call)
    }

    pub fn hold_keychain(&self, op: StoreOp) -> StoreHold {
        self.keychain.hold(op)
    }

    pub fn release_keychain(&mut self) {
        for hold in self.holds.drain(..) {
            hold.release();
        }
    }

    pub fn relaunch(self) -> Rig {
        let Rig {
            handle,
            opener,
            picker,
            jira,
            keychain,
            config,
            folder,
            clock,
            connector,
            ..
        } = self;
        drop(handle);
        let rig = Rig {
            handle: Rc::new(start_core(
                &keychain, &config, &folder, &clock, &connector, None,
            )),
            opener,
            picker,
            jira,
            keychain,
            config,
            folder,
            clock,
            connector,
            holds: Vec::new(),
        };
        rig.quiet();
        rig
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Site,
    Email,
    Token,
}

pub struct Ui<'a> {
    pub cx: &'a mut VisualTestContext,
    pub rig: Rig,
    pub shell: Entity<Shell>,
}

impl Ui<'_> {
    pub fn relaunch(self) -> Rig {
        let Ui {
            cx: window,
            rig,
            shell,
        } = self;
        window.update(|window, _| window.remove_window());
        drop(shell);
        window.run_until_parked();
        rig.relaunch()
    }

    pub fn settle(&mut self) {
        self.rig.quiet();
        self.cx.run_until_parked();
        self.redraw();
    }

    pub fn await_rows(&mut self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.loaded_rows().len() != count && Instant::now() < deadline {
            self.settle();
        }
        self.settle();
    }

    pub fn await_has(&mut self, id: &str) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !self.has(id) && Instant::now() < deadline {
            self.settle();
        }
    }

    pub fn apply_before_a_draw(&mut self, intents: impl IntoIterator<Item = Intent>) {
        let mut sent = 0;
        let applied = self.before_a_draw(|rig| {
            for intent in intents {
                rig.handle.send(intent);
                sent += 1;
            }
        });
        assert!(applied >= sent, "{applied} snapshots for {sent} intents");
    }

    pub fn drain_snapshots_then(
        &mut self,
        snapshots: &Receiver<Snapshot>,
        after: impl FnOnce(&mut gpui::Window, &mut App),
    ) -> usize {
        let shell = self.shell.clone();
        self.cx.update(|window, app| {
            let applied = shell.update(app, |shell, cx| {
                let mut applied = 0;
                while let Ok(snapshot) = snapshots.try_recv() {
                    shell.apply(snapshot, window, cx);
                    applied += 1;
                }
                applied
            });
            after(window, app);
            applied
        })
    }

    pub fn drain_snapshots(&mut self, snapshots: &Receiver<Snapshot>) -> usize {
        self.drain_snapshots_then(snapshots, |_, _| {})
    }

    pub fn before_a_draw(&mut self, act: impl FnOnce(&Rig)) -> usize {
        let snapshots = self.rig.handle.snapshots();
        act(&self.rig);
        self.rig.quiet();
        let applied = self.drain_snapshots(&snapshots);
        self.settle();
        applied
    }

    pub fn click_then_draw_an_older_snapshot(&mut self, id: &str) {
        let older = self.rig.handle.latest();
        self.click_without_a_draw(id);
        let shell = self.shell.clone();
        self.cx.update(|window, app| {
            shell.update(app, |shell, cx| shell.apply(older, window, cx));
        });
        self.redraw();
        self.settle();
    }

    pub fn click_without_a_draw(&mut self, id: &str) {
        assert!(
            query::click(self.cx, id),
            "{id} is missing, disabled or has no handler"
        );
    }

    pub fn redraw(&mut self) {
        self.cx.update(|window, app| window.draw(app).clear(app));
    }

    pub fn advance(&mut self, by: Duration) {
        self.rig.clock.advance(by);
        self.settle();
    }

    pub fn tick(&mut self, by: Duration) {
        self.cx.executor().advance_clock(by);
        self.settle();
    }

    pub fn board_offset(&mut self) -> f32 {
        self.cx.read_entity(&self.shell, |shell, _| {
            -f32::from(shell.board_across_offset().x)
        })
    }

    pub fn backlog_offset(&mut self) -> f32 {
        self.cx.read_entity(&self.shell, |shell, _| {
            -f32::from(shell.backlog_rows().scroll_px_offset_for_scrollbar().y)
        })
    }

    pub fn backlog_top(&mut self) -> gpui::ListOffset {
        self.cx.read_entity(&self.shell, |shell, _| {
            shell.backlog_rows().logical_scroll_top()
        })
    }

    pub fn row_parts(&mut self, row: &str) -> Vec<&'static str> {
        [
            ("priority", format!("{row}-priority")),
            ("type", format!("{row}-type")),
            ("labels", format!("{row}-label-0")),
            ("epic", format!("{row}-epic")),
            ("age", format!("{row}-age")),
        ]
        .into_iter()
        .filter(|(_, part)| self.shown(part))
        .map(|(name, _)| name)
        .collect()
    }

    pub fn identities(&mut self) -> BTreeMap<String, (Role, String)> {
        self.nodes()
            .into_iter()
            .filter(|node| node.id != "pane-close" && node.id != "pane-back")
            .map(|node| (node.id, (node.role, node.label)))
            .collect()
    }

    pub fn nodes(&mut self) -> Vec<Node> {
        let window = query::window_id(self.cx);
        query::all(window)
    }

    pub fn assert_unique_ids(&mut self) {
        let mut ids: Vec<String> = self.nodes().into_iter().map(|node| node.id).collect();
        let total = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), total);
    }

    pub fn find(&mut self, id: &str) -> Option<Node> {
        let window = query::window_id(self.cx);
        query::find(window, id)
    }

    pub fn node(&mut self, id: &str) -> Node {
        if let Some(node) = self.find(id) {
            return node;
        }
        let ids: Vec<String> = self.nodes().into_iter().map(|node| node.id).collect();
        panic!("no element with id {id}, the screen holds {ids:?}")
    }

    pub fn has(&mut self, id: &str) -> bool {
        self.find(id).is_some()
    }

    pub fn label(&mut self, id: &str) -> String {
        self.node(id).label
    }

    pub fn within(&mut self, scope: &str) -> Vec<Node> {
        let window = query::window_id(self.cx);
        query::within(window, scope)
    }

    pub fn type_options(&mut self) -> Vec<Node> {
        self.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("issues-type-option-"))
            .collect()
    }

    pub fn type_option(&mut self, name: &str) -> String {
        self.type_options()
            .into_iter()
            .find(|node| node.label == name)
            .unwrap_or_else(|| panic!("expected a type option named {name}"))
            .id
    }

    pub fn tick_every_type(&mut self) {
        self.click("issues-type");
        let names: Vec<String> = self
            .type_options()
            .into_iter()
            .map(|node| node.label)
            .collect();
        self.press("escape");
        for name in names {
            self.tick_type(&name);
        }
    }

    pub fn tick_type(&mut self, name: &str) {
        if !self.has("issues-type-options") {
            self.click("issues-type");
        }
        let option = self.type_option(name);
        self.click(&option);
        self.focus_node(&option);
        self.press("escape");
        self.advance(j4m_core::PAUSE);
        self.settle();
    }

    pub fn by_role(&mut self, scope: &str, role: Role) -> Vec<Node> {
        self.within(scope)
            .into_iter()
            .filter(|node| node.role == role)
            .collect()
    }

    pub fn ids_of(&mut self, scope: &str, role: Role) -> Vec<String> {
        self.by_role(scope, role)
            .into_iter()
            .map(|node| node.id)
            .collect()
    }

    pub fn labels_of(&mut self, scope: &str, role: Role) -> Vec<String> {
        self.by_role(scope, role)
            .into_iter()
            .map(|node| node.label)
            .collect()
    }

    pub fn rows(&mut self) -> Vec<String> {
        self.ids_of("issues", Role::ListItem)
            .into_iter()
            .map(|id| id.trim_start_matches("issue-").to_string())
            .collect()
    }

    pub fn loaded_rows(&mut self) -> Vec<String> {
        let snapshot = self.rig.handle.latest();
        let j4m_core::snapshot::Screen::Main(main) = snapshot.screen else {
            return Vec::new();
        };
        let Some(issues) = main.issues else {
            return Vec::new();
        };
        let j4m_core::snapshot::IssuesState::Groups { groups, .. } = issues.state else {
            return Vec::new();
        };
        groups
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| row.key)
            .collect()
    }

    pub fn issues_view(&self) -> j4m_core::snapshot::IssuesView {
        let snapshot = self.rig.handle.latest();
        let j4m_core::snapshot::Screen::Main(main) = snapshot.screen else {
            panic!("the main screen is not shown");
        };
        main.issues.unwrap()
    }

    pub fn scroll_to_end(&mut self) {
        self.cx.read_entity(&self.shell, |shell, _| {
            let rows = shell.rows();
            let count = rows.item_count();
            if count > 0 {
                rows.scroll_to(gpui::ListOffset {
                    item_ix: count - 1,
                    offset_in_item: gpui::px(0.),
                });
            }
        });
        self.redraw();
    }

    pub fn top_item(&mut self) -> usize {
        self.cx.read_entity(&self.shell, |shell, _| {
            shell.rows().logical_scroll_top().item_ix
        })
    }

    pub fn top_entry(&mut self) -> Option<String> {
        let at = self.top_item();
        j4m_app::views::issue_list::entry_id(&self.issues_view(), at)
    }

    pub fn scroll_rows_by(&mut self, distance: gpui::Pixels) {
        self.cx.read_entity(&self.shell, |shell, _| {
            shell.rows().scroll_by(distance);
        });
        self.redraw();
    }

    pub fn rows_viewport(&mut self) -> gpui::Bounds<gpui::Pixels> {
        self.cx
            .read_entity(&self.shell, |shell, _| shell.rows().viewport_bounds())
    }

    pub fn scroll_rows_to(&mut self, item: usize) {
        self.cx.read_entity(&self.shell, |shell, _| {
            shell.rows().scroll_to(gpui::ListOffset {
                item_ix: item,
                offset_in_item: gpui::px(0.),
            });
        });
        self.redraw();
    }

    pub fn scroll_epics_to(&mut self, item: usize) {
        self.cx.read_entity(&self.shell, |shell, _| {
            shell.epic_rows().scroll_to(gpui::ListOffset {
                item_ix: item,
                offset_in_item: gpui::px(0.),
            });
        });
        self.redraw();
    }

    pub fn groups(&mut self) -> Vec<String> {
        self.ids_of("issues", Role::Button)
            .into_iter()
            .filter(|id| id.starts_with("group-") && !id.ends_with("-icon"))
            .collect()
    }

    pub fn group_labels(&mut self) -> Vec<String> {
        self.by_role("issues", Role::Button)
            .into_iter()
            .filter(|node| node.id.starts_with("group-"))
            .map(|node| node.label)
            .collect()
    }

    pub fn rows_outside(&mut self, group: &str) -> Vec<String> {
        let inside = self.rows_in(group);
        self.rows()
            .into_iter()
            .filter(|key| !inside.contains(key))
            .collect()
    }

    pub fn rows_in(&mut self, group: &str) -> Vec<String> {
        let mut inside = false;
        let mut keys = Vec::new();
        for node in self.within("issues") {
            if node.id.starts_with("group-")
                && !node.id.contains("-icon")
                && !node.id.ends_with("-chevron")
            {
                inside = node.id == group;
            } else if inside && node.role == Role::ListItem && node.id.starts_with("issue-") {
                keys.push(node.id.trim_start_matches("issue-").to_string());
            }
        }
        keys
    }

    pub fn read_keys(&self) -> Vec<String> {
        self.rig
            .requests_of(Call::ReadIssue)
            .into_iter()
            .map(|request| request.target)
            .collect()
    }

    pub fn read_count(&self) -> usize {
        self.read_keys().len()
    }

    pub fn pane_key(&mut self) -> Option<String> {
        self.find("issue-pane")
            .and_then(|node| node.label.split(' ').next_back().map(str::to_string))
    }

    pub fn selected_rows(&mut self) -> Vec<String> {
        self.by_role("issues", Role::ListItem)
            .into_iter()
            .filter(|node| node.selected)
            .map(|node| node.id.trim_start_matches("issue-").to_string())
            .collect()
    }

    pub fn project_rows(&mut self) -> Vec<Node> {
        self.by_role("sidebar", Role::ListItem)
            .into_iter()
            .filter(|node| {
                ["-issues", "-epics", "-board"]
                    .iter()
                    .all(|view| !node.id.ends_with(view))
            })
            .collect()
    }

    pub fn projects(&mut self) -> Vec<String> {
        self.project_rows()
            .into_iter()
            .map(|node| node.id.trim_start_matches("project-").to_string())
            .collect()
    }

    pub fn current_projects(&mut self) -> Vec<String> {
        self.project_rows()
            .into_iter()
            .filter(|node| node.selected)
            .map(|node| node.id.trim_start_matches("project-").to_string())
            .collect()
    }

    pub fn message(&mut self) -> Option<String> {
        let label = self.label("message");
        (label != strings::MESSAGE_SLOT).then_some(label)
    }

    pub fn options(&mut self) -> Vec<Node> {
        self.by_role("status-picker", Role::ListBoxOption)
    }

    pub fn click(&mut self, id: &str) {
        assert!(
            query::click(self.cx, id),
            "{id} is missing, disabled or has no handler"
        );
        self.settle();
    }

    pub fn pointer_click(&mut self, selector: &'static str) {
        let bounds = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} has no recorded bounds"));
        self.cx
            .simulate_click(bounds.center(), gpui::Modifiers::none());
        self.settle();
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.cx
            .simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
        self.settle();
    }

    pub fn resize_with_no_extra_frame(&mut self, width: f32, height: f32) {
        self.cx
            .simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
        self.rig.quiet();
        self.cx.run_until_parked();
    }

    pub fn bounds(&mut self, id: &str) -> gpui::Bounds<gpui::Pixels> {
        let selector: &'static str = Box::leak(id.to_owned().into_boxed_str());
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{id} has no recorded bounds"))
    }

    pub fn assert_shown_in_dialog(&mut self, id: &str) {
        let card = self.bounds("create-dialog");
        let footer = self.bounds("create-submit").top();
        let found = self.bounds(id);
        assert!(
            found.top() >= card.top() && found.bottom() <= footer,
            "{id} spans {:?} to {:?}, outside {:?} to the footer at {footer:?}",
            found.top(),
            found.bottom(),
            card.top()
        );
    }

    pub fn pointer_click_id(&mut self, id: &str) {
        self.pointer_click(Box::leak(id.to_owned().into_boxed_str()));
    }

    pub fn pointer_click_corner(&mut self, selector: &'static str) {
        let bounds = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} has no recorded bounds"));
        let at = gpui::point(bounds.right() - gpui::px(6.), bounds.top() + gpui::px(6.));
        self.cx.simulate_click(at, gpui::Modifiers::none());
        self.settle();
    }

    pub fn assert_inside(&mut self, id: &str, outer: &str) {
        let (inner, around) = (self.bounds(id), self.bounds(outer));
        assert!(
            inner.left() >= around.left()
                && inner.right() <= around.right()
                && inner.top() >= around.top()
                && inner.bottom() <= around.bottom(),
            "{id} {inner:?} outside {outer} {around:?}"
        );
    }

    pub fn assert_one_line(&mut self, id: &str, max_height: f32) {
        let height = self.bounds(id).size.height;
        assert!(
            height <= gpui::px(max_height),
            "{id} is {height:?} tall, more than one line of {max_height}"
        );
    }

    pub fn assert_fits(&mut self, state: &str, width: f32) {
        let ids: Vec<(String, Role)> = self
            .nodes()
            .into_iter()
            .map(|node| (node.id, node.role))
            .collect();
        let mut checked = 0;
        let scrolled = self.shown("board-columns");
        for (id, role) in ids {
            if !self.shown(&id) {
                continue;
            }
            checked += 1;
            if scrolled && (id.starts_with("board-column-") || id.starts_with("card-")) {
                continue;
            }
            let drawn = self.bounds(&id);
            assert!(
                drawn.left() >= gpui::px(0.) && drawn.right() <= gpui::px(width),
                "{state}: {id} at {drawn:?} leaves the {width} px window"
            );
            let row = id.starts_with("issue-")
                || id.starts_with("epic-")
                || id.starts_with("backlog-row-");
            if role == Role::ListItem && row {
                self.assert_one_line(&id, ROW_LINE);
            }
        }
        assert!(checked > 10, "{state}: only {checked} elements drawn");
        if scrolled {
            for id in ["board-columns", "board-columns-scrollbar"] {
                if self.shown(id) {
                    let drawn = self.bounds(id);
                    assert!(
                        drawn.left() >= gpui::px(0.) && drawn.right() <= gpui::px(width),
                        "{state}: {id} at {drawn:?} leaves the {width} px window"
                    );
                }
            }
        }
    }

    pub fn assert_backlog_lines(&mut self, state: &str) {
        let ids: Vec<(String, Role)> = self
            .nodes()
            .into_iter()
            .map(|node| (node.id, node.role))
            .collect();
        for (id, role) in ids {
            if !self.shown(&id) {
                continue;
            }
            let head = id == "backlog-section"
                || id
                    .strip_prefix("backlog-sprint-")
                    .is_some_and(|rest| rest.chars().all(|at| at.is_ascii_digit()));
            let row = role == Role::ListItem && id.starts_with("backlog-row-");
            let line = if head { SECTION_LINE } else { ROW_LINE };
            if head || row {
                let height = self.bounds(&id).size.height;
                assert!(
                    height <= gpui::px(line),
                    "{state}: {id} is {height:?} tall, more than one line"
                );
            }
        }
        if self.shown("backlog-selection") {
            let height = self.bounds("backlog-selection").size.height;
            assert!(
                height <= gpui::px(SECTION_LINE),
                "{state}: the selection bar is {height:?} tall"
            );
            for id in ["backlog-selection-move", "backlog-selection-clear"] {
                if self.shown(id) {
                    self.assert_inside(id, "backlog-selection");
                }
            }
        }
    }

    pub fn shown(&mut self, id: &str) -> bool {
        let selector: &'static str = Box::leak(id.to_owned().into_boxed_str());
        self.cx.debug_bounds(selector).is_some()
    }

    pub fn hover(&mut self, selector: &'static str) {
        let bounds = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} has no recorded bounds"));
        self.cx
            .simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
        self.settle();
    }

    pub fn drag_start(&mut self, from: &str) {
        let start = self.bounds(from).center();
        self.drag_from(start, start + gpui::point(gpui::px(12.), gpui::px(12.)));
    }

    pub fn drag_from(&mut self, start: gpui::Point<gpui::Pixels>, past: gpui::Point<gpui::Pixels>) {
        self.cx
            .simulate_mouse_down(start, gpui::MouseButton::Left, gpui::Modifiers::none());
        self.redraw();
        self.drag_to(past);
    }

    pub fn drag_to(&mut self, at: gpui::Point<gpui::Pixels>) {
        let held = Some(gpui::MouseButton::Left);
        self.cx
            .simulate_mouse_move(at, held, gpui::Modifiers::none());
        self.settle();
    }

    pub fn drag_over(&mut self, to: &str) {
        let end = self.bounds(to).center();
        self.drag_to(end);
    }

    pub fn release_over(&mut self, to: &str) {
        let end = self.bounds(to).center();
        self.release_at(end);
    }

    pub fn release_at(&mut self, at: gpui::Point<gpui::Pixels>) {
        self.cx
            .simulate_mouse_up(at, gpui::MouseButton::Left, gpui::Modifiers::none());
        self.settle();
    }

    pub fn click_blank_above(&mut self, id: &str) {
        let bounds = self.bounds(id);
        let blank = gpui::point(bounds.center().x, bounds.top() - gpui::px(40.));
        self.cx.simulate_click(blank, gpui::Modifiers::none());
        self.settle();
    }

    pub fn dragging(&mut self) -> bool {
        self.cx.update(|_, app| app.has_active_drag())
    }

    pub fn leave(&mut self) {
        self.cx.simulate_mouse_move(
            gpui::point(gpui::px(1.), gpui::px(1.)),
            None,
            gpui::Modifiers::none(),
        );
        self.settle();
    }

    pub fn click_without_settling(&mut self, id: &str) -> bool {
        let clicked = query::click(self.cx, id);
        self.rig.quiet();
        self.cx.run_until_parked();
        self.redraw();
        clicked
    }

    pub fn pick(&mut self, name: &str) -> bool {
        let id = self
            .options()
            .into_iter()
            .find(|node| node.label == name)
            .map(|node| node.id);
        match id {
            Some(id) => self.click_without_settling(&id),
            None => false,
        }
    }

    pub fn open_issue(&mut self, key: &str) {
        self.click(&format!("issue-{key}"));
    }

    pub fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    pub fn activate(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).unwrap();
        self.cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        self.cx.simulate_event(KeyUpEvent { keystroke });
        self.settle();
    }

    pub fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.settle();
    }

    fn state(&mut self, field: Field) -> Entity<InputState> {
        let form = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.form().clone());
        match field {
            Field::Site => form.site,
            Field::Email => form.email,
            Field::Token => form.token,
        }
    }

    pub fn filter_state(&mut self) -> Entity<InputState> {
        self.cx
            .read_entity(&self.shell, |shell, _| shell.filter().clone())
    }

    pub fn filter_placeholder(&mut self) -> String {
        let state = self.filter_state();
        self.cx.read_entity(&state, |state, _| {
            state.presentation().placeholder().to_string()
        })
    }

    pub fn filter_value(&mut self) -> String {
        let state = self.filter_state();
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn pill_search_value(&mut self) -> String {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.pill_search().clone());
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn candidate_search_value(&mut self) -> String {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.candidate_search().clone());
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn people_search_value(&mut self) -> String {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.people_search().clone());
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn create_summary_value(&mut self) -> String {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.create_summary().clone());
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn create_description_value(&mut self) -> String {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.create_description().clone());
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn create_summary_focused(&mut self) -> bool {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.create_summary().clone());
        self.cx
            .update(|window, app| state.read(app).focus_handle(app).is_focused(window))
    }

    fn title_state(&mut self) -> Entity<InputState> {
        self.cx
            .read_entity(&self.shell, |shell, _| shell.title().clone())
    }

    pub fn title_value(&mut self) -> String {
        let state = self.title_state();
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn title_focused(&mut self) -> bool {
        let state = self.title_state();
        self.cx
            .update(|window, app| state.read(app).focus_handle(app).is_focused(window))
    }

    pub fn line_value(&mut self) -> String {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.property_line().clone());
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn search_value(&mut self) -> String {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.property_search().clone());
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn palette_text(&mut self) -> String {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.palette_search().clone());
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn option_nodes(&mut self) -> Vec<Node> {
        self.nodes()
            .into_iter()
            .filter(|node| node.id.starts_with("create-list-option-"))
            .collect()
    }

    pub fn focus_node(&mut self, id: &str) {
        let focused = self
            .cx
            .update(|window, app| j4m_app::a11y::focus(id, window, app));
        assert!(focused, "{id} cannot take focus");
        self.settle();
    }

    pub fn type_into(&mut self, id: &str, text: &str) {
        self.focus_node(id);
        self.type_text(text);
    }

    pub fn type_summary(&mut self, text: &str) {
        self.type_into("create-summary", text);
    }

    pub fn field_text(&mut self, id: &str) -> String {
        let id = id
            .strip_prefix("create-field-")
            .and_then(|rest| rest.strip_suffix("-input"))
            .unwrap_or(id);
        let input = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.create_field_input(id))
            .unwrap_or_else(|| panic!("{id} has no text control"));
        match input {
            j4m_app::views::create_fields::FieldInput::Line(state) => self
                .cx
                .read_entity(&state, |state, _| state.value().to_string()),
            j4m_app::views::create_fields::FieldInput::Area(state) => self
                .cx
                .read_entity(&state, |state, _| state.value().to_string()),
        }
    }

    pub fn focus_create_description(&mut self) {
        let state = self
            .cx
            .read_entity(&self.shell, |shell, _| shell.create_description().clone());
        self.cx.update(|window, app| {
            let handle = state.read(app).focus_handle(app);
            window.focus(&handle, app);
        });
        self.settle();
    }

    pub fn focus_filter(&mut self) {
        let state = self.filter_state();
        self.cx.update(|window, app| {
            let handle = state.read(app).focus_handle(app);
            window.focus(&handle, app);
        });
        self.settle();
    }

    pub fn timed_keystroke(
        &mut self,
        character: char,
        typed: &str,
        text_in_snapshot: impl Fn(&Self) -> String,
    ) -> Duration {
        let started = MachineTime::now();
        self.cx.simulate_input(&character.to_string());
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.filter_value() != typed && Instant::now() < deadline {
            self.cx.run_until_parked();
        }
        while text_in_snapshot(self) != typed && Instant::now() < deadline {
            std::thread::yield_now();
        }
        self.cx.run_until_parked();
        self.redraw();
        started.elapsed()
    }

    pub fn timed_click(&mut self, id: &str) -> Duration {
        self.timed(|ui| assert!(query::click(ui.cx, id), "{id} cannot be clicked"))
    }

    pub fn timed_input(&mut self, character: char) -> Duration {
        self.timed(|ui| ui.cx.simulate_input(&character.to_string()))
    }

    fn timed(&mut self, act: impl FnOnce(&mut Self)) -> Duration {
        let before = self.rig.handle.revision();
        let started = MachineTime::now();
        act(self);
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.rig.handle.revision() == before && Instant::now() < deadline {
            self.cx.run_until_parked();
            std::thread::yield_now();
        }
        self.cx.run_until_parked();
        self.redraw();
        started.elapsed()
    }

    pub fn filter_typing(&mut self, text: &str) {
        self.focus_filter();
        self.type_text(text);
    }

    pub fn value(&mut self, field: Field) -> String {
        let state = self.state(field);
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn placeholder(&mut self, field: Field) -> String {
        let state = self.state(field);
        self.cx.read_entity(&state, |state, _| {
            state.presentation().placeholder().to_string()
        })
    }

    pub fn values(&mut self) -> [String; 3] {
        [Field::Site, Field::Email, Field::Token].map(|field| self.value(field))
    }

    pub fn set(&mut self, field: Field, text: &str) {
        let state = self.state(field);
        self.cx
            .update(|window, app| state.update(app, |input, cx| input.set_value(text, window, cx)));
    }

    pub fn fill(&mut self, site: &str, email: &str, token: &str) {
        self.set(Field::Site, site);
        self.set(Field::Email, email);
        self.set(Field::Token, token);
        self.settle();
    }

    pub fn fill_valid(&mut self) {
        self.fill(SITE, EMAIL, TOKEN);
    }

    pub fn focus(&mut self, field: Field) {
        let state = self.state(field);
        self.cx.update(|window, app| {
            let handle = state.read(app).focus_handle(app);
            window.focus(&handle, app);
        });
        self.settle();
    }

    pub fn focused(&mut self) -> Option<Field> {
        let states = [
            (Field::Site, self.state(Field::Site)),
            (Field::Email, self.state(Field::Email)),
            (Field::Token, self.state(Field::Token)),
        ];
        self.cx.update(|window, app| {
            states
                .iter()
                .find(|(_, state)| state.read(app).focus_handle(app).is_focused(window))
                .map(|(field, _)| *field)
        })
    }

    pub fn focused_id(&mut self) -> Option<String> {
        let field = self.focused().map(|field| match field {
            Field::Site => "site",
            Field::Email => "email",
            Field::Token => "token",
        });
        if let Some(id) = field {
            return Some(id.to_string());
        }
        self.cx
            .update(|window, _| j4m_app::a11y::focused_id(window))
    }

    pub fn tab_stops(&mut self, count: usize) -> Vec<Option<String>> {
        (0..count)
            .map(|_| {
                self.press("tab");
                self.focused_id()
            })
            .collect()
    }

    pub fn tab_to(&mut self, id: &str) {
        for _ in 0..200 {
            self.press("tab");
            if self.focused_id().as_deref() == Some(id) {
                return;
            }
        }
        panic!("Tab never reached {id}");
    }

    pub fn assert_unknown_site(&mut self, authority: &str) {
        assert_eq!(
            self.label("sign-in-error"),
            j4m_core::copy::no_site_at(authority)
        );
        assert!(self.node("site").invalid);
        assert!(!self.node("token").invalid);
    }

    pub fn sign_in(&mut self) {
        self.fill_valid();
        self.click("sign-in");
    }

    pub fn signed_in_with<'c>(cx: &'c mut TestAppContext, jira: &FakeJira) -> Ui<'c> {
        let mut ui = Setup::new().jira(jira).open(cx);
        ui.sign_in();
        ui
    }

    pub fn signed_in_to_a_failed_list(cx: &mut TestAppContext) -> Ui<'_> {
        let fake = FakeJira::mockup_world();
        fake.refuse_next(Call::ProjectStatuses, 503);
        let mut ui = Ui::signed_in_with(cx, &fake);
        assert!(ui.has("issues-error"));
        ui
    }

    pub fn signed_in(cx: &mut TestAppContext) -> Ui<'_> {
        let mut ui = Setup::new().open(cx);
        ui.sign_in();
        ui
    }

    pub fn signed_in_to_epics<'c>(cx: &'c mut TestAppContext, jira: &FakeJira) -> Ui<'c> {
        let mut ui = Ui::signed_in_with(cx, jira);
        ui.show_epics("CASE");
        ui
    }

    pub fn show_epics(&mut self, project: &str) {
        self.click(&format!("project-{project}-epics"));
    }

    pub fn epic_rows(&mut self) -> Vec<String> {
        self.ids_of("epics", Role::ListItem)
            .into_iter()
            .map(|id| id.trim_start_matches("epic-").to_string())
            .collect()
    }

    pub fn selected_epics(&mut self) -> Vec<String> {
        self.by_role("epics", Role::ListItem)
            .into_iter()
            .filter(|node| node.selected)
            .map(|node| node.id.trim_start_matches("epic-").to_string())
            .collect()
    }

    pub fn epic_groups(&mut self) -> Vec<String> {
        self.ids_of("epics", Role::Button)
            .into_iter()
            .filter(|id| id.starts_with("group-"))
            .collect()
    }

    pub fn row_label(&mut self, key: &str) -> String {
        self.label(&format!("issue-{key}"))
    }

    pub fn summary_of(&mut self, key: &str, status: &str) -> String {
        let label = self.row_label(key);
        let rest = label.strip_prefix(&format!("{key} ")).unwrap_or(&label);
        rest.strip_suffix(&format!(" {status}"))
            .unwrap_or(rest)
            .to_string()
    }

    pub fn option_names(&mut self) -> Vec<String> {
        self.options().into_iter().map(|node| node.label).collect()
    }

    pub fn opened_url(&self) -> Option<String> {
        self.rig.opener.opened().last().cloned()
    }

    pub fn opened_urls(&self) -> Vec<String> {
        self.rig.opener.opened()
    }

    pub fn list_probe(
        &mut self,
    ) -> Option<(gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>)> {
        let snapshot = self.rig.handle.latest();
        let j4m_core::snapshot::Screen::Main(main) = snapshot.screen else {
            return None;
        };
        let issues = main.issues.as_ref()?;
        let key = j4m_app::views::issue_list::highlighted(issues)?;
        let at = j4m_app::views::issue_list::row_index(issues, &key)?;
        self.cx.read_entity(&self.shell, |shell, _| {
            let rows = shell.rows();
            Some((rows.viewport_bounds(), rows.bounds_for_item(at)?))
        })
    }

    pub fn scroll_offset(&mut self) -> gpui::Point<gpui::Pixels> {
        self.cx.read_entity(&self.shell, |shell, _| {
            shell.rows().scroll_px_offset_for_scrollbar()
        })
    }

    pub fn scroll_top(&mut self) -> gpui::ListOffset {
        self.cx
            .read_entity(&self.shell, |shell, _| shell.rows().logical_scroll_top())
    }

    pub fn header(&mut self) -> Vec<(String, String)> {
        self.within("header")
            .into_iter()
            .filter(|node| node.id != "header")
            .map(|node| (node.id, node.label))
            .collect()
    }

    pub fn project_labels(&mut self) -> Vec<String> {
        self.project_rows()
            .into_iter()
            .map(|node| node.label)
            .collect()
    }

    pub fn ids_labelled(&mut self, label: &str) -> Vec<String> {
        self.nodes()
            .into_iter()
            .filter(|node| node.label == label)
            .map(|node| node.id)
            .collect()
    }

    pub fn search_targets(&self) -> Vec<String> {
        self.rig
            .requests_of(Call::SearchOpen)
            .into_iter()
            .map(|request| request.target)
            .collect()
    }

    pub fn only_issues_of(&mut self, project: &str) {
        let rows = self.rows();
        some(rows.clone());
        let prefix = format!("{project}-");
        assert!(
            rows.iter().all(|key| key.starts_with(&prefix)),
            "rows {rows:?} are not all {project}'s"
        );
    }
}

impl Ui<'_> {
    pub fn content_editor(&mut self) -> Entity<TextareaState> {
        self.cx
            .read_entity(&self.shell, |shell, _| shell.content_editor().clone())
    }

    pub fn editor_text(&mut self) -> String {
        let state = self.content_editor();
        self.cx
            .read_entity(&state, |state, _| state.value().to_string())
    }

    pub fn editor_caret(&mut self) -> usize {
        let state = self.content_editor();
        self.cx.read_entity(&state, |state, _| state.cursor())
    }

    pub fn editor_focused(&mut self) -> bool {
        let state = self.content_editor();
        self.cx
            .update(|window, app| state.read(app).focus_handle(app).is_focused(window))
    }

    pub fn open_editor(&mut self, prefix: &str) {
        self.click(&format!("{prefix}-edit"));
    }

    pub fn type_markdown(&mut self, text: &str) {
        self.press("ctrl-a cmd-a backspace");
        for (at, line) in text.split('\n').enumerate() {
            if at > 0 {
                self.press("enter");
            }
            if !line.is_empty() {
                self.type_text(line);
            }
        }
    }

    pub fn save_content(&mut self, prefix: &str, text: &str) {
        self.open_editor(prefix);
        self.type_markdown(text);
        self.press("ctrl-enter");
    }

    pub fn edit_bodies(&self) -> Vec<Value> {
        self.rig
            .requests_of(Call::EditIssue)
            .iter()
            .map(|request| serde_json::from_str(&request.detail).unwrap())
            .collect()
    }

    pub fn writes(&self) -> usize {
        self.rig
            .jira
            .requests()
            .iter()
            .filter(|request| {
                matches!(
                    request.call,
                    Call::EditIssue | Call::RunTransition | Call::CreateIssue
                )
            })
            .count()
    }

    pub fn shown_within(&mut self, prefix: &str) -> Vec<(Role, String)> {
        self.nodes()
            .into_iter()
            .filter_map(|node| {
                let rest = node.id.strip_prefix(prefix)?.to_owned();
                let content = ["-block-", "-placeholder-", "-inline-", "-link-", "-empty"]
                    .iter()
                    .any(|part| rest.starts_with(part));
                content.then_some((node.role, node.label))
            })
            .collect()
    }
}

pub fn description_case(name: &str) -> Value {
    descriptions::document(name).unwrap()
}

pub fn seed_field(fake: &FakeJira, key: &str, field: &str, case: &str) {
    scenario::with_rich_field(fake, key, field, &description_case(case));
}

pub fn stored_field(fake: &FakeJira, key: &str, field: &str) -> Value {
    fake.with_world(|world| world.read_issue(key, Some(field), None))
        .unwrap_or_else(|refusal| panic!("{key} is not stored: {refusal:?}"))
        .body["fields"][field]
        .clone()
}

pub struct Story {
    pub fake: FakeJira,
    pub criteria: String,
    pub prefix: String,
}

pub fn story(key: &str, description: &str, criteria: &str) -> Story {
    let fake = FakeJira::mockup_world();
    let id = screen_field(&fake, key, "Acceptance criteria");
    seed_field(&fake, key, "description", description);
    seed_field(&fake, key, &id, criteria);
    Story {
        prefix: format!("paragraph-{id}"),
        criteria: id,
        fake,
    }
}

pub fn by_build(debug: Duration, release: Duration) -> Duration {
    if cfg!(debug_assertions) {
        debug
    } else {
        release
    }
}

pub fn pane_limits() -> (Duration, Duration) {
    (
        by_build(Duration::from_secs(4), Duration::from_secs(1)),
        by_build(Duration::from_millis(800), Duration::from_millis(200)),
    )
}

pub fn tab_answers_within(ui: &mut Ui<'_>, limit: Duration) {
    let before = ui.focused_id();
    let pressed = MachineTime::now();
    ui.cx.simulate_keystrokes("tab");
    let answered = pressed.elapsed();
    assert_ne!(ui.focused_id(), before);
    assert!(answered < limit, "answered after {answered:?}");
}

pub fn ids_in(ui: &mut Ui<'_>, prefix: &str) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with(prefix) && node.role == Role::ListItem)
        .map(|node| node.id)
        .collect()
}

pub fn requests_of_call(fake: &FakeJira, call: Call) -> Vec<jira_api::local_jira::Recorded> {
    fake.requests()
        .into_iter()
        .filter(|request| request.call == call)
        .collect()
}

pub fn description_nodes(ui: &mut Ui<'_>) -> Vec<Node> {
    ui.within("description")
        .into_iter()
        .filter(|node| node.id != "description")
        .collect()
}

pub fn ids(ui: &mut Ui<'_>, prefix: &str) -> Vec<Node> {
    description_nodes(ui)
        .into_iter()
        .filter(|node| node.id.starts_with(prefix))
        .collect()
}

pub fn block_placeholders(ui: &mut Ui<'_>) -> Vec<String> {
    ids(ui, "description-placeholder-")
        .into_iter()
        .filter(|node| node.role == Role::Group)
        .map(|node| node.label)
        .collect()
}

pub fn retype_title(ui: &mut Ui<'_>, text: &str) {
    ui.press("ctrl-a cmd-a backspace");
    if !text.is_empty() {
        ui.type_text(text);
    }
}

pub fn save_title(ui: &mut Ui<'_>, text: &str) {
    ui.click("pane-title");
    retype_title(ui, text);
    ui.press("enter");
}

pub fn stored_issue(fake: &FakeJira, key: &str) -> serde_json::Value {
    fake.with_world(|world| world.read_issue(key, None, None))
        .unwrap_or_else(|refusal| panic!("{key} is not stored: {refusal:?}"))
        .body
}

pub fn create_by_keyboard(ui: &mut Ui<'_>, fake: &FakeJira) -> serde_json::Value {
    ui.press("ctrl-enter");
    assert_eq!(creates(ui), 1);
    assert!(!ui.has("create-dialog"));
    let key = created_key(ui);
    stored_issue(fake, &key)
}

pub fn creates(ui: &Ui<'_>) -> usize {
    ui.rig.requests_of(Call::CreateIssue).len()
}

pub fn type_id(ui: &mut Ui<'_>, name: &str) -> String {
    ui.nodes()
        .into_iter()
        .find(|node| node.id.starts_with("create-type-") && node.label == name)
        .unwrap()
        .id
}

pub fn choose(ui: &mut Ui<'_>, name: &str) {
    let id = type_id(ui, name);
    ui.click(&id);
}

pub fn field_names(ui: &mut Ui<'_>) -> Vec<String> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::ListItem && node.id.starts_with("create-field-"))
        .map(|node| node.label)
        .collect()
}

pub fn assert_create_nodes_named(ui: &mut Ui<'_>) {
    let named: Vec<_> = ui
        .nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("create-"))
        .collect();
    some(named.iter());
    for node in named {
        assert!(!node.label.is_empty(), "{} has no label", node.id);
    }
}

pub fn assert_nothing_marked(ui: &mut Ui<'_>) {
    none(ui.nodes().into_iter().filter(|node| {
        node.id.starts_with("create-") && node.id.ends_with("-mark")
            || node.id == "create-mark"
            || node.id == "create-error"
            || node.id == "create-outcome"
    }));
}

pub const THEMES: [ThemeMode; 2] = [ThemeMode::Light, ThemeMode::Dark];

pub fn open_as(ui: &mut Ui<'_>, kind: &str) {
    ui.press("c");
    ui.await_has("create-submit");
    choose(ui, kind);
    ui.await_has("create-fields");
    ui.settle();
}

pub fn field_id(ui: &mut Ui<'_>, name: &str) -> String {
    ui.nodes()
        .into_iter()
        .filter(|node| node.role == Role::ListItem)
        .find(|node| node.label == name || node.label == format!("{name}, required"))
        .and_then(|node| node.id.strip_prefix("create-field-").map(str::to_owned))
        .unwrap_or_else(|| panic!("{name} has no row"))
}

pub fn field_input(ui: &mut Ui<'_>, name: &str) -> String {
    format!("create-field-{}-input", field_id(ui, name))
}

pub fn screen_reads(ui: &Ui<'_>) -> usize {
    ui.rig.requests_of(Call::CreateFields).len()
}

pub fn stored_type_id(fake: &FakeJira, project: &str, type_name: &str) -> String {
    let body = fake
        .with_world(|world| world.creatable_types(project, None, None))
        .unwrap()
        .body;
    body["issueTypes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|kind| kind["name"] == type_name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub fn create_screen_address(fake: &FakeJira, project: &str, type_name: &str) -> String {
    let pid = fake.with_world(|world| world.project(project).unwrap().id());
    let kind = stored_type_id(fake, project, type_name);
    format!("/secure/CreateIssueDetails!init.jspa?pid={pid}&issuetype={kind}")
}

pub fn picker(ui: &mut Ui<'_>, name: &str) -> String {
    format!("create-field-{}-picker", field_id(ui, name))
}

pub fn open_list(ui: &mut Ui<'_>, name: &str) -> String {
    let id = picker(ui, name);
    ui.click(&id);
    assert!(ui.has("create-list-search"), "{name} did not open");
    ui.settle();
    id
}

pub fn option_id(ui: &mut Ui<'_>, label: &str) -> String {
    ui.option_nodes()
        .into_iter()
        .find(|node| node.label == label)
        .unwrap_or_else(|| panic!("no option {label}"))
        .id
}

pub fn retry_by_keyboard(ui: &mut Ui<'_>) {
    ui.await_has("create-retry");
    ui.tab_to("create-retry");
    ui.activate("enter");
    ui.await_has("create-fields");
    ui.settle();
}

pub fn click_option(ui: &mut Ui<'_>, label: &str) {
    let id = option_id(ui, label);
    ui.click(&id);
}

pub fn assert_no_token(ui: &mut Ui<'_>) {
    for node in ui.nodes() {
        assert!(!node.label.contains(TOKEN), "{}", node.id);
        assert!(!node.description.clone().unwrap_or_default().contains(TOKEN));
    }
}

pub fn assert_named(ui: &mut Ui<'_>) {
    ui.assert_unique_ids();
    for node in ui.nodes() {
        assert_ne!(node.label.trim(), "", "{} has no label", node.id);
        assert_ne!(node.role, Role::Unknown, "{} has no role", node.id);
    }
}

pub fn assert_toast_clears_at_four_seconds(ui: &mut Ui<'_>, pane: &str) {
    assert_toast_clears_after(ui, Duration::from_secs(4), pane);
}

pub fn assert_toast_clears_after(ui: &mut Ui<'_>, shown: Duration, pane: &str) {
    assert!(ui.has("message-dismiss"));
    ui.advance(shown.checked_sub(Duration::from_millis(100)).unwrap());
    assert!(ui.has("message-dismiss"));
    ui.advance(Duration::from_millis(100));
    assert!(!ui.has("message-dismiss"));
    assert_eq!(ui.message(), None);
    assert!(ui.has(pane));
}

pub fn open_case_3_with_its_read_refused(cx: &mut TestAppContext) -> (FakeJira, Ui<'_>) {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::ReadIssue, 404);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    (fake, ui)
}

pub fn created_key(ui: &mut Ui<'_>) -> String {
    ui.message()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .trim_end_matches('.')
        .to_owned()
}

pub fn theme(ui: &mut Ui<'_>, mode: ThemeMode) {
    ui.cx.update(|_, app| Theme::change(mode, None, app));
    ui.settle();
}

pub fn pill_id(slug: &str) -> String {
    pill_in("issues", slug)
}

pub fn pill_in(bar: &str, slug: &str) -> String {
    if bar == "issues" {
        format!("issues-{slug}")
    } else {
        format!("{bar}-pill-{slug}")
    }
}

pub fn value_prefix(bar: &str, slug: &str) -> String {
    if bar == "issues" {
        format!("issues-{slug}-option-")
    } else {
        format!("{bar}-pill-{slug}-value-")
    }
}

pub fn open_pill(ui: &mut Ui<'_>, slug: &str) {
    open_pill_in(ui, "issues", slug);
}

pub fn open_pill_in(ui: &mut Ui<'_>, bar: &str, slug: &str) {
    ui.click(&pill_in(bar, slug));
}

pub fn value_id(ui: &mut Ui<'_>, slug: &str, text: &str) -> String {
    value_in(ui, "issues", slug, text)
}

pub fn value_in(ui: &mut Ui<'_>, bar: &str, slug: &str, text: &str) -> String {
    let prefix = value_prefix(bar, slug);
    let counted = format!("{text}, ");
    ui.within(&format!("{bar}-filters"))
        .into_iter()
        .find(|node| {
            node.id.starts_with(&prefix)
                && if bar == "issues" {
                    node.label == text
                } else {
                    node.label.starts_with(&counted)
                }
        })
        .unwrap_or_else(|| panic!("expected a {slug} value named {text}"))
        .id
}

pub fn tick_epic(ui: &mut Ui<'_>, summary: &str) {
    ui.click(&pill_id("epic"));
    let id = epic_value(ui, summary).id;
    ui.click(&id);
    ui.press("escape");
}

pub fn tick_value(ui: &mut Ui<'_>, slug: &str, text: &str) {
    let id = value_id(ui, slug, text);
    ui.click(&id);
}

pub fn value_nodes(ui: &mut Ui<'_>, slug: &str) -> Vec<Node> {
    let prefix = value_prefix("issues", slug);
    ui.by_role("issues-filters", Role::ListBoxOption)
        .into_iter()
        .filter(|node| node.id.starts_with(&prefix))
        .collect()
}

pub fn epic_value(ui: &mut Ui<'_>, text: &str) -> Node {
    value_nodes(ui, "epic")
        .into_iter()
        .find(|node| node.label.contains(text))
        .unwrap_or_else(|| panic!("no epic value shows {text}"))
}

pub fn created(fake: &FakeJira, project: &str, kind: &str, summary: &str, extra: &Value) -> String {
    let mut fields = json!({
        "project": {"key": project},
        "issuetype": {"name": kind},
        "summary": summary,
    });
    for (id, value) in extra.as_object().unwrap() {
        fields[id.as_str()] = value.clone();
    }
    let answer = fake
        .with_world(|world| world.create_issue(&json!({ "fields": fields })))
        .unwrap_or_else(|refusal| panic!("{summary} was refused: {refusal:?}"));
    answer.body["key"].as_str().unwrap().to_owned()
}

pub fn edit_stored(fake: &FakeJira, key: &str, body: &Value) {
    fake.with_world(|world| world.edit_issue(key, body))
        .unwrap_or_else(|refusal| panic!("{key} refused {body}: {refusal:?}"));
}

pub fn screen_field(fake: &FakeJira, like: &str, name: &str) -> String {
    let read = stored_edit_screen(fake, like);
    let (id, _) = read
        .iter()
        .find(|(_, field)| field["name"] == name)
        .unwrap_or_else(|| panic!("{like}'s edit screen has no {name}"));
    id.clone()
}

fn stored_edit_screen(fake: &FakeJira, key: &str) -> Vec<(String, Value)> {
    let answer = fake
        .with_world(|world| world.read_issue(key, Some("*all"), Some("names,schema,editmeta")))
        .unwrap_or_else(|refusal| panic!("{key} is not stored: {refusal:?}"));
    answer.body["editmeta"]["fields"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, field)| (id.clone(), field.clone()))
        .collect()
}

pub fn property_labels(ui: &mut Ui<'_>) -> Vec<String> {
    ui.labels_of("properties", Role::ListItem)
}

pub const LIST_SEARCH: &str = "prop-list-search";

pub fn opened_issue<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, key: &str) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    ui.advance(Duration::from_secs(3));
    ui.open_issue(key);
    ui
}

pub fn assert_second_status_pick_is_refused_while_saving(ui: &mut Ui<'_>) {
    assert!(!ui.pick("Done"));
    assert_eq!(ui.rig.requests_of(Call::RunTransition).len(), 1);
}

pub fn assert_status_rolled_back_with_the_toast(ui: &mut Ui<'_>) {
    assert!(!ui.has("issue-CASE-3-saving"));
    assert!(!ui.has("pane-saving"));
    assert_eq!(ui.label("pane-status"), "To Do");
    assert!(ui.row_label("CASE-3").ends_with(" To Do"));
    let expected = j4m_core::copy::change_refused("CASE-3", &http_error(400));
    assert_eq!(ui.message().as_deref(), Some(expected.as_str()));
}

pub fn refusing_status_change(cx: &mut TestAppContext) -> Ui<'_> {
    let fake = FakeJira::mockup_world();
    fake.refuse_next(Call::RunTransition, 400);
    let mut ui = Ui::signed_in_with(cx, &fake);
    ui.open_issue("CASE-3");
    ui
}

pub fn pick_and_settle(ui: &mut Ui<'_>, status: &str) {
    assert!(ui.pick(status));
    ui.settle();
}

pub fn failed_pane<'c>(cx: &'c mut TestAppContext, fake: &FakeJira, key: &str) -> Ui<'c> {
    let mut ui = Ui::signed_in_with(cx, fake);
    fake.refuse_next(Call::ReadIssue, 404);
    ui.open_issue(key);
    assert!(ui.has("pane-error"));
    ui
}

pub fn value_button(field: &str) -> String {
    format!("prop-{field}-value")
}

pub fn line_input(field: &str) -> String {
    format!("prop-{field}-input")
}

pub fn reveal_empty_fields(ui: &mut Ui<'_>) {
    if ui
        .find("empty-fields")
        .is_some_and(|line| line.expanded == Some(false))
    {
        ui.click("empty-fields");
    }
}

pub fn open_property(ui: &mut Ui<'_>, field: &str) {
    reveal_empty_fields(ui);
    ui.click(&value_button(field));
}

pub fn list_rows(ui: &mut Ui<'_>) -> Vec<Node> {
    ui.nodes()
        .into_iter()
        .filter(|node| node.id.starts_with("prop-list-option-"))
        .collect()
}

pub fn list_labels(ui: &mut Ui<'_>) -> Vec<String> {
    list_rows(ui).into_iter().map(|row| row.label).collect()
}

pub fn ticked_labels(ui: &mut Ui<'_>) -> Vec<String> {
    list_rows(ui)
        .into_iter()
        .filter(|row| row.selected)
        .map(|row| row.label)
        .collect()
}

pub fn pick_row(ui: &mut Ui<'_>, label: &str) {
    let rows = list_rows(ui);
    let row = rows
        .iter()
        .find(|row| row.label == label)
        .unwrap_or_else(|| {
            let shown: Vec<&String> = rows.iter().map(|row| &row.label).collect();
            panic!("the list has no row {label}: {shown:?}")
        });
    let id = row.id.clone();
    ui.click(&id);
}

pub fn assert_saving(ui: &mut Ui<'_>, field: &str, shown: &str) {
    let node = ui.node(&value_button(field));
    assert_eq!(node.label, j4m_core::copy::saving_label(shown));
    assert!(node.handler.is_none(), "{shown} can be pressed");
}

pub fn assert_settled(ui: &mut Ui<'_>, field: &str, shown: &str) {
    let node = ui.node(&value_button(field));
    assert_eq!(node.label, shown);
    assert!(node.handler.is_some(), "{shown} cannot be pressed");
}

pub fn marked(ui: &mut Ui<'_>, key: &str) -> bool {
    ui.has(&format!("issue-{key}-saving"))
}

pub fn assert_marked(ui: &mut Ui<'_>, key: &str) {
    for id in [format!("issue-{key}-saving"), "pane-saving".to_owned()] {
        let node = ui.node(&id);
        assert_eq!(node.role, Role::Status, "{id}");
        assert_eq!(node.label, strings::SAVING, "{id}");
    }
}

pub fn assert_unmarked(ui: &mut Ui<'_>, key: &str) {
    assert!(!marked(ui, key), "{key} still shows the mark");
    assert!(!ui.has("pane-saving"));
}

pub fn nothing(ui: &mut Ui<'_>) -> Option<String> {
    ui.find("prop-list-nothing").map(|node| node.label)
}

pub fn assert_list_closed(ui: &mut Ui<'_>) {
    assert!(!ui.has(LIST_SEARCH));
    none(list_labels(ui));
}

pub fn click_row(ui: &mut Ui<'_>, label: &str) {
    let id = list_rows(ui)
        .into_iter()
        .find(|row| row.label == label)
        .unwrap_or_else(|| panic!("no row {label}"))
        .id;
    ui.pointer_click_id(&id);
}

pub fn highlighted_row(ui: &mut Ui<'_>) -> Option<String> {
    ui.node("prop-list-options").active_descendant
}

pub fn retype_line(ui: &mut Ui<'_>, text: &str) {
    ui.press("ctrl-a cmd-a backspace");
    if !text.is_empty() {
        ui.type_text(text);
    }
}

pub fn save_line(ui: &mut Ui<'_>, field: &str, text: &str) {
    open_property(ui, field);
    retype_line(ui, text);
    ui.press("enter");
}

pub fn assert_identities_kept(
    wide: &BTreeMap<String, (Role, String)>,
    narrow: &BTreeMap<String, (Role, String)>,
    width: f32,
) {
    for (id, seen) in narrow {
        if let Some(before) = wide.get(id) {
            assert_eq!(seen, before, "{id} at {width}");
        }
    }
}
