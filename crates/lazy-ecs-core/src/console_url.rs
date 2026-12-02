#[must_use]
pub fn build_cluster_url(region: &str, cluster_name: &str) -> String {
    format!("https://{region}.console.aws.amazon.com/ecs/v2/clusters/{cluster_name}")
}

#[must_use]
pub fn build_service_url(region: &str, cluster_name: &str, service_name: &str) -> String {
    format!(
        "{}/services/{service_name}",
        build_cluster_url(region, cluster_name)
    )
}

#[must_use]
pub fn build_task_url(region: &str, cluster_name: &str, task_arn: &str) -> String {
    let task_id = extract_task_id(task_arn);
    format!(
        "{}/tasks/{task_id}",
        build_cluster_url(region, cluster_name)
    )
}

fn extract_task_id(task_arn: &str) -> &str {
    if task_arn.starts_with("arn:aws:ecs:") {
        return task_arn.rsplit_once('/').map_or(task_arn, |(_, id)| id);
    }
    task_arn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_cluster_url() {
        let url = build_cluster_url("us-east-1", "production");
        assert_eq!(
            url,
            "https://us-east-1.console.aws.amazon.com/ecs/v2/clusters/production"
        );
    }

    #[test]
    fn test_build_cluster_url_with_special_characters() {
        let url = build_cluster_url("eu-west-1", "test-cluster-123");
        assert_eq!(
            url,
            "https://eu-west-1.console.aws.amazon.com/ecs/v2/clusters/test-cluster-123"
        );
    }

    #[test]
    fn test_build_service_url() {
        let url = build_service_url("us-east-1", "production", "web-api");
        let expected =
            "https://us-east-1.console.aws.amazon.com/ecs/v2/clusters/production/services/web-api";
        assert_eq!(url, expected);
    }

    #[test]
    fn test_build_service_url_with_special_characters() {
        let url = build_service_url("ap-southeast-2", "test-cluster", "worker-service-v2");
        let expected = "https://ap-southeast-2.console.aws.amazon.com/ecs/v2/clusters/test-cluster/services/worker-service-v2";
        assert_eq!(url, expected);
    }

    #[test]
    fn test_build_task_url() {
        let task_arn = "arn:aws:ecs:us-east-1:123456789012:task/production/abc123def456";
        let url = build_task_url("us-east-1", "production", task_arn);
        let expected = "https://us-east-1.console.aws.amazon.com/ecs/v2/clusters/production/tasks/abc123def456";
        assert_eq!(url, expected);
    }

    #[test]
    fn test_build_task_url_extracts_task_id_from_arn() {
        let task_arn = "arn:aws:ecs:eu-west-1:987654321098:task/my-cluster/xyz789abc123";
        let url = build_task_url("eu-west-1", "my-cluster", task_arn);
        let expected = "https://eu-west-1.console.aws.amazon.com/ecs/v2/clusters/my-cluster/tasks/xyz789abc123";
        assert_eq!(url, expected);
    }

    #[test]
    fn test_build_task_url_with_just_task_id() {
        let url = build_task_url("us-west-2", "staging", "simple-task-id-123");
        let expected = "https://us-west-2.console.aws.amazon.com/ecs/v2/clusters/staging/tasks/simple-task-id-123";
        assert_eq!(url, expected);
    }

    #[test]
    fn only_an_ecs_arn_in_the_aws_partition_counts_as_an_arn() {
        let cases = [
            (
                "arn:aws-cn:ecs:cn-north-1:123456789012:task/c/abc",
                "arn:aws-cn:ecs:cn-north-1:123456789012:task/c/abc",
            ),
            ("arn:aws:s3:::bucket/key", "arn:aws:s3:::bucket/key"),
            ("arn:aws:ecs:us-east-1:123456789012:task/abc", "abc"),
            (
                "arn:aws:ecs:us-east-1:123456789012:task",
                "arn:aws:ecs:us-east-1:123456789012:task",
            ),
            ("a/b/c", "a/b/c"),
            ("arn:aws:ecs:r:1:task/a/b/c", "c"),
            ("arn:aws:ecs:r:1:task/c/", ""),
        ];
        for (arn, task_id) in cases {
            let url = build_task_url("r", "c", arn);
            assert!(
                url.ends_with(&format!("/tasks/{task_id}")),
                "{arn} gave {url}"
            );
        }
    }
}
