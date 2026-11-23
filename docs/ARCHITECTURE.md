# Architecture

## Crate boundary

The dependency direction is `app` to `core` to (`jira-api`, `adf`).
`core` is the library `j4m_core` in the package `jira4manager-core`.
Only `app` depends on GPUI.
`core`, `jira-api` and `adf` build and test without a display.

## Core

The model is a pure reducer: `AppModel::update(Msg) -> Vec<Cmd>`.
The reducer does no I/O and reads no clock.
A tokio `Runner` executes each `Cmd` and feeds the result back as a `Msg`.
The runner publishes a `Snapshot` on an `async_channel` after each update.
The app receives `Intent` values from the UI and forwards them to the runner.

Each request carries a generation token.
The reducer drops an answer whose token is stale.

The 30 s no-answer rule lives once, in the runner, over the `Clock` port.

## Ports

Ports are `Send + Sync` `async_trait` traits.
The runner holds each one as `Arc<dyn _>`.

| Port | Role |
| --- | --- |
| `JiraApi` | Calls the Jira REST API. |
| `CredentialStore` | Reads and writes the API token. |
| `ConfigStore` | Reads and writes the config file. |
| `Clock` | Supplies time and timers. |
| `JiraConnector` | Builds a `JiraApi` for a site and credentials. |

Fakes for the ports live behind the feature `test-support` of core.

## Fake Jira

`FakeJira` lives in `jira-api` behind the feature `fake`.
`cargo xtask fake-jira` serves it over HTTP.

## Unconfirmed

The field `hierarchyLevel` on `createmeta` issue types is unconfirmed against a real site.
It stays unconfirmed until the live test runs.
The live test is `crates/core/tests/live.rs`, behind the feature `live`, and it is ignored.
It runs on request.
