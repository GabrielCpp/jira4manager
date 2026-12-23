use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use jira_api::local_jira::FakeJira;
use jira_api::{Credentials, JiraApi, LoopbackHttp, Queued, Site};

use super::{
    FakeCredentialStore, KeychainMode, ManualClock, MemoryConfig, MemoryCopyFolder, StoreHold,
    StoreOp, TEST_EMAIL, TEST_SITE, TEST_TOKEN, arranged_stores,
};
use crate::config::{DebugOverrides, DebugSession};
use crate::config_store::Config;
use crate::ports::JiraConnector;
use crate::runner::{Core, CoreHandle, Ports};
use crate::snapshot::{CoreEvent, Intent, Screen, Snapshot};
use jira_api::Token;

pub struct FakeConnector {
    jira: FakeJira,
    sites: Vec<(String, FakeJira)>,
    seen: Mutex<Vec<(String, String, String)>>,
    queued: bool,
}

impl FakeConnector {
    #[must_use]
    pub fn new(jira: FakeJira) -> Self {
        Self {
            jira,
            sites: Vec::new(),
            seen: Mutex::new(Vec::new()),
            queued: false,
        }
    }

    #[must_use]
    pub fn queued(mut self) -> Self {
        self.queued = true;
        self
    }

    #[must_use]
    pub fn with_sites(jira: FakeJira, sites: Vec<(String, FakeJira)>) -> Self {
        sites
            .into_iter()
            .fold(Self::new(jira), |connector, (site, jira)| {
                connector.site(&site, jira)
            })
    }

    #[must_use]
    pub fn site(mut self, site: &str, jira: FakeJira) -> Self {
        self.sites.push((site_text(site), jira));
        self
    }

    #[must_use]
    pub fn seen(&self) -> Vec<(String, String, String)> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl JiraConnector for FakeConnector {
    fn connect(&self, credentials: &Credentials) -> Arc<dyn JiraApi> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((
                credentials.site.as_str().to_string(),
                credentials.email.clone(),
                credentials.token.expose().to_string(),
            ));
        let site = credentials.site.as_str();
        let jira = self
            .sites
            .iter()
            .find(|(known, _)| known == site)
            .map_or(&self.jira, |(_, jira)| jira);
        let api: Arc<dyn JiraApi> = Arc::new(jira.clone());
        if self.queued {
            Arc::new(Queued::new(api))
        } else {
            api
        }
    }
}

fn site_text(site: &str) -> String {
    Site::parse(site, LoopbackHttp::Allowed).map_or_default(|site| site.as_str().to_string())
}

pub struct HarnessBuilder {
    jira: FakeJira,
    mode: KeychainMode,
    stored: Option<String>,
    config: Option<Config>,
    config_unreadable: bool,
    config_unwritable: bool,
    other_sites: Vec<(String, FakeJira)>,
    holds: Vec<StoreOp>,
    debug: Option<DebugSession>,
    queued: bool,
}

impl HarnessBuilder {
    #[must_use]
    pub fn queued(mut self) -> Self {
        self.queued = true;
        self
    }

    #[must_use]
    pub fn jira(mut self, jira: FakeJira) -> Self {
        self.jira = jira;
        self
    }

    #[must_use]
    pub fn keychain(mut self, mode: KeychainMode) -> Self {
        self.mode = mode;
        self
    }

    #[must_use]
    pub fn stored_token(mut self, token: &str) -> Self {
        self.stored = Some(token.to_string());
        self
    }

    #[must_use]
    pub fn other_site(mut self, site: &str, jira: FakeJira) -> Self {
        self.other_sites.push((site.to_string(), jira));
        self
    }

    #[must_use]
    pub fn config_unwritable(mut self) -> Self {
        self.config_unwritable = true;
        self
    }

    #[must_use]
    pub fn hold_keychain(mut self, op: StoreOp) -> Self {
        self.holds.push(op);
        self
    }

    #[must_use]
    pub fn config(mut self, config: Config) -> Self {
        self.config = Some(config);
        self
    }

    #[must_use]
    pub fn config_unreadable(mut self) -> Self {
        self.config_unreadable = true;
        self
    }

    #[must_use]
    pub fn debug_session(self) -> Self {
        self.debug_site(TEST_SITE)
    }

    #[must_use]
    pub fn debug_site(mut self, site: &str) -> Self {
        self.debug = Some(DebugSession {
            site: site.to_string(),
            email: TEST_EMAIL.to_string(),
            token: Token::new(TEST_TOKEN),
        });
        self
    }

    #[must_use]
    pub fn start(self) -> CoreHarness {
        let (keychain, config, holds) = arranged_stores(
            self.mode,
            self.stored.as_deref(),
            self.config,
            self.config_unreadable,
            self.config_unwritable,
            &self.holds,
        );
        let mut connector = FakeConnector::with_sites(self.jira.clone(), self.other_sites);
        if self.queued {
            connector = connector.queued();
        }
        let mut harness = launch(
            self.jira,
            keychain,
            config,
            Arc::new(MemoryCopyFolder::new()),
            Arc::new(ManualClock::new()),
            Arc::new(connector),
            self.debug,
        );
        harness.holds = holds;
        harness
    }
}

fn settle_core_within(handle: &CoreHandle, held: impl Fn() -> u64, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut last = handle.revision();
    let mut quiet = 0u32;
    let mut busy_spins = 0u32;
    while quiet < 2 {
        assert!(
            Instant::now() < deadline,
            "core did not settle within {timeout:?} (revision={last}, held={})",
            held()
        );
        let now = handle.revision();
        if now == last && handle.waits_only_on(held()) {
            quiet += 1;
            busy_spins = 0;
            if quiet < 2 {
                std::thread::yield_now();
            }
        } else {
            quiet = 0;
            last = now;
            busy_spins += 1;
            if busy_spins < 16 {
                std::thread::yield_now();
            } else {
                sleep(Duration::from_millis(1));
            }
        }
    }
}

pub fn settle_core(handle: &CoreHandle, held: impl Fn() -> u64) {
    settle_core_within(handle, held, Duration::from_secs(60));
}

fn drain_events_with_pick(
    events: &Receiver<CoreEvent>,
    mut sink: impl FnMut(CoreEvent),
) -> Option<u64> {
    let mut serial = None;
    while let Ok(event) = events.try_recv() {
        if let CoreEvent::PickFolder { serial: next } = event {
            serial = Some(next);
        }
        sink(event);
    }
    serial
}

#[must_use]
pub fn expect_pick_serial(events: &Receiver<CoreEvent>) -> u64 {
    drain_events_with_pick(events, |_| {})
        .unwrap_or_else(|| panic!("expected CoreEvent::PickFolder"))
}

#[must_use]
pub fn start_core(
    keychain: &Arc<FakeCredentialStore>,
    config: &Arc<MemoryConfig>,
    folder: &Arc<MemoryCopyFolder>,
    clock: &Arc<ManualClock>,
    connector: &Arc<FakeConnector>,
    debug: Option<DebugSession>,
) -> CoreHandle {
    Core::start(Ports {
        connector: connector.clone(),
        credentials: keychain.clone(),
        config: config.clone(),
        copy_folder: folder.clone(),
        clock: clock.clone(),
        overrides: DebugOverrides {
            session: debug,
            config_dir: None,
            folder_picker: None,
        },
    })
}

fn launch(
    jira: FakeJira,
    keychain: Arc<FakeCredentialStore>,
    config: Arc<MemoryConfig>,
    folder: Arc<MemoryCopyFolder>,
    clock: Arc<ManualClock>,
    connector: Arc<FakeConnector>,
    debug: Option<DebugSession>,
) -> CoreHarness {
    let handle = start_core(&keychain, &config, &folder, &clock, &connector, debug);
    let events = handle.events();
    let snapshots = handle.snapshots();
    let harness = CoreHarness {
        handle,
        jira,
        keychain,
        config,
        folder,
        clock,
        connector,
        holds: Vec::new(),
        events,
        pending_events: Mutex::new(Vec::new()),
        last_pick: AtomicU64::new(0),
        snapshots,
    };
    harness.settle();
    harness
}

pub struct CoreHarness {
    handle: CoreHandle,
    pub jira: FakeJira,
    pub keychain: Arc<FakeCredentialStore>,
    pub config: Arc<MemoryConfig>,
    pub folder: Arc<MemoryCopyFolder>,
    pub clock: Arc<ManualClock>,
    pub connector: Arc<FakeConnector>,
    holds: Vec<StoreHold>,
    events: Receiver<CoreEvent>,
    pending_events: Mutex<Vec<CoreEvent>>,
    last_pick: AtomicU64,
    snapshots: Receiver<Snapshot>,
}

impl CoreHarness {
    #[must_use]
    pub fn builder() -> HarnessBuilder {
        HarnessBuilder {
            jira: FakeJira::mockup_world(),
            mode: KeychainMode::Works,
            stored: None,
            config: None,
            config_unreadable: false,
            config_unwritable: false,
            other_sites: Vec::new(),
            holds: Vec::new(),
            debug: None,
            queued: false,
        }
    }

    #[must_use]
    pub fn relaunch(self) -> CoreHarness {
        let Self {
            handle,
            jira,
            keychain,
            config,
            folder,
            clock,
            connector,
            ..
        } = self;
        drop(handle);
        launch(jira, keychain, config, folder, clock, connector, None)
    }

    pub fn release_keychain(&mut self) {
        for hold in self.holds.drain(..) {
            hold.release();
        }
        self.settle();
    }

    pub fn send(&self, intent: Intent) {
        self.send_without_settling(intent);
        self.settle();
    }

    pub fn send_without_settling(&self, intent: Intent) {
        if matches!(intent, Intent::SignIn { .. }) {
            self.settle_until(|snapshot| !matches!(snapshot.screen, Screen::Checking));
        }
        self.handle.send(intent);
    }

    pub fn sign_in(&self) {
        self.send(Intent::SignIn {
            site: TEST_SITE.to_string(),
            email: TEST_EMAIL.to_string(),
            token: TEST_TOKEN.to_string(),
        });
    }

    pub fn advance(&self, by: Duration) {
        self.clock.advance(by);
        self.settle();
    }

    pub fn settle(&self) {
        settle_core(&self.handle, || {
            self.keychain.held_calls() + self.config.held_calls() + self.folder.held_calls()
        });
    }

    pub fn settle_until(&self, reached: impl Fn(&Snapshot) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !reached(&self.handle.latest()) && Instant::now() < deadline {
            self.settle();
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.handle.latest()
    }

    #[must_use]
    pub fn waits_only_on(&self, held: u64) -> bool {
        self.handle.waits_only_on(held)
    }

    fn drain_events(&self) {
        let mut pending = self
            .pending_events
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(serial) = drain_events_with_pick(&self.events, |event| pending.push(event)) {
            self.last_pick.store(serial, Ordering::SeqCst);
        }
    }

    #[must_use]
    pub fn pick_serial(&self) -> u64 {
        self.drain_events();
        self.last_pick.load(Ordering::SeqCst)
    }

    #[must_use]
    pub fn events(&self) -> Vec<CoreEvent> {
        self.drain_events();
        let mut pending = self
            .pending_events
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *pending)
    }

    #[must_use]
    pub fn published(&self) -> Vec<Snapshot> {
        let mut seen = Vec::new();
        while let Ok(snapshot) = self.snapshots.try_recv() {
            seen.push(snapshot);
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::panic_message;

    #[test]
    fn settle_core_panics_on_timeout_and_expect_pick_serial_panics_when_missing() {
        let (tx, rx) = async_channel::unbounded::<CoreEvent>();
        let missing = std::panic::catch_unwind(|| expect_pick_serial(&rx)).unwrap_err();
        assert!(
            panic_message(&*missing).contains("expected CoreEvent::PickFolder"),
            "missing event panic message did not match"
        );

        tx.try_send(CoreEvent::PickFolder { serial: 7 }).unwrap();
        assert_eq!(expect_pick_serial(&rx), 7);

        let harness = CoreHarness::builder().start();
        harness.sign_in();
        assert!(matches!(harness.snapshot().screen, Screen::Main(_)));

        let held_judge = harness.folder.hold_judge();
        harness.send(Intent::OpenSettings);
        harness.send(Intent::PressKeepCopy);
        let serial = harness.pick_serial();
        assert!(serial > 0);
        harness.send_without_settling(Intent::FolderPicked {
            serial,
            folder: Some(std::path::PathBuf::from("/home/ana/notes/jira")),
        });
        settle_core_within(
            &harness.handle,
            || harness.folder.held_calls(),
            Duration::from_secs(2),
        );
        assert_eq!(harness.folder.held_calls(), 1);
        settle_core_within(&harness.handle, || 1, Duration::from_secs(2));

        let timed_out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            settle_core_within(&harness.handle, || 0, Duration::from_millis(200));
        }))
        .unwrap_err();
        assert!(
            panic_message(&*timed_out).contains("core did not settle within"),
            "timeout panic message did not match"
        );

        held_judge.release();
        harness.settle();
    }
}
