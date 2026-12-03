---
name: jira4manager-rust-desktop
description: "Rust desktop apps with GPUI and gpui-component through gpui-kit: views as entities, Render, presenter, tokio calls from cx.spawn, theme colours, actions and key bindings, accessible labels, headless #[gpui_kit::test] tests. Load when adding or changing a window, view, component, action, key binding or UI test, or the UI freezes during a call."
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

GPUI is the GPU-accelerated UI framework from Zed. gpui-component, from Longbridge, adds styled controls, the theme and the window `Root`. Both draw every pixel themselves, so the app ships as one native binary with no browser engine and no webview inside.

## Dependency

- Depend on `gpui-kit` alone. It pins the matching `gpui-pre`, `gpui-base`, `gpui-component` and assets, so the versions never drift apart. Never list `gpui`, `gpui-pre` or `gpui-component` in a manifest beside it.
- Pin `gpui-kit` with `=` to one exact version, and turn on `test-support` under `[dev-dependencies]`. GPUI is pre-1.0 and gpui-kit releases about weekly with breaking changes.
- Upgrade on purpose, in its own commit, after reading the release notes. Record the pinned version and the reason in the repo's dependency notes.
- Import with `use gpui_kit::*;` for GPUI and `gpui_kit::component::<module>` for a control. Do not write `gpui::` paths.
- APIs in blog posts and older answers are often stale. Before using a control for the first time, read its source or its test in the pinned gpui-kit crate under `~/.cargo/registry/src/`.

## Layout

```text
crates/desktop/
  src/
    lib.rs          the module tree and re-exports
    main.rs         runtime, composition root, application().run
    actions.rs      actions! and the key bindings
    presenter.rs    Action in, ViewState out, no GPUI type
    tasks_view.rs   one view entity per file: state, dispatch, Render
    task_row.rs     a RenderOnce component for one row
  tests/
    tasks_view.rs   headless window tests
```

## Data flow

1. A control's handler, wrapped in `cx.listener`, calls a method on the view.
2. The method sets `busy`, calls `cx.notify()` and dispatches an `Action`.
3. The presenter runs on the tokio runtime, calls the service and returns a `ViewState`.
4. The task returns to the UI thread, stores the state on the view and calls `cx.notify()`. GPUI then calls `render` again.

State lives in one place: the service. The view holds the last `ViewState` it received.

## Views

```rust
pub struct TasksView {
    tasks: TaskService,
    runtime: Handle,
    title: Entity<InputState>,
    state: ViewState,
    busy: bool,
    pending: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl TasksView {
    fn dispatch(&mut self, action: Action, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let tasks = self.tasks.clone();
        let job = self
            .runtime
            .spawn(async move { presenter::handle(action, &tasks).await });
        self.pending = Some(cx.spawn(async move |this, cx| {
            let state = job
                .await
                .unwrap_or_else(|error| ViewState::failed(error.to_string()));
            this.update(cx, |view, cx| {
                view.state = state;
                view.busy = false;
                cx.notify();
            })
            .ok();
        }));
    }
}
```

- Make each screen a view: a struct that implements `Render`, created with `cx.new(...)` and held as `Entity<T>`. Make a stateless piece, such as one row, a `#[derive(IntoElement)]` struct that implements `RenderOnce`.
- Keep the state a control owns, such as `InputState`, in an `Entity` field created in `new`. Creating it inside `render` loses the text and the focus on every frame.
- Call `cx.notify()` after every change that `render` reads. GPUI re-renders a view only when it is notified.
- Wrap every handler in `cx.listener(|this, event, window, cx| ...)`. It holds a weak handle, so a dropped view does not run its handlers.
- Hold every `Subscription` from `cx.subscribe_in` and `cx.observe` in a field. Dropping one ends it.
- Have one view talk to another through `cx.emit` and `EventEmitter`, or through a method on its `Entity`. Do not share a `RefCell` between them.

## Async work

- Run every service call on the tokio runtime with `runtime.spawn`, and await the `JoinHandle` inside `cx.spawn`. GPUI runs its own executor, and HTTP clients such as reqwest need the tokio reactor.
- Never block inside `render` or a handler, and never call `Handle::block_on` there. The window freezes until the call returns.
- Store the `Task` that `cx.spawn` returns in a field. Dropping it cancels the task, so a new dispatch replaces the old one, and the view ignores the stale result. Call `.detach()` only on a task whose result nothing reads.
- Return to the view with `this.update(cx, ...)` on the `WeakEntity` that `cx.spawn` passes in. It returns an error once the window has closed, and `.ok()` ignores that case on purpose.
- Set `busy` before the spawn and clear it when the state arrives. Pass `.loading(self.busy)` to the button or `.disabled(self.busy)` to a control that must not fire twice.

## Presenter

```rust
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ViewState {
    pub rows: Vec<Row>,
    pub error: Option<String>,
}

pub async fn handle(action: Action, tasks: &TaskService) -> ViewState {
    let failure = perform(action, tasks).await.err();
    match tasks.list().await {
        Ok(listed) => ViewState {
            rows: listed.iter().map(Row::from).collect(),
            error: failure.map(|error| error.to_string()),
        },
        Err(error) => ViewState::failed(error.to_string()),
    }
}
```

- Write the presenter with no `gpui_kit` import. Its tests then run as plain `#[tokio::test]` functions over the fakes.
- Model every user intent as a variant of one `Action` enum, and return the whole `ViewState` each time.
- Carry a failure as text in the state. A rejected action keeps the rows on screen and shows the reason.

## Render

```rust
impl Render for TasksView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .p_4()
            .gap_4()
            .key_context("TasksView")
            .on_action(cx.listener(Self::focus_title))
            .child(
                h_flex()
                    .gap_2()
                    .child(Input::new(&self.title).id("title").aria_label("New task title"))
                    .child(
                        Button::new("add")
                            .primary()
                            .label("Add")
                            .loading(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
            )
            .children(self.state.error.as_ref().map(|error| {
                div()
                    .id("error")
                    .role(Role::Alert)
                    .test_support()
                    .aria_label(format!("Error: {error}"))
                    .text_color(cx.theme().danger)
                    .child(error.clone())
            }))
            .children(self.state.rows.iter().map(|row| self.row(row, cx)))
    }
}
```

- Lay out with `v_flex()`, `h_flex()` and `div()`, and space with the scale methods: `gap_2`, `p_4`, `px_3`. A `px(...)` literal appears for a window size or a fixed column width alone, named as a `const` in one module.
- Read every colour from `cx.theme()`: `foreground`, `muted_foreground`, `border`, `danger` and the rest. A literal `rgb(...)` or `hsla(...)` breaks the dark theme. Change the palette by changing the theme, not a view.
- Use the gpui-component controls (`Button`, `Input`, `Checkbox`, `Select`, `List`, `Table`, `Dialog`, `Popover`) before drawing your own. They carry focus, keyboard handling and accessibility roles that a hand-drawn `div` lacks.
- Show a long list with the virtualized `List` or `uniform_list`. A plain `.children(...)` lays out every row on every frame.
- Give every interactive element a stable `id`. A repeated element gets an id that is unique within its parent, under a parent whose id names the item, such as the record id.

The full view, row component and `main.rs` are in [references/app.md](references/app.md). Copy from there when starting a window.

## Keyboard

- Declare commands with `actions!(tasks, [NewTask, Refresh])` and bind them in one function with `cx.bind_keys([KeyBinding::new("secondary-n", NewTask, Some("TasksView"))])`. `secondary` is Cmd on macOS and Ctrl elsewhere.
- Mark the element with `.key_context("TasksView")` and handle the action with `.on_action(cx.listener(Self::method))`. The binding then fires only while focus is inside that view.
- Give a view that takes keys a `FocusHandle` from `cx.focus_handle()`, implement `Focusable`, and attach it with `.track_focus(&handle)`.
- Every action reachable by mouse is reachable by keyboard. Show the shortcut with the `Kbd` component or a tooltip.

## Accessibility

- Give every `Input` an `aria_label`. A placeholder disappears as soon as the user types.
- Give a custom element that carries meaning a `role` and an `aria_label`, and call `.test_support()` before `.aria_label(...)` and `.track_focus(...)`. GPUI exposes only elements that set a role, and drops the rest of the layout from the tree.
- A button takes its accessible name from its label. A repeated "Remove" button sits inside a row element whose `aria_label` names the item.
- Give an error `Role::Alert` and a label that starts with "Error:". A screen reader then announces what a sighted user sees in red.

## Tests

```rust
#[gpui_kit::test]
async fn adding_a_task_lists_it(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.executor().allow_parking();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    let (window, _) = open(cx, move |window, cx| {
        cx.new(|cx| TasksView::new(fake_tasks(), handle, window, cx))
    });

    cx.update_window(window, |_, window, cx| {
        window.click("title", cx);
        window.input("buy milk", cx);
        window.click("add", cx);
    })
    .unwrap();

    cx.wait_for(window, Duration::from_secs(5), |window, _| {
        window.try_find_by_label("buy milk").is_some()
    })
    .await;
}
```

- Test the presenter for every state: success, rejected action, failed load. [jira4manager-rust-testing](../jira4manager-rust-testing/SKILL.md) covers the fakes.
- Test each view in a headless window with `#[gpui_kit::test]` and `gpui_kit::test::{TestWindowExt, TestAppContextExt, TestQueryExt}`. It needs no display, so the tests pass in CI.
- Call `cx.update(gpui_kit::init)` first, and open the window through `gpui_kit::open_window`, the same entry point `main` uses.
- Drive the window the way a user does: `click` and `input` by element id, `press("secondary-n")` for a shortcut. Then assert on `find(id)` or `find_by_label(label)`: `value()`, `checked()`, `focused()`, `disabled()`. A test that passes this way proves the control is reachable by assistive technology.
- Call `cx.executor().allow_parking()` in a test whose view awaits the tokio runtime, and wait for the result with `cx.wait_for`. Run `wait_for` outside `update_window`.
- Re-query after every interaction. A snapshot records one frame and does not change.
- Assert on the view's own state through `entity.read(cx)` when the screen does not show it.

## Platform build

- Linux needs the Vulkan, Wayland and X11 development packages: `libvulkan-dev`, `libwayland-dev`, `libxkbcommon-x11-dev`, `libx11-xcb-dev`, `libfontconfig-dev`. Headless CI renders with Mesa lavapipe (`mesa-vulkan-drivers`).
- macOS needs Xcode and its Metal toolchain. Windows needs the MSVC toolchain.
- List these in the README beside the build command.

## Licence

GPUI is Apache-2.0, gpui-component and gpui-kit are Apache-2.0. Check the licence of every pinned crate with `cargo deny check licenses` before the first release, and keep the result compatible with the app's own licence.

## Closing check

```bash
cargo test -p tally-desktop
cargo run -p tally-desktop
```

The window opens, the changed control works with the keyboard alone, and a failed action shows its reason. Then run the closing commands in [jira4manager-rust](../jira4manager-rust/SKILL.md).
