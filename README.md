# jira4manager

jira4manager is a native desktop client for Jira Cloud, written in Rust.
It shows a project's issues, epics and board, and it signs in with your email and an API token.

## Prerequisites

- A Rust toolchain from [rustup](https://rustup.rs). The repository pins the stable channel.
- On Linux, these packages:

  ```bash
  sudo apt-get install libxkbcommon-x11-dev libwayland-dev libxcb1-dev libssl-dev \
    pkg-config libasound2-dev libfontconfig-dev mesa-vulkan-drivers
  ```

- A Jira Cloud site, your email on it and an
  [API token](https://id.atlassian.com/manage-profile/security/api-tokens).
  To try the app without one, use the local fake Jira below.

## Quick start

Try the app against a local fake Jira.
Start the fake in one terminal:

```bash
make fake-jira
```

Start the app in a second terminal:

```bash
make dev
```

The first run builds the app, which takes several minutes.
The app opens on "Sign in to Jira".
Fill its three boxes in order, then click Sign in:

1. Site: `http://127.0.0.1:8788`. The box takes a full URL.
2. Email: `ana.ruiz@acme-labs.test`.
3. API token: `fake-jira-token`.

The sidebar then lists the fake site's projects, and the first project's issues show.

To use your own site, run `make run` and sign in with your site, email and API token.
Only `make dev` can sign in to the fake Jira.

## Commands

Run `make help` to list them.

| Command | What it does |
| --- | --- |
| `make dev` | Runs a debug build of the app. |
| `make build` | Builds the release app. |
| `make run` | Runs the release app. |
| `make test` | Runs the workspace tests. |
| `make lint` | Checks formatting and runs clippy. |
| `make fake-jira` | Serves the fake Jira on port 8788. Set `FAKE_PORT` to change the port, and `FAKE_SCENARIOS` to seed other states. |

## Guides

- [Work on the project board](docs/guide/BOARD.md): open a project's board, see its active sprint and choose which board shows.
