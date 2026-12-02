#!/usr/bin/env python3
from __future__ import annotations

from _common import call_case, write_cases

from lazy_ecs.core.aws_console import build_cluster_url, build_service_url, build_task_url

REGIONS = ["us-east-1", "eu-west-1", "ap-southeast-2", "us-west-2", "", "région-é"]
CLUSTERS = ["production", "test-cluster-123", "test-cluster", "my-cluster", "staging", "", "klöster/名前", "a/b/c"]
SERVICES = ["web-api", "worker-service-v2", "", "サービス", "svc/with/slashes"]
TASK_ARNS = [
    "arn:aws:ecs:us-east-1:123456789012:task/production/abc123def456",
    "arn:aws:ecs:eu-west-1:987654321098:task/my-cluster/xyz789abc123",
    "simple-task-id-123",
    "",
    "arn:aws:ecs:us-east-1:123456789012:task/abc123def456",
    "arn:aws:ecs:us-east-1:123456789012:task",
    "arn:aws:ecs:",
    "arn:aws:ecs:us-east-1:123456789012:task/production/",
    "arn:aws:ecs:r:1:task/a/b/c/d",
    "arn:aws:ecs:us-east-1:123456789012:task/クラスター/タスク",
    "arn:aws:s3:::bucket/key",
    "arn:aws-cn:ecs:cn-north-1:123456789012:task/production/abc123",
    "arn:aws-us-gov:ecs:us-gov-west-1:123456789012:task/production/abc123",
    "ARN:AWS:ECS:us-east-1:123456789012:task/production/abc123",
    " arn:aws:ecs:us-east-1:123456789012:task/production/abc123",
    "abc123def456",
    "a/b/c",
    "/leading/slash",
    "trailing/slash/",
]


BASE_REGION = REGIONS[0]
BASE_CLUSTER = CLUSTERS[0]
BASE_SERVICE = SERVICES[0]
BASE_TASK_ARN = TASK_ARNS[0]


def main() -> None:
    cases = [call_case(build_cluster_url, region, BASE_CLUSTER) for region in REGIONS]
    cases.extend(call_case(build_cluster_url, BASE_REGION, cluster) for cluster in CLUSTERS)

    cases.extend(call_case(build_service_url, region, BASE_CLUSTER, BASE_SERVICE) for region in REGIONS)
    cases.extend(call_case(build_service_url, BASE_REGION, cluster, BASE_SERVICE) for cluster in CLUSTERS)
    cases.extend(call_case(build_service_url, BASE_REGION, BASE_CLUSTER, service) for service in SERVICES)

    cases.extend(call_case(build_task_url, region, BASE_CLUSTER, BASE_TASK_ARN) for region in REGIONS)
    cases.extend(call_case(build_task_url, BASE_REGION, cluster, BASE_TASK_ARN) for cluster in CLUSTERS)
    cases.extend(call_case(build_task_url, BASE_REGION, BASE_CLUSTER, arn) for arn in TASK_ARNS)

    path = write_cases("console_url", cases)
    print(f"{path.name}: {len(cases)} cases")


if __name__ == "__main__":
    main()
