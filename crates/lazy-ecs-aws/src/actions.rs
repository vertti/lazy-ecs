use crate::config::Aws;
use crate::error::{self, AwsError};

impl Aws {
    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn force_new_deployment(&self, cluster: &str, service: &str) -> Result<(), AwsError> {
        force_deployment(&self.ecs, cluster, service).await
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn stop_task(
        &self,
        cluster: &str,
        task_arn: &str,
        reason: &str,
    ) -> Result<(), AwsError> {
        stop(&self.ecs, cluster, task_arn, reason).await
    }
}

async fn force_deployment(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    service: &str,
) -> Result<(), AwsError> {
    client
        .update_service()
        .cluster(cluster)
        .service(service)
        .force_new_deployment(true)
        .send()
        .await
        .map_err(|err| error::from_sdk("UpdateService", err))?;
    Ok(())
}

async fn stop(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    task_arn: &str,
    reason: &str,
) -> Result<(), AwsError> {
    client
        .stop_task()
        .cluster(cluster)
        .task(task_arn)
        .reason(reason)
        .send()
        .await
        .map_err(|err| error::from_sdk("StopTask", err))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use aws_sdk_ecs::config::retry::RetryConfig;
    use aws_sdk_ecs::error::ErrorMetadata;
    use aws_sdk_ecs::operation::stop_task::{StopTaskError, StopTaskOutput};
    use aws_sdk_ecs::operation::update_service::{UpdateServiceError, UpdateServiceOutput};
    use aws_smithy_mocks::{RuleMode, mock, mock_client};
    use lazy_ecs_core::error::AwsErrorKind;

    use super::*;

    fn no_retry(config: aws_sdk_ecs::config::Builder) -> aws_sdk_ecs::config::Builder {
        config.retry_config(RetryConfig::disabled())
    }

    #[tokio::test]
    async fn force_deployment_sends_cluster_service_and_flag() {
        let rule = mock!(aws_sdk_ecs::Client::update_service)
            .match_requests(|r| {
                r.cluster() == Some("prod")
                    && r.service() == Some("web")
                    && r.force_new_deployment() == Some(true)
            })
            .then_output(|| UpdateServiceOutput::builder().build());
        let client = mock_client!(aws_sdk_ecs, RuleMode::Sequential, &[&rule], no_retry);
        force_deployment(&client, "prod", "web").await.unwrap();
        assert_eq!(rule.num_calls(), 1);
    }

    #[tokio::test]
    async fn force_deployment_maps_access_denied() {
        let rule = mock!(aws_sdk_ecs::Client::update_service).then_error(|| {
            UpdateServiceError::generic(
                ErrorMetadata::builder()
                    .code("AccessDeniedException")
                    .message("no")
                    .build(),
            )
        });
        let client = mock_client!(aws_sdk_ecs, RuleMode::Sequential, &[&rule], no_retry);
        let err = force_deployment(&client, "prod", "web").await.unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
        assert_eq!(err.operation, "UpdateService");
    }

    #[tokio::test]
    async fn stop_sends_cluster_task_and_reason() {
        let rule = mock!(aws_sdk_ecs::Client::stop_task)
            .match_requests(|r| {
                r.cluster() == Some("prod")
                    && r.task() == Some("arn:aws:ecs:eu-west-1:1:task/prod/abc")
                    && r.reason() == Some("Stopped via lazy-ecs")
            })
            .then_output(|| StopTaskOutput::builder().build());
        let client = mock_client!(aws_sdk_ecs, RuleMode::Sequential, &[&rule], no_retry);
        stop(
            &client,
            "prod",
            "arn:aws:ecs:eu-west-1:1:task/prod/abc",
            "Stopped via lazy-ecs",
        )
        .await
        .unwrap();
        assert_eq!(rule.num_calls(), 1);
    }

    #[tokio::test]
    async fn stop_forwards_a_caller_reason() {
        let rule = mock!(aws_sdk_ecs::Client::stop_task)
            .match_requests(|r| {
                r.cluster() == Some("prod")
                    && r.task() == Some("arn:aws:ecs:eu-west-1:1:task/prod/abc")
                    && r.reason() == Some("Manual restart")
            })
            .then_output(|| StopTaskOutput::builder().build());
        let client = mock_client!(aws_sdk_ecs, RuleMode::Sequential, &[&rule], no_retry);
        stop(
            &client,
            "prod",
            "arn:aws:ecs:eu-west-1:1:task/prod/abc",
            "Manual restart",
        )
        .await
        .unwrap();
        assert_eq!(rule.num_calls(), 1);
    }

    #[tokio::test]
    async fn stop_maps_not_found() {
        let rule = mock!(aws_sdk_ecs::Client::stop_task).then_error(|| {
            StopTaskError::generic(
                ErrorMetadata::builder()
                    .code("ClusterNotFoundException")
                    .message("gone")
                    .build(),
            )
        });
        let client = mock_client!(aws_sdk_ecs, RuleMode::Sequential, &[&rule], no_retry);
        let err = stop(&client, "prod", "t", "r").await.unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::NotFound);
        assert_eq!(err.operation, "StopTask");
    }
}
