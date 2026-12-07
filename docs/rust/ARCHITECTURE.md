# lazy-ecs in Rust: target architecture

The design of the Rust app, which replaces the Python app (last release 0.9.0, tag `v0.9.0`).

## What we are building

A single self-contained binary that does what Python lazy-ecs 0.9.0 does: browse ECS clusters, services, tasks and containers, read logs, and run the two write actions (force new deployment, stop task). The Python app is a sequence of questionary prompts that print rich output into the scrollback. The Rust app is a full-screen ratatui TUI. That change is the largest difference from the Python app and it drives most of the others.

## Requirements

| ID  | Requirement                                                                                                                                                                                                                                                         | How we check it                                                 |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| R1  | Release binary is 6 MB or less on macOS arm64, 9 MB on Linux x86_64, 7 MB on Linux arm64 and 7.2 MB on macOS x86_64 and Windows. No bundled runtime, no aws-cli, no child processes except the OS URL opener and whatever `credential_process` the user configured. | `mise run size` in CI and the release build fail over budget    |
| R2  | `--version` and `--help` return in under 20 ms. The first frame is drawn before the first ECS response arrives. Credentials are loaded before that (see Startup check).                                                                                             | Binary test, manual timing                                      |
| R3  | No AWS call and no blocking I/O on the render path. Independent AWS calls run concurrently. The process is idle (no timer wakeups) when nothing is loading or tailing.                                                                                              | Layering check, review                                          |
| R4  | Credentials and region resolve as described below, including every aws-vault mode.                                                                                                                                                                                  | Pure-function tests on the resolver, manual run under aws-vault |
| R5  | `unsafe` is forbidden. We never read, log or print credential material. Secret values are never fetched, only their names and sources (same as Python).                                                                                                             | `unsafe_code = "forbid"`, review checklist                      |
| R6  | Write actions need an explicit confirmation that names the cluster, service or task, and the account and region.                                                                                                                                                    | Snapshot tests                                                  |
| R7  | The app writes nothing to disk and sends nothing anywhere except AWS endpoints.                                                                                                                                                                                     | Review, dependency list                                         |
| R8  | Tier 1 targets are macOS arm64, Linux x86_64 and Linux aarch64 (musl, static). Tier 2 (built, not release-blocking) are macOS x86_64 and Windows x86_64.                                                                                                            | Release matrix                                                  |
| R10 | Supply chain: `Cargo.lock` committed, `--locked` builds, cargo-deny (advisories, licenses, bans, sources), actions pinned by SHA, release artifacts with checksums and build provenance attestations.                                                               | CI jobs                                                         |

### Measured baseline

A throwaway spike linked the real dependency set (aws-config, ECS, CloudWatch Logs with live tail, CloudWatch, tokio, ratatui, clap) and called every AWS operation the app needs. Rust 1.100.0, macOS arm64.

| Build                                                                    | Size    |
| ------------------------------------------------------------------------ | ------- |
| Default features, plain `--release`                                      | 27.6 MB |
| Trimmed features, plain `--release`                                      | 24.2 MB |
| Trimmed, `opt-level=3`, fat LTO, 1 codegen unit, `panic=abort`, stripped | 8.4 MB  |
| Same with `opt-level="s"`                                                | 5.9 MB  |
| Same with `opt-level="z"`                                                | 4.5 MB  |

`--help` took 3.5 ms including process spawn in all three optimised builds, so there is no startup reason to prefer `s` or `3` over `z`. Python lazy-ecs takes 135 ms for `--version` from an existing venv. The spike binary links only system libraries (Security, CoreFoundation, libiconv, libSystem). It resolves 273 crates; with default features it resolves 363, because the SDK crates' default `rustls` feature adds a second, older HTTP stack (hyper 0.14 next to hyper 1).

## Credential and region resolution

The resolver is a pure function from `(cli args, environment snapshot)` to a decision. `lazy-ecs-aws` then builds the SDK config from that decision. Tests cover every row.

### Profile

| Order | Source                | Effect                                                                                                                                                                                                                                                                                                                                                                                |
| ----- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | `--profile NAME`      | Credentials come from that profile only. Environment keys are ignored. botocore does the same ("an explicitly provided profile will negate an EnvProvider"), and the Rust SDK default chain does not, so we build a profile-file provider ourselves in this case and give it the resolved region. Built without one, its STS client has no region and every `role_arn` profile fails. |
| 2     | `AWS_DEFAULT_PROFILE` | Profile name for the default chain.                                                                                                                                                                                                                                                                                                                                                   |
| 3     | `AWS_PROFILE`         | Profile name for the default chain.                                                                                                                                                                                                                                                                                                                                                   |
| 4     | none                  | Profile `default`.                                                                                                                                                                                                                                                                                                                                                                    |

Rows 2 and 3 keep botocore's order (`AWS_DEFAULT_PROFILE` wins), which is what Python lazy-ecs users have today. The Rust SDK reads only `AWS_PROFILE`, so row 2 is our code. With rows 2 to 4 the SDK default chain applies: environment keys, shared config and credentials files, web identity, container credentials, IMDS.

Profile types that must work: static keys, `role_arn` with `source_profile`, `credential_process`, `sso_session`, web identity. `aws-config` features `sso` and `credentials-process` are on. `credentials-login` (the `aws login` flow) is off. It adds 133,600 bytes, but with aws-config 1.13.4 it needs a pre-release `ecdsa` that the lock file does not resolve.

### Region

`--region` (new flag), then `AWS_REGION`, then `AWS_DEFAULT_REGION`, then the profile's `region`, then IMDS. With no region the app exits with code 2 and a one-line message that names the flag and both variables.

### aws-vault

| How the user runs it                                                                                    | What we see                                                                                                        | Provider                                    |
| ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------- |
| `aws-vault exec P -- lazy-ecs`                                                                          | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`, `AWS_REGION`, `AWS_DEFAULT_REGION`, `AWS_VAULT` | Environment                                 |
| `aws-vault exec --server P -- lazy-ecs` or `--ecs-server`                                               | `AWS_CONTAINER_CREDENTIALS_FULL_URI`, `AWS_CONTAINER_AUTHORIZATION_TOKEN`                                          | Container credentials, refreshed by the SDK |
| `credential_process = aws-vault export --format=json P` in `~/.aws/config`, then `lazy-ecs --profile P` | Nothing in the environment                                                                                         | Profile, which runs the process             |

Environment credentials from the first mode expire. An expired-token error shows a message that says so and suggests `--server`, instead of the raw SDK error. The header shows the `--profile` name, else the `AWS_VAULT` value, else the profile name from the environment, else `default`. Next to it are the region and the account id parsed from the cluster ARN.

Other variables the SDK honours and we leave alone: `AWS_CONFIG_FILE`, `AWS_SHARED_CREDENTIALS_FILE`, `AWS_ENDPOINT_URL` (used by our moto tests).

### Startup check

`Aws::connect` resolves the region and loads credentials once, before the terminal switches to the alternate screen. A profile that calls SSO or STS, or runs a `credential_process`, adds that time to startup. If the region or the credentials cannot be resolved, the app prints one fixed line to stderr and exits with code 2. Any other startup failure exits with code 1. The SDK's own error text is not printed, so nothing a credential source says can reach the terminal through us.

## Workspace

```
Cargo.toml                    workspace root, [workspace.lints], [workspace.dependencies], profiles
crates/
  lazy-ecs-core/              domain types and pure logic
    src/{arn,service,task,taskdef,container,logs,metrics,console_url,time,error}.rs
    tests/conformance/        cases recorded from the Python functions, replayed here
  lazy-ecs-aws/               the only crate that names aws_* types
    src/{config,ecs,ecs_convert,logs,metrics,actions,error}.rs
    tests/moto.rs             every public operation against a local moto server
src/                          the lazy-ecs binary
  main.rs  cli.rs  runtime.rs
  app.rs  screens.rs  ui.rs   module roots (`mod.rs` files are denied by `mod_module_files`)
  app/                        Model, Msg, Effect, Request, Response, Screen trait
  screens/                    one file per screen: state, key handling, draw, tests
  ui/                         shared widgets: menu, list page, text view, tabs, confirm, input, load, chrome, theme
tests/                        binary tests (--version, --help, startup errors)
```

Three crates for a small app needs a reason. Many agents wrote this code in parallel, and a crate boundary is the one layering rule the compiler enforces for free. `lazy-ecs-core` also builds and tests in a second or two because it has none of the AWS dependencies. umi-tools-rs uses the same root-binary-plus-`crates/*` shape.

### Layer rules

| Layer                              | May depend on                                 | Must not                                                        |
| ---------------------------------- | --------------------------------------------- | --------------------------------------------------------------- |
| `lazy-ecs-core`                    | `jiff`, `thiserror`                           | Do I/O, be async, name AWS or terminal types                    |
| `lazy-ecs-aws`                     | core, `aws-*`, `tokio`, `futures-util`        | Format anything for display, name ratatui types                 |
| `src/app`, `src/screens`, `src/ui` | core, `ratatui` (and its crossterm key types) | Name `lazy_ecs_aws`, spawn tasks, read the clock or environment |
| `src/runtime.rs`, `src/main.rs`    | everything                                    | Hold UI logic                                                   |

The first two rows are enforced by `Cargo.toml`. The third is enforced by `mise run layering`, a grep that fails if `lazy_ecs_aws` or `tokio` appears under `src/app`, `src/screens` or `src/ui`.

## The app loop

Elm style, with effects as data. Everything a test needs to drive is a plain function call.

```rust
pub enum Msg {
    Key(KeyEvent),
    Paste(String),                                   // a bracketed paste, never key presses
    Tick,
    Aws { origin: ScreenId, response: Response },
    Status(String),                                  // from the runtime, for the status line
}

pub enum Effect {
    Aws { origin: ScreenId, request: Request },
    StartTail { origin: ScreenId, generation: u64, target: LogTarget, filter: Option<String> },
    StopTail { origin: ScreenId },
    OpenUrl(String),
    Quit,
}

pub trait Screen {
    fn id(&self) -> ScreenId;
    fn title(&self) -> String;                       // breadcrumb segment
    fn hints(&self) -> Vec<Hint>;                    // footer key hints
    fn is_busy(&self) -> bool;                       // loading or tailing; drives the tick
    fn wants_text_input(&self) -> bool { false }     // true while a text input or a dialog has focus
    fn has_dialog(&self) -> bool { false }           // true while a confirm dialog is open
    fn on_enter(&mut self, ctx: &Context) -> Vec<Effect>;
    fn on_key(&mut self, key: KeyEvent, ctx: &Context) -> Outcome;
    fn on_response(&mut self, response: Response, ctx: &Context) -> Outcome;
    fn draw(&mut self, frame: &mut Frame, area: Rect, ctx: &Context);
}

pub struct Context {
    pub profile_label: String,                       // profile name, AWS_VAULT value, or "default"
    pub region: String,
    pub account_id: Option<String>,                  // set from the first cluster ARN
    pub time_zone: TimeZone,
}

pub struct Outcome { pub nav: Nav, pub effects: Vec<Effect>, pub status: Option<String> }
pub enum Nav { Stay, Push(Box<dyn Screen>) }
```

`Model` holds a stack of `Box<dyn Screen>`, the `Context`, a transient status line, a tick counter and whether the help overlay is open. A screen sets the status line by returning `status` in its `Outcome`, the runtime sets it with `Msg::Status` (a browser that would not open), and the next key press clears it. Screens get `&Context` on every call, which is how they learn the region for console URLs and the time zone for timestamps without reading either themselves. `update(&mut Model, Msg) -> Vec<Effect>` handles global keys (quit, back, help), routes everything else to the top screen, and routes AWS responses to the screen whose id matches `origin`. A response for a screen that was popped is dropped, except the result of a write action, which becomes the status line.

The screen stack uses trait objects so that adding a screen touches no shared file. A parent pushes `Box::new(HistoryScreen::new(id, cluster, service))` and nothing else needs to know the new type exists. That property let agents write the screens in parallel without merge conflicts.

`Request` and `Response` have one variant per `Aws` method, with the same name in both. `Response` has two more for live tail, `LogTail { generation, events }` and `LogTailEnded { generation, error }`, so a screen receives everything through `on_response`. The screen picks the generation number when it starts a tail and the runtime copies it into every message of that tail. A screen that restarts its tail with a new filter ignores messages that carry an old number, because aborting a task does not remove what it already queued. A screen makes its own id with `ScreenId::next()` and its parent passes one to the child's constructor.

`main.rs` refuses to start when stdout is not a terminal: one line on stderr and exit code 1, after the startup check so that a credential failure still exits with 2. `runtime.rs` owns the terminal and the tokio runtime (current-thread). It selects over the crossterm event stream, an mpsc channel of `Msg` from spawned effect tasks, and a tick interval that only runs while a screen reports it is loading or tailing. It draws once after each handled message. Live tail runs as a spawned task that the runtime aborts on `StopTail` or when its screen is popped.

`draw` takes `&mut self` only because ratatui's stateful widgets update scroll offsets during render. It changes nothing else.

### Screens

Every level uses one pattern: a list of the child resources followed by the actions for the current resource, with a shortcut key on each action.

| Screen                                                 | Shows                                                                               | Python equivalent                              |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------- | ---------------------------------------------- |
| Clusters                                               | cluster names                                                                       | `select_cluster`                               |
| Cluster                                                | services with health and counts, then "Open in AWS console"                         | `select_cluster_action` + `select_service`     |
| Service                                                | tasks, then events, metrics, history, console, force deployment                     | `select_service_action`                        |
| Task                                                   | details panel, then history, compare, console, stop, and five actions per container | `display_task_details` + `select_task_feature` |
| History                                                | tasks with status and details, Enter for failure details, `t` to open the task      | the `show_*` and `display_*` printers          |
| Events, Metrics, Compare, Env, Secrets, Ports, Volumes | scrollable read-only views                                                          | the `show_*` and `display_*` printers          |
| Logs                                                   | recent events, live tail, filter input                                              | `show_logs_live_tail`                          |

Keys: Ctrl-C quits from anywhere. The app handles `q` to quit, Esc or `b` to go back and `?` for help, unless the top screen reports `wants_text_input()`. A screen never pops itself. The runtime turns on bracketed paste, so pasted text arrives as one `Msg::Paste`. A terminal without bracketed paste, and every terminal on Windows, delivers a paste as key presses instead. `update` types it into a focused text input without its control characters and drops it everywhere else, a confirm dialog included. A key held with Control or Alt is dropped unless a text input has focus, so a chord never acts as its key. The runtime drops key release events. A key repeat event acts only where repeating is harmless: moving, scrolling and typing. A confirm dialog ignores it. The dialog starts on No and only Left or Right moves it to Yes, so text pasted as key presses cannot select Yes. Enter answers with the selected button, which leaves two cases: a paste that carries the escape sequence of an arrow key and then a carriage return, and a paste with a carriage return while Yes is already selected. A pasted line feed is Ctrl-J in raw mode and is dropped as a chord. Any key closes the help overlay, a chord included. The answer to a write action carries its target, and `Response::write_status()` builds the status line for it, on the screen and after the screen was left. A write result is added under a status that is still shown. The status line gives each message up to three rows, and older messages shrink first when the terminal is short. The `Menu` widget handles arrows or `j`/`k` to move, Enter to select and `/` to filter. `ListPage` handles `r` to reload.

## Domain types

One `Task` type replaces Python's `TaskInfo`, `TaskDetails` and `TaskHistoryDetails`, which are three views of the same `describe_tasks` payload. The AWS layer returns data. Labels, health, failure analysis and diffs are core functions over that data, so they are testable without any AWS type.

```rust
pub struct Cluster { pub arn: String, pub name: String }

pub struct Service {
    pub name: String,
    pub running: i32,
    pub desired: i32,
    pub pending: i32,
    pub task_definition_arn: Option<String>,
    pub events: Vec<ServiceEvent>,
}
pub struct ServiceEvent { pub id: String, pub created_at: Option<Timestamp>, pub message: String }

pub struct Task {
    pub arn: String,
    pub task_definition_arn: String,
    pub last_status: String,
    pub desired_status: String,
    pub stop_code: Option<String>,
    pub stopped_reason: Option<String>,
    pub created_at: Option<Timestamp>,
    pub started_at: Option<Timestamp>,
    pub stopped_at: Option<Timestamp>,
    pub containers: Vec<TaskContainer>,
}
pub struct TaskContainer {
    pub name: String,
    pub image: Option<String>,
    pub exit_code: Option<i32>,
    pub reason: Option<String>,
    pub health_status: Option<String>,
    pub last_status: Option<String>,
}

pub struct TaskDefinition {
    pub arn: String,
    pub family: String,
    pub revision: i32,
    pub cpu: Option<String>,
    pub memory: Option<String>,
    pub containers: Vec<ContainerDefinition>,
    pub volumes: Vec<Volume>,
}
pub struct ContainerDefinition {
    pub name: String,
    pub image: String,
    pub cpu: Option<i32>,
    pub memory: Option<i32>,
    pub memory_reservation: Option<i32>,
    pub environment: BTreeMap<String, String>,
    pub secrets: BTreeMap<String, String>,          // name -> valueFrom
    pub port_mappings: Vec<PortMapping>,
    pub mount_points: Vec<MountPoint>,
    pub command: Option<Vec<String>>,
    pub entry_point: Option<Vec<String>>,
    pub log_driver: Option<String>,
    pub log_options: BTreeMap<String, String>,
}

pub struct PortMapping {
    pub container_port: Option<i32>,
    pub host_port: Option<i32>,
    pub protocol: Option<String>,
    pub name: Option<String>,
    pub app_protocol: Option<String>,
    pub container_port_range: Option<String>,
}
pub struct MountPoint { pub source_volume: String, pub container_path: String, pub read_only: bool }
pub struct Volume { pub name: String, pub host_path: Option<String> }

pub struct LogTarget { pub group: String, pub group_arn: String, pub stream: String }
pub struct LogEvent { pub timestamp_ms: Option<i64>, pub message: String, pub event_id: Option<String> }

pub struct MetricPoint { pub at: Timestamp, pub average: Option<f64>, pub maximum: Option<f64>, pub minimum: Option<f64> }
pub struct ServiceMetrics { pub cpu: Vec<MetricPoint>, pub memory: Vec<MetricPoint> }

pub struct AuthOptions { pub profile: Option<String>, pub region: Option<String> }
```

`Timestamp` is `jiff::Timestamp`, re-exported from core together with `TimeZone` so the other crates do not depend on jiff directly. Maps are `BTreeMap` so iteration order is fixed and output is stable. `LogTarget` is built by a core function from a container's log configuration, the task ARN and the region.

The types above cross the boundary between the AWS layer and the screens, and only a contract change adds to them. A core module also exports the result types of its own functions, next to those functions: `task::{TaskListEntry, HistoryRow, HistorySummary, FailureAnalysis, KnownExit, Tone, FailureView, FailedContainer, TaskDetails, DetailContainer}`, `container::{SecretRow, SecretSource, VolumeMount}`, `logs::LogEventKey`, `metrics::MetricStatistics`, `taskdef::{TaskDefChange, KeyChange}`, `service::{ServiceHealth, ServiceLabel, EventCategory}`. The source is the reference for their fields.

## AWS layer API

These signatures are the contract between the AWS crate and the screens. `Request` and `Response` in `src/app` have one variant per method, and the runtime's executor is one `match` from `Request` to a call on `Aws`.

```rust
impl Aws {
    pub async fn connect(auth: &AuthOptions) -> Result<Self, AwsError>;
    pub fn profile_label(&self) -> &str;
    pub fn region(&self) -> &str;

    pub async fn clusters(&self) -> Result<Vec<Cluster>, AwsError>;
    pub async fn services(&self, cluster: &str) -> Result<Vec<Service>, AwsError>;
    pub async fn service(&self, cluster: &str, service: &str) -> Result<Option<Service>, AwsError>;
    pub async fn tasks(&self, cluster: &str, service: &str) -> Result<Vec<Task>, AwsError>;
    pub async fn task_history(&self, cluster: &str, service: &str, stopped_limit: usize) -> Result<Vec<Task>, AwsError>;
    pub async fn task_with_definition(&self, cluster: &str, task_arn: &str) -> Result<Option<(Task, TaskDefinition)>, AwsError>;
    pub async fn task_definition(&self, arn: &str) -> Result<TaskDefinition, AwsError>;
    pub async fn task_definition_revisions(&self, family: &str, limit: usize) -> Result<Vec<String>, AwsError>;
    pub async fn service_metrics(&self, cluster: &str, service: &str, hours: u32) -> Result<ServiceMetrics, AwsError>;

    pub async fn force_new_deployment(&self, cluster: &str, service: &str) -> Result<(), AwsError>;
    pub async fn stop_task(&self, cluster: &str, task_arn: &str, reason: &str) -> Result<(), AwsError>;

    pub async fn recent_logs(&self, target: &LogTarget, filter: Option<&str>, limit: usize) -> Result<Vec<LogEvent>, AwsError>;
    pub fn live_tail(&self, target: LogTarget, filter: Option<String>) -> impl Stream<Item = Result<Vec<LogEvent>, AwsError>> + Send + 'static;
    pub async fn log_groups(&self, prefix: &str) -> Result<Vec<String>, AwsError>;
}
```

`Aws` is `Clone` (the SDK clients are reference-counted), so the runtime clones it into each spawned task. The live tail stream owns everything it needs, because the runtime moves it into a task that outlives the call.

`AwsError` carries the operation name, a kind (`Credentials`, `ExpiredToken`, `AccessDenied`, `NotFound`, `Throttled`, `Network`, `Service`) and a message in the `Code: message` form Python shows today. Screens branch on the kind and print the message. The type and its kind enum are defined in `lazy-ecs-core`, because screens have to match on them and may not name the AWS crate. `lazy-ecs-aws` re-exports them and owns `error::from_sdk(operation, err)`, the one function that builds an `AwsError` from an SDK error. It is a free function because an inherent method would have to live in core.

Batch limits live here and nowhere else: `describe_services` takes 10 names, `describe_tasks` takes 100 ARNs. Batches run concurrently. A Describe response's `failures` must be read: `MISSING` means not found, anything else is an error. Lists use the SDK paginators. Retries stay at the SDK standard mode with 3 attempts.

## Dependencies

Versions were the latest on crates.io on 2026-12-02. `[workspace.dependencies]` pins them.

| Crate                                                   | Version             | Notes                                                                                                                                                                             |
| ------------------------------------------------------- | ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| aws-config                                              | 1.13                | `default-features = false`; `behavior-version-latest`, `default-https-client`, `rt-tokio`, `credentials-process`, `sso`                                                           |
| aws-sdk-ecs, aws-sdk-cloudwatchlogs, aws-sdk-cloudwatch | 1.162, 1.167, 1.146 | `default-features = false`; `default-https-client`, `rt-tokio`. The default `rustls` feature is the legacy hyper 0.14 stack and stays off.                                        |
| tokio                                                   | 1.54                | `rt`, `macros`, `time`, `sync`                                                                                                                                                    |
| futures-util                                            | 0.3                 | stream adapters, `try_join_all`                                                                                                                                                   |
| ratatui                                                 | 0.30                | `default-features = false`; `crossterm`, `layout-cache`, `unstable-rendered-line-info` (`Paragraph::line_count`, which the text view and the confirm dialog size themselves with) |
| unicode-segmentation                                    | 1                   | already in the tree through ratatui; the text view splits very long lines on grapheme boundaries                                                                                  |
| crossterm                                               | 0.29                | `event-stream`; must match the version ratatui re-exports                                                                                                                         |
| clap                                                    | 4.6                 | derive, `env`                                                                                                                                                                     |
| jiff                                                    | 1.1                 | timestamps and local time                                                                                                                                                         |
| thiserror, anyhow                                       | 2, 1                | thiserror in the library crates, anyhow in `main` only                                                                                                                            |
| open                                                    | 5.4                 | opens the console URL without a shell                                                                                                                                             |
| insta, aws-smithy-mocks, serde_json                     | dev                 | snapshots, SDK operation mocks, conformance case files                                                                                                                            |

TLS is rustls with aws-lc-rs and the operating system trust store (`rustls-native-certs`), which is the SDK default.

Left out on purpose: `aws-sdk-sts` (the account id is in every ECS ARN, so `GetCallerIdentity` and its IAM permission are not needed), `color-eyre`, `tui-input`, `tui-textarea`, `similar`, `chrono`, `rstest`, `assert_cmd`, `webbrowser`, and any tracing subscriber. Adding a dependency needs the owner's approval.

## Build profiles

```toml
[profile.release]
opt-level = "z"
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true

[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
debug = false
```

`rust-version` is 1.100, the current stable. A binary has no downstream crates to keep old compilers working for, so the minimum is whatever mise pins and CI needs no separate MSRV job.

## Lint and format policy

The Python project selected every ruff rule and listed its exceptions with a reason each. The Rust workspace does the same.

- rustc: `unsafe_code = "forbid"`; `future_incompatible`, `nonstandard_style`, `rust_2018_idioms`, `unused` as groups; plus `unreachable_pub`, `unused_qualifications`, `unused_lifetimes`, `single_use_lifetimes`, `trivial_casts`, `trivial_numeric_casts`, `missing_debug_implementations`, `redundant_lifetimes`, `unnameable_types`.
- clippy groups: `all`, `pedantic`, `nursery`, `cargo`.
- clippy restriction lints, picked one by one (the group as a whole contradicts itself): `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `unreachable`, `dbg_macro`, `print_stdout`, `print_stderr`, `use_debug`, `indexing_slicing`, `string_slice`, `arithmetic_side_effects`, `as_conversions`, `iter_over_hash_type`, `allow_attributes`, `allow_attributes_without_reason`, `mod_module_files`, `clone_on_ref_ptr`, `map_err_ignore`, `if_then_some_else_none`, `get_unwrap`, `exit`, `mem_forget`, `rest_pat_in_fully_bound_structs`, `same_name_method`, `tests_outside_test_module`, `unused_trait_names`, `unwrap_in_result`, `panic_in_result_fn`, `infinite_loop`, `let_underscore_must_use`, `string_add`, `try_err`, `verbose_file_reads`.
- `clippy.toml`: `too-many-lines-threshold = 60`, `cognitive-complexity-threshold = 15`, `too-many-arguments-threshold = 5`, `max-fn-params-bools = 1`, `max-struct-bools = 2`, and the `allow-*-in-tests` switches for unwrap, expect, panic and indexing.
- Suppression is `#[expect(lint, reason = "...")]` on the smallest item. `#[allow]` is itself denied.
- Every lint that is switched off in `Cargo.toml` has a comment that says why. Two are off: `clippy::multiple_crate_versions`, because the AWS SDK tree pins duplicates we cannot remove (cargo-deny still reports them), and `clippy::redundant_pub_crate`, because it contradicts `unreachable_pub` in a binary crate.

Three of these catch bugs this app is prone to. `arithmetic_side_effects` catches `area.width - 2` on a terminal one column wide, the classic ratatui crash. `string_slice` catches the Rust version of Python's `task_id[:8]`, which panics on a multi-byte boundary. `print_stdout` and `print_stderr` catch stray output that would corrupt the screen.

`rustfmt.toml` sets every stable option we have an opinion on: `edition`, `style_edition = "2024"`, `max_width = 100`, `use_field_init_shorthand`, `use_try_shorthand`, `newline_style = "Unix"`. `imports_granularity` and `group_imports` are still unstable in rustfmt 1.100, so they are not set. dprint keeps formatting Markdown, YAML, JSON and TOML.

## Testing

| Layer           | Technique                                                                                                                                                                                                                                                                                                                     |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| core            | Unit tests ported from pytest, one named Rust test per Python test. Conformance replay: JSON lines files hold what the original Python functions returned for a fixed input corpus; a Rust test replays them and reports "N compared, M differences". Mutation testing (`cargo mutants`) ran on the crate during the rewrite. |
| aws             | SDK-to-core conversions as plain unit tests built from SDK builders. Operations (pagination, batching, error mapping) with `aws-smithy-mocks`. The auth resolver as a pure function. `mise run integration` runs every public operation against a local moto server through `AWS_ENDPOINT_URL`.                               |
| screens and app | Feed `Msg` values, assert on state and returned effects. Render with `TestBackend` at 80x24 and at 20x5, snapshot with insta. The small size exists to catch layout arithmetic panics.                                                                                                                                        |
| binary          | `--version`, `--help`, and the no-region and no-credentials messages, run with a scrubbed environment.                                                                                                                                                                                                                        |
| manual          | Drive the real binary in a terminal against a local moto server, as CLAUDE.md describes. Write actions run only against moto.                                                                                                                                                                                                 |

The conformance corpus is the same idea as `tests/golden` in umi-tools-rs. The case files are a frozen record of what the Python app did; a case changed on purpose after 1.0.0 holds the new expected value. The scripts that recorded them went away with the Python code.

## Tooling and CI

`mise.toml` pins Rust 1.100.1 with rustfmt and clippy, plus cargo-nextest, cargo-deny, cargo-shear, cargo-insta, typos, sccache, hk, dprint, actionlint and zizmor. `sccache` is the compiler wrapper so that parallel worktrees share compiled dependencies.

| Task                   | Runs                                                                                                 |
| ---------------------- | ---------------------------------------------------------------------------------------------------- |
| `mise run fmt`         | `cargo fmt --all -- --check`, `dprint check`                                                         |
| `mise run lint`        | `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`, `mise run layering` |
| `mise run test`        | `cargo nextest run --workspace --locked`, including conformance replay                               |
| `mise run deny`        | `cargo deny --workspace --locked check`, `cargo shear`, `typos`                                      |
| `mise run size`        | release build, fail over budget, print the size                                                      |
| `mise run ci`          | all of the above                                                                                     |
| `mise run integration` | the `lazy-ecs-aws` tests against a local moto server                                                 |
| `mise run duplicates`  | jscpd with the umi-tools-rs settings                                                                 |
| `mise run coverage`    | `cargo llvm-cov nextest --workspace --locked`, LCOV output for Codecov                               |

hk runs format and typos checks before commit. Nothing slow goes in a hook.

CI runs `mise run ci` on Linux and macOS, `cargo check` on Windows, the moto integration tests and the duplicates check on Linux, actionlint and zizmor on the workflows, and coverage through cargo-llvm-cov to Codecov. Workflows use `permissions: contents: read`, a concurrency group and SHA-pinned actions.

Release is tag-triggered, modelled on umi-tools-rs. A test job gates a build matrix, each target uploads an archive and a checksum, and a release job creates the GitHub release with provenance attestations. Four jobs follow it. They publish the three crates to crates.io, binary wheels built with maturin to PyPI, a Docker image that holds the static musl binary and CA certificates on a scratch base, and the Homebrew formula in `vertti/homebrew-lazy-ecs`, which installs the release tarballs. A pull request that touches a release file runs the same workflow as a dry run and publishes nothing.

## Known quirks

Each row is behaviour that looks like a bug. It came from the Python app and the port kept it.

| Behaviour                                                                                                                                                                                                                                                                                                                                                           | Where                                                                                          |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `AWS_DEFAULT_PROFILE` wins over `AWS_PROFILE`                                                                                                                                                                                                                                                                                                                       | `resolve` in `crates/lazy-ecs-aws/src/config.rs`                                               |
| An explicit `--profile` ignores credentials in the environment                                                                                                                                                                                                                                                                                                      | `with_explicit_profile` in `crates/lazy-ecs-aws/src/config.rs`                                 |
| A profile or region variable that is set but empty is selected like any other value and fails startup; it never falls through to the next variable. An empty `--profile` or `--region` counts as not given                                                                                                                                                          | `resolve` in `crates/lazy-ecs-aws/src/config.rs`                                               |
| The image tag is whatever follows the last `:` of the image string, so a registry port with no tag is shown as the tag                                                                                                                                                                                                                                              | `image_tags` in `crates/lazy-ecs-core/src/task.rs`                                             |
| Event categories are checked in the order failure, deployment, scaling, and the first keyword match wins                                                                                                                                                                                                                                                            | `categorize_event` in `crates/lazy-ecs-core/src/service.rs`                                    |
| A service with `running == desired` and `pending > 0` is `PENDING`, not healthy                                                                                                                                                                                                                                                                                     | `ServiceHealth::from_counts` in `crates/lazy-ecs-core/src/service.rs`                          |
| A secret ARN with 8 or more colon-separated parts shows as `name-suffix`                                                                                                                                                                                                                                                                                            | `parse_secret_source` in `crates/lazy-ecs-core/src/container.rs`                               |
| Log group ranking weights (120/80/20 for cluster and container, 90/60/15 for service, 70/50/10 for family, +10 for `/ecs`) and the 20-page cap on listing groups                                                                                                                                                                                                    | `crates/lazy-ecs-core/src/logs.rs`, `LOG_GROUP_MAX_PAGES` in `crates/lazy-ecs-aws/src/logs.rs` |
| Log events de-duplicate on event id, falling back to timestamp plus message                                                                                                                                                                                                                                                                                         | `LogEvent::key` in `crates/lazy-ecs-core/src/logs.rs`                                          |
| With a log filter, one `FilterLogEvents` call reads a single page of at most `limit` events, oldest first, and does not follow the continuation token. The view shows the oldest matches, not the newest, and can be short or empty while more matches exist                                                                                                        | `fetch_recent` in `crates/lazy-ecs-aws/src/logs.rs`                                            |
| A container that exists in only one of two task definitions produces no diff line                                                                                                                                                                                                                                                                                   | `compare_task_definitions` in `crates/lazy-ecs-core/src/taskdef.rs`                            |
| In a task definition diff an absent `command` or `entryPoint` differs from an empty list                                                                                                                                                                                                                                                                            | `compare_launch_settings` in `crates/lazy-ecs-core/src/taskdef.rs`                             |
| When the short form of a container's port mappings (`host:container/protocol`) changes, the diff prints only that form, so a change to `name`, `appProtocol` or `containerPortRange` made at the same time is not shown                                                                                                                                             | `ports_lines` in `src/screens/compare.rs`                                                      |
| In a history row the analysis text of a running task is green and that of a task in transition is yellow. An out-of-memory, container-failed or stopped analysis is red. Any other analysis is red when its text contains "failed", in any case and including inside a container name, and yellow otherwise, so a task that completed without a stop code is yellow | `FailureAnalysis::tone` in `crates/lazy-ecs-core/src/task.rs`                                  |
| Revisions come from one `ListTaskDefinitions` call, so only the newest page (at most 100) is seen                                                                                                                                                                                                                                                                   | `fetch_task_definition_revisions` in `crates/lazy-ecs-aws/src/ecs.rs`                          |
