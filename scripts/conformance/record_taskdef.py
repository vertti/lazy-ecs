#!/usr/bin/env python3
from __future__ import annotations

import copy
from typing import Any

from _common import call_case, write_cases

from lazy_ecs.features.task import comparison


def compare_task_definitions(source: dict[str, Any], target: dict[str, Any]) -> list[dict[str, Any]]:
    return comparison.compare_task_definitions(
        comparison.normalize_task_definition(source),
        comparison.normalize_task_definition(target),
    )


def container(name: str = "web", **fields: Any) -> dict[str, Any]:
    return {"name": name, "image": "nginx:1.0", **fields}


def task_def(*containers: dict[str, Any], **fields: Any) -> dict[str, Any]:
    return {"family": "app", "revision": 1, "containerDefinitions": list(containers), **fields}


def env(**pairs: str) -> list[dict[str, str]]:
    return [{"name": k, "value": v} for k, v in sorted(pairs.items())]


def secrets(**pairs: str) -> list[dict[str, str]]:
    return [{"name": k, "valueFrom": v} for k, v in sorted(pairs.items())]


ARN = "arn:aws:secretsmanager:us-east-1:123456789012:secret:db"
PORT_80 = {"containerPort": 80, "hostPort": 80, "protocol": "tcp"}
PORT_8080 = {"containerPort": 8080, "hostPort": 8080, "protocol": "tcp"}
MOUNT = {"sourceVolume": "data", "containerPath": "/data", "readOnly": False}
MOUNT_LOGS = {"sourceVolume": "logs", "containerPath": "/logs", "readOnly": False}
MOUNT_RO = {"sourceVolume": "data", "containerPath": "/data", "readOnly": True}

# Environment and secret lists are sorted by name: the Rust types hold them in a BTreeMap, so
# Python's insertion order is only comparable when the input order is the sorted order.
BASE = task_def(
    container(
        cpu=256,
        memory=512,
        environment=env(A="1", B="2"),
        secrets=secrets(S=ARN),
        portMappings=[PORT_80],
        mountPoints=[MOUNT],
        command=["run"],
        entryPoint=["/bin/sh"],
        logConfiguration={"logDriver": "awslogs"},
    ),
    cpu="256",
    memory="512",
)


def variant(change: Any) -> dict[str, Any]:
    new = copy.deepcopy(BASE)
    change(new)
    return new


def first(td: dict[str, Any]) -> dict[str, Any]:
    return td["containerDefinitions"][0]


def drop_task_resources(td: dict[str, Any]) -> None:
    td.pop("cpu")
    td.pop("memory")


def change_everything(td: dict[str, Any]) -> None:
    td["cpu"] = "1024"
    first(td).update(
        image="nginx:3",
        cpu=1,
        memory=2,
        command=["x"],
        entryPoint=["y"],
        environment=env(Z="z"),
        secrets=secrets(Z=ARN),
        portMappings=[],
        mountPoints=[],
    )


PAIRS: list[tuple[dict[str, Any], dict[str, Any]]] = [
    (BASE, copy.deepcopy(BASE)),
    (task_def(container()), task_def(container())),
    (task_def(), task_def()),
    (BASE, variant(lambda t: t.update(cpu="512"))),
    (BASE, variant(lambda t: t.update(memory="1024"))),
    (BASE, variant(drop_task_resources)),
    (variant(drop_task_resources), BASE),
    (BASE, variant(lambda t: t.update(cpu="512", memory="1024"))),
    (BASE, variant(lambda t: first(t).update(image="nginx:2.0"))),
    (BASE, variant(lambda t: first(t).update(cpu=512))),
    (BASE, variant(lambda t: first(t).pop("cpu"))),
    (BASE, variant(lambda t: first(t).update(memory=1024))),
    (BASE, variant(lambda t: first(t).pop("memory"))),
    (BASE, variant(lambda t: first(t).update(environment=env(A="1", B="2", C="3")))),
    (BASE, variant(lambda t: first(t).update(environment=env(A="1")))),
    (BASE, variant(lambda t: first(t).update(environment=env(A="1", B="changed")))),
    (BASE, variant(lambda t: first(t).update(environment=env(A="x", B="y", C="z")))),
    (BASE, variant(lambda t: first(t).update(environment=env(A="1", C="3")))),
    (BASE, variant(lambda t: first(t).update(environment=env(B="2", C="3", D="")))),
    (BASE, variant(lambda t: first(t).pop("environment"))),
    (BASE, variant(lambda t: first(t).update(secrets=secrets(S=ARN, T=ARN + "2")))),
    (BASE, variant(lambda t: first(t).update(secrets=[]))),
    (BASE, variant(lambda t: first(t).update(secrets=secrets(S=ARN + "-new")))),
    (BASE, variant(lambda t: first(t).update(secrets=secrets(S=ARN + "-new", U="u")))),
    (BASE, variant(lambda t: first(t).pop("secrets"))),
    (BASE, variant(lambda t: first(t).update(portMappings=[PORT_80, PORT_8080]))),
    (BASE, variant(lambda t: first(t).update(portMappings=[]))),
    (BASE, variant(lambda t: first(t).pop("portMappings"))),
    (BASE, variant(lambda t: first(t).update(portMappings=[{"containerPort": 80}]))),
    (BASE, variant(lambda t: first(t).update(portMappings=[PORT_8080, PORT_80]))),
    (BASE, variant(lambda t: first(t).update(portMappings=[{**PORT_80, "name": "http"}]))),
    (BASE, variant(lambda t: first(t).update(portMappings=[{**PORT_80, "appProtocol": "http2"}]))),
    (BASE, variant(lambda t: first(t).update(portMappings=[{**PORT_80, "containerPortRange": "80-90"}]))),
    (
        variant(lambda t: first(t).update(portMappings=[{"containerPortRange": "8000-8010", "protocol": "tcp"}])),
        variant(lambda t: first(t).update(portMappings=[{"containerPortRange": "9000-9010", "protocol": "tcp"}])),
    ),
    (BASE, variant(lambda t: first(t).update(command=["run", "--fast"]))),
    (BASE, variant(lambda t: first(t).update(command=[]))),
    (BASE, variant(lambda t: first(t).pop("command"))),
    (BASE, variant(lambda t: first(t).update(entryPoint=["/bin/bash", "-c"]))),
    (BASE, variant(lambda t: first(t).update(entryPoint=[]))),
    (BASE, variant(lambda t: first(t).pop("entryPoint"))),
    (BASE, variant(lambda t: first(t).update(mountPoints=[MOUNT_RO]))),
    (BASE, variant(lambda t: first(t).update(mountPoints=[]))),
    (BASE, variant(lambda t: first(t).pop("mountPoints"))),
    (BASE, variant(lambda t: first(t).update(logConfiguration={"logDriver": "fluentd"}))),
    (BASE, variant(lambda t: first(t).pop("logConfiguration"))),
    (BASE, variant(change_everything)),
    (BASE, variant(lambda t: first(t).update(mountPoints=[{**MOUNT, "containerPath": "/var/data"}]))),
    (BASE, variant(lambda t: first(t).update(mountPoints=[{**MOUNT, "sourceVolume": "logs"}]))),
    (variant(lambda t: first(t).pop("command")), variant(lambda t: first(t).update(command=[]))),
    (variant(lambda t: first(t).update(command=[])), variant(lambda t: first(t).pop("command"))),
    (variant(lambda t: first(t).pop("entryPoint")), variant(lambda t: first(t).update(entryPoint=[]))),
    (variant(lambda t: first(t).update(entryPoint=[])), variant(lambda t: first(t).pop("entryPoint"))),
    (
        variant(lambda t: first(t).update(portMappings=[PORT_80, PORT_8080])),
        variant(lambda t: first(t).update(portMappings=[PORT_8080, PORT_80])),
    ),
    (
        variant(lambda t: first(t).update(mountPoints=[MOUNT, MOUNT_LOGS])),
        variant(lambda t: first(t).update(mountPoints=[MOUNT_LOGS, MOUNT])),
    ),
    (task_def(container("web"), container("worker")), task_def(container("web"))),
    (task_def(container("web")), task_def(container("web"), container("worker"))),
    (task_def(container("web")), task_def(container("worker"))),
    (task_def(), task_def(container("web"))),
    (
        task_def(container("web", image="a"), container("worker", image="b")),
        task_def(container("worker", image="c"), container("web", image="d")),
    ),
    (
        task_def(container("web", environment=env(A="1")), container("worker", environment=env(A="1"))),
        task_def(container("web", environment=env(A="2")), container("worker", environment=env(A="3"))),
    ),
    (task_def(container("日本語", image="a")), task_def(container("日本語", image="b"))),
    (task_def(container(environment=env(**{"É": "é"}))), task_def(container(environment=env(**{"É": "è"})))),
]


def main() -> None:
    cases = [call_case(compare_task_definitions, source, target) for source, target in PAIRS]
    path = write_cases("taskdef", cases)
    print(f"{path.name}: {len(cases)} cases")


if __name__ == "__main__":
    main()
