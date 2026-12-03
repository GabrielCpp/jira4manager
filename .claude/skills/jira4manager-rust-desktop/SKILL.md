---
name: jira4manager-rust-desktop
description: "Rust desktop apps with GPUI and Longbridge's gpui-component: views and Render, the snapshot and intent channels to the core, theme colours, actions and focus, accessible ids and roles, #[gpui::test] tests and screenshots. Load when adding or changing a window, view, widget, key binding, focus rule or UI test, or the window stops redrawing or freezes during a call."
metadata:
  name: rust-desktop
  generated_by: farrier
  source: library/skills/stacks/rust/rust-desktop/SKILL.md
  resolve: "farrier source .claude/skills/jira4manager-rust-desktop/SKILL.md"
  do_not_edit: "generated — run the `resolve` command below for this machine's editable source path, edit that, then `make agent-install` to regenerate"
  tags: [rust, mobile, standards, tests, entrypoint]
---

# Desktop App

The generic contracts are [ui-design-system](~/.claude/skills/ui-design-system/SKILL.md), [ui-accessibility](~/.claude/skills/ui-accessibility/SKILL.md) and [ui-context-ownership](~/.claude/skills/ui-context-ownership/SKILL.md). This skill states how they land in a GPUI app. Load [jira4manager-rust](../jira4manager-rust/SKILL.md) first for the crate map.

GPUI is the GPU-drawn UI framework of the Zed editor. gpui-component, from Longbridge, adds the widgets, the theme and the `Root` that hosts dialogs and popovers. The app ships as one native binary with no browser engine inside.

## Versions

```toml
gpui = { version = "=0.3.12", package = "gpui-pre" }
gpui-component = "=0.10.0"
gpui-kit-assets = "=0.10.0"
gpui_platform = { version = "=0.3.12", package = "gpui-pre-platform" }
gpui_wgpu = { version = "=0.3.12", package = "gpui-pre-wgpu" }
```

- Pin every GPUI crate with `=`. gpui-component builds against one GPUI release, and the GPUI API changes between pre-releases. Bump the set in one commit.
- Rename the `gpui-pre` packages in the manifest. Code then writes `gpui::` and `gpui_platform::`.
- Give the desktop crate an `x11` feature that turns on `gpui_platform/x11`. A Linux build also needs `libxkbcommon-x11-dev`, `libwayland-dev`, `libxcb1-dev`, `libfontconfig-dev` and a Vulkan driver.

## Layout

```text
crates/desktop/
  src/
    lib.rs          the modules, so tests/ can import them
    main.rs         tracing, compose(), app::run
    app.rs          init(cx) and run(): application, window, Root
    compose.rs      the composition root: the core's ports
    theme.rs        gpui_component::init and the theme changes
    assets.rs       the AssetSource for icons
    strings.rs      every visible text the core does not own
    a11y.rs         the accessibility registry the tests query
    widgets.rs      the controls, each with an id, a role and a label
    views/
      mod.rs
      shell.rs      the root view: holds the snapshot, draws the screen
      sign_in.rs    one file per screen, pane or dialog
  tests/
    support/mod.rs  Setup and Ui: a window over fakes, click, type, settle
    sign_in.rs      one file per journey
    screens.rs      a screenshot of every state, run on demand
```

## Data flow

1. A control's handler sends an `Intent` through the `CoreHandle`.
2. The core's reducer, `Model::update(Msg) -> Vec<Cmd>`, changes the state and returns commands. It does no I/O and reads no clock.
3. The core's runner executes each `Cmd` through the ports on its own tokio runtime, and feeds the result back as a `Msg`.
4. After each update the runner publishes a `Snapshot` on an `async_channel`.
5. The root view receives the snapshot on the GPUI executor, stores it and calls `cx.notify()`. GPUI then calls `render`.

State lives in one place: the core's model. A view holds the last snapshot and the GPUI entities a widget keeps between frames.

- Keep tokio inside the core. `Core::start(ports)` builds the runtime and the `CoreHandle` shuts it down on drop. GPUI runs its own executor, and `tokio::spawn` from a view panics for want of a runtime.
- Cross between the two executors with `async_channel`. Its channels work from either side.
- Put every rule about the data in the reducer, where a plain `#[test]` proves it. A view decides how the snapshot looks.
- Give each request a generation token in the model. The reducer drops an answer whose token is stale, so a slow reply cannot overwrite a newer screen.

## Application and window

```rust
pub fn run(ports: Ports) {
    let handle = Rc::new(Core::start(ports));
    gpui_platform::application()
        .with_assets(AppAssets)
        .run(move |cx| {
            init(cx);
            cx.spawn(async move |cx| {
                let options = cx.update(|cx| layout::window_options(cx));
                let opened = cx.open_window(options, |window, cx| {
                    let shell = cx.new(|cx| Shell::new(handle, window, cx));
                    cx.new(|cx| Root::new(shell, window, cx))
                });
                if let Err(error) = opened {
                    tracing::error!(%error, "the window did not open");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}
```

- Call `gpui_component::init(cx)` from `init` before a window opens. Its widgets read the theme and the key bindings it installs.
- Wrap the root view in `gpui_component::Root`. Dialogs, popovers and notifications draw in its layers.
- Make every `bind_keys` call from `init`. The tests call the same `init`, so a test runs with the production bindings.

## Views

```rust
fn watch(handle: &Rc<CoreHandle>, window: &mut Window, cx: &mut Context<Shell>) {
    let snapshots = handle.snapshots();
    cx.spawn_in(window, async move |this, cx| {
        while let Ok(snapshot) = snapshots.recv().await {
            let applied = this.update_in(cx, |shell, window, cx| {
                shell.apply(snapshot, window, cx);
            });
            if applied.is_err() {
                break;
            }
        }
    })
    .detach();
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        a11y::begin_frame(window);
        match &self.snapshot.screen {
            Screen::SignIn(view) => sign_in::render(view, &self.form, &self.handle, cx).into_any_element(),
            Screen::Main(main) => self.main(main, window, cx).into_any_element(),
        }
    }
}
```

- Make a view an entity only when it keeps state between frames: the root, an `InputState`, a `ListState`, a `FocusHandle`. Draw the rest with a function from a snapshot slice to `impl IntoElement`, or a `#[derive(IntoElement)]` struct with `RenderOnce`.
- End `apply` and every change to a view's own fields with `cx.notify()`. Without it the window keeps the old frame.
- Let the spawned loop hold the `WeakEntity` it is given. `update_in` fails once the window closes, and the loop ends.
- Keep each `Subscription` in a `_subscriptions: Vec<Subscription>` field. Dropping one unsubscribes it.
- Lay out with `div()`, `h_flex()` and `v_flex()` and the style methods: `.gap_2()`, `.p_6()`, `.flex_1()`.
- Draw a long list with `gpui::list` over a `ListState`, or `uniform_list` when every row has one height. Only the visible rows draw.
- Hand a handler the core handle as `Rc<CoreHandle>`. It lives on the UI thread with the views.

## Text fields

```rust
let site = cx.new(|cx| InputState::new(window, cx).placeholder(strings::SITE_PLACEHOLDER));
let enter = cx.subscribe_in(&site, window, move |_, _, event: &InputEvent, _, cx| {
    if let InputEvent::PressEnter { .. } = event {
        handle.send(form.intent(cx));
    }
});
```

- Create each `InputState` once, when the view is built, and keep it in the view. One created in `render` loses the typed text on the next frame.
- Read the text when the intent is sent: `state.read(cx).value().to_string()`.
- Send the raw text in the `Intent`. The reducer validates it and the snapshot carries the error back.

## Theme

- Read every colour from the theme through `cx.theme()`, such as `cx.theme().muted_foreground` or `cx.theme().danger`. A literal colour appears in `theme.rs` alone.
- Adjust the light and dark `ThemeConfig` in `theme.rs` during `init`, then apply them with `Theme::change(mode, None, cx)`.
- Size with the style steps: `gap_2`, `p_6`, `text_sm`. A raw `px(...)` is a named `const` for a size the design states.

## Keyboard and focus

```rust
actions!(palette, [Close]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Close, Some("Palette"))]);
}

v_flex()
    .key_context("Palette")
    .track_focus(&self.focus)
    .on_action(cx.listener(|this, _: &Close, _, _| this.handle.send(Intent::ClosePalette)))
```

- Declare an action with `actions!` and bind it inside a key context. The binding fires only while focus sits inside an element with that `key_context`.
- Make a `FocusHandle` with `cx.focus_handle()` once, keep it in the view and attach it with `track_focus`. Move focus with `window.focus(&handle, cx)`.
- Set `tab_index` on the controls of a form in reading order.
- Move focus to a named neighbour when a snapshot removes the focused control. A window whose focus fell to nothing ignores the keyboard.

## Accessibility

GPUI hands an element's role and name to the platform through `.role(...)` and `.aria_label(...)`. gpui-component ships no test query by label or role. The app therefore draws every control through `widgets.rs`, and each widget also registers a node in the registry in `a11y.rs`:

```rust
pub fn region(id: &str, label: &str, role: Role) -> Stateful<Div> {
    a11y::register(Node::new(id, role, label));
    div()
        .id(SharedString::from(id.to_owned()))
        .debug_selector({
            let id = id.to_owned();
            move || id
        })
        .role(role)
        .aria_label(SharedString::from(label.to_owned()))
}
```

- Give every control a stable kebab-case id and the label a screen reader says. Debug builds panic on a duplicate id within one frame.
- Name a repeated or icon control by its target: "Remove buy milk", not "Remove".
- Give an error note `Role::Alert` and a progress note `Role::Status`.
- Keep visible text in `strings.rs` or the core's copy module. A test asserts on the constant the view draws.

The registry, the widget pattern and the desktop manifest are in [references/app.md](references/app.md). Copy them when starting a desktop crate.

## Tests

```rust
#[gpui::test]
fn a_blank_title_shows_the_reason(cx: &mut TestAppContext) {
    let mut ui = Setup::new().open(cx);

    ui.fill("new-title", "   ");
    ui.click("add");

    assert_eq!(ui.label("add-error"), copy::BLANK_TITLE);
    assert_eq!(ui.node("add-error").role, Role::Alert);
}
```

- Prove each rule first as a reducer test, `Msg` in and `Cmd` and state out. [jira4manager-rust-testing](../jira4manager-rust-testing/SKILL.md) covers the fakes.
- Write a UI test as `#[gpui::test]` over a `TestAppContext`. It runs on GPUI's test platform with no display, so it passes in CI.
- Open the window as production does: `cx.update(app::init)`, then `cx.add_window_view` with the shell wrapped in `Root`. Call `cx.executor().allow_parking()` first, because the core answers from another thread.
- Settle in two steps: wait until the core handle is idle and its revision holds still, then `run_until_parked()`. `run_until_parked` alone returns before the core's reply lands.
- Find a control in the registry by id, label or role. Click through its registered handler, or with `simulate_click` at the centre of `debug_bounds(id)` when the pointer path matters. Type with `simulate_input` and press keys with `simulate_keystrokes`.
- Hold a fake's reply to see an in-flight state, then release it. Keep `sleep` out of the assertion path.
- Enable `gpui/test-support` and the core's `test-support` feature under the desktop crate's dev-dependencies.

The `Setup` and `Ui` harness is in [references/app.md](references/app.md).

## Screenshots

- Keep a `tests/screens.rs` target with `test = false`. It draws each named state and writes a PNG under `target/screens/`.
- Run it with `cargo test -p tally-desktop --test screens`. On Linux it draws text through `gpui_wgpu`, a dev-dependency.
- Look at the PNG of every state the change touched before calling the work done.

## Closing check

```bash
cargo test -p tally-desktop
cargo run -p tally-desktop --features x11
```

Drop `--features x11` off Linux. The window opens, the changed control works with the keyboard alone, and a failed action shows its reason. Then run the closing commands in [jira4manager-rust](../jira4manager-rust/SKILL.md).
