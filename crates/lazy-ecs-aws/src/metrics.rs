#![expect(
    clippy::unused_async,
    clippy::unused_async_trait_impl,
    unused_variables,
    reason = "stubs until unit A4"
)]

use lazy_ecs_core::metrics::ServiceMetrics;

use crate::config::Aws;
use crate::error::{AwsError, AwsErrorKind};

impl Aws {
    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn service_metrics(
        &self,
        cluster: &str,
        service: &str,
        hours: u32,
    ) -> Result<ServiceMetrics, AwsError> {
        Err(AwsError::new(
            "GetMetricStatistics",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }
}
