#![expect(
    clippy::needless_pass_by_value,
    clippy::unused_async,
    clippy::unused_async_trait_impl,
    unused_variables,
    reason = "stubs until unit A3"
)]

use futures_util::Stream;
use futures_util::stream;
use lazy_ecs_core::container::LogTarget;
use lazy_ecs_core::logs::LogEvent;

use crate::config::Aws;
use crate::error::{AwsError, AwsErrorKind};

impl Aws {
    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn recent_logs(
        &self,
        target: &LogTarget,
        filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<LogEvent>, AwsError> {
        Err(AwsError::new(
            "FilterLogEvents",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }

    pub fn live_tail(
        &self,
        target: LogTarget,
        filter: Option<String>,
    ) -> impl Stream<Item = Result<Vec<LogEvent>, AwsError>> + Send + 'static {
        stream::empty()
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn log_groups(&self, prefix: &str) -> Result<Vec<String>, AwsError> {
        Err(AwsError::new(
            "DescribeLogGroups",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }
}
