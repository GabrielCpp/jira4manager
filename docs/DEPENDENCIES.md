# Dependencies

Each row is a direct dependency declared in `[workspace.dependencies]` and used by a member manifest.
The version is the one resolved in `Cargo.lock`.
The licence comes from the crate manifest in the cargo registry.

| Crate | Version | Licence | Reason |
| --- | --- | --- | --- |
| anyhow | 1.0.104 | MIT OR Apache-2.0 | Error plumbing in the app and xtask binaries. |
| async-channel | 2.5.0 | Apache-2.0 OR MIT | Carries snapshots and intents between core and app. |
| async-trait | 0.1.92 | MIT OR Apache-2.0 | Makes the port traits async and object safe. |
| axum | 0.8.9 | MIT | Serves FakeJira over HTTP behind the `fake` feature. |
| base64 | 0.22.1 | MIT OR Apache-2.0 | Encodes the basic auth header for Jira. |
| chrono | 0.4.45 | MIT OR Apache-2.0 | Reads the manager's local UTC offset for dates and times in the properties column. |
| clap | 4.6.9 | MIT OR Apache-2.0 | Parses the xtask command line. |
| directories | 6.0.0 | MIT OR Apache-2.0 | Finds the per-user config directory. |
| futures | 0.3.34 | MIT OR Apache-2.0 | Combinators for the runner and its tasks. |
| gpui (package gpui-pre, pinned `=0.3.12`) | 0.3.12 | Apache-2.0 | UI framework for the app crate. |
| gpui-component (pinned `=0.10.0`) | 0.10.0 | Apache-2.0 | Widget set on top of GPUI. |
| gpui_platform (package gpui-pre-platform, pinned `=0.3.12`) | 0.3.12 | Apache-2.0 | Builds the native platform and the application object for the app binary. |
| gpui_wgpu (dev-dependency of app on Linux, package gpui-pre-wgpu, pinned `=0.3.12`) | 0.3.12 | Apache-2.0 | Draws the text in the screenshots that `tests/screens.rs` captures on Linux. |
| image (dev-dependency of app, `0.25`, png only) | 0.25.10 | MIT OR Apache-2.0 | Holds and writes the screenshots that `tests/screens.rs` captures. |
| http-body-util | 0.1.5 | MIT | Reads response bodies in jira-api tests. |
| keyring | 3.6.3 | MIT OR Apache-2.0 | Stores the API token in the OS credential store. |
| reqwest | 0.12.28 | MIT OR Apache-2.0 | HTTP client for the Jira REST API, with rustls. |
| serde | 1.0.229 | MIT OR Apache-2.0 | Derives for wire types and config. |
| serde_json | 1.0.154 | MIT OR Apache-2.0 | Reads and writes Jira JSON and ADF documents. |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | Temporary config directories in tests. |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | Derives error types in the library crates. |
| tokio | 1.54.1 | MIT | Async runtime for the runner and timers. |
| toml | 0.9.12 | MIT OR Apache-2.0 | Reads and writes the config file. |
| tower | 0.5.3 | MIT | Drives the FakeJira router in tests. |
| tracing | 0.1.44 | MIT | Structured logging in the libraries. |
| tracing-subscriber | 0.3.23 | MIT | Installs the log subscriber in the app and tests. |
| url | 2.5.9 | MIT OR Apache-2.0 | Parses and joins site URLs. |
| wiremock | 0.6.5 | MIT/Apache-2.0 | Mocks Jira in jira-api tests. |

The workspace crates `adf`, `jira-api` and `jira4manager-core` are first party and carry GPL-3.0-or-later.

Every licence above is compatible with GPL-3.0-or-later.
MIT, Apache-2.0 and their dual forms allow inclusion in a GPL-3.0-or-later work.
Apache-2.0 is compatible with GPL-3.0 and later.

## Test queries

gpui-component 0.10.0 ships no query module for tests.
The crate has no function named `find_by_label`, `find_all_by_role`, `within` or a test `click` helper.
The `click` functions in its sources are private helpers inside its own unit tests.

Its dependency gpui-base 0.10.0 ships `test_support`, behind the `test-support` feature.
That module finds elements by `ElementId` path through `find`, `find_all`, `snapshots` and `texts`.
It does not query by label or role, and it has no `within` or click.

The app therefore owns an accessibility registry in `crates/app`.
The registry exposes `find`, `find_by_label`, `find_all_by_role`, `within` and `click`.
It sits behind the feature `test-support`.
