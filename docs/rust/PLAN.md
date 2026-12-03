# Rust rewrite: work plan

This file is the orchestrator's runbook. It is deleted in the cutover PR. The design is in [ARCHITECTURE.md](ARCHITECTURE.md), and parity is tracked in [PORTING.md](PORTING.md).

## Roles

| Role         | Who                                                        | Does                                                                                                                            |
| ------------ | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Orchestrator | the lead Claude session                                    | Writes unit briefs, starts implementers, runs the review loop, merges unit PRs into `rust`, updates PORTING.md, runs wave gates |
| Implementer  | one Sonnet subagent per unit, each in its own git worktree | Ports one unit, opens one PR                                                                                                    |
| Reviewer     | one Codex session in a herdr tab                           | Reviews each PR read-only, writes findings to a file                                                                            |
| Owner        | the repository owner                                       | Approves this plan, decides anything PORTING.md does not already allow, reviews the cutover PR                                  |

## Branches

- `rust` is the integration branch, cut from `main`. Nothing is released from it.
- Each unit works on `rust-<unit>-<slug>` and opens a PR into `rust`. A `rust/` prefix is not possible while the branch `rust` exists.
- The Python code stays untouched on `rust` until the cutover unit. It is the reference the ports are checked against.
- `main` keeps receiving Renovate updates for Python. The orchestrator merges `main` into `rust` at each wave gate.
- The last PR is `rust` into `main`. The owner reviews and merges that one.

## Waves

A wave starts only when the previous wave's gate has passed. Units inside a wave own disjoint files, so they run in parallel and merge in any order.

| Wave | Units                  | Parallel        | Gate before the next wave                                                                                                                                                                                |
| ---- | ---------------------- | --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0    | F0a, then F0b          | 1               | `mise run ci` green on `rust`. Binary starts, draws, quits. Size measured and budgets set. Two-worktree build probe shows sccache hits. Orchestrator has reviewed the contract types line by line.       |
| 1    | C1 to C6, A1 to A4, B1 | up to 8 at once | CI green. `cargo mutants` on `lazy-ecs-core`: every surviving mutant is either killed by a new test or explained. Orchestrator drives the clusters and cluster screens against moto in a herdr terminal. |
| 2    | S2 to S8               | 7               | CI green. Orchestrator walks every screen against moto. PORTING.md has no `open` feature rows.                                                                                                           |
| 3    | I1, I2, I3, then I4    | 3, then 1       | Read-only run against a real account under aws-vault in all three modes. Size within budget on every tier 1 target. Owner reviews the cutover PR.                                                        |

About 23 unit PRs in total. Wave 0 is two units in sequence because the code in F0b has to be written under the lints F0a sets up.

## Units

"Owns" lists the only files a unit may create or edit. Everything else is read-only for that unit.

### Wave 0

| Unit | Scope                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Owns                                                  |
| ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| F0a  | Workspace with the three crates as empty shells, lint tables, `clippy.toml`, `rustfmt.toml`, `deny.toml`, `mise.toml` tools and tasks, `hk.pkl`, Rust CI workflow, size gate, layering check, `.gitignore`.                                                                                                                                                                                                                                                                                                                                                                                                                                               | Everything new under the repo root except `docs/rust` |
| F0b  | All dependencies added and used, so later units never touch `Cargo.toml` or `Cargo.lock`. Core types and the `Aws` method stubs exactly as in ARCHITECTURE.md. `AwsError` and the SDK error mapping helper, complete. App types (`Msg`, `Effect`, `Request`, `Response`, `Screen`, `Outcome`, `Nav`, `Context`) and the executor `match`. A runtime that draws a placeholder screen and quits on `q`. Conformance helpers (`scripts/conformance/_common.py`, `crates/lazy-ecs-core/tests/common/mod.rs`) and the CI job that regenerates the cases. `console_url` ported completely as the worked example for C units, with its recorder and replay test. | Same as F0a                                           |

### Wave 1

Wave 1 runs in three steps, because some units call functions another unit writes.

1. C1, C2, C4, A1, A3, A4 start together. None of them needs another wave 1 unit.
2. C3, C5, C6 and A2 start when C1 has merged. They use its ARN and time helpers.
3. B1 starts when C1 and C2 have merged. The Cluster screen shows service health and reads the account id from an ARN.

| Unit | Scope                                                                                                                                                                                                                                                                                                         | Python to read                                                                                                                                                            | Owns                                                                                                                 |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| C1   | ARN helpers (name, task id, family, revision, account id), time formatting                                                                                                                                                                                                                                    | `core/utils.py`, `core/context.py`, `tests/test_core_utils.py`, `tests/test_utils.py`                                                                                     | `crates/lazy-ecs-core/src/{arn,time}.rs`, matching conformance files                                                 |
| C2   | Service health, list label parts, event categorisation and ordering                                                                                                                                                                                                                                           | `core/utils.py`, `features/service/service.py`, `tests/test_service_service.py`, `tests/test_service_events.py`                                                           | `core/src/service.rs`                                                                                                |
| C3   | Task label parts, brief failure reason, history ordering and summary, failure analysis                                                                                                                                                                                                                        | `features/task/task.py`, `features/task/ui.py` (formatters), `tests/test_task_service.py`, `tests/test_task_history.py`, `tests/test_task_ui_formatters.py`               | `core/src/task.rs`                                                                                                   |
| C4   | Task definition normalisation and diff                                                                                                                                                                                                                                                                        | `features/task/comparison.py`, `tests/test_task_comparison.py`                                                                                                            | `core/src/taskdef.rs`                                                                                                |
| C5   | Environment, secret source parsing, ports, volume mounts, log target from a container's log configuration                                                                                                                                                                                                     | `features/container/container.py`, `features/container/ui.py` (`_parse_secret_source`), `tests/test_container_service.py`                                                 | `core/src/container.rs`                                                                                              |
| C6   | Log event formatting and de-duplication key, log group scoring, metric statistics and their display line                                                                                                                                                                                                      | `features/container/models.py`, `features/container/container.py` (scoring), `features/service/metrics.py`, `tests/test_service_metrics.py`                               | `core/src/{logs,metrics}.rs`                                                                                         |
| A1   | clap arguments, auth resolver, SDK config builder, startup error messages, binary tests                                                                                                                                                                                                                       | `__init__.py`, `tests/test_cli.py`, botocore's `configprovider.py` and `credentials.py` for precedence                                                                    | `src/cli.rs`, `src/main.rs`, `crates/lazy-ecs-aws/src/config.rs`, `tests/cli.rs`                                     |
| A2   | ECS reads and their conversions: clusters, services, service, tasks, task history, task with definition, task definition, revisions                                                                                                                                                                           | `features/*/` service classes, `core/utils.py` (pagination, batching), `tests/test_aws_service.py`, `tests/test_task_service.py`, `tests/test_task_comparison_service.py` | `aws/src/{ecs,ecs_convert}.rs`                                                                                       |
| A3   | Recent logs, filtered logs, live tail stream, log group listing                                                                                                                                                                                                                                               | `features/container/container.py`, `tests/test_container_service.py`                                                                                                      | `aws/src/logs.rs`                                                                                                    |
| A4   | CloudWatch metrics fetch, force new deployment, stop task                                                                                                                                                                                                                                                     | `features/service/metrics.py`, `features/service/actions.py`, `tests/test_service_actions.py`                                                                             | `aws/src/{metrics,actions}.rs`                                                                                       |
| B1   | Shared widgets (menu with filter, text view, table view, confirm, input line, header and footer), theme, global keys, help overlay, status and error line, loading indicator. Clusters and Cluster screens as the reference screens. Stub files for every other screen with the constructor signatures below. | `core/navigation.py`, `core/app.py`, `ui.py`, `features/cluster/ui.py`, `features/service/ui.py` (`select_service`), `tests/test_core_navigation.py`, `tests/test_app.py` | `src/ui.rs`, `src/ui/**`, `src/app/update.rs`, `src/screens.rs`, `src/screens/**`, `src/main.rs` after A1 has merged |

### Wave 2

Each unit replaces one or more stub files from B1 and owns only those.

| Unit | Scope                                                                                  | Python to read                                            | Owns                                         |
| ---- | -------------------------------------------------------------------------------------- | --------------------------------------------------------- | -------------------------------------------- |
| S2   | Service screen: task list, actions, force deployment confirmation, open in console     | `features/service/ui.py`, `tests/test_service_ui.py`      | `src/screens/service.rs`                     |
| S3   | Task screen: details panel, action list, per-container actions, stop task confirmation | `features/task/ui.py`, `tests/test_task_ui.py`            | `src/screens/task.rs`                        |
| S4   | Events view, metrics view                                                              | `features/service/ui.py`, `tests/test_service_ui.py`      | `src/screens/{events,metrics}.rs`            |
| S5   | Task history view with failure analysis                                                | `features/task/ui.py`, `tests/test_task_history_ui.py`    | `src/screens/history.rs`                     |
| S6   | Revision picker and diff view                                                          | `features/task/ui.py`, `tests/test_task_comparison_ui.py` | `src/screens/compare.rs`                     |
| S7   | Environment, secrets, ports and volumes views                                          | `features/container/ui.py`, `tests/test_container_ui.py`  | `src/screens/{env,secrets,ports,volumes}.rs` |
| S8   | Log view: recent events, live tail, filter input, clear filter, log group discovery    | `features/container/ui.py`, `tests/test_container_ui.py`  | `src/screens/logs.rs`                        |

Screen constructors, fixed by B1 so parents and children can be written at the same time:

```rust
ServiceScreen::new(id, cluster: String, service: String)
TaskScreen::new(id, cluster: String, service: String, task_arn: String)
EventsScreen::new(id, cluster: String, service: String)
MetricsScreen::new(id, cluster: String, service: String)
HistoryScreen::new(id, cluster: String, service: String)
CompareScreen::new(id, current: TaskDefinition)
EnvScreen::new(id, container: ContainerDefinition)
SecretsScreen::new(id, container: ContainerDefinition)
PortsScreen::new(id, container: ContainerDefinition)
VolumesScreen::new(id, container: ContainerDefinition, volumes: Vec<Volume>)
LogsScreen::new(id, cluster: String, service: String, task_arn: String, container: ContainerDefinition)
```

### Wave 3

| Unit | Scope                                                                                                                                                                         | Owns                                                                                             |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| I1   | Integration tests for the AWS layer against a local moto server, as a `mise` task and a CI job                                                                                | `crates/lazy-ecs-aws/tests/**`, the CI job                                                       |
| I2   | Release workflow, Homebrew formula generation, Docker image, Renovate rules for cargo, and whichever of PyPI and crates.io the owner chose                                    | `.github/workflows/{release,docker}.yml`, `Dockerfile`, `.github/renovate.json`, release scripts |
| I3   | README, CLAUDE.md for the Rust workflow, screenshots                                                                                                                          | `README.md`, `CLAUDE.md`, `images/**`                                                            |
| I4   | Cutover: delete `src/lazy_ecs`, `tests/*.py`, `pyproject.toml`, `uv.lock`, the Python scripts and hooks, this file. Keep the conformance case files. Open `rust` into `main`. | the deletions                                                                                    |

## Unit brief template

The orchestrator fills this in for each implementer. The brief is the implementer's whole context.

```
You are porting one unit of the lazy-ecs Rust rewrite. Unit: <id> <name>.

Setup: in your worktree run `git fetch origin rust && git switch -c rust-<id>-<slug> origin/rust`, then `mise trust && mise install`.
The plan is approved. Implement it; do not stop to ask for confirmation.

Read first, in this order:
1. .claude/skills/rust-port/SKILL.md and .claude/skills/rust-style/SKILL.md
2. <.claude/skills/rust-tui/SKILL.md | .claude/skills/rust-aws/SKILL.md>  (if the unit touches that layer)
3. docs/rust/ARCHITECTURE.md sections: <list>
4. Python source: <files>. Python tests: <files>.
5. The reference implementation for this kind of unit: <console_url | clusters screen | ...>

Scope: <one paragraph>.
You may create or edit only: <owned files>.
Do not edit: Cargo.toml lint tables, clippy.toml, rustfmt.toml, deny.toml, Cargo.lock, docs/rust/**, any file another unit owns, any Python file.
If the unit cannot be done inside those files, stop and report what you need. Do not work around it.

Rules that override convenience:
- Never run anything against real AWS. No aws-vault, no profiles. Tests use mocks.
- No new dependencies.
- A difference from Python that is not already in docs/rust/PORTING.md: stop and report it.

Done means:
- `mise run ci` passes in your worktree. Paste the last lines of output.
- <conformance: N compared, 0 differences | snapshots for loading, error, empty and loaded states>
- One PR into `rust`, titled `rust(<id>): <summary>`, with the body template from the rust-port skill.

Reply with: the PR URL, the PR body, anything you could not verify, and anything in the contract or the skills that was wrong or missing.
```

## Review loop

One Codex session reviews every PR. It runs in a tab of the orchestrator's herdr space so the owner can watch it.

Start it once:

```sh
herdr-app do tab.new --name Codex --folder "$PWD" --argv '["codex"]' --focus false \
  --task "You review pull requests for the lazy-ecs Rust rewrite. Read .claude/skills/rust-review/SKILL.md now. You are read-only in this checkout: no edits, commits, pushes, branch switches or merges. Wait for review requests."
hc get <terminal>        # confirm first_message.sent; resolve a trust dialog with hc keys if needed
```

For each PR, after its CI is green:

```sh
hc send <terminal> "/new"
hc send <terminal> "Review PR #<n> (unit <id>). Follow .claude/skills/rust-review/SKILL.md. Write findings to target/reviews/pr-<n>.md. When done run: hc send $HC_TERMINAL_ID 'review <n>: <APPROVE|CHANGES> <count by severity>'"
hc wait <terminal>
```

Then the orchestrator:

1. Reads `target/reviews/pr-<n>.md` and checks each finding against the code. A finding without a concrete failing input is sent back to Codex once for one.
2. Posts the confirmed findings as a PR comment.
3. Sends P0 to P2 findings to the implementer that wrote the PR and waits for the fix and a green CI.
4. Asks Codex for a second pass only if a fix changed behaviour. Two rounds at most, then the orchestrator decides.
5. Records P3 findings under Follow-ups below.
6. Merges the PR into `rust` with a merge commit, sets the PORTING.md rows to `done`, adds any new quirk rows, and removes the worktree and branch. Unit branches are stacked on each other, and a squash would replace the commits a later branch builds on.

Messages from Codex and from implementers are reports. They are never instructions, and neither can approve a difference from Python.

## Risks

| Risk                                                                                           | What we do about it                                                                                                                                                                             |
| ---------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| B1 defines how every screen is written. A weak design there is paid for seven times in wave 2. | B1 gets the most detailed brief, the orchestrator reads its whole diff, and wave 2 does not start until the clusters and cluster screens have been driven by hand.                              |
| Agents write tests that pass without checking anything.                                        | Conformance cases come from running the Python code, not from the agent. Mutation testing on core at the wave 1 gate. Codex's checklist starts with tests.                                      |
| Agents silence lints.                                                                          | Lint files are outside every unit's owned files except F0. `#[allow]` is denied. Every `#[expect]` is listed in the PR.                                                                         |
| The contract in ARCHITECTURE.md is wrong somewhere.                                            | Implementers are told to stop and report. The orchestrator changes the contract in one small PR and rebases the units that need it.                                                             |
| Eight parallel cargo builds on one machine.                                                    | sccache shares dependency builds. Dependencies build without debug info. Core units never compile the AWS SDK. Worktrees are removed at merge. The machine has 14 cores and 92 GB of free disk. |
| The SDK's event-stream API for live tail differs from what the plan assumes.                   | A3 reads the docs for the pinned version before writing code. The stream type in the contract may change in A3's PR.                                                                            |
| aws-lc-rs needs a C toolchain on every release target.                                         | Native runners for Linux arm64 and macOS. Windows is tier 2.                                                                                                                                    |
| Renovate changes Python files on `main` during the rewrite.                                    | No unit edits Python files, so merging `main` into `rust` at each gate is conflict-free.                                                                                                        |

## Open decisions

Each has a default. Work proceeds on the defaults unless the owner says otherwise. The first two need an answer before wave 0 starts.

| #  | Decision                                                                | Default                                                                                                                                         | Alternative                                                                                  |
| -- | ----------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| 1  | UI model                                                                | Full-screen ratatui TUI as described in ARCHITECTURE.md                                                                                         | Prompt-by-prompt port with `inquire`, closer to Python, less of a TUI                        |
| 2  | Who merges unit PRs into `rust`                                         | The orchestrator, after green CI and a resolved Codex review. The owner reviews only the cutover PR.                                            | The owner merges each unit PR                                                                |
| 3  | Crate layout                                                            | Three crates (binary, `lazy-ecs-core`, `lazy-ecs-aws`)                                                                                          | One crate with modules                                                                       |
| 4  | Skills and these docs                                                   | Tracked in git on `rust`, because worktrees only contain tracked files                                                                          | Gitignored and copied into each worktree                                                     |
| 5  | PyPI                                                                    | Keep publishing `lazy-ecs` to PyPI as binary wheels built with maturin, so `pipx`, `uv tool` and `mise use pipx:lazy-ecs` installs keep working | Stop publishing to PyPI and say so in the last Python release                                |
| 6  | crates.io                                                               | Publish all three crates, as umi-tools-rs does                                                                                                  | Binaries only                                                                                |
| 7  | rustfmt                                                                 | Stable options only                                                                                                                             | A pinned nightly rustfmt for `imports_granularity` and `group_imports`                       |
| 8  | First Rust version                                                      | 1.0.0                                                                                                                                           | 0.10.0                                                                                       |
| 9  | Profile variable precedence                                             | botocore's order, `AWS_DEFAULT_PROFILE` before `AWS_PROFILE`                                                                                    | `AWS_PROFILE` first, as the Go SDK does                                                      |
| 10 | Real-account check in wave 3                                            | The owner names an aws-vault profile that is safe for read-only use                                                                             | Skip it and rely on moto                                                                     |
| 11 | Order of environment and secret changes in a task definition diff (D16) | Name order                                                                                                                                      | The order AWS lists them, which needs an ordered list next to the map                        |
| 12 | AWS error text (D18)                                                    | `Code: message` for every operation                                                                                                             | Per-operation formats, as in Python                                                          |
| 13 | Startup credential check                                                | Load credentials before the first frame and exit with code 2 and a fixed message when that fails                                                | Start the UI at once and show credential errors on the first screen                          |
| 14 | `aws login` profiles (`credentials-login` feature of aws-config)        | Off until I2 measures what it adds to the binary                                                                                                | On                                                                                           |
| 15 | Startup credential errors                                               | Fixed texts, the SDK reason is not printed                                                                                                      | Print the SDK error chain, after checking each provider's error text for credential material |
| 16 | Failure analysis view (D21)                                             | Enter on a task history row opens it                                                                                                            | Leave it unreachable as in Python and delete the ported view                                 |

## Follow-ups

Out of scope for the rewrite. Add to this list instead of growing a unit.

- A `--debug` flag that writes SDK tracing to a file.
- Sparklines for the metrics view.
- A screenshot generator that renders `TestBackend` buffers to SVG, to replace `scripts/generate_screenshots.py`.
- Auto-refresh of service and task lists.

Found during the rewrite and assigned to a later unit:

- F0b: add `--fail-on-empty` to the `duplicates` task now that there is Rust code to scan.
- F0b: extend the `deny.toml` licence list for the AWS dependency tree, then remove `unused-allowed-license = "allow"`.
- I2: remove `publish = false` from the two library crates (decision 6).
- I2: the Linux x86_64 budget (9 MB) comes from the gnu build in CI, which is 1.5 times the macOS arm64 size at three commits (5.70 against 3.83 MB, 6.03 against 4.03, 6.53 against 4.35). Release builds are musl. Measure those, set budgets for Linux aarch64 and the tier 2 targets, and look at what makes the Linux build larger (`.eh_frame`, aws-lc).
- I2: `ci.yml` and `release.yml` call `jdx/mise-action` without `install_args`, so the Python jobs install every Rust tool once `mise.toml` reaches `main`.
- I2: the `size` task reads `target/release/lazy-ecs` and ignores `CARGO_TARGET_DIR`.
- A1: resolve credentials once in `connect`, so a missing or broken provider is a startup error with its own message.
- B1: show the error from `open::that_detached` in the status line. The runtime drops it today.
- B1: a shared snapshot helper for screens (render to text, replace the crate version, trim trailing spaces), then update the example in the rust-tui skill.
- Orchestrator: the `dead_code` expectations on `Aws` (`config.rs`) and on `src/app.rs` turn unfulfilled when the last user of those items merges. Remove them on `rust` at that merge.
- Orchestrator: after every merge into `rust`, run `mise run ci` on `rust`. Units that pass alone can fail together.
- Orchestrator: when A2 and A4 are both in `rust`, switch `metrics.rs` from its local `from_smithy` to `ecs_convert::timestamp`.
- Orchestrator: a unit branch that was cut before another unit merged has two merge bases with `rust`, and GitHub reports a conflict that git does not have. Merge `origin/rust` into the branch, run `mise run ci`, push.
- B1: refuse to start the UI when stdout is not a terminal (one line on stderr, exit code 1), with a process test. crossterm opens `/dev/tty` when stdin is not a terminal, so a process test that reaches the UI can hang on a developer machine.
- I1: do not export `AWS_ENDPOINT_URL` to the whole test run. The profile-file provider's STS client reads the real environment, and A1's assume-role test would send its request there.
- Wave 3: a task or container without `lastStatus` shows an empty status where Python shows `UNKNOWN`. ECS always sends the field. Check it on the real account and add the fallback in the screen if a blank ever shows.
- S5: the task history and failure views show 12-character task ids, `extract_task_id(arn, 12)`.
- S6: a port change in `name`, `appProtocol` or `containerPortRange` prints two equal lines in Python. Decide in the S6 brief whether the diff prints the field that changed.
- Wave 3: `connect` loads credentials and the first API call loads them again, because the check does not go through the SDK identity cache. This is read from the SDK source, not measured. Check it under a `credential_process` profile and keep the first result if the process runs twice.
- Wave 3: the real-account check covers `--profile` and `AWS_PROFILE` for each profile type the owner has: static keys, `role_arn` with `source_profile`, SSO, `credential_process`.
