---
name: rust-style
description: House rules for all Rust code in this repository. Read it before writing or reviewing any Rust here. Covers the lint policy, panic-free code, types, errors, ownership, comments, module layout and tests.
---

# Rust style in this repository

The lint configuration in `Cargo.toml` and `clippy.toml` is the specification. This file explains how to satisfy it and covers what lints cannot check.

## Lints

- Fix the code, never the configuration. `Cargo.toml` lint tables, `clippy.toml`, `rustfmt.toml` and `deny.toml` are off limits unless the owner says otherwise.
- `#[allow]` is denied. When a lint is wrong for one site, write `#[expect(clippy::name, reason = "...")]` on the smallest item that contains it, and list it in the PR.
- No `#![...]` crate-level suppressions.
- Run `mise run lint` before every commit. A clean `cargo build` proves nothing about clippy.

## Code that cannot panic

Outside tests, the lints reject `unwrap`, `expect`, `panic!`, `unreachable!`, `todo!`, indexing, string slicing, unchecked integer arithmetic and `as`.

| Instead of                        | Write                                                        |
| --------------------------------- | ------------------------------------------------------------ |
| `v[i]`                            | `v.get(i)` and handle `None`                                 |
| `&s[..n]`                         | `s.chars().take(n)` or `s.char_indices()`                    |
| `a - b`, `a + b` on integers      | `a.saturating_sub(b)`, `a.checked_add(b)`                    |
| `x as usize`                      | `usize::from(x)`, `usize::try_from(x)`                       |
| `opt.unwrap()`                    | `?`, `let Some(x) = opt else { ... }`, `unwrap_or_default()` |
| iterating a `HashMap` into output | `BTreeMap`, or sort first                                    |
| `process::exit`                   | return from `main`                                           |

If a value truly cannot be absent, restructure so the type says so. A comment that says "never fails" is not a fix.

## Types

- A closed set of values is an enum. When AWS can send values we do not know, the enum has an `Other(String)` variant.
- Absent data is `Option`. Strings such as `"unknown"` or `"N/A"` are display text and belong in the screens.
- No `bool` parameters. Use a two-variant enum.
- Derive `Debug` on everything, and `Clone`, `PartialEq`, `Eq` where tests compare values.
- Do not add newtypes, builders or traits speculatively. A trait needs two real implementations.

## Errors

- Each library crate has one `thiserror` enum. Convert with `?` and `#[from]`.
- `anyhow` appears only in `main.rs`.
- Error messages are sentences a user can act on. Never show `{:?}` output to the user.
- Branch on error kinds, never on message text.

## Ownership

- Parameters are `&str` and `&[T]`, not `&String` and `&Vec<T>`.
- Every `.clone()` should have a reason you could say out loud. "The borrow checker complained" is not one.
- No `Rc`, `Arc`, `RefCell` or `Mutex` in `lazy-ecs-core` or in screens.

## Functions and modules

- Functions are small and take what they need as parameters. Clippy fails a function over 60 lines.
- A module is `foo.rs`, with children in `foo/`. No `mod.rs`.
- In the binary, items are `pub(crate)` unless something outside needs them. In the library crates, `pub` is for the contract in ARCHITECTURE.md.
- Imports are explicit. No glob imports except `super::*` in a test module.

## Comments

Default to none. No doc comments that restate a name. When a reader could not follow the code without help, write one short line that says why. Never describe history or rejected alternatives.

## Status symbols and colour

No emoji in output, because terminals disagree on emoji cell width and that misaligns ratatui's cell grid. Screens take symbols and colours from `ui::theme`.

## Tests

- Unit tests live in `#[cfg(test)] mod tests` at the bottom of the file they test.
- Table-driven tests loop over `(input, expected)` pairs and put the input in the assert message.
- Assert on values and enum variants. Assert on strings only when the function's job is to produce that string.
- No network, no real clock, no environment reads. Pass time and time zone in.
- See every new test fail once before you make it pass.

## Dependencies

Add none. The standard library first, then what is already in `[workspace.dependencies]`.

## Verify

```sh
mise run fmt
mise run lint
mise run test
rg '#\[allow|\.unwrap\(\)|\.expect\(' --glob '*.rs' --glob '!**/tests/**' src crates
```

The last command should print only lines inside `#[cfg(test)]` modules.
