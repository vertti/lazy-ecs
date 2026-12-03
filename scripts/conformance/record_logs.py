#!/usr/bin/env python3
from __future__ import annotations

from unittest.mock import Mock

from _common import call_case, write_cases

from lazy_ecs.features.container.container import (
    ContainerService,
    _score_log_group_name,
    _tokenize_match_terms,
)
from lazy_ecs.features.container.models import LogEvent

TOKENIZE_INPUTS = [
    "",
    "production-web",
    "/ECS/Prod_web-1",
    "  spaced out  ",
    "---",
    "a1b2",
    "ファミリー",
    "web-ファ-api",
    "Straße",
    "İstanbul",
    "/ecs/a//b",
]

BASE_NAME = "/ecs/production-web"
BASE = {"cluster": "production", "container": "web", "service": None, "family": None}
SCORE_NAMES = [
    BASE_NAME,
    "/ECS/Production-Web",
    "/ecs/production-web-backup",
    "/ecs/staging-api",
    "/aws/lambda/function",
    "ecs/production-web",
    "/ecs",
    "/ecsfoo",
    "production-web",
    "web",
    "",
    "/ecs/ファ-production",
]
CLUSTERS = ["\x1cproduction\x1f", "\x1d \x1e", "", "  ", "PRODUCTION", "production-web", "prod", "ファ", "/web", "a-b"]
CONTAINERS = ["", "  ", "WEB", "production-web", "web-backup", "ファ"]
SERVICES = [None, "", " ", "web", "API", "production-web", "staging-api"]
FAMILIES = [None, "", " ", "web", "payments", "production-web", "staging-api"]

RANK_BASE_GROUPS = [
    "/ecs/staging-api",
    "/aws/lambda/function",
    "/ecs/production-worker",
    "/ecs/production-web",
]
RANK_SCENARIOS = [
    ("rank_base", RANK_BASE_GROUPS, "production", "web", None, None),
    (
        "service_and_family",
        ["/ecs/production-web", "/ecs/production-api", "/ecs/generic", "/ecs/payments-worker"],
        "production",
        "worker",
        "api",
        "payments",
    ),
    ("empty_lookup", ["/ecs/default", "/aws/lambda/function"], "", "", None, None),
    (
        "exact_suffix",
        ["/ecs/production-web-backup", "/ecs/production-web"],
        "production-web",
        "container",
        None,
        None,
    ),
    (
        "top_ten",
        [
            *(f"/ecs/production-web-{n}" for n in range(1, 6)),
            *(f"/ecs/production-api-{n}" for n in range(1, 5)),
            *(f"/ecs/generic-{n}" for n in range(1, 4)),
        ],
        "production",
        "web",
        None,
        None,
    ),
    (
        "tie_sorted_by_name",
        ["/ecs/b-web", "/ecs/a-web", "/ecs/c-web", "/ecs/B-web"],
        "",
        "web",
        None,
        None,
    ),
    (
        "twelve_tied",
        [f"/ecs/svc-{n:02d}" for n in (12, 3, 11, 1, 10, 2, 9, 4, 8, 5, 7, 6)],
        "",
        "svc",
        None,
        None,
    ),
    (
        "control_char_strip",
        ["/ecs/a-production", "/ecs/z/production"],
        "\x1cproduction\x1f",
        "",
        None,
        None,
    ),
    ("nothing_scores", ["/aws/lambda/function", "/other"], "production", "web", None, None),
    ("no_groups", [], "production", "web", None, None),
]

EVENTS = [
    (1_700_000_000_000, "hello", "event-1"),
    (1_700_000_000_000, "hello", None),
    (1_700_000_000_000, "hello", ""),
    (None, "hello", None),
    (None, "hello", ""),
    (0, "hello", None),
    (-5, "hello", None),
    (1_700_000_000_123, "", None),
    (1_700_000_000_000, "ファ \n tail", None),
    (None, "", "event-2"),
]


def tokenize_match_terms(value: str) -> list[str]:
    return sorted(_tokenize_match_terms(value))


def score_log_group_name(name: str, cluster: str, container: str, service: str | None, family: str | None) -> int:
    return _score_log_group_name(name, cluster, container, service, family)


def rank_log_groups(
    names: list[str], cluster: str, container: str, service: str | None, family: str | None
) -> list[str]:
    logs_client = Mock()
    logs_client.describe_log_groups.return_value = {"logGroups": [{"logGroupName": n} for n in names]}
    return ContainerService(Mock(), Mock(), logs_client=logs_client).list_log_groups(
        cluster, container, service_name=service, task_family=family
    )


def log_event_key(timestamp: int | None, message: str, event_id: str | None) -> object:
    key = LogEvent(timestamp, message, event_id).key
    return list(key) if isinstance(key, tuple) else key


def format_without_clock(timestamp: int | None, message: str, event_id: str | None) -> str:
    # Events with a clock print local time (D06); only the clockless branch is recorded.
    return LogEvent(timestamp, message, event_id).format()


def main() -> None:
    cases = [call_case(tokenize_match_terms, value) for value in TOKENIZE_INPUTS]

    base = [BASE["cluster"], BASE["container"], BASE["service"], BASE["family"]]
    cases.extend(call_case(score_log_group_name, name, *base) for name in SCORE_NAMES)
    cases.extend(call_case(score_log_group_name, BASE_NAME, cluster, *base[1:]) for cluster in CLUSTERS)
    cases.extend(call_case(score_log_group_name, BASE_NAME, base[0], container, *base[2:]) for container in CONTAINERS)
    cases.extend(call_case(score_log_group_name, BASE_NAME, *base[:2], service, base[3]) for service in SERVICES)
    cases.extend(call_case(score_log_group_name, BASE_NAME, *base[:3], family) for family in FAMILIES)
    cases.append(call_case(score_log_group_name, "/ecs/payments-worker", "production", "worker", "api", "payments"))

    cases.extend(
        call_case(rank_log_groups, names, cluster, container, service, family)
        for _, names, cluster, container, service, family in RANK_SCENARIOS
    )

    cases.extend(call_case(log_event_key, *event) for event in EVENTS)
    cases.extend(call_case(format_without_clock, *event) for event in EVENTS if not event[0])

    path = write_cases("logs", cases)
    print(f"{path.name}: {len(cases)} cases")


if __name__ == "__main__":
    main()
