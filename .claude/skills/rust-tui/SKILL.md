---
name: rust-tui
description: How screens and widgets are written in the lazy-ecs ratatui app. Read it before touching src/app, src/screens or src/ui. Covers the Screen trait, effects, loading states, key handling, layout arithmetic, shared widgets and snapshot tests.
---

# Screens and widgets

A screen is a state machine plus a draw function. It never does I/O. It asks for I/O by returning `Effect` values, and it receives results as `Response` values. The clusters screen is the reference; copy its shape.

## What a screen may not do

- Name `lazy_ecs_aws`, `tokio` or `std::env`. `mise run layering` fails the build if it does.
- Spawn, sleep, read the clock or the time zone. Region, account and time zone arrive as `&Context` on every trait call.
- Print. `println!` and `eprintln!` corrupt the alternate screen, and the lints reject them.
- Touch the terminal. Only `runtime.rs` calls `ratatui::init` and `ratatui::restore`.

## Lifecycle

1. `new(id, ...)` stores the arguments. No work.
2. `on_enter(ctx)` returns the effects that load the screen's data.
3. `on_response(response, ctx)` stores the result and may return more effects.
4. `on_key(key, ctx)` changes state and returns an `Outcome`: stay, push a child, pop, or quit, plus effects.
5. `draw(frame, area, ctx)` renders the current state.

`is_busy()` returns true while the screen is loading or tailing. The runtime only ticks the loading indicator while some screen is busy.

Hold loaded data in one enum so every state has a rendering.

```rust
enum Load<T> {
    Loading,
    Failed(String),
    Ready(T),
}
```

Draw all three. An empty `Ready` list gets its own message, the one the Python app prints for that case.

## Keys

The app handles quit, back, help and Ctrl-C before the screen sees a key. Do not handle them again. While the screen has a text input focused, return `true` from `wants_text_input()` so that `q` and `b` reach the input.

Every action on a screen is both a list entry and a shortcut key. The key appears in the entry's label and in `hints()`.

Write actions (force deployment, stop task) open `ui::confirm`. The dialog names the target, the account and the region. It defaults to No.

## Layout

- Split areas with `Layout` and `Constraint`. Do not compute coordinates by hand.
- Never subtract from a `Rect` field. Use `saturating_sub`, `Rect::inner`, or a `Layout` with a margin.
- A screen must render without panicking into a 20 by 5 area. If the area is too small to be useful, draw nothing.
- Do not slice strings to fit. ratatui truncates `Line` and `Span` by display width.

## Shared widgets

Use what `src/ui` has: `menu` (scrolling list with `/` filter), `text_view`, `table_view`, `confirm`, `input`, `chrome`, `theme`. If a screen needs something they lack, add it to the widget in your unit's files only if you own it; otherwise stop and report.

Colours and symbols come from `ui::theme`. No `Color::` literals in screens.

## Tests

Two kinds for every screen.

State tests build the screen, call `on_enter`, `on_response` and `on_key`, and assert on the screen's state and the returned `Outcome`. They need no terminal and no mocks.

```rust
#[test]
fn enter_on_a_service_pushes_the_service_screen() {
    let mut screen = loaded_cluster_screen();
    let outcome = screen.on_key(key(KeyCode::Enter), &test_context());
    assert!(matches!(outcome.nav, Nav::Push(_)));
}
```

Snapshot tests render into `TestBackend` and compare with insta.

```rust
#[test]
fn renders_loaded_services() {
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut screen = loaded_cluster_screen();
    terminal.draw(|frame| screen.draw(frame, frame.area(), &test_context())).unwrap();
    insta::assert_snapshot!(terminal.backend());
}
```

Cover loading, failed, empty and loaded, and render once at 20 by 5 to prove the layout arithmetic holds. `test_context()` has a fixed region, account and time zone, and test data uses fixed timestamps, so snapshots are stable.

Read a snapshot before you accept it. Check it against what the Python app shows for the same data. Paste one loaded-state snapshot into the PR.

## Verify

```sh
mise run ci
cargo insta pending-snapshots     # must print nothing
```
