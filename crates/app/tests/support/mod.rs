#![allow(dead_code)]

use std::rc::Rc;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use gpui::{
    AppContext as _, Entity, FocusHandle, Focusable as _, KeyDownEvent, KeyUpEvent, Keystroke,
    Role, TestAppContext, VisualTestContext,
};
use gpui_component::Root;
use gpui_component::input::InputState;
use j4m_app::a11y::{Node, query};
use j4m_app::strings;
use j4m_app::views::shell::Shell;
use j4m_core::test_support::{
    FakeConnector, FakeCredentialStore, KeychainMode, ManualClock, MemoryConfig, TEST_EMAIL,
    TEST_SITE, TEST_TOKEN,
};
use j4m_core::{Config, Core, CoreHandle, DebugOverrides, Ports, View};
use jira_api::fake::{Call, FakeJira, Held, Recorded};
use jira_api::{JiraError, LoopbackHttp, Site};

pub const SITE: &str = TEST_SITE;
pub const EMAIL: &str = TEST_EMAIL;
pub const TOKEN: &str = TEST_TOKEN;

pub struct Rig {
    pub handle: Rc<CoreHandle>,
    pub jira: FakeJira,
    pub keychain: Arc<FakeCredentialStore>,
    pub config: Arc<MemoryConfig>,
    pub clock: Arc<ManualClock>,
}

pub struct Setup {
    jira: FakeJira,
    mode: KeychainMode,
    token: bool,
    config: Option<Config>,
}

pub fn account_site() -> String {
    Site::parse(SITE, LoopbackHttp::Allowed)
        .map(|site| site.as_str().to_string())
        .unwrap_or_default()
}

pub fn none<T>(items: impl IntoIterator<Item = T>) {
    let count = items.into_iter().count();
    assert_eq!(count, 0, "expected nothing, found {count} items");
}

pub fn some<T>(items: impl IntoIterator<Item = T>) {
    assert_ne!(items.into_iter().count(), 0, "expected at least one item");
}

pub fn http_error(code: u16) -> JiraError {
    JiraError::Status {
        code,
        messages: Vec::new(),
    }
}

pub fn saved_config(project: Option<&str>) -> Config {
    Config {
        site: SITE.to_string(),
        email: EMAIL.to_string(),
        last_project: project.map(str::to_string),
        last_view: project.map(|_| View::Issues),
    }
}

impl Setup {
    pub fn new() -> Self {
        Self {
            jira: FakeJira::mockup_world(),
            mode: KeychainMode::Works,
            token: false,
            config: None,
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

    pub fn saved_session(mut self, project: Option<&str>) -> Self {
        self.token = true;
        self.config = Some(saved_config(project));
        self
    }

    pub fn saved_config_only(mut self) -> Self {
        self.config = Some(saved_config(None));
        self
    }

    pub fn start(self) -> Rig {
        let keychain = Arc::new(FakeCredentialStore::new(self.mode));
        if self.token {
            keychain.put(&account_site(), EMAIL, TOKEN);
        }
        let config = Arc::new(MemoryConfig::new());
        if let Some(saved) = self.config {
            config.put(saved);
        }
        let clock = Arc::new(ManualClock::new());
        let handle = Core::start(Ports {
            connector: Arc::new(FakeConnector::new(self.jira.clone())),
            credentials: keychain.clone(),
            config: config.clone(),
            clock: clock.clone(),
            overrides: DebugOverrides {
                session: None,
                config_dir: None,
            },
        });
        let rig = Rig {
            handle: Rc::new(handle),
            jira: self.jira,
            keychain,
            config,
            clock,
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
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut seen = self.handle.revision();
        let mut still = 0;
        while still < 20 && Instant::now() < deadline {
            sleep(Duration::from_millis(3));
            let now = self.handle.revision();
            still = if now == seen { still + 1 } else { 0 };
            seen = now;
        }
    }

    pub fn open(self, cx: &mut TestAppContext) -> Ui<'_> {
        cx.executor().allow_parking();
        cx.update(gpui_component::init);
        let handle = Rc::clone(&self.handle);
        let mut shell = None;
        let (_, window) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Shell::new(handle, window, cx));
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
        self.jira
            .requests()
            .into_iter()
            .filter(|request| request.call == call)
            .collect()
    }

    pub fn hold(&self, call: Call) -> Held {
        self.jira.hold(call)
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
    pub fn settle(&mut self) {
        self.rig.quiet();
        self.cx.run_until_parked();
        self.redraw();
    }

    pub fn await_rows(&mut self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.rows().len() != count && Instant::now() < deadline {
            self.settle();
        }
    }

    pub fn await_has(&mut self, id: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.has(id) && Instant::now() < deadline {
            self.settle();
        }
    }

    pub fn redraw(&mut self) {
        self.cx.update(|window, app| window.draw(app).clear(app));
    }

    pub fn advance(&mut self, by: Duration) {
        self.rig.clock.advance(by);
        self.settle();
    }

    pub fn nodes(&mut self) -> Vec<Node> {
        let window = query::window_id(self.cx);
        query::all(window)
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

    pub fn selected_rows(&mut self) -> Vec<String> {
        self.by_role("issues", Role::ListItem)
            .into_iter()
            .filter(|node| node.selected)
            .map(|node| node.id.trim_start_matches("issue-").to_string())
            .collect()
    }

    pub fn projects(&mut self) -> Vec<String> {
        self.ids_of("sidebar", Role::ListItem)
            .into_iter()
            .map(|id| id.trim_start_matches("project-").to_string())
            .collect()
    }

    pub fn current_projects(&mut self) -> Vec<String> {
        self.by_role("sidebar", Role::ListItem)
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
        let handles: Vec<(String, FocusHandle)> = self
            .nodes()
            .into_iter()
            .filter_map(|node| node.focus.map(|focus| (node.id, focus)))
            .collect();
        self.cx.update(|window, _| {
            handles
                .into_iter()
                .find(|(_, focus)| focus.is_focused(window))
                .map(|(id, _)| id)
        })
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

    pub fn signed_in(cx: &mut TestAppContext) -> Ui<'_> {
        let mut ui = Setup::new().open(cx);
        ui.sign_in();
        ui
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
        self.cx.opened_url()
    }

    pub fn header(&mut self) -> Vec<(String, String)> {
        self.within("header")
            .into_iter()
            .filter(|node| node.id != "header")
            .map(|node| (node.id, node.label))
            .collect()
    }

    pub fn project_labels(&mut self) -> Vec<String> {
        self.labels_of("sidebar", Role::ListItem)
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
            .requests_of(Call::Search)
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
