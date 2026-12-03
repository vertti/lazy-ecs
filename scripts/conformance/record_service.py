#!/usr/bin/env python3
from __future__ import annotations

from datetime import UTC, datetime, timedelta

from _common import call_case, write_cases

from lazy_ecs.core.utils import determine_service_status as py_determine_service_status
from lazy_ecs.features.service.service import ServiceService, _categorize_event, _create_service_info

# Naive datetimes: datetime.min is naive, so a None time only sorts against naive ones.
EPOCH = datetime(1970, 1, 1)


def determine_service_status(running: int, desired: int, pending: int) -> str:
    # D05: the emoji is dropped; the screen picks a symbol from the status.
    return py_determine_service_status(running, desired, pending)[1]


def create_service_info(name: str, running: int, desired: int, pending: int) -> dict[str, object]:
    info = _create_service_info(
        {"serviceName": name, "runningCount": running, "desiredCount": desired, "pendingCount": pending}  # type: ignore[typeddict-item]
    )
    # D05: "name" is the emoji-decorated label string; the remaining keys are the parts Rust returns.
    return {key: value for key, value in info.items() if key != "name"}


class _StubClient:
    def __init__(self, events: list[dict[str, object]]) -> None:
        self.events = events

    def describe_services(self, **_kwargs: object) -> dict[str, object]:
        return {"services": [{"events": self.events}]}


def sort_events(events: list[list[object]]) -> list[object]:
    # Events are [id, seconds since the epoch or None]; the result is the ids in the order get_service_events returns.
    raw = [
        {"id": event_id, "createdAt": None if seconds is None else EPOCH + timedelta(seconds=seconds), "message": ""}  # type: ignore[arg-type]
        for event_id, seconds in events
    ]
    result = ServiceService(_StubClient(raw)).get_service_events("c", "s")  # type: ignore[arg-type]
    return [event["id"] for event in result]


def sort_events_aware(events: list[list[object]]) -> list[object]:
    # D15: botocore returns timezone-aware times, so a missing time raises TypeError here; Rust sorts it last.
    raw = [
        {
            "id": event_id,
            "createdAt": None if seconds is None else EPOCH.replace(tzinfo=UTC) + timedelta(seconds=seconds),  # type: ignore[arg-type]
            "message": "",
        }
        for event_id, seconds in events
    ]
    result = ServiceService(_StubClient(raw)).get_service_events("c", "s")  # type: ignore[arg-type]
    return [event["id"] for event in result]


COUNTS = [
    (3, 3, 0),
    (1, 3, 2),
    (5, 3, 0),
    (3, 3, 1),
    (0, 0, 0),
    (0, 0, 2),
    (2, 3, 0),
    (4, 3, 2),
    (1, 3, 0),
    (-1, 0, 0),
    (0, -1, 0),
    (3, 3, -1),
    (2147483647, 2147483647, 0),
    (-2147483648, 2147483647, 0),
]

MESSAGES = [
    "has started a deployment",
    "task definition updated",
    "service web-api has started deployment",
    "deployment completed successfully",
    "stopped 2 running tasks",
    "has started 3 tasks",
    "registered 1 targets in target-group",
    "deregistered 1 targets in target-group",
    "has reached a steady state with 3 running tasks",
    "desired count changed from 2 to 4",
    "capacity provider scaling",
    "service is scaling up",
    "task failed to start",
    "service is unhealthy",
    "unable to place task",
    "deployment failed due to error",
    "task stopped unexpectedly with error",
    "ELB health check configuration has been changed",
    "service discovery configuration changed",
    "random message that doesn't fit categories",
    "task definition family revision changed",
    "",
    "   ",
    "FAILED",
    "Deployment",
    "SCALE",
    "Desired Count",
    "desired  count",
    "steady-state",
    "scaling failed",
    "started scaling",
    "errors",
    "redeploy",
    "unstarted",
    "TARGETS",
    "İstanbul started",
    "ǅ error",
    "ΑΣ scale",
    "ΣΑΣ unable",
    "ß capacity",
    "ŞERROR",
    "名前 deploy",
    "エラー",
]

EVENT_LISTS = [
    [],
    [["only", 5]],
    [["only-none", None]],
    [["older", 10], ["newer", 12], ["middle", 11]],
    [["a", 1], ["b", 2], ["c", 3]],
    [["c", 3], ["b", 2], ["a", 1]],
    [["tie-1", 5], ["tie-2", 5], ["tie-3", 5]],
    [["none-1", None], ["dated", 5], ["none-2", None]],
    [["none", None], ["old", -100], ["zero", 0], ["new", 100]],
    [["x", None], ["y", None], ["z", None]],
    [["t1", 7], ["n1", None], ["t2", 7], ["n2", None], ["hi", 9]],
]


def main() -> None:
    cases = [call_case(determine_service_status, *counts) for counts in COUNTS]
    cases.extend(call_case(create_service_info, "web-api", *counts) for counts in COUNTS)
    cases.extend(call_case(create_service_info, name, 2, 3, 1) for name in ["", "サービス", "a (1/2)"])
    cases.extend(call_case(_categorize_event, message) for message in MESSAGES)
    cases.extend(call_case(sort_events, events) for events in EVENT_LISTS)

    cases.append(call_case(sort_events_aware, [["missing", None], ["dated", 5]]))
    cases.append(call_case(sort_events_aware, [["dated", 5], ["dated-2", 6]]))

    path = write_cases("service", cases)
    print(f"{path.name}: {len(cases)} cases")


if __name__ == "__main__":
    main()
