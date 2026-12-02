#![expect(
    clippy::unused_async,
    clippy::unused_async_trait_impl,
    unused_variables,
    reason = "stubs until unit A4"
)]

use crate::config::Aws;
use crate::error::{AwsError, AwsErrorKind};

impl Aws {
    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn force_new_deployment(&self, cluster: &str, service: &str) -> Result<(), AwsError> {
        Err(AwsError::new(
            "UpdateService",
            AwsErrorKind::Service,
            "not implemented",
        ))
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
        Err(AwsError::new(
            "StopTask",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }
}
