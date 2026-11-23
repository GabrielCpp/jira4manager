mod clock;
mod harness;
mod stores;

pub use clock::ManualClock;
pub use harness::{CoreHarness, FakeConnector, HarnessBuilder};
pub use stores::{FakeCredentialStore, KeychainMode, MemoryConfig, StoreCall};

pub const TEST_SITE: &str = "https://acme-labs.atlassian.net";
pub const TEST_EMAIL: &str = "ana.ruiz@acme-labs.test";
pub const TEST_TOKEN: &str = "fake-jira-token";
