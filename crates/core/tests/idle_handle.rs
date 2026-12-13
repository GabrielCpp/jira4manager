#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread::yield_now;
use std::time::{Duration, Instant};

use j4m_core::ports::JiraConnector;
use j4m_core::snapshot::Screen;
use j4m_core::test_support::{
    CoreHarness, FakeConnector, FakeCredentialStore, GatedClock, KeychainMode, ManualClock,
    MemoryConfig, TEST_EMAIL, TEST_SITE, TEST_TOKEN,
};
use j4m_core::{Core, CoreHandle, DebugOverrides, Intent, Ports};
use jira_api::local_jira::FakeJira;
use jira_api::{Credentials, JiraApi};

fn wait_until(what: &str, reached: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !reached() {
        assert!(Instant::now() < deadline, "{what}");
        yield_now();
    }
}

fn started(clock: &Arc<GatedClock>) -> CoreHandle {
    started_with(clock, Arc::new(connector()), Arc::new(MemoryConfig::new()))
}

fn connector() -> FakeConnector {
    FakeConnector::new(FakeJira::mockup_world())
}

fn started_with(
    clock: &Arc<GatedClock>,
    connector: Arc<dyn JiraConnector>,
    config: Arc<MemoryConfig>,
) -> CoreHandle {
    Core::start(Ports {
        connector,
        credentials: Arc::new(FakeCredentialStore::new(KeychainMode::Works)),
        config,
        clock: clock.clone(),
        overrides: DebugOverrides::default(),
    })
}

struct HeldConnector {
    inner: FakeConnector,
    arrived: AtomicBool,
    open: Mutex<Receiver<()>>,
}

impl JiraConnector for HeldConnector {
    fn connect(&self, credentials: &Credentials) -> Arc<dyn JiraApi> {
        self.arrived.store(true, Ordering::SeqCst);
        let _ = self.open.lock().unwrap().recv();
        self.inner.connect(credentials)
    }
}

fn hold_an_update(clock: &Arc<GatedClock>, handle: &CoreHandle) {
    clock.shut();
    handle.send(Intent::ToggleShowDone);
    wait_until("the update reaches the clock", || clock.held() == 1);
}

#[test]
fn the_handle_is_busy_while_an_update_runs_though_the_revision_has_not_moved() {
    let clock = Arc::new(GatedClock::new(Arc::new(ManualClock::new())));
    let handle = started(&clock);
    wait_until("the boot message settles", || handle.is_idle());
    let before = handle.revision();

    clock.shut();
    handle.send(Intent::ToggleShowDone);
    wait_until("the update reaches the clock", || clock.held() == 1);

    assert_eq!(handle.revision(), before);
    assert!(!handle.is_idle());

    clock.open();
    wait_until("the update lands", || handle.is_idle());
    assert!(handle.revision() > before);
}

#[test]
fn a_command_task_that_has_not_finished_its_poll_counts_beside_the_running_update() {
    let clock = Arc::new(GatedClock::new(Arc::new(ManualClock::new())));
    let (open, held) = channel();
    let connector = Arc::new(HeldConnector {
        inner: connector(),
        arrived: AtomicBool::new(false),
        open: Mutex::new(held),
    });
    let handle = started_with(&clock, connector.clone(), Arc::new(MemoryConfig::new()));
    wait_until("the sign-in form shows", || {
        matches!(handle.latest().screen, Screen::SignIn(_))
    });
    handle.send(Intent::SignIn {
        site: TEST_SITE.to_owned(),
        email: TEST_EMAIL.to_owned(),
        token: TEST_TOKEN.to_owned(),
    });
    wait_until("the sign-in reaches the connector", || {
        connector.arrived.load(Ordering::SeqCst)
    });

    hold_an_update(&clock, &handle);

    assert!(!handle.waits_only_on(1));
    drop(open);
    clock.open();
    wait_until("the sign-in lands", || handle.is_idle());
}

#[test]
fn a_blocking_call_counts_beside_the_running_update() {
    let clock = Arc::new(GatedClock::new(Arc::new(ManualClock::new())));
    let config = Arc::new(MemoryConfig::new());
    let held = config.hold_load();
    let handle = started_with(&clock, Arc::new(connector()), config.clone());
    wait_until("the config load arrives", || config.held_calls() == 1);

    hold_an_update(&clock, &handle);

    assert!(!handle.waits_only_on(1));
    held.release();
    clock.open();
    wait_until("the load lands", || handle.is_idle());
}

#[test]
fn settling_an_idle_core_again_and_again_takes_no_fixed_wait() {
    let harness = CoreHarness::builder().start();
    let started = Instant::now();

    for _ in 0..100 {
        harness.settle();
    }

    let spent = started.elapsed();
    assert!(spent < Duration::from_secs(3), "100 settles took {spent:?}");
}
