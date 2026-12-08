# lazy-ecs

[![PyPI version](https://img.shields.io/pypi/v/lazy-ecs)](https://pypi.org/project/lazy-ecs/)
[![License](https://img.shields.io/pypi/l/lazy-ecs)](https://github.com/vertti/lazy-ecs/blob/main/LICENSE)

A full-screen terminal app for browsing Amazon ECS. It is a single binary written in Rust.

## Why I built this

When running services in ECS, I constantly needed to check:

- What exactly is running where?
- Is my service healthy?
- What parameters or environment variables got applied?
- What do the latest logs show - did the container start as expected?

The AWS ECS web console is confusing to navigate, with multiple clicks through different screens just to get basic information. The AWS CLI is powerful but verbose and requires memorizing complex commands.

**lazy-ecs** is a terminal app that lets you drill down from clusters to services to tasks to containers with just the keyboard. It beats the AWS CLI in usability for ECS exploration and debugging.

## Table of contents

- [Features](#features)
- [Key bindings](#key-bindings)
- [Installation](#installation)
- [AWS authentication](#aws-authentication)
- [Coming from the Python version](#coming-from-the-python-version)
- [Roadmap](#roadmap)
- [Development](#development)

## Features

You move down one level at a time: clusters, services, tasks, containers. Each screen shows a list of the items below it, followed by the actions for the current item. A header shows the profile, region and account. A footer shows the keys that work on the current screen. When they do not all fit, `?` lists the rest.

The text blocks below are the screen snapshots that the tests check, at 80 columns.

### Browse

- Clusters: the clusters in your account and region.
- Services: each service with a status symbol and its running/desired task count. `✓` is healthy, `▲` is scaling, `●` has pending tasks, `✗` has more running tasks than desired.
- Tasks: each task with its definition revision, short id, image tags, creation time and, unless it is running, its status. `✓` marks tasks on the desired task definition, `✗` marks the others.
- Task details: ARN, definition, status, version, times and a line per container with CPU, memory and image.
- Open in AWS console: from a cluster, service or task, open the matching console page in your browser.

```text
  Services (4)
> ✓ web-api (3/3)
  ▲ worker (1/2)
  ✗ cron (5/3)
  ● batch (2/2)

  Actions
  [o] Open in AWS console
```

```text
  Tasks (2)
> ✓ v7 web-api (abc123de) - v1.4 - 22:05:09
  ✗ v6 web-api (fed987cb) - unknown - 22:05:09

  Actions
  [e] Show service events
  [m] Show metrics
  [h] Show task history and failures
  [o] Open in AWS console
  [f] Force new deployment
```

### Debug

- Service events: the 20 most recent events, newest first, labelled as deployment, scaling, failure or other.
- Metrics: CPU and memory utilization of a service over the last hour, with current, average, peak and low values.
- Task history: running tasks and up to 50 stopped ones, all shown, newest first by stop time, with a summary. Open it from the service screen (also when the service has no tasks) or from a task. Enter on a row opens the failure details: the analysis, the ECS stop code and stop reason, and the failed containers. `t` opens the task itself, with its containers and their logs. The analysis recognizes exit codes such as 137 (SIGKILL, shown as out of memory only when the container's reason says so). A stop by the scheduler, a user or a spot interruption is reported as such even when containers exited as a result, and failed health checks are named.
- Task definition comparison: pick another revision of the task's family and see what changed: added and removed containers, images, CPU and memory, environment variables, secret references (names only), ports, commands, entry points and volume mounts.

```text
Metrics for service 'web-api' (last hour):
CPU:    Current:  45.5%  |  Avg:  40.2%  |  Peak:  78.0%  |  Low:  30.0%
Memory: Current:  62.3%  |  Avg:  56.1%  |  Peak:  85.0%  |  Low:  50.0%
```

```text
Stopped task history fetch is capped at 50 tasks.
    Status         Task ID      Revision Created     Status Details
> ✓ RUNNING        running-task v6       01/15 12:00 Task is currently running
  ✗ STOPPED        failed-task  v5       01/15 11:30 Container 'web-api' killed
  ✗ STOPPED        scheduler-ta v5       01/15 10:00 Task stopped by service sch
  ✗ STOPPED        undated-task v5       Unknown     Task manually stopped by us

Summary: 1 running, 3 stopped/failed
```

```text
Comparing: web:v5 → v4
Found 6 changes:

Task CPU changed:
   - 256
   + 512
Image changed for 'web':
   - nginx:1.0
   + nginx:2.0
Environment variable added (web):
   + DEBUG=true
Secret reference changed (web):
   API_KEY: ARN updated
Port mappings changed (web):
   - containerPort=8080 protocol=tcp
   + containerPort=3000 hostPort=80 protocol=tcp
Command changed (web):
   + node server.js
```

### Containers

- Environment variables, sorted by name.
- Secrets: name and source (Parameter Store or Secrets Manager). lazy-ecs never fetches or shows the values.
- Port mappings.
- Volume mounts.
- Logs: the last 50 events, then a live tail. Press `f` to filter with a CloudWatch filter pattern and `c` to clear it. A filter shows the newest matching events. The search stops after 20 pages and does not reach events logged before 2024, because CloudWatch searches newest first only from that year on. When a container has no `awslogs` configuration, lazy-ecs lists the log groups it found and ranks them by how well they match the cluster and container names.

```text
Tailing logs (following)
Last 3 log entries for container 'web':
Log group: /ecs/web
Log stream: ecs/web/abc123
Active filter: -healthcheck
[12:34:56] Server starting
[12:34:57] Listening on 8080
[12:34:58] GET /health  200
```

### Actions

Two actions change anything. Both ask for confirmation, and the dialog names the target, the account and the region. The dialog starts on No. To confirm, move to Yes with `←` or `→` and press `Enter`. No letter key means yes.

- Force new deployment: on a service screen, key `f`.
- Stop task: on a task screen, key `s`.

The result names the service or task and shows above the footer, also when you have left the screen. The screen reloads after a success.

```text
  Tasks (2)
> ✓ v7 web-api (abc123de) - v1.4 - 22:05:09
  ✗ v6 web-api (fed987cb) - unknown - 22:05:09

  Actions
  [e] Show service events
  [m] Show metrics
  [h] Show task history and failures
  [o] Open┌ Confirm ─────────────────────────────────────────────────┐
  [f] Forc│Force new deployment                                      │
          │Target:  web-api in cluster production                    │
          │Account: 123456789012                                     │
          │Region:  eu-west-1                                        │
          │                                                          │
          │[ Yes ]  [ No ]                                           │
          │Choose with ← →, then press Enter                         │
          └──────────────────────────────────────────────────────────┘
```

## Key bindings

Keys that work on every screen:

| Key                        | Action                                      |
| -------------------------- | ------------------------------------------- |
| `↑` `↓` or `j` `k`         | Move or scroll                              |
| `PgUp` `PgDn` `Home` `End` | Move by a page, or to the first or last row |
| `Esc` or `b`               | Go back                                     |
| `?`                        | Show help. Any key closes it                |
| `q`                        | Quit                                        |
| `Ctrl-C`                   | Quit, also while typing in a filter         |

Keys on lists (clusters, services, tasks, task history, revisions):

| Key     | Action                                                                                                      |
| ------- | ----------------------------------------------------------------------------------------------------------- |
| `Enter` | Open the selected row                                                                                       |
| `/`     | Filter the list. `Esc` clears the filter while you type it. After `Enter` keeps the filter, `Esc` goes back |

Reload:

| Key | Action                                                                                                                                                                                                                                                 |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `r` | Reload lists and the views loaded from AWS: service events, metrics and a task definition diff. Does nothing on fixed views: task details, failure details, environment, secrets, ports and volumes. On the logs screen it only retries a failed fetch |

While a filter, a text field or a confirmation dialog has focus, `q`, `b`, `?` and `Esc` go to it instead of the screen. The footer then shows only the keys of that filter or text field.

Pasted text is typed only into a filter or a text field, without line breaks. Anywhere else a paste does nothing, so it cannot press keys. This needs a terminal that supports bracketed paste. A terminal that does not, and every terminal on Windows, delivers a paste as key presses. Such a paste can open a confirmation dialog, but its text cannot move the dialog from No to Yes, because that takes an arrow key. Two cases are left. A paste that carries the escape sequence of an arrow key and then a line break confirms. So does a paste with a line break after you moved to Yes yourself. A key held with `Ctrl` or `Alt` does nothing outside a text field, except that `Ctrl-C` quits and any key closes the help.

Action keys, shown in brackets in the lists:

| Screen              | Key        | Action                                           |
| ------------------- | ---------- | ------------------------------------------------ |
| Cluster             | `o`        | Open in AWS console                              |
| Service             | `e`        | Show service events                              |
| Service             | `m`        | Show metrics                                     |
| Service             | `h`        | Show task history and failures                   |
| Service             | `o`        | Open in AWS console                              |
| Service             | `f`        | Force new deployment                             |
| Task history        | `t`        | Open the task of the selected row                |
| Task                | `d`        | Show task details as scrollable text             |
| Task                | `h`        | Show task history and failures                   |
| Task                | `c`        | Compare task definitions                         |
| Task                | `o`        | Open in AWS console                              |
| Task                | `s`        | Stop task                                        |
| Logs                | `f`        | Filter by CloudWatch pattern                     |
| Logs                | `c`        | Clear the filter                                 |
| Confirmation dialog | `←` `→`    | Move between Yes and No. The dialog starts on No |
| Confirmation dialog | `Enter`    | Answer with the selected button                  |
| Confirmation dialog | `n`, `Esc` | No                                               |

## Installation

The first Rust release is 1.0.0. Earlier versions are the Python app.

### Homebrew

```bash
brew tap vertti/lazy-ecs
brew install lazy-ecs
```

### pipx or uv

The PyPI package ships the binary.

```bash
pipx install lazy-ecs
# or
uv tool install lazy-ecs
```

### Cargo

```bash
cargo install lazy-ecs --locked
```

### Prebuilt archives

The [GitHub releases page](https://github.com/vertti/lazy-ecs/releases) has archives for:

- macOS arm64
- Linux x86_64 (static musl)
- Linux aarch64 (static musl)
- macOS x86_64 and Windows x86_64, built on a best-effort basis

### Docker

The app needs a terminal, so run the container with `-it`.

```bash
# With aws-vault
aws-vault exec your-profile -- docker run -it --rm \
  -e AWS_ACCESS_KEY_ID -e AWS_SECRET_ACCESS_KEY -e AWS_SESSION_TOKEN -e AWS_REGION \
  vertti/lazy-ecs

# With long-lived IAM credentials
docker run -it --rm \
  -e AWS_ACCESS_KEY_ID -e AWS_SECRET_ACCESS_KEY -e AWS_REGION \
  vertti/lazy-ecs
```

### From source

```bash
git clone https://github.com/vertti/lazy-ecs.git
cd lazy-ecs
cargo build --release --locked
target/release/lazy-ecs
```

## AWS authentication

```text
A fast terminal UI for browsing and managing Amazon ECS

Usage: lazy-ecs [OPTIONS]

Options:
      --profile <NAME>   AWS profile to use for authentication
      --region <REGION>  AWS region (overrides AWS_REGION and AWS_DEFAULT_REGION)
  -h, --help             Print help
  -V, --version          Print version
```

lazy-ecs uses the standard AWS SDK credential chain: environment keys, the shared config and credentials files, web identity, container credentials and the instance metadata service. Profiles with `role_arn`, `credential_process` and SSO work. lazy-ecs checks that the credentials can be loaded before the screen opens. The SDK resolves them again for the first request and refreshes them when the provider supports it.

### Profile

lazy-ecs picks the profile in this order:

1. `--profile NAME`. The credentials come from that profile only. Credentials in the environment are ignored.
2. `AWS_DEFAULT_PROFILE`
3. `AWS_PROFILE`
4. The profile named `default`.

A profile variable that is set but empty is an error. It does not fall through to the next one.

### Region

lazy-ecs picks the region in this order:

1. `--region REGION`
2. `AWS_REGION`
3. `AWS_DEFAULT_REGION`
4. The region in the selected profile.
5. The EC2 instance metadata service (IMDS).

When no region resolves, lazy-ecs prints a message that names the flag and both variables, and exits with code 2. It also exits with code 2 when the credentials cannot be loaded.

### aws-vault

```bash
aws-vault exec your-profile -- lazy-ecs
```

aws-vault puts temporary credentials and the region in the environment. The header shows the value of `AWS_VAULT` as the profile name. Those credentials expire. When they do, lazy-ecs shows: "Your AWS credentials have expired. Start lazy-ecs again with fresh credentials. Under aws-vault, `exec --server` keeps them refreshed." Start lazy-ecs again with fresh credentials.

If you use `credential_process = aws-vault export --format=json your-profile` in `~/.aws/config`, run `lazy-ecs --profile your-profile` instead.

## Coming from the Python version

The Rust app does the same jobs as the Python app. The interface changed from prompts printed into your scrollback to one full-screen app. Lists no longer have pages: they scroll and filter with `/`. The cluster action menu is gone, because selecting a cluster shows its services directly. Status uses a symbol and colour instead of emoji. `--region` and `AWS_REGION` are new.

[The porting ledger as of the 1.0.0 release](https://github.com/vertti/lazy-ecs/blob/v1.0.0/docs/rust/PORTING.md#intended-differences) lists every intended difference with its reason.

## Roadmap

Not built yet:

- Health check configuration: show health check settings and current status
- Export container environment to a `.env` file
- Export task definitions as JSON or YAML
- Download logs to a file
- Load balancer health: target group health and routing
- Resource usage against limits, with right-sizing hints
- Service update: image tag and environment variables
- Security groups
- Auto-scaling configuration
- Task placement details
- Port forwarding to container ports
- Service deployment history with rollback
- Sparklines for the metrics view
- Auto-refresh of service and task lists
- Compare resources across clusters
- A `--debug` flag that writes SDK tracing to a file

## Development

Tools come from [mise](https://mise.jdx.dev/):

```bash
mise install
```

| Command                | What it does                                                              |
| ---------------------- | ------------------------------------------------------------------------- |
| `mise run ci`          | Format check, lint, tests, supply chain checks and the release size check |
| `mise run fmt`         | Check Rust and Markdown formatting                                        |
| `mise run lint`        | Clippy with warnings denied, plus the layering check                      |
| `mise run test`        | Run the tests with cargo nextest                                          |
| `mise run integration` | Run the AWS-layer tests against a local moto server                       |
| `mise run deny`        | cargo-deny, cargo-shear and spelling                                      |
| `mise run size`        | Release build, print the binary size, fail over the budget                |
| `mise run duplicates`  | Reject duplicated Rust blocks                                             |
| `mise run coverage`    | Write coverage to `target/lcov.info`                                      |

The release binary is 4.99 MB on macOS arm64.

See [CLAUDE.md](CLAUDE.md) for the code layout and the working rules, and [docs/rust/ARCHITECTURE.md](docs/rust/ARCHITECTURE.md) for the design.
