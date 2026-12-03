# CLAUDE.md

## Project overview

`lazy-ecs` is a full-screen terminal UI for browsing Amazon ECS, written in Rust with ratatui. Read [docs/rust/ARCHITECTURE.md](docs/rust/ARCHITECTURE.md) for the design and [docs/rust/PORTING.md](docs/rust/PORTING.md) for the feature list and the intended differences from the Python app. [docs/rust/PLAN.md](docs/rust/PLAN.md) holds the units and the follow-ups.

## Crates

| Path                   | Holds                                                                                            | Must not                                                    |
| ---------------------- | ------------------------------------------------------------------------------------------------ | ----------------------------------------------------------- |
| `crates/lazy-ecs-core` | Domain types and pure logic: ARNs, health, failure analysis, diffs, log ranking, time            | Do I/O, be async, name AWS or terminal types                |
| `crates/lazy-ecs-aws`  | The only code that names `aws_*` types: credentials, region, ECS, logs, metrics, actions         | Format anything for display, name ratatui types             |
| `src/` (the binary)    | `app` (Model, Msg, Effect), `screens` (one file per screen), `ui` (shared widgets), `runtime.rs` | Name `lazy_ecs_aws` or `tokio` under `app`, `screens`, `ui` |

`mise run layering` enforces the last row.

## Workflow

Write the test first, watch it fail, then write the smallest code that passes. Prefer small pure functions that take their data as parameters, so a test needs no mocks.

```bash
cargo nextest run -p lazy-ecs-core   # fast loop on the core crate
cargo nextest run                    # all tests
cargo insta review                   # accept or reject changed screen snapshots
mise run fmt                         # rustfmt and dprint checks
mise run lint                        # clippy -D warnings and the layering check
mise run test                        # nextest, same as CI
mise run integration                 # AWS-layer tests against a local moto server
mise run deny                        # cargo-deny, cargo-shear, typos
mise run size                        # release build and binary size budget
mise run duplicates                  # duplicated-block check
mise run coverage                    # lcov in target/lcov.info
mise run ci                          # fmt, lint, test, deny, size: run before every PR
```

Screen snapshots are insta files in `src/screens/snapshots/`. The README shows some of them, so update the README when a snapshot it quotes changes.

## Skills

Read the matching skill in `.claude/skills/` before you start. They hold the details; this file does not repeat them.

| Skill         | Read it when                                                       |
| ------------- | ------------------------------------------------------------------ |
| `rust-style`  | You write or review any Rust                                       |
| `rust-tui`    | You touch `src/app`, `src/screens` or `src/ui`                     |
| `rust-aws`    | You touch `crates/lazy-ecs-aws`, credentials, regions or SDK calls |
| `rust-port`   | You start a unit from `docs/rust/PLAN.md`                          |
| `rust-review` | You review a unit pull request                                     |

## Lint policy

The lint tables in `Cargo.toml` are the specification: clippy pedantic, nursery and cargo, `unsafe` forbidden, no panicking code outside tests. Fix the code, never the lint configuration. `#[allow]` is denied; use `#[expect(..., reason = "...")]` on the smallest item. Details are in `rust-style`.

## Driving the UI by hand

Never point a manual run at a real account unless the owner asked for it. Use a local moto server:

```bash
uvx --from 'moto[server]' moto_server -p 5055 &
export AWS_ENDPOINT_URL=http://127.0.0.1:5055 AWS_REGION=us-east-1
export AWS_ACCESS_KEY_ID=test AWS_SECRET_ACCESS_KEY=test
# create clusters, services and tasks with boto3 (uvx --with boto3) against the same endpoint
cargo run --release
```

The app refuses to start when stdout is not a terminal, so run it in a real terminal or a pty. Stop the server when you are done.

## Code style

- No docstrings or comments that repeat what the code says. A comment is one short sentence explaining a non-obvious why. If you need more, rename or extract a function.
- Do not add docstrings, type annotations or comments to code you did not change.
- Small functions that take what they need as parameters. Extract pure functions so tests need no mocks.
- Emoji only where they carry status or navigation. The app itself uses the status symbols in `src/ui/theme.rs`, not emoji.
- Test names describe the behavior. No test docstrings.
