use lazy_ecs_core::arn::{self, Cluster};
use lazy_ecs_core::container::LogTarget;
use lazy_ecs_core::error::AwsError;
use lazy_ecs_core::logs::LogEvent;
use lazy_ecs_core::metrics::ServiceMetrics;
use lazy_ecs_core::service::Service;
use lazy_ecs_core::task::Task;
use lazy_ecs_core::taskdef::TaskDefinition;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Request {
    Clusters,
    Services {
        cluster: String,
    },
    Service {
        cluster: String,
        service: String,
    },
    Tasks {
        cluster: String,
        service: String,
    },
    TaskHistory {
        cluster: String,
        service: String,
        stopped_limit: usize,
    },
    TaskWithDefinition {
        cluster: String,
        task_arn: String,
    },
    TaskDefinition {
        arn: String,
    },
    TaskDefinitionRevisions {
        family: String,
        limit: usize,
    },
    ServiceMetrics {
        cluster: String,
        service: String,
        hours: u32,
    },
    ForceNewDeployment {
        cluster: String,
        service: String,
    },
    StopTask {
        cluster: String,
        task_arn: String,
        reason: String,
    },
    RecentLogs {
        target: LogTarget,
        filter: Option<String>,
        limit: usize,
    },
    LogGroups {
        prefix: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "TaskWithDefinition carries a Task and a TaskDefinition by value as the contract says"
)]
pub(crate) enum Response {
    Clusters(Result<Vec<Cluster>, AwsError>),
    Services(Result<Vec<Service>, AwsError>),
    Service(Result<Option<Service>, AwsError>),
    Tasks(Result<Vec<Task>, AwsError>),
    TaskHistory(Result<Vec<Task>, AwsError>),
    TaskWithDefinition(Result<Option<(Task, TaskDefinition)>, AwsError>),
    TaskDefinition(Result<TaskDefinition, AwsError>),
    TaskDefinitionRevisions(Result<Vec<String>, AwsError>),
    ServiceMetrics(Result<ServiceMetrics, AwsError>),
    ForceNewDeployment {
        cluster: String,
        service: String,
        result: Result<(), AwsError>,
    },
    StopTask {
        task_arn: String,
        result: Result<(), AwsError>,
    },
    RecentLogs(Result<Vec<LogEvent>, AwsError>),
    LogGroups(Result<Vec<String>, AwsError>),
    LogTail {
        generation: u64,
        events: Vec<LogEvent>,
    },
    LogTailEnded {
        generation: u64,
        error: Option<String>,
    },
}

impl Response {
    pub(crate) fn write_status(&self) -> Option<String> {
        let (result, done, failed) = match self {
            Self::ForceNewDeployment {
                cluster,
                service,
                result,
            } => {
                let target = format!("{service} in cluster {cluster}");
                (
                    result,
                    format!("Triggered a new deployment of {target}"),
                    format!("Failed to trigger a deployment of {target}"),
                )
            }
            Self::StopTask { task_arn, result } => {
                let task = arn::short_task_id(task_arn);
                (
                    result,
                    format!("Stop requested for task {task}"),
                    format!("Failed to stop task {task}"),
                )
            }
            _ => return None,
        };
        Some(match result {
            Ok(()) => done,
            Err(err) => format!("{failed}: {}", err.message),
        })
    }
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::error::AwsErrorKind;

    use super::*;

    fn denied() -> AwsError {
        AwsError::new("op", AwsErrorKind::AccessDenied, "AccessDenied: no")
    }

    fn deployment(result: Result<(), AwsError>) -> Response {
        Response::ForceNewDeployment {
            cluster: "production".to_owned(),
            service: "web-api".to_owned(),
            result,
        }
    }

    fn stop(result: Result<(), AwsError>) -> Response {
        Response::StopTask {
            task_arn: "arn:aws:ecs:eu-west-1:123456789012:task/production/abc123def456".to_owned(),
            result,
        }
    }

    #[test]
    fn a_write_status_names_its_target() {
        let cases = [
            (
                deployment(Ok(())),
                "Triggered a new deployment of web-api in cluster production",
            ),
            (
                deployment(Err(denied())),
                "Failed to trigger a deployment of web-api in cluster production: AccessDenied: no",
            ),
            (stop(Ok(())), "Stop requested for task abc123de"),
            (
                stop(Err(denied())),
                "Failed to stop task abc123de: AccessDenied: no",
            ),
        ];
        for (response, expected) in cases {
            assert_eq!(response.write_status().as_deref(), Some(expected));
        }
    }

    #[test]
    fn a_read_response_has_no_write_status() {
        assert_eq!(Response::Clusters(Ok(Vec::new())).write_status(), None);
    }
}
