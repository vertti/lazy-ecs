use lazy_ecs_core::arn::Cluster;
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
    ForceNewDeployment(Result<(), AwsError>),
    StopTask(Result<(), AwsError>),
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
