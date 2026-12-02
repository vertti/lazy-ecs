#![expect(
    clippy::unused_async,
    clippy::unused_async_trait_impl,
    unused_variables,
    reason = "stubs until unit A2"
)]

use lazy_ecs_core::arn::Cluster;
use lazy_ecs_core::service::Service;
use lazy_ecs_core::task::Task;
use lazy_ecs_core::taskdef::TaskDefinition;

use crate::config::Aws;
use crate::error::{AwsError, AwsErrorKind};

impl Aws {
    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn clusters(&self) -> Result<Vec<Cluster>, AwsError> {
        Err(AwsError::new(
            "ListClusters",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn services(&self, cluster: &str) -> Result<Vec<Service>, AwsError> {
        Err(AwsError::new(
            "DescribeServices",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn service(&self, cluster: &str, service: &str) -> Result<Option<Service>, AwsError> {
        Err(AwsError::new(
            "DescribeServices",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn tasks(&self, cluster: &str, service: &str) -> Result<Vec<Task>, AwsError> {
        Err(AwsError::new(
            "ListTasks",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn task_history(
        &self,
        cluster: &str,
        service: &str,
        stopped_limit: usize,
    ) -> Result<Vec<Task>, AwsError> {
        Err(AwsError::new(
            "ListTasks",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn task_with_definition(
        &self,
        cluster: &str,
        task_arn: &str,
    ) -> Result<Option<(Task, TaskDefinition)>, AwsError> {
        Err(AwsError::new(
            "DescribeTasks",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn task_definition(&self, arn: &str) -> Result<TaskDefinition, AwsError> {
        Err(AwsError::new(
            "DescribeTaskDefinition",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn task_definition_revisions(
        &self,
        family: &str,
        limit: usize,
    ) -> Result<Vec<String>, AwsError> {
        Err(AwsError::new(
            "ListTaskDefinitions",
            AwsErrorKind::Service,
            "not implemented",
        ))
    }
}
