#!/usr/bin/env python3
from __future__ import annotations

from _common import call_case, write_cases

from lazy_ecs.core.context import ContainerContext
from lazy_ecs.core.utils import (
    extract_name_from_arn,
    extract_task_def_family,
    extract_task_def_revision,
    extract_task_id,
)

ARNS = [
    "arn:aws:ecs:us-east-1:123456789012:cluster/production",
    "arn:aws:ecs:us-east-1:123456789012:service/production/web-api",
    "arn:aws:ecs:us-east-1:123456789012:task/production/abc123def456",
    "arn:aws:ecs:us-east-1:123456789012:task/production/abc",
    "arn:aws:ecs:us-east-1:123456789012:task/production/12345678",
    "arn:aws:ecs:us-east-1:123456789012:task/production/123456789",
    "arn:aws:ecs:us-east-1:123456789012:task/abc123def456",
    "arn:aws:ecs:us-east-1:123456789012:task/production/",
    "arn:aws:ecs:us-east-1:123456789012:task/クラスター/タスクタスクタスクタスク",
    "arn:aws:ecs:us-east-1:123456789012:task/c/ééééééééééé",
    "arn:aws:ecs:us-east-1:123456789012:task/c/😀😀😀😀😀😀😀😀😀😀",
    "arn:aws-cn:ecs:cn-north-1:123456789012:task/production/abc123def456",
    "arn:aws-us-gov:ecs:us-gov-west-1:123456789012:task/production/abc123def456",
    "just-a-name",
    "",
    "/",
    "/leading",
    "a//b",
    "a/b/c/d",
]
TASK_DEF_ARNS = [
    "arn:aws:ecs:us-east-1:123456789012:task-definition/web-api:12",
    "arn:aws:ecs:us-east-1:123456789012:task-definition/web-api",
    "arn:aws:ecs:us-east-1:123456789012:task-definition/web-api:",
    "arn:aws:ecs:us-east-1:123456789012:task-definition/:7",
    "web-api:3",
    "web-api",
    ":",
    "a:b:c",
    "a/b:c:d",
    "ファミリー:5",
    "",
    "/",
]


LENGTH_ARNS = [
    "arn:aws:ecs:us-east-1:123456789012:task/production/abc123def456",
    "arn:aws:ecs:us-east-1:123456789012:task/クラスター/タスクタスクタスクタスク",
    "arn:aws:ecs:us-east-1:123456789012:task/c/😀😀😀😀😀😀😀😀😀😀",
    "just-a-name",
    "",
]
LENGTHS = [0, 1, 8, 12, 100]


def _context(task_arn: str) -> ContainerContext:
    return ContainerContext(
        cluster_name="c",
        service_name="s",
        task_arn=task_arn,
        container_name="c",
        task_definition={},  # type: ignore[typeddict-item]
        container_definition={},  # type: ignore[typeddict-item]
    )


def task_id(task_arn: str) -> str:
    return _context(task_arn).task_id


def short_task_id(task_arn: str) -> str:
    return _context(task_arn).short_task_id


def main() -> None:
    cases = [call_case(extract_name_from_arn, arn) for arn in ARNS]
    cases.extend(call_case(extract_task_id, arn, length) for arn in LENGTH_ARNS for length in LENGTHS)
    cases.extend(call_case(task_id, arn) for arn in ARNS)
    cases.extend(call_case(short_task_id, arn) for arn in ARNS)
    cases.extend(call_case(extract_task_def_family, arn) for arn in TASK_DEF_ARNS)
    cases.extend(call_case(extract_task_def_revision, arn) for arn in TASK_DEF_ARNS)
    path = write_cases("arn", cases)
    print(f"{path.name}: {len(cases)} cases")


if __name__ == "__main__":
    main()
