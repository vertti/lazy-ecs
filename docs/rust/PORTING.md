# Porting ledger

Two tables. The first maps every Python feature to the unit that ports it. The second lists every place the Rust app behaves differently on purpose, with the reason. The orchestrator owns this file and updates it when a unit merges. Implementing agents report in their PR description and do not edit it.

## Rule for differences

The Rust app may differ from the Python app only when one of these holds.

1. Matching Python would need code that exists only to imitate questionary or rich in a full-screen TUI.
2. ratatui has an established way to do the same job and the Python approach works against it.
3. Python has a bug, and reproducing it would mislead the user.

Anything else is a behaviour change and needs the repository owner's decision before it is built. An agent that thinks a fourth kind of difference is warranted stops and reports it.

## Feature inventory

Unit ids refer to [PLAN.md](PLAN.md). Status is `open`, `in progress` or `done`.

| ID  | Feature                                                                                                             | Python source                                  | Unit           | Status |
| --- | ------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- | -------------- | ------ |
| F01 | `--version`, `--help`, `--profile`                                                                                  | `__init__.py`                                  | A1             | open   |
| F02 | Startup error when credentials are missing                                                                          | `__init__.py`                                  | A1, B1         | open   |
| F03 | Cluster list, paginated API                                                                                         | `features/cluster`                             | A2, S1         | open   |
| F04 | Service list with health and running/desired counts                                                                 | `features/service/service.py`, `core/utils.py` | C2, A2, S1     | open   |
| F05 | Task list entry: desired-version marker, revision, family, short id, image tags, created time, brief failure reason | `features/task/task.py`                        | C3, A2, S2     | open   |
| F06 | Task details: ARN, definition, status, version, created, started, container table                                   | `features/task/task.py`, `features/task/ui.py` | C3, A2, S3     | open   |
| F07 | Back, exit, Esc, shortcut keys                                                                                      | `core/navigation.py`                           | B1             | open   |
| F08 | Loading indicator                                                                                                   | `core/utils.py`                                | B1             | open   |
| F09 | Open cluster, service or task in the AWS console                                                                    | `core/aws_console.py`, `ui.py`                 | C1, S1, S2, S3 | open   |
| F10 | Service events: newest first, 20 shown, categorised as deployment, scaling, failure or other                        | `features/service`                             | C2, S4         | open   |
| F11 | Service metrics: CPU and memory, current, average, peak and low over one hour                                       | `features/service/metrics.py`                  | C6, A4, S4     | open   |
| F12 | Force new deployment with confirmation                                                                              | `features/service/actions.py`, `ui.py`         | A4, S2         | open   |
| F13 | Task history: running plus up to 50 stopped, 10 shown, summary counts, failure analysis                             | `features/task/task.py`, `ui.py`               | C3, A2, S5     | open   |
| F14 | Failure analysis rules: exit codes 1, 137, 139, 143, OOM, stop codes                                                | `features/task/task.py`                        | C3             | open   |
| F15 | Task definition comparison: revision picker, structured diff                                                        | `features/task/comparison.py`, `ui.py`         | C4, A2, S6     | open   |
| F16 | Stop task with confirmation                                                                                         | `features/task`                                | A4, S3         | open   |
| F17 | Container environment variables, sorted                                                                             | `features/container`                           | C5, S7         | open   |
| F18 | Container secrets: name, source type, display name, never the value                                                 | `features/container/ui.py`                     | C5, S7         | open   |
| F19 | Container port mappings                                                                                             | `features/container`                           | C5, S7         | open   |
| F20 | Container volume mounts with host path                                                                              | `features/container`                           | C5, S7         | open   |
| F21 | Recent logs, 50 events                                                                                              | `features/container`                           | C6, A3, S8     | open   |
| F22 | Live tail with event de-duplication                                                                                 | `features/container`                           | C6, A3, S8     | open   |
| F23 | Log filter pattern, clear filter                                                                                    | `features/container/ui.py`                     | A3, S8         | open   |
| F24 | Log group discovery and ranking when a container has no awslogs configuration                                       | `features/container/container.py`              | C6, A3, S8     | open   |
| F25 | Lists longer than 30 items                                                                                          | `core/navigation.py`                           | B1             | open   |

## Intended differences

`Proposed` rows are part of this plan and take effect when the plan is approved. Rows added later carry the date and who decided.

| ID  | Python                                                                                                   | Rust                                                                                             | Rule | Reason                                                                                                                                            | State    |
| --- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| D01 | Prompts and printed output in the scrollback                                                             | Full-screen TUI on the alternate screen with a header, a breadcrumb and a key-hint footer        | 2    | The premise of the port.                                                                                                                          | Proposed |
| D02 | Lists over 30 items are split into pages of 25 with Next and Previous entries                            | One scrolling list with `/` to filter                                                            | 1    | Pages worked around questionary's fixed-height select. A ratatui list scrolls.                                                                    | Proposed |
| D03 | A cluster action menu (browse services, open console) sits between the cluster list and the service list | Selecting a cluster shows its services, with "Open in AWS console" as an action in the same list | 1    | Removes a screen that has one useful entry. Every level then uses the same children-then-actions list.                                            | Proposed |
| D04 | "Show task details" menu entry reprints the details                                                      | No such entry; the details panel is always visible on the task screen                            | 1    | Reprinting has no meaning when the screen is redrawn from state.                                                                                  | Proposed |
| D05 | Emoji status markers (✅ ⚠️ 🔴 🟡) and emoji in failure texts                                             | A narrow symbol plus colour for status; no emoji in failure texts                                | 2    | Terminals disagree on emoji cell width, which misaligns ratatui's cell grid. The project's own CLAUDE.md already calls the decorative ones noise. | Proposed |
| D06 | Task and failure views label times "UTC" but print local time (botocore returns `tzlocal` datetimes)     | Local time everywhere, labelled with the zone offset                                             | 3    | The label is wrong today. Log lines already use local time.                                                                                       | Proposed |
| D07 | Live tail calls STS `GetCallerIdentity` to build the log group ARN                                       | Account id parsed from the task ARN                                                              | 1    | One less API call, IAM permission and SDK crate.                                                                                                  | Proposed |
| D08 | Region comes from `AWS_DEFAULT_REGION` or the profile                                                    | `--region` and `AWS_REGION` are also honoured, ahead of `AWS_DEFAULT_REGION`                     | 2    | The Rust SDK reads `AWS_REGION` natively; ignoring it would take code. aws-vault sets both to the same value.                                     | Proposed |
| D09 | Welcome banner and "Goodbye" lines                                                                       | None                                                                                             | 1    | The alternate screen restores the user's terminal on exit; printed lines would be the only output left behind.                                    | Proposed |
| D10 | Log output grows without bound in the scrollback                                                         | The log view keeps the most recent 10,000 lines                                                  | 2    | The alternate screen has no scrollback, so the app holds the buffer and has to bound it.                                                          | Proposed |
| D11 | Live tail keys are `s` stop, `f` filter, `c` clear                                                       | Same keys, and Esc or `b` also stop, as on every other screen                                    | 2    | Consistent back key. Nothing is removed.                                                                                                          | Proposed |
| D12 | Retries use botocore adaptive mode with 2 attempts                                                       | SDK standard mode with 3 attempts                                                                | 1    | The SDK default. Adaptive mode adds client-side rate limiting that a single-user tool does not need.                                              | Proposed |
| D13 | Three typed dicts for one task payload                                                                   | One `Task` type                                                                                  | 1    | Removes duplicated parsing. Not visible to the user.                                                                                              | Proposed |
| D14 | No context display                                                                                       | Header shows profile, region and account id                                                      | 2    | A persistent header is normal for a full-screen tool, and it shows which account a write action will hit.                                         | Proposed |

## Python quirks kept as they are

Behaviour that looks odd but is preserved. A unit that finds another one adds it to its PR description.

| Quirk                                                                                                                                          | Where                                      |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| `AWS_DEFAULT_PROFILE` wins over `AWS_PROFILE`                                                                                                  | botocore `configprovider.py`               |
| An explicit `--profile` ignores credentials in the environment                                                                                 | botocore `credentials.py`                  |
| Image tag is whatever follows the last `:` of the image string, so a registry port with no tag is shown as the tag                             | `_create_task_info`                        |
| Event categories are checked in the order failure, deployment, scaling, and the first keyword match wins                                       | `_categorize_event`                        |
| A service with `running == desired` and `pending > 0` is `PENDING`, not healthy                                                                | `determine_service_status`                 |
| A secret ARN with 8 or more colon-separated parts shows as `name-suffix`                                                                       | `_parse_secret_source`                     |
| Log group ranking weights (120/80/20 for cluster and container, 90/60/15 for service, 70/50/10 for family, +10 for `/ecs`) and the 20-page cap | `_score_log_group_name`, `list_log_groups` |
| Log events de-duplicate on event id, falling back to timestamp plus message                                                                    | `LogEvent.key`                             |
