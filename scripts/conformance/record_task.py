#!/usr/bin/env python3
from __future__ import annotations

import re
from contextlib import nullcontext
from datetime import UTC, datetime
from typing import Any
from unittest.mock import Mock, patch

from _common import call_case, write_cases

from lazy_ecs.features.task import ui as task_ui
from lazy_ecs.features.task.task import (
    TaskService,
    _create_task_info,
    _get_brief_exit_reason,
    _get_brief_failure_reason,
    _get_brief_stop_reason,
)

# Times are recorded only in the history ordering cases, as UTC ISO strings. Everywhere else
# created_at is absent, because Python formats it in the machine's zone (D06); the Rust unit
# tests cover formatting with fixed zones.

TASK_ARN = "arn:aws:ecs:us-east-1:123456789012:task/cluster/abc123def456abc"
TASK_DEF_ARN = "arn:aws:ecs:us-east-1:123456789012:task-definition/web:5"
OOM = "OutOfMemoryError: Container killed due to memory usage"


def container(**fields: Any) -> dict[str, Any]:
    base = {"name": "web", "image": "nginx:latest", "lastStatus": "STOPPED", **fields}
    return {key: value for key, value in base.items() if value is not ABSENT}


def task(**fields: Any) -> dict[str, Any]:
    base: dict[str, Any] = {
        "taskArn": TASK_ARN,
        "taskDefinitionArn": TASK_DEF_ARN,
        "lastStatus": "STOPPED",
        "desiredStatus": "STOPPED",
        "containers": [container(exitCode=137)],
    }
    base.update(fields)
    return {key: value for key, value in base.items() if value is not ABSENT}


ABSENT = object()


def with_containers(*containers: dict[str, Any]) -> dict[str, Any]:
    return task(containers=list(containers))


# Each entry varies one field of the base task.
TASKS: list[dict[str, Any]] = [
    task(),
    task(lastStatus="RUNNING"),
    task(lastStatus="PENDING"),
    task(lastStatus=""),
    task(lastStatus="running"),
    task(containers=[]),
    task(containers=ABSENT),
    with_containers(container()),
    with_containers(container(exitCode=0)),
    task(containers=[container(exitCode=0)], stopCode="UserInitiated"),
    with_containers(container(exitCode=1, reason="App crashed")),
    with_containers(container(exitCode=1, reason=None)),
    with_containers(container(exitCode=1, reason="")),
    with_containers(container(exitCode=137, reason=OOM)),
    with_containers(container(exitCode=137, reason="Task killed")),
    with_containers(container(exitCode=137, reason="")),
    with_containers(container(exitCode=137, reason="outofmemoryerror in lowercase")),
    with_containers(container(exitCode=1, reason=OOM)),
    with_containers(container(exitCode=139)),
    with_containers(container(exitCode=143)),
    with_containers(container(exitCode=42, reason="Unknown error")),
    with_containers(container(exitCode=42)),
    with_containers(container(exitCode=-1, reason="negative")),
    with_containers(container(exitCode=255)),
    with_containers(container(name="failed-job", exitCode=143)),
    with_containers(container(name="ünïcode-コンテナ", exitCode=139)),
    with_containers(container(name="ok", exitCode=0), container(name="bad", exitCode=1)),
    with_containers(container(name="first", exitCode=1), container(name="second", exitCode=137)),
    with_containers(container(name="no-code"), container(name="bad", exitCode=143)),
    with_containers(container(name="run", exitCode=1, lastStatus="RUNNING"), container(name="x", exitCode=None)),
    task(containers=[container(exitCode=0)], stopCode="TaskFailedToStart"),
    task(containers=[], stopCode="TaskFailedToStart"),
    task(containers=[], stopCode="TaskFailedToStart", stoppedReason="CannotPullContainerError: image not found"),
    task(containers=[], stopCode="TaskFailedToStart", stoppedReason="ResourcesNotAvailable: insufficient memory"),
    task(containers=[], stopCode="TaskFailedToStart", stoppedReason="Some other reason"),
    task(containers=[], stopCode="TaskFailedToStart", stoppedReason="cannotpullcontainererror in lowercase"),
    task(containers=[], stopCode="TaskFailedToStart", stoppedReason="CannotPullContainerError ResourcesNotAvailable"),
    task(containers=[], stopCode="TaskFailedToStart", stoppedReason=""),
    task(containers=[], stopCode="ServiceSchedulerInitiated", stoppedReason="Service scaling"),
    task(containers=[], stopCode="ServiceSchedulerInitiated"),
    task(containers=[], stopCode="SpotInterruption", stoppedReason="EC2 spot instance reclaimed"),
    task(containers=[], stopCode="UserInitiated", stoppedReason="Stopped by admin"),
    task(containers=[], stopCode="UserInitiated"),
    task(containers=[], stopCode="EssentialContainerExited", stoppedReason="Essential container in task exited"),
    task(containers=[], stopCode="EssentialContainerExited"),
    task(containers=[], stopCode="SomeOtherCode", stoppedReason="reason with failed inside"),
    task(containers=[], stopCode="ÉCODE"),
    task(containers=[], stopCode="", stoppedReason="only a reason"),
    task(containers=[], stopCode="", stoppedReason=""),
    task(containers=[], stopCode=None, stoppedReason=None),
    task(containers=[], stopCode=None, stoppedReason="Essential container in task exited"),
    task(containers=[], stopCode="UserInitiated", stoppedReason=None),
    task(lastStatus="RUNNING", containers=[container(exitCode=1)], stopCode="UserInitiated"),
    task(containers=[container(exitCode=1)], stopCode="EssentialContainerExited", stoppedReason="Essential container in task exited"),
    task(taskArn="arn:aws:ecs:us-east-1:123456789012:task/cluster/short"),
    task(taskArn="arn:aws:ecs:us-east-1:123456789012:task/cluster/タスクタスクタスクタスク"),
    task(taskArn="just-an-id"),
    task(taskDefinitionArn="web:12"),
    task(taskDefinitionArn="arn:aws:ecs:us-east-1:123456789012:task-definition/web"),
    task(taskDefinitionArn="arn:aws:ecs:us-east-1:123456789012:task-definition/ファミリー:7"),
]

IMAGE_TASKS: list[dict[str, Any]] = [
    task(containers=[container(image="nginx:latest")]),
    task(containers=[container(image="nginx")]),
    task(containers=[container(image="")]),
    task(containers=[container(image="nginx:")]),
    task(containers=[container(image=ABSENT)]),
    task(containers=[container(image="registry.example.com:5000/app")]),
    task(containers=[container(image="registry.example.com:5000/app:v1.2.3")]),
    task(containers=[container(image="a:b:c")]),
    task(containers=[container(image="repo/app@sha256:0123abcd")]),
    task(containers=[container(image="123.dkr.ecr.us-east-1.amazonaws.com/app:release-ü")]),
    task(containers=[container(image="nginx:1.25"), container(name="side", image="envoy:v1")]),
    task(containers=[container(image="nginx"), container(name="side", image="envoy:v1")]),
    task(containers=[container(image="nginx:1.25"), container(name="side", image="envoy")]),
    task(containers=[container(image="nginx"), container(name="side", image="envoy")]),
    task(containers=[container(image="same:1"), container(name="side", image="same:1")]),
    task(containers=[]),
    task(containers=[container(image="nginx:latest", exitCode=137)], lastStatus="RUNNING"),
]

DETAIL_TASKS: list[dict[str, Any]] = [
    task(lastStatus="RUNNING"),
    task(lastStatus=""),
    task(taskArn="just-an-id"),
    task(taskDefinitionArn="web:12"),
    task(taskDefinitionArn="arn:aws:ecs:us-east-1:123456789012:task-definition/web"),
    task(taskDefinitionArn="arn:aws:ecs:us-east-1:123456789012:task-definition/ファミリー:7"),
]

DESIRED = [None, TASK_DEF_ARN, "arn:aws:ecs:us-east-1:123456789012:task-definition/web:6", ""]

DEFINITIONS: list[dict[str, Any]] = [
    {"containerDefinitions": [{"name": "web", "image": "nginx:latest", "cpu": 256, "memory": 512}]},
    {"containerDefinitions": [{"name": "web", "image": "nginx:latest"}]},
    {"containerDefinitions": [{"name": "web", "image": "nginx:latest", "memoryReservation": 128}]},
    {"containerDefinitions": [{"name": "web", "image": "nginx:latest", "cpu": 0, "memory": 0, "memoryReservation": 0}]},
    {"containerDefinitions": [{"name": "web", "image": "nginx:latest", "cpu": 128, "memory": 256, "memoryReservation": 64}]},
    {
        "containerDefinitions": [
            {"name": "web", "image": "nginx:latest", "cpu": 256},
            {"name": "ünï", "image": "repo/app@sha256:ab", "memory": 1024},
        ]
    },
]


def strip_emoji(text: str) -> str:
    symbol, rest = text.split(" ", 1)
    assert not symbol.isascii(), text
    return rest


def parse(raw: dict[str, Any]) -> Any:
    return TaskService._parse_task_history(raw)  # type: ignore[arg-type]


def to_datetime(text: str | None) -> datetime | None:
    if text is None:
        return None
    return datetime.fromisoformat(text).astimezone(UTC)


def with_times(raw: dict[str, Any]) -> dict[str, Any]:
    return {**raw, "createdAt": to_datetime(raw["createdAt"])} if "createdAt" in raw else raw


def create_task_info(raw: dict[str, Any], desired_task_def_arn: str | None) -> dict[str, Any]:
    info = _create_task_info(raw, desired_task_def_arn)
    assert info["created_at"] is None
    return {
        "name": strip_emoji(info["name"]),
        "value": info["value"],
        "task_def_arn": info["task_def_arn"],
        "is_desired": info["is_desired"],
        "revision": info["revision"],
        "images": info["images"],
        "failure_reason": info["failure_reason"],
    }


def get_task_failure_analysis(raw: dict[str, Any]) -> str:
    return strip_emoji(TaskService(Mock()).get_task_failure_analysis(parse(raw)))


def analyze_container_failure(
    name: str, exit_code: int, reason: str | None, stop_code: str | None, stopped_reason: str | None
) -> str:
    return strip_emoji(TaskService._analyze_container_failure(name, exit_code, reason, stop_code, stopped_reason))


def analyze_task_failure(stop_code: str | None, stopped_reason: str | None) -> str:
    return strip_emoji(TaskService._analyze_task_failure(stop_code, stopped_reason))


def format_task_row(raw: dict[str, Any]) -> dict[str, str]:
    row = task_ui.TaskUI(TaskService(Mock()))._format_task_row(parse(raw))
    status, task_id, revision, created, markup = row
    assert created == "Unknown"
    match = re.fullmatch(r"\[(green|red|yellow)\](.*)\[/\1\]", markup, re.DOTALL)
    assert match, markup
    return {
        "status": strip_emoji(status),
        "task_id": task_id,
        "revision": revision,
        "tone": match.group(1),
        "text": strip_emoji(match.group(2)),
    }


def captured_prints(call: Any) -> list[str]:
    console = Mock()
    with patch.object(task_ui, "console", console):
        call()
    return [str(c.args[0]) for c in console.print.call_args_list if c.args]


def display_task_history(raws: list[dict[str, Any]]) -> dict[str, Any]:
    history = [parse(with_times(raw)) for raw in raws]
    service = Mock()
    service.get_task_history.return_value = history
    ui = task_ui.TaskUI(service)
    order: list[str] = []

    def row(_self: object, entry: Any) -> tuple[str, str, str, str, str]:
        order.append(entry["task_arn"])
        return ("", "", "", "", "")

    with patch.object(task_ui.TaskUI, "_format_task_row", row), patch.object(task_ui, "show_spinner", nullcontext):
        prints = captured_prints(lambda: ui.display_task_history("cluster", "service"))
    showing = next(re.fullmatch(r"Showing (\d+) of (\d+) fetched tasks\.", p) for p in prints if p.startswith("Showing"))
    summary = next(re.fullmatch(r"\nSummary: (\d+) running, (\d+) stopped/failed", p) for p in prints if "Summary" in p)
    assert showing and summary
    return {
        "order": order,
        "showing": int(showing.group(1)),
        "fetched": int(showing.group(2)),
        "running": int(summary.group(1)),
        "stopped": int(summary.group(2)),
    }


def display_failure_analysis(raw: dict[str, Any]) -> dict[str, Any]:
    history = parse(raw)
    prints = captured_prints(lambda: task_ui.TaskUI(TaskService(Mock())).display_failure_analysis(history))
    head = re.fullmatch(r"Task: (.*) \(v(.*)\)", prints[2])
    assert head and prints[3].startswith("\n")
    failed: list[dict[str, Any]] = []
    for line in prints[4:]:
        match = re.fullmatch(r"  • (.*): exit code (-?\d+)", line)
        if match:
            failed.append({"name": match.group(1), "exit_code": int(match.group(2)), "reason": None})
        elif line.startswith("    Reason: "):
            failed[-1]["reason"] = line.removeprefix("    Reason: ")
    return {
        "task_id": head.group(1),
        "revision": head.group(2),
        "analysis": strip_emoji(prints[3].removeprefix("\n")),
        "failed_containers": failed,
    }


def get_task_details(raw: dict[str, Any], definition: dict[str, Any], desired_task_def_arn: str | None) -> Any:
    client = Mock()
    client.describe_tasks.return_value = {"tasks": [raw]}
    client.describe_task_definition.return_value = {"taskDefinition": definition}
    details = TaskService(client).get_task_details("cluster", raw["taskArn"], desired_task_def_arn)
    assert details is not None
    assert details["created_at"] is None
    assert details["started_at"] is None
    return {key: value for key, value in details.items() if key not in ("created_at", "started_at")}


def history_task(arn: str, created: str | None, status: str = "STOPPED") -> dict[str, Any]:
    raw = task(taskArn=f"arn:aws:ecs:us-east-1:123456789012:task/cluster/{arn}", lastStatus=status, containers=[])
    return raw if created is None else {**raw, "createdAt": created}


def stamp(minute: int, second: int = 0) -> str:
    return f"2024-01-15T10:{minute:02d}:{second:02d}Z"


HISTORIES: list[list[dict[str, Any]]] = [
    [history_task("only", stamp(1))],
    [history_task("old", stamp(1)), history_task("new", stamp(5)), history_task("mid", stamp(3))],
    [history_task("a", stamp(5)), history_task("b", stamp(5)), history_task("c", stamp(5))],
    [history_task("x", None), history_task("y", None), history_task("z", None, "RUNNING")],
    [history_task(f"t{i:02d}", stamp(i)) for i in range(10)],
    [history_task(f"t{i:02d}", stamp(i)) for i in range(11)],
    [history_task(f"t{i:02d}", stamp((i * 7) % 60), "RUNNING" if i % 3 == 0 else "STOPPED") for i in range(25)],
    [history_task(f"s{i}", stamp(2)) for i in range(12)],
    [history_task("r1", stamp(1), "RUNNING"), history_task("r2", stamp(2), "RUNNING")],
    [history_task("p1", stamp(1), "PENDING"), history_task("s1", stamp(2), "STOPPED")],
    [history_task("sec1", stamp(1, 1)), history_task("sec2", stamp(1, 2)), history_task("sec0", stamp(1, 0))],
    [history_task("run", stamp(9), "RUNNING")] + [history_task(f"gone{i}", stamp(i)) for i in range(11)],
]


def main() -> None:
    cases: list[dict[str, Any]] = []
    cases.extend(call_case(_get_brief_exit_reason, code) for code in [1, 137, 139, 143, 0, 2, 42, -1, 255, 128])
    stop_codes = [
        None,
        "",
        "TaskFailedToStart",
        "ServiceSchedulerInitiated",
        "SpotInterruption",
        "UserInitiated",
        "SomeOtherCode",
        "EssentialContainerExited",
        "ÉCODE",
        "İstanbul",
        "taskfailedtostart",
    ]
    cases.extend(call_case(_get_brief_stop_reason, code) for code in stop_codes)
    cases.extend(call_case(_get_brief_failure_reason, raw) for raw in TASKS)
    cases.extend(call_case(create_task_info, raw, None) for raw in TASKS + IMAGE_TASKS)
    cases.extend(call_case(create_task_info, TASKS[0], desired) for desired in DESIRED)
    cases.extend(call_case(get_task_failure_analysis, raw) for raw in TASKS)
    cases.extend(call_case(format_task_row, raw) for raw in TASKS)
    cases.extend(call_case(display_failure_analysis, raw) for raw in TASKS)

    container_names = ["web", "failed-worker", "ünï"]
    container_reasons = [None, "", "App crashed", OOM, "Out of memory failed"]
    cases.extend(call_case(analyze_container_failure, "web", code, "Task killed", None, None) for code in [1, 137, 139, 143, 2, 0, -9])
    cases.extend(call_case(analyze_container_failure, "web", 137, reason, None, None) for reason in container_reasons)
    cases.extend(call_case(analyze_container_failure, "web", 42, reason, None, None) for reason in container_reasons)
    cases.extend(call_case(analyze_container_failure, name, 137, OOM, None, None) for name in container_names)
    cases.extend(call_case(analyze_container_failure, name, 143, None, None, None) for name in container_names)

    reasons = [None, "", "CannotPullContainerError: image not found", "ResourcesNotAvailable: no cpu", "other", "x failed y"]
    cases.extend(call_case(analyze_task_failure, "TaskFailedToStart", reason) for reason in reasons)
    cases.extend(call_case(analyze_task_failure, code, "some reason") for code in stop_codes)
    cases.extend(call_case(analyze_task_failure, code, None) for code in stop_codes)
    cases.extend(call_case(analyze_task_failure, "SomeOtherCode", reason) for reason in reasons)
    cases.extend(call_case(analyze_task_failure, None, reason) for reason in reasons)

    for definition in DEFINITIONS:
        cases.append(call_case(get_task_details, TASKS[0], definition, TASK_DEF_ARN))
    cases.extend(call_case(get_task_details, TASKS[0], DEFINITIONS[0], desired) for desired in DESIRED)
    cases.extend(call_case(get_task_details, raw, DEFINITIONS[0], None) for raw in DETAIL_TASKS)

    cases.extend(call_case(display_task_history, history) for history in HISTORIES)

    path = write_cases("task", cases)
    print(f"{path.name}: {len(cases)} cases")


if __name__ == "__main__":
    main()
