use std::sync::{Arc, Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use jira_api::fake::FakeJira;
use jira_api::{Credentials, JiraApi, LoopbackHttp, Site};

use super::{
    FakeCredentialStore, KeychainMode, ManualClock, MemoryConfig, TEST_EMAIL, TEST_SITE, TEST_TOKEN,
};
use crate::config::{DebugOverrides, DebugSession};
use crate::ports::{Config, JiraConnector};
use crate::runner::{Core, CoreHandle, Ports};
use crate::snapshot::{CoreEvent, Intent, Snapshot};
use jira_api::Token;

pub struct FakeConnector {
    jira: FakeJira,
    seen: Mutex<Vec<(String, String, String)>>,
}

impl FakeConnector {
    #[must_use]
    pub fn new(jira: FakeJira) -> Self {
        Self {
            jira,
            seen: Mutex::new(Vec::new()),
        }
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
        Arc::new(self.jira.clone())
    }
}

pub struct HarnessBuilder {
    jira: FakeJira,
    mode: KeychainMode,
    stored: Option<(String, String)>,
    config: Option<Config>,
    config_unreadable: bool,
    debug: Option<DebugSession>,
}

impl HarnessBuilder {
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
        self.stored = Some((TEST_EMAIL.to_string(), token.to_string()));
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
        let keychain = Arc::new(FakeCredentialStore::new(self.mode));
        if let Some((email, token)) = &self.stored {
            keychain.put(&account_site(), email, token);
        }
        let config = Arc::new(MemoryConfig::new());
        if let Some(saved) = self.config {
            config.put(saved);
        }
        if self.config_unreadable {
            config.make_unreadable();
        }
        let clock = Arc::new(ManualClock::new());
        let connector = Arc::new(FakeConnector::new(self.jira.clone()));
        let handle = Core::start(Ports {
            connector: connector.clone(),
            credentials: keychain.clone(),
            config: config.clone(),
            clock: clock.clone(),
            overrides: DebugOverrides {
                session: self.debug,
                config_dir: None,
            },
        });
        let events = handle.events();
        let snapshots = handle.snapshots();
        let harness = CoreHarness {
            handle,
            jira: self.jira,
            keychain,
            config,
            clock,
            connector,
            events,
            snapshots,
        };
        harness.settle();
        harness
    }
}

pub struct CoreHarness {
    handle: CoreHandle,
    pub jira: FakeJira,
    pub keychain: Arc<FakeCredentialStore>,
    pub config: Arc<MemoryConfig>,
    pub clock: Arc<ManualClock>,
    pub connector: Arc<FakeConnector>,
    events: Receiver<CoreEvent>,
    snapshots: Receiver<Snapshot>,
}

#[must_use]
pub fn account_site() -> String {
    Site::parse(TEST_SITE, LoopbackHttp::Allowed)
        .map(|site| site.as_str().to_string())
        .unwrap_or_default()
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
            debug: None,
        }
    }

    pub fn send(&self, intent: Intent) {
        self.handle.send(intent);
        self.settle();
    }

    pub fn send_without_settling(&self, intent: Intent) {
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
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut last = self.handle.revision();
        let mut quiet = 0;
        while quiet < 20 && Instant::now() < deadline {
            sleep(Duration::from_millis(3));
            let now = self.handle.revision();
            if now == last {
                quiet += 1;
            } else {
                quiet = 0;
                last = now;
            }
        }
    }

    pub fn settle_until(&self, reached: impl Fn(&Snapshot) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !reached(&self.handle.latest()) && Instant::now() < deadline {
            self.settle();
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.handle.latest()
    }

    #[must_use]
    pub fn events(&self) -> Vec<CoreEvent> {
        let mut seen = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            seen.push(event);
        }
        seen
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
