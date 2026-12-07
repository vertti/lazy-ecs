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
4. `on_key(key, ctx)` changes state and returns an `Outcome`: stay or push a child, plus effects.
5. `draw(frame, area, ctx)` renders the current state.

`is_busy()` returns true while the screen is loading or tailing. The runtime only ticks the loading indicator while some screen is busy.

Hold loaded data in `ui::load::Load<T>` so every state has a rendering.

```rust
enum Load<T> {
    Loading,
    Failed(String),
    Ready(T),
}
```

Draw all three. `load::draw_pending(frame, area, &load)` draws `Loading` and `Failed`; the screen draws `Ready`. An empty `Ready` list gets its own message.

A response carries only the screen's id, not which attempt it answers. So a screen never has two attempts in flight. A screen that loads with two requests stays in `Loading` until both have answered, and only then shows the result or the first error. If it showed the error at once, `r` would start a second attempt and the late answer from the first would land in it. Ignore `r` while loading; `ListPage` and `TextScreen` already do.

A screen that is one list uses `ui::list_page::ListPage<V>`. It owns the `Load` state and a `Menu<V>`, draws all three states, and turns `r` into `PageEvent::Reload`. `ClustersScreen` and `ClusterScreen` are built on it.

A screen that only shows text has no struct of its own. Its module holds pure functions that build the lines, and one constructor function that returns `screens::text::TextScreen`.

```rust
pub(crate) fn screen(id: ScreenId, cluster: String, service: String) -> TextScreen {
    let request = Request::Service { cluster, service: service.clone() };
    TextScreen::loaded_by(id, service.clone(), request, move |response, ctx| match response {
        Response::Service(Ok(found)) => Some(Ok(event_lines(found.as_ref(), &service, ctx))),
        Response::Service(Err(err)) => Some(Err(err.message)),
        _ => None,
    })
}
```

`TextScreen::loaded_by` sends the request on entry, shows loading and failed states, and reloads on `r`. The closure returns `None` for a response that does not answer the request. `TextScreen::fixed(id, title, lines)` shows lines that need no request. Test the line-building functions directly; `TextScreen` has its own tests.

## Outcome

`on_key` and `on_response` return an `Outcome`. Build it with the constructors.

| To                                                | Write                                                        |
| ------------------------------------------------- | ------------------------------------------------------------ |
| Stay                                              | `Outcome::default()`                                         |
| Open a child screen                               | `Outcome::push(Box::new(Child::new(ScreenId::next(), ...)))` |
| Ask for I/O                                       | `Outcome::effects(vec![...])`                                |
| Show one line above the footer until the next key | `Outcome { status: Some(text), ..Outcome::default() }`       |

`Effect::OpenUrl` sets the status line itself ("Opening <url>"), and a failure to open the browser replaces it. Do not add a status for it.

## Keys

Ctrl-C always quits. The app handles `q`, `?`, Esc and `b` before the screen sees them, unless `wants_text_input()` returns true. Then every key except Ctrl-C reaches the screen. Return true while a filter or a confirm dialog is open and drawn, and only then. A focused filter behind a loading or failed state returns false, or Esc and `q` would stop working there. `ListPage::wants_text_input()` covers the filter.

A screen with a confirm dialog also returns true from `has_dialog()` while the dialog is open. The app types pasted text only into a text input, and it drops every key held with Control or Alt unless a text input has focus. `has_dialog()` is what keeps a paste or a chord from answering the dialog. `Input` types a character held with both Control and Alt, because that is AltGr on Windows.

A screen does not pop itself. Going back is the app's Esc and `b`.

`Menu` handles arrows, `j`, `k`, Home, End, PageUp, PageDown, Enter and `/`. `ListPage` handles `r`. Do not handle these again.

Reserved keys, never an action shortcut: `q` `b` `r` `j` `k` `/` `?`.

Every action on a screen is both a list entry and a shortcut key. Pass it to `Menu::new` as an `Action { key, label, value }`. The menu lists it after the items, and its key works from any row. Add the key to `hints()` with `chrome::hint("o", "console")`. When the footer is too narrow it drops hints from the end of that list and keeps help, back and quit, so list the keys by how much a user needs them. The `?` overlay shows all of them. `hints()` returns the keys that work now: `menu::FILTER_HINTS` while the filter has focus, and none while a dialog is open. While a screen takes text input the footer leaves out help, back and quit, because those keys go to the field.

Write actions (force deployment, stop task) open `ui::confirm::Confirm`. The dialog names the target, the account and the region. It defaults to No, and Yes takes Left or Right and then Enter. Give Yes no letter key: a paste can arrive as key presses, and printable text holds no arrow key. Send the request only on `Answer::Yes`, and test that no effect leaves the screen before it.

## Layout

- Split areas with `Layout` and `Constraint`. Do not compute coordinates by hand.
- Never subtract from a `Rect` field. Use `saturating_sub`, `Rect::inner`, or a `Layout` with a margin.
- A screen must render without panicking into a 20 by 5 area. If the area is too small to be useful, draw nothing.
- Do not slice strings to fit. ratatui truncates `Line` and `Span` by display width.

## Shared widgets

Use what `src/ui` has.

| Module      | Item                                                                                                                                                                                          | Use                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `menu`      | `Menu::new(Heading, empty_text, actions)`, `set_items(Vec<Item<V>>)`, `on_key -> Option<V>`, `draw`                                                                                           | Scrolling list with `/` filter. `Heading::Counted("Tasks")` renders `Tasks (N)` or `Tasks (N of M)`, `Heading::Plain(text)` renders the text alone. The heading and the notice are fixed rows above the list; when the area is short, a list with an item or an action to select keeps one row first, then come the filter, the notice and the heading. `Item { label: Line<'static>, value: V }`.                    |
| `list_page` | `ListPage::new(menu)`, `start_loading`, `ready(items)`, `failed(message)`, `on_key -> Option<PageEvent<V>>`, `draw`                                                                           | A menu with loading and failed states. `PageEvent::{Chosen(V), Reload}`.                                                                                                                                                                                                                                                                                                                                              |
| `load`      | `Load<T>`, `draw_pending`                                                                                                                                                                     | Loading state for a screen that is not a list.                                                                                                                                                                                                                                                                                                                                                                        |
| `tabs`      | `expand_tabs(line)`                                                                                                                                                                           | Tab characters to 8-column stops, for text a terminal would have aligned. ratatui drops a raw tab.                                                                                                                                                                                                                                                                                                                    |
| `text_view` | `TextView::new(Vec<Line<'static>>)`, `TextView::tail(cap)`, `push(line)`, `clear()`, `is_following()`, `on_key -> bool`, `draw`                                                               | Scrolling text. Long lines wrap; nothing is cut. Scrolls by rows. Only a `tail` view follows: it keeps the newest `cap` lines and stays at the bottom until the user scrolls up. `is_following()` is current after `draw`. A line over 2,048 graphemes is stored as several lines. A `Line` does not break on `\n`, and ratatui drops control characters, tabs included, when it draws; split and replace them first. |
| `confirm`   | `Confirm::new(action, target, ctx)`, `.with_note(text)`, `on_key -> Option<Answer>`, `draw`                                                                                                   | Yes/No dialog for write actions. `Answer::{Yes, No}`. Left or Right moves between the buttons and Enter answers; `n` and Esc answer No. Long targets and notes wrap. While the dialog does not fit the area it asks for a larger terminal and refuses Yes.                                                                                                                                                            |
| `input`     | `Input`, `text`, `clear`, `on_key -> bool`, `line(prompt)`                                                                                                                                    | One line of text entry.                                                                                                                                                                                                                                                                                                                                                                                               |
| `chrome`    | `hint(key, label)`                                                                                                                                                                            | Footer hints. The app draws the header, status line and footer; a screen draws only its own area.                                                                                                                                                                                                                                                                                                                     |
| `theme`     | `Tone::{Healthy, Warning, Pending, Failure}` with `symbol()`, `style()`, `span()`; `health_tone(ServiceHealth)`; `SELECTED`, `DIM`, `HEADER`, `ERROR`, `STATUS`, `INFO`, `KEY_HINT`, `CURSOR` | Colours and symbols.                                                                                                                                                                                                                                                                                                                                                                                                  |

If a screen needs something they lack, add it to the widget.

Colours and symbols come from `ui::theme`. No `Color::` literals in screens. A status is never a colour alone. Pair the colour with a symbol or a word.

Keep `Screen` methods in the trait's order. The duplicate check already ignores `use` declarations, the signatures of `on_key`, `on_response` and `draw`, and the one-expression methods (`id`, `title`, `is_busy`, `wants_text_input`, `on_enter`); do not reorder code to get under it. Two screens that still share ten lines usually want `TextScreen` or a shared function.

There is no table widget. ratatui cuts a table cell at the column edge, so rows of data are wrapped lines in a `TextView`, or `Menu` items when a row opens something.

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

Snapshot tests render through `ui::testing` and compare with insta.

```rust
#[test]
fn renders_loaded_services() {
    let mut screen = loaded_cluster_screen();
    insta::assert_snapshot!(render(&mut screen, 80, 24));
}
```

`render(&mut screen, width, height)` draws the screen alone, without the app's header and footer, and returns the text. `render_frame(width, height, |frame| ...)` does the same for a widget. `key(KeyCode::Enter)` builds a key event.

Cover loading, failed, empty and loaded, and render once at 20 by 5 to prove the layout arithmetic holds. `test_context()` has a fixed region, account and time zone, and test data uses fixed timestamps, so snapshots are stable.

Read a snapshot before you accept it. Paste one loaded-state snapshot into the PR.

## Verify

```sh
mise run ci
cargo insta pending-snapshots     # must print nothing
```
