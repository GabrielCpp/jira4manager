#![allow(clippy::unwrap_used)]

use std::thread::yield_now;
use std::time::{Duration, Instant};

use j4m_core::test_support::{
    FakeConnector, FakeCredentialStore, GatedClock, KeychainMode, ManualClock, MemoryConfig,
};
use j4m_core::{Core, CoreHandle, DebugOverrides, Intent, Ports};
use jira_api::fake::FakeJira;
use std::sync::Arc;

fn wait_until(what: &str, reached: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !reached() {
        assert!(Instant::now() < deadline, "{what}");
        yield_now();
    }
}

fn started(clock: &Arc<GatedClock>) -> CoreHandle {
    Core::start(Ports {
        connector: Arc::new(FakeConnector::new(FakeJira::mockup_world())),
        credentials: Arc::new(FakeCredentialStore::new(KeychainMode::Works)),
        config: Arc::new(MemoryConfig::new()),
        clock: clock.clone(),
        overrides: DebugOverrides::default(),
    })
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
