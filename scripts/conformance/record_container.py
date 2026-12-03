#!/usr/bin/env python3
from __future__ import annotations

from typing import Any
from unittest.mock import Mock

from _common import call_case, write_cases

from lazy_ecs.core.context import ContainerContext
from lazy_ecs.features.container import ui
from lazy_ecs.features.container.container import ContainerService, build_log_group_arn, build_log_stream_name

TASK_ARN = "arn:aws:ecs:us-east-1:123456789012:task/production/abc123def456"
SECRETS_MANAGER_ARN = "arn:aws:secretsmanager:us-east-1:123456789012:secret:db-password"
PARAMETER_ARN = "arn:aws:ssm:us-east-1:123456789012:parameter/app/db"


def container(name: str = "web", **fields: Any) -> dict[str, Any]:
    return {"name": name, "image": f"{name}:latest", **fields}


def task_def(*containers: dict[str, Any], **fields: Any) -> dict[str, Any]:
    return {"family": "app", "revision": 1, "containerDefinitions": list(containers), **fields}


def awslogs(**options: str) -> dict[str, Any]:
    return {"logDriver": "awslogs", "options": options}


def env(*pairs: tuple[str, str]) -> list[dict[str, str]]:
    return [{"name": k, "value": v} for k, v in pairs]


def secrets(*pairs: tuple[str, str]) -> list[dict[str, str]]:
    return [{"name": k, "valueFrom": v} for k, v in pairs]


def _service(task_definition: dict[str, Any], task_arn: str) -> ContainerService:
    task_service = Mock()
    task_service.get_task_and_definition.return_value = ({"taskArn": task_arn}, task_definition)
    return ContainerService(Mock(), task_service)


def _context(container_def: dict[str, Any], task_definition: dict[str, Any] | None = None) -> ContainerContext:
    return ContainerContext(
        cluster_name="c",
        service_name="s",
        task_arn=TASK_ARN,
        container_name=container_def["name"],
        task_definition=task_definition or task_def(container_def),  # type: ignore[arg-type]
        container_definition=container_def,  # type: ignore[arg-type]
    )


def get_container_definition(task_definition: dict[str, Any], name: str) -> str | None:
    found = ContainerService(Mock(), Mock()).get_container_definition(task_definition, name)  # type: ignore[arg-type]
    return found["image"] if found else None


# D07: the account id comes from the task ARN, so the group ARN is built here from the same ARN
# field the Rust function reads. Python's get_log_config returns only the group and the stream.
def log_target(container_def: dict[str, Any], task_arn: str, region: str) -> dict[str, str] | None:
    config = _service(task_def(container_def), task_arn).get_log_config("c", task_arn, container_def["name"])
    if config is None:
        return None
    account = task_arn.split(":")[4]
    return {
        "group": config["log_group"],
        "group_arn": build_log_group_arn(region, account, config["log_group"]),
        "stream": config["log_stream"],
    }


def get_environment_variables(container_def: dict[str, Any]) -> list[list[str]]:
    variables = ContainerService(Mock(), Mock()).get_environment_variables(_context(container_def))
    return [list(item) for item in sorted(variables.items())]


def get_secrets(container_def: dict[str, Any]) -> list[list[str]]:
    found = ContainerService(Mock(), Mock()).get_secrets(_context(container_def))
    return [[name, *ui._parse_secret_source(value_from)] for name, value_from in sorted(found.items())]


def get_port_mappings(container_def: dict[str, Any]) -> list[dict[str, Any]]:
    return ContainerService(Mock(), Mock()).get_port_mappings(_context(container_def))


# The screen prints "N/A" for a missing host path and for an empty one (`host_path or "N/A"`), so
# both are recorded as null.
def get_volume_mounts(task_definition: dict[str, Any], container_def: dict[str, Any]) -> list[dict[str, Any]]:
    mounts = ContainerService(Mock(), Mock()).get_volume_mounts(_context(container_def, task_definition))
    return [{**mount, "host_path": mount["host_path"] or None} for mount in mounts]


def _parse_secret_source(value_from: str) -> list[str]:
    return list(ui._parse_secret_source(value_from))


PORT = {"containerPort": 8080, "hostPort": 80, "protocol": "tcp"}
MOUNT = {"sourceVolume": "data", "containerPath": "/data", "readOnly": False}
LOGGED = container(logConfiguration=awslogs(**{"awslogs-group": "/ecs/app"}))


def with_log(**fields: Any) -> dict[str, Any]:
    return container(logConfiguration=fields)


LOG_CONTAINERS = [
    LOGGED,
    container(),
    with_log(logDriver="awslogs", options={"awslogs-group": "/ecs/app", "awslogs-stream-prefix": "app"}),
    with_log(logDriver="awslogs", options={"awslogs-group": "/ecs/app", "awslogs-stream-prefix": ""}),
    with_log(logDriver="awslogs", options={"awslogs-group": "/ecs/app", "awslogs-region": "eu-west-1"}),
    with_log(logDriver="awslogs", options={"awslogs-group": "/ecs/アプリ", "awslogs-stream-prefix": "ログ"}),
    with_log(logDriver="awslogs", options={}),
    with_log(logDriver="awslogs", options=None),
    with_log(logDriver="awslogs"),
    with_log(logDriver="awslogs", options={"awslogs-group": ""}),
    with_log(logDriver="awslogs", options={"awslogs-stream-prefix": "app"}),
    with_log(logDriver="splunk", options={"awslogs-group": "/ecs/app"}),
    with_log(logDriver="AWSLOGS", options={"awslogs-group": "/ecs/app"}),
    with_log(options={"awslogs-group": "/ecs/app"}),
    container("worker", logConfiguration=awslogs(**{"awslogs-group": "/ecs/app"})),
    container("ワーカー", logConfiguration=awslogs(**{"awslogs-group": "/ecs/app"})),
]
TASK_ARNS = [
    "arn:aws:ecs:us-east-1:123456789012:task/production/abc123def456",
    "arn:aws:ecs:us-east-1:123456789012:task/abc123def456",
    "arn:aws:ecs:us-east-1:123456789012:task/production/タスク",
    "arn:aws-cn:ecs:cn-north-1:123456789012:task/production/abc123def456",
]
REGIONS = ["us-east-1", "eu-west-1", "cn-north-1", ""]

ENV_CONTAINERS = [
    container(),
    container(environment=[]),
    container(environment=env(("ZED", "1"), ("ALPHA", "2"), ("Mid", "3"))),
    container(environment=env(("a", "1"), ("B", "2"), ("_c", "3"), ("É", "4"), ("z", "5"))),
    container(environment=env(("EMPTY", ""), ("URL", "https://x/?a=b&c=d"), ("MULTI", "a\nb"))),
    container(environment=env(("DUP", "first"), ("OTHER", "x"), ("DUP", "second"))),
    container(environment=env(("日本語", "値"), ("emoji", "😀"))),
]

SECRET_CONTAINERS = [
    container(),
    container(secrets=[]),
    container(secrets=secrets(("SECRET_KEY", SECRETS_MANAGER_ARN), ("PARAM_KEY", PARAMETER_ARN), ("PLAIN", "x"))),
    container(secrets=secrets(("Z", "z"), ("A", "a"), ("M", PARAMETER_ARN))),
]

SECRET_VALUES = [
    "arn:aws:secretsmanager:us-east-1:123:secret:test",
    SECRETS_MANAGER_ARN,
    f"{SECRETS_MANAGER_ARN}:json-key::",
    f"{SECRETS_MANAGER_ARN}:json-key:AWSCURRENT:",
    f"{SECRETS_MANAGER_ARN}:json-key:AWSCURRENT:version-id",
    "arn:aws:secretsmanager:us-east-1:123:secret",
    "arn:aws:secretsmanager:us-east-1:123:secret:",
    "arn:aws:secretsmanager:us-east-1:123:secret:name:",
    "secretsmanager",
    "my-secretsmanager-thing",
    "arn:aws:ssm:us-east-1:123:parameter/test",
    "arn:aws:ssm:us-east-1:123:parameter/a/b/c",
    "arn:aws:ssm:us-east-1:123:parameter/",
    "arn:aws:ssm:us-east-1:123:parameter/x:parameter/y",
    "arn:aws:ssm:us-east-1:123:document/test",
    "arn:aws:ssm:us-east-1:123:other",
    "ssm",
    "/app/parameter-name",
    "my-parameter",
    "plain-value",
    "arn:aws:s3:::bucket/key",
    "SECRETSMANAGER",
    "",
    "シークレット",
    "arn:aws:secretsmanager:us-east-1:123:secret:シークレット-AbCdEf",
]

PORT_CONTAINERS = [
    container(),
    container(portMappings=[]),
    container(portMappings=[PORT]),
    container(portMappings=[PORT, {"containerPort": 53, "hostPort": 53, "protocol": "udp"}, {"containerPort": 443}]),
    container(portMappings=[{"containerPort": 8080}]),
    container(portMappings=[{"containerPort": 8080, "hostPort": 0, "protocol": "tcp"}]),
    container(portMappings=[{"hostPort": 80}]),
    container(portMappings=[{"protocol": "udp"}]),
    container(portMappings=[{}]),
    container(portMappings=[{**PORT, "name": "http"}]),
    container(portMappings=[{**PORT, "appProtocol": "http2"}]),
    container(portMappings=[{"containerPortRange": "8000-8010", "protocol": "tcp"}]),
    container(portMappings=[{**PORT, "name": "http", "appProtocol": "grpc", "containerPortRange": "80-90"}]),
    container(portMappings=[{"containerPort": 9000}, PORT]),
]

MOUNT_RO = {**MOUNT, "readOnly": True}
MOUNT_UNSET = {"sourceVolume": "data", "containerPath": "/data"}
VOLUMES = [{"name": "data", "host": {"sourcePath": "/host/data"}}, {"name": "cache", "host": {}}, {"name": "scratch"}]
MOUNT_CASES: list[tuple[dict[str, Any], dict[str, Any]]] = [
    (task_def(container()), container()),
    (task_def(container(mountPoints=[]), volumes=VOLUMES), container(mountPoints=[])),
    (task_def(container(mountPoints=[MOUNT]), volumes=VOLUMES), container(mountPoints=[MOUNT])),
    (task_def(container(mountPoints=[MOUNT])), container(mountPoints=[MOUNT])),
    (task_def(container(mountPoints=[MOUNT_RO]), volumes=VOLUMES), container(mountPoints=[MOUNT_RO])),
    (task_def(container(mountPoints=[MOUNT_UNSET]), volumes=VOLUMES), container(mountPoints=[MOUNT_UNSET])),
    (
        task_def(container(mountPoints=[{**MOUNT, "sourceVolume": "cache"}]), volumes=VOLUMES),
        container(mountPoints=[{**MOUNT, "sourceVolume": "cache"}]),
    ),
    (
        task_def(container(mountPoints=[{**MOUNT, "sourceVolume": "scratch"}]), volumes=VOLUMES),
        container(mountPoints=[{**MOUNT, "sourceVolume": "scratch"}]),
    ),
    (
        task_def(container(mountPoints=[{**MOUNT, "sourceVolume": "missing"}]), volumes=VOLUMES),
        container(mountPoints=[{**MOUNT, "sourceVolume": "missing"}]),
    ),
    (
        task_def(container(mountPoints=[MOUNT]), volumes=[{"name": "data", "host": {"sourcePath": ""}}]),
        container(mountPoints=[MOUNT]),
    ),
    (
        task_def(
            container(mountPoints=[MOUNT]),
            volumes=[{"name": "data", "host": {"sourcePath": "/first"}}, {"name": "data", "host": {"sourcePath": "/second"}}],
        ),
        container(mountPoints=[MOUNT]),
    ),
    (
        task_def(
            container(mountPoints=[{**MOUNT_RO, "sourceVolume": "cache", "containerPath": "/c"}, MOUNT, MOUNT_RO]),
            volumes=VOLUMES,
        ),
        container(mountPoints=[{**MOUNT_RO, "sourceVolume": "cache", "containerPath": "/c"}, MOUNT, MOUNT_RO]),
    ),
    (
        task_def(
            container(mountPoints=[{"sourceVolume": "データ", "containerPath": "/データ"}]),
            volumes=[{"name": "データ", "host": {"sourcePath": "/ホスト"}}],
        ),
        container(mountPoints=[{"sourceVolume": "データ", "containerPath": "/データ"}]),
    ),
]

LOOKUP_DEFINITIONS = [
    task_def(container("web"), container("worker")),
    task_def(container("web")),
    task_def(),
    task_def(container("web", image="first"), container("web", image="second")),
    task_def(container("ウェブ"), container("web")),
]
LOOKUP_NAMES = ["web", "worker", "missing", "", "WEB", "ウェブ"]


LOG_GROUP_ARGS = [
    ("us-east-1", "123456789012", "/ecs/app"),
    ("eu-west-1", "123456789012", "/ecs/app"),
    ("us-east-1", "", "/ecs/app"),
    ("us-east-1", "123456789012", ""),
]
LOG_STREAM_ARGS = [
    ("ecs", "web", "abc123def456"),
    ("my-app", "web", "abc123def456"),
    ("ecs", "worker", "abc123def456"),
    ("ecs", "web", "task-id-123"),
    ("", "web", "abc"),
    ("ログ", "ウェブ", "タスク"),
]


def main() -> None:
    cases = [call_case(build_log_group_arn, *args) for args in LOG_GROUP_ARGS]
    cases.extend(call_case(build_log_stream_name, *args) for args in LOG_STREAM_ARGS)
    cases.extend(call_case(get_container_definition, definition, "web") for definition in LOOKUP_DEFINITIONS)
    cases.extend(call_case(get_container_definition, LOOKUP_DEFINITIONS[0], name) for name in LOOKUP_NAMES)
    cases.extend(call_case(log_target, c, TASK_ARNS[0], REGIONS[0]) for c in LOG_CONTAINERS)
    cases.extend(call_case(log_target, LOGGED, arn, REGIONS[0]) for arn in TASK_ARNS[1:])
    cases.extend(call_case(log_target, LOGGED, TASK_ARNS[0], region) for region in REGIONS[1:])
    cases.extend(call_case(get_environment_variables, c) for c in ENV_CONTAINERS)
    cases.extend(call_case(get_secrets, c) for c in SECRET_CONTAINERS)
    cases.extend(call_case(_parse_secret_source, value) for value in SECRET_VALUES)
    cases.extend(call_case(get_port_mappings, c) for c in PORT_CONTAINERS)
    cases.extend(call_case(get_volume_mounts, td, c) for td, c in MOUNT_CASES)
    path = write_cases("container", cases)
    print(f"{path.name}: {len(cases)} cases")


if __name__ == "__main__":
    main()
