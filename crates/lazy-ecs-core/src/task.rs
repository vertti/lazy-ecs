use std::cmp::Reverse;

use crate::arn::{extract_task_def_family, extract_task_def_revision, extract_task_id};
use crate::taskdef::TaskDefinition;
use crate::time::{TimeZone, Timestamp, format_clock, format_full, format_short};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub arn: String,
    pub task_definition_arn: String,
    pub last_status: String,
    pub desired_status: String,
    pub stop_code: Option<String>,
    pub stopped_reason: Option<String>,
    pub created_at: Option<Timestamp>,
    pub started_at: Option<Timestamp>,
    pub stopped_at: Option<Timestamp>,
    pub containers: Vec<TaskContainer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskContainer {
    pub name: String,
    pub image: Option<String>,
    pub exit_code: Option<i32>,
    pub reason: Option<String>,
    pub health_status: Option<String>,
    pub last_status: Option<String>,
}

const LIST_ID_LENGTH: usize = 8;
const HISTORY_ID_LENGTH: usize = 12;
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownExit {
    Sigkill,
    Segfault,
    Sigterm,
    AppError,
}

impl KnownExit {
    const fn from_code(exit_code: i32) -> Option<Self> {
        match exit_code {
            137 => Some(Self::Sigkill),
            139 => Some(Self::Segfault),
            143 => Some(Self::Sigterm),
            1 => Some(Self::AppError),
            _ => None,
        }
    }

    const fn brief(self) -> &'static str {
        match self {
            Self::Sigkill => "SIGKILL",
            Self::Segfault => "segfault",
            Self::Sigterm => "SIGTERM",
            Self::AppError => "app error",
        }
    }

    const fn description(self) -> &'static str {
        match self {
            Self::Sigkill => "killed by SIGKILL (OOM, manual kill, or timeout)",
            Self::Segfault => "crashed with segmentation fault (exit code 139)",
            Self::Sigterm => "stopped by SIGTERM (exit code 143)",
            Self::AppError => "application error (exit code 1)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Success,
    Warning,
    Failure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FailureAnalysis {
    Running,
    Completed,
    InTransition {
        status: String,
    },
    OutOfMemory {
        container: String,
    },
    ContainerExit {
        container: String,
        exit: KnownExit,
    },
    ContainerFailed {
        container: String,
        exit_code: i32,
        reason: Option<String>,
    },
    ImagePullFailed,
    InsufficientResources,
    FailedToStart {
        reason: Option<String>,
    },
    HealthCheckFailed {
        reason: String,
    },
    SchedulerStopped {
        reason: Option<String>,
    },
    SpotInterruption,
    UserStopped,
    Stopped {
        stop_code: Option<String>,
        reason: Option<String>,
    },
}

impl FailureAnalysis {
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Running => "Task is currently running".to_owned(),
            Self::Completed => "Task completed successfully".to_owned(),
            Self::InTransition { status } if status.is_empty() => {
                "Task status is unknown".to_owned()
            }
            Self::InTransition { status } => format!("Task is {status}"),
            Self::OutOfMemory { container } => {
                format!("Container '{container}' killed due to out of memory (OOM)")
            }
            Self::ContainerExit { container, exit } => {
                format!("Container '{container}' {}", exit.description())
            }
            Self::ContainerFailed {
                container,
                exit_code,
                reason,
            } => format!(
                "Container '{container}' failed with exit code {exit_code}{}",
                reason_suffix(reason.as_deref())
            ),
            Self::ImagePullFailed => {
                "Failed to pull container image - check image exists and permissions".to_owned()
            }
            Self::InsufficientResources => {
                "Insufficient resources available to start task".to_owned()
            }
            Self::FailedToStart { reason } => {
                format!("Task failed to start{}", reason_suffix(reason.as_deref()))
            }
            Self::HealthCheckFailed { reason } => reason.clone(),
            Self::SchedulerStopped { reason } => format!(
                "Task stopped by service scheduler{}",
                reason_suffix(reason.as_deref())
            ),
            Self::SpotInterruption => "Task stopped due to spot instance interruption".to_owned(),
            Self::UserStopped => "Task manually stopped by user".to_owned(),
            Self::Stopped { stop_code, reason } => {
                let code_text = stop_code
                    .as_deref()
                    .map_or_else(String::new, |code| format!("({code}) "));
                format!(
                    "Task stopped {code_text}{}",
                    reason_suffix(reason.as_deref())
                )
            }
        }
    }

    #[must_use]
    pub const fn tone(&self) -> Tone {
        match self {
            Self::Running | Self::Completed => Tone::Success,
            Self::InTransition { .. }
            | Self::SchedulerStopped { .. }
            | Self::SpotInterruption
            | Self::UserStopped
            | Self::ContainerExit {
                exit: KnownExit::Sigterm,
                ..
            } => Tone::Warning,
            Self::OutOfMemory { .. }
            | Self::ContainerFailed { .. }
            | Self::ContainerExit {
                exit: KnownExit::Sigkill | KnownExit::Segfault | KnownExit::AppError,
                ..
            }
            | Self::ImagePullFailed
            | Self::InsufficientResources
            | Self::FailedToStart { .. }
            | Self::HealthCheckFailed { .. }
            | Self::Stopped { .. } => Tone::Failure,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskListEntry {
    pub arn: String,
    pub task_definition_arn: String,
    pub is_desired: bool,
    pub family: String,
    pub revision: String,
    pub short_id: String,
    pub images: Vec<String>,
    pub status: String,
    pub created: Option<String>,
    pub failure_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub last_status: String,
    pub task_id: String,
    pub revision: String,
    pub created: Option<String>,
    pub analysis: FailureAnalysis,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySummary {
    pub running: usize,
    pub stopped: usize,
    pub in_transition: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedContainer {
    pub name: String,
    pub exit_code: i32,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureView {
    pub task_id: String,
    pub revision: String,
    pub created: Option<String>,
    pub stopped: Option<String>,
    pub analysis: FailureAnalysis,
    pub stop_code: Option<String>,
    pub stopped_reason: Option<String>,
    pub failed_containers: Vec<FailedContainer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailContainer {
    pub name: String,
    pub image: String,
    pub cpu: Option<i32>,
    pub memory: Option<i32>,
    pub memory_reservation: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDetails {
    pub arn: String,
    pub family: String,
    pub revision: String,
    pub is_desired_version: bool,
    pub status: String,
    pub created: Option<String>,
    pub started: Option<String>,
    pub containers: Vec<DetailContainer>,
}

fn non_empty(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

fn reason_suffix(reason: Option<&str>) -> String {
    non_empty(reason).map_or_else(String::new, |reason| format!(" - {reason}"))
}

fn is_external_stop(stop_code: Option<&str>) -> bool {
    matches!(
        non_empty(stop_code),
        Some(
            "ServiceSchedulerInitiated"
                | "UserInitiated"
                | "SpotInterruption"
                | "TerminationNotice"
                | "InfrastructureHealth"
        )
    )
}

fn is_health_check(stopped_reason: Option<&str>) -> bool {
    non_empty(stopped_reason).is_some_and(|reason| reason.to_lowercase().contains("health check"))
}

fn failed_exit(container: &TaskContainer) -> Option<i32> {
    container.exit_code.filter(|code| *code != 0)
}

fn first_failed_container(task: &Task) -> Option<(&TaskContainer, i32)> {
    task.containers
        .iter()
        .find_map(|container| failed_exit(container).map(|code| (container, code)))
}

fn formatted(
    timestamp: Option<Timestamp>,
    time_zone: &TimeZone,
    format: fn(Timestamp, &TimeZone) -> String,
) -> Option<String> {
    timestamp.map(|timestamp| format(timestamp, time_zone))
}

fn is_desired(task: &Task, desired_task_definition_arn: Option<&str>) -> bool {
    Some(task.task_definition_arn.as_str()) == desired_task_definition_arn
}

#[must_use]
pub fn brief_exit_reason(exit_code: i32) -> String {
    KnownExit::from_code(exit_code).map_or_else(
        || format!("exit {exit_code}"),
        |exit| exit.brief().to_owned(),
    )
}

#[must_use]
pub fn brief_stop_reason(stop_code: Option<&str>, stopped_reason: Option<&str>) -> Option<String> {
    let reason = match non_empty(stop_code)? {
        "ServiceSchedulerInitiated" if is_health_check(stopped_reason) => {
            "health check failed".to_owned()
        }
        "TaskFailedToStart" => "failed to start".to_owned(),
        "ServiceSchedulerInitiated" => "scheduler stopped".to_owned(),
        "SpotInterruption" => "spot interrupted".to_owned(),
        "UserInitiated" => "user stopped".to_owned(),
        other => other.to_lowercase(),
    };
    Some(reason)
}

#[must_use]
pub fn brief_failure_reason(task: &Task) -> Option<String> {
    if task.last_status == RUNNING {
        return None;
    }
    let stop_code = task.stop_code.as_deref();
    let stop_reason = brief_stop_reason(stop_code, task.stopped_reason.as_deref());
    if is_external_stop(stop_code) {
        return stop_reason;
    }
    match first_failed_container(task) {
        Some((_, exit_code)) => Some(brief_exit_reason(exit_code)),
        None => stop_reason,
    }
}

#[must_use]
pub fn task_list_entry(
    task: &Task,
    desired_task_definition_arn: Option<&str>,
    time_zone: &TimeZone,
) -> TaskListEntry {
    TaskListEntry {
        arn: task.arn.clone(),
        task_definition_arn: task.task_definition_arn.clone(),
        is_desired: is_desired(task, desired_task_definition_arn),
        family: extract_task_def_family(&task.task_definition_arn).to_owned(),
        revision: extract_task_def_revision(&task.task_definition_arn).to_owned(),
        short_id: extract_task_id(&task.arn, LIST_ID_LENGTH),
        images: image_tags(&task.containers),
        status: task.last_status.clone(),
        created: formatted(task.created_at, time_zone, format_clock),
        failure_reason: brief_failure_reason(task),
    }
}

// The tag is whatever follows the last ':', so a registry port without a tag is shown as the tag.
fn image_tags(containers: &[TaskContainer]) -> Vec<String> {
    containers
        .iter()
        .filter_map(|container| container.image.as_deref())
        .filter_map(|image| image.rsplit_once(':'))
        .map(|(_, tag)| tag.to_owned())
        .collect()
}

#[must_use]
pub fn analyze_container_failure(
    container: &str,
    exit_code: i32,
    container_reason: Option<&str>,
) -> FailureAnalysis {
    let container = container.to_owned();
    let reason = non_empty(container_reason);
    if exit_code == 137 && reason.is_some_and(|reason| reason.contains("OutOfMemoryError")) {
        return FailureAnalysis::OutOfMemory { container };
    }
    match KnownExit::from_code(exit_code) {
        Some(exit) => FailureAnalysis::ContainerExit { container, exit },
        None => FailureAnalysis::ContainerFailed {
            container,
            exit_code,
            reason: reason.map(str::to_owned),
        },
    }
}

#[must_use]
pub fn analyze_task_failure(
    stop_code: Option<&str>,
    stopped_reason: Option<&str>,
) -> FailureAnalysis {
    let stop_code = non_empty(stop_code);
    let reason = non_empty(stopped_reason);
    let owned_reason = reason.map(str::to_owned);
    match (stop_code, reason) {
        (None, None) => FailureAnalysis::Completed,
        (Some("TaskFailedToStart"), _) => match reason {
            Some(text) if text.contains("CannotPullContainerError") => {
                FailureAnalysis::ImagePullFailed
            }
            Some(text) if text.contains("ResourcesNotAvailable") => {
                FailureAnalysis::InsufficientResources
            }
            _ => FailureAnalysis::FailedToStart {
                reason: owned_reason,
            },
        },
        (Some("ServiceSchedulerInitiated"), Some(text)) if is_health_check(Some(text)) => {
            FailureAnalysis::HealthCheckFailed {
                reason: text.to_owned(),
            }
        }
        (Some("ServiceSchedulerInitiated"), _) => FailureAnalysis::SchedulerStopped {
            reason: owned_reason,
        },
        (Some("SpotInterruption"), _) => FailureAnalysis::SpotInterruption,
        (Some("UserInitiated"), _) => FailureAnalysis::UserStopped,
        (code, _) => FailureAnalysis::Stopped {
            stop_code: code.map(str::to_owned),
            reason: owned_reason,
        },
    }
}

#[must_use]
pub fn failure_analysis(task: &Task) -> FailureAnalysis {
    if task.last_status == RUNNING {
        return FailureAnalysis::Running;
    }
    let stop_code = task.stop_code.as_deref();
    let reason = task.stopped_reason.as_deref();
    if is_external_stop(stop_code) {
        return analyze_task_failure(stop_code, reason);
    }
    if let Some((container, exit_code)) = first_failed_container(task) {
        return analyze_container_failure(&container.name, exit_code, container.reason.as_deref());
    }
    if task.last_status != STOPPED && non_empty(stop_code).is_none() && non_empty(reason).is_none()
    {
        return FailureAnalysis::InTransition {
            status: task.last_status.clone(),
        };
    }
    analyze_task_failure(stop_code, reason)
}

#[must_use]
pub fn history_row(task: &Task, time_zone: &TimeZone) -> HistoryRow {
    HistoryRow {
        last_status: task.last_status.clone(),
        task_id: extract_task_id(&task.arn, HISTORY_ID_LENGTH),
        revision: extract_task_def_revision(&task.task_definition_arn).to_owned(),
        created: formatted(task.created_at, time_zone, format_short),
        analysis: failure_analysis(task),
    }
}

#[must_use]
pub fn failure_view(task: &Task, time_zone: &TimeZone) -> FailureView {
    FailureView {
        task_id: extract_task_id(&task.arn, HISTORY_ID_LENGTH),
        revision: extract_task_def_revision(&task.task_definition_arn).to_owned(),
        created: formatted(task.created_at, time_zone, format_full),
        stopped: formatted(task.stopped_at, time_zone, format_full),
        analysis: failure_analysis(task),
        stop_code: non_empty(task.stop_code.as_deref()).map(str::to_owned),
        stopped_reason: non_empty(task.stopped_reason.as_deref()).map(str::to_owned),
        failed_containers: task
            .containers
            .iter()
            .filter_map(|container| {
                failed_exit(container).map(|exit_code| FailedContainer {
                    name: container.name.clone(),
                    exit_code,
                    reason: non_empty(container.reason.as_deref()).map(str::to_owned),
                })
            })
            .collect(),
    }
}

// A task with neither a stop nor a creation time sorts last.
#[must_use]
pub fn recent_history(tasks: &[Task]) -> Vec<&Task> {
    let mut newest_first: Vec<&Task> = tasks.iter().collect();
    newest_first.sort_by_key(|task| Reverse(task.stopped_at.or(task.created_at)));
    newest_first
}

#[must_use]
pub fn history_summary(recent: &[&Task]) -> HistorySummary {
    let count = |status: &str| {
        recent
            .iter()
            .filter(|task| task.last_status == status)
            .count()
    };
    let running = count(RUNNING);
    let stopped = count(STOPPED);
    HistorySummary {
        running,
        stopped,
        in_transition: recent.len().saturating_sub(running.saturating_add(stopped)),
    }
}

#[must_use]
pub fn task_details(
    task: &Task,
    definition: &TaskDefinition,
    desired_task_definition_arn: Option<&str>,
    time_zone: &TimeZone,
) -> TaskDetails {
    TaskDetails {
        arn: task.arn.clone(),
        family: extract_task_def_family(&task.task_definition_arn).to_owned(),
        revision: extract_task_def_revision(&task.task_definition_arn).to_owned(),
        is_desired_version: is_desired(task, desired_task_definition_arn),
        status: task.last_status.clone(),
        created: formatted(task.created_at, time_zone, format_full),
        started: formatted(task.started_at, time_zone, format_full),
        containers: definition
            .containers
            .iter()
            .map(|container| DetailContainer {
                name: container.name.clone(),
                image: container.image.clone(),
                cpu: container.cpu,
                memory: container.memory,
                memory_reservation: container.memory_reservation,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::taskdef::ContainerDefinition;

    const TASK_ARN: &str = "arn:aws:ecs:us-east-1:123:task/cluster/abc123def456";
    const TASK_DEF_ARN: &str = "arn:aws:ecs:us-east-1:123:task-definition/web:5";
    const OOM: &str = "OutOfMemoryError: Container killed due to memory usage";

    fn ts(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn container(exit_code: Option<i32>, reason: Option<&str>) -> TaskContainer {
        TaskContainer {
            name: "web".to_owned(),
            image: Some("nginx:latest".to_owned()),
            exit_code,
            reason: reason.map(str::to_owned),
            health_status: None,
            last_status: None,
        }
    }

    fn task(last_status: &str, containers: Vec<TaskContainer>) -> Task {
        Task {
            arn: TASK_ARN.to_owned(),
            task_definition_arn: TASK_DEF_ARN.to_owned(),
            last_status: last_status.to_owned(),
            desired_status: last_status.to_owned(),
            stop_code: None,
            stopped_reason: None,
            created_at: None,
            started_at: None,
            stopped_at: None,
            containers,
        }
    }

    fn stopped(stop_code: Option<&str>, reason: Option<&str>) -> Task {
        Task {
            stop_code: stop_code.map(str::to_owned),
            stopped_reason: reason.map(str::to_owned),
            ..task("STOPPED", Vec::new())
        }
    }

    fn created(arn: &str, status: &str, at: Option<&str>) -> Task {
        Task {
            arn: arn.to_owned(),
            created_at: at.map(ts),
            ..task(status, Vec::new())
        }
    }

    fn order(tasks: &[Task]) -> Vec<&str> {
        recent_history(tasks)
            .iter()
            .map(|task| task.arn.as_str())
            .collect()
    }

    #[test]
    fn brief_exit_reasons() {
        let cases = [
            (137, "SIGKILL"),
            (139, "segfault"),
            (143, "SIGTERM"),
            (1, "app error"),
            (42, "exit 42"),
            (-1, "exit -1"),
        ];
        for (code, expected) in cases {
            assert_eq!(brief_exit_reason(code), expected, "{code}");
        }
    }

    #[test]
    fn brief_stop_reasons() {
        let cases = [
            (Some("TaskFailedToStart"), Some("failed to start")),
            (Some("ServiceSchedulerInitiated"), Some("scheduler stopped")),
            (Some("SpotInterruption"), Some("spot interrupted")),
            (Some("UserInitiated"), Some("user stopped")),
            (Some("SomeOtherCode"), Some("someothercode")),
            (Some(""), None),
            (None, None),
        ];
        for (code, expected) in cases {
            assert_eq!(
                brief_stop_reason(code, None).as_deref(),
                expected,
                "{code:?}"
            );
        }
    }

    #[test]
    fn brief_failure_reasons() {
        let mut with_code = stopped(Some("UserInitiated"), None);
        with_code.containers = vec![container(Some(0), None)];
        let mut failed_to_start = stopped(Some("TaskFailedToStart"), None);
        failed_to_start.containers = Vec::new();
        let cases = [
            (task("RUNNING", Vec::new()), None),
            (
                task("STOPPED", vec![container(Some(137), None)]),
                Some("SIGKILL"),
            ),
            (
                task("STOPPED", vec![container(Some(1), None)]),
                Some("app error"),
            ),
            (failed_to_start, Some("failed to start")),
            (with_code, Some("user stopped")),
        ];
        for (task, expected) in cases {
            assert_eq!(brief_failure_reason(&task).as_deref(), expected, "{task:?}");
        }
    }

    #[test]
    fn failed_container_exit_code_wins_over_the_stop_code_in_the_brief_reason() {
        let mut essential = stopped(
            Some("EssentialContainerExited"),
            Some("Essential container in task exited"),
        );
        essential.containers = vec![container(Some(1), None)];
        assert_eq!(
            brief_failure_reason(&essential).as_deref(),
            Some("app error")
        );
    }

    #[test]
    fn running_task_has_no_failure_reason_even_with_a_failed_container() {
        let running = task("RUNNING", vec![container(Some(137), None)]);
        assert_eq!(brief_failure_reason(&running), None);
    }

    #[test]
    fn task_list_entry_includes_failure_reason() {
        let stopped = task("STOPPED", vec![container(Some(137), None)]);
        let entry = task_list_entry(&stopped, None, &TimeZone::UTC);
        assert_eq!(entry.failure_reason.as_deref(), Some("SIGKILL"));
        assert_eq!(entry.short_id, "abc123de");
        assert_eq!(entry.family, "web");
        assert_eq!(entry.revision, "5");
        assert_eq!(entry.images, ["latest"]);
        assert_eq!(entry.status, "STOPPED");
        assert!(!entry.is_desired);
    }

    #[test]
    fn task_list_entry_has_no_failure_for_running() {
        let running = task("RUNNING", vec![container(None, None)]);
        let entry = task_list_entry(&running, Some(TASK_DEF_ARN), &TimeZone::UTC);
        assert_eq!(entry.failure_reason, None);
        assert!(entry.is_desired);
    }

    #[test]
    fn image_tag_is_whatever_follows_the_last_colon() {
        let cases = [
            ("nginx:latest", Some("latest")),
            ("nginx", None),
            ("", None),
            ("nginx:", Some("")),
            ("registry.example.com:5000/app", Some("5000/app")),
            ("registry.example.com:5000/app:v1", Some("v1")),
            ("repo/app@sha256:0123", Some("0123")),
        ];
        for (image, tag) in cases {
            let mut with_image = container(None, None);
            with_image.image = Some(image.to_owned());
            assert_eq!(
                image_tags(&[with_image]),
                tag.map(str::to_owned).into_iter().collect::<Vec<_>>(),
                "{image}"
            );
        }
        let mut no_image = container(None, None);
        no_image.image = None;
        assert_eq!(image_tags(&[no_image]), Vec::<String>::new());
    }

    #[test]
    fn task_list_entry_time_follows_the_zone_given() {
        let mut with_time = task("RUNNING", Vec::new());
        with_time.created_at = Some(ts("2024-12-31T22:05:09Z"));
        let utc = task_list_entry(&with_time, None, &TimeZone::UTC);
        let plus = task_list_entry(&with_time, None, &TimeZone::fixed(jiff::tz::offset(5)));
        assert_eq!(utc.created.as_deref(), Some("22:05:09"));
        assert_eq!(plus.created.as_deref(), Some("03:05:09"));
    }

    #[test]
    fn analyze_oom_kill_failure() {
        let analysis = analyze_container_failure("web-api", 137, Some(OOM));
        assert_eq!(
            analysis,
            FailureAnalysis::OutOfMemory {
                container: "web-api".to_owned()
            }
        );
        assert_eq!(analysis.tone(), Tone::Failure);
        assert!(analysis.text().to_lowercase().contains("memory"));
    }

    #[test]
    fn analyze_successful_completion() {
        let analysis = analyze_task_failure(None, None);
        assert_eq!(analysis, FailureAnalysis::Completed);
        assert_eq!(analysis.text(), "Task completed successfully");
        assert_eq!(analyze_task_failure(Some(""), Some("")), analysis);
    }

    #[test]
    fn analyze_container_failure_exit_codes() {
        let cases = [
            (137, Some("Task killed"), "sigkill", Tone::Failure),
            (139, None, "segmentation fault", Tone::Failure),
            (143, None, "stopped by sigterm", Tone::Warning),
            (
                1,
                Some("Application crashed"),
                "application error",
                Tone::Failure,
            ),
            (42, Some("Unknown error"), "exit code 42", Tone::Failure),
        ];
        for (code, reason, text, tone) in cases {
            let analysis = analyze_container_failure("container", code, reason);
            assert!(analysis.text().to_lowercase().contains(text), "{code}");
            assert_eq!(analysis.tone(), tone, "{code}");
        }
    }

    #[test]
    fn container_failure_text() {
        let cases = [
            (42, None, "Container 'c' failed with exit code 42"),
            (42, Some(""), "Container 'c' failed with exit code 42"),
            (
                42,
                Some("boom"),
                "Container 'c' failed with exit code 42 - boom",
            ),
            (
                137,
                Some("outofmemoryerror"),
                "Container 'c' killed by SIGKILL (OOM, manual kill, or timeout)",
            ),
            (
                1,
                Some(OOM),
                "Container 'c' application error (exit code 1)",
            ),
        ];
        for (code, reason, text) in cases {
            assert_eq!(
                analyze_container_failure("c", code, reason).text(),
                text,
                "{code} {reason:?}"
            );
        }
    }

    #[test]
    fn analyze_task_failure_stop_codes() {
        let cases = [
            (
                "TaskFailedToStart",
                "CannotPullContainerError: image not found",
                "pull container image",
            ),
            (
                "TaskFailedToStart",
                "ResourcesNotAvailable: insufficient memory",
                "insufficient resources",
            ),
            ("TaskFailedToStart", "Some other reason", "failed to start"),
            (
                "ServiceSchedulerInitiated",
                "Service scaling",
                "service scheduler",
            ),
            (
                "SpotInterruption",
                "EC2 spot instance reclaimed",
                "spot instance interruption",
            ),
            ("UserInitiated", "Stopped by admin", "manually stopped"),
        ];
        for (code, reason, text) in cases {
            let analysis = analyze_task_failure(Some(code), Some(reason));
            assert!(analysis.text().to_lowercase().contains(text), "{code}");
        }
    }

    #[test]
    fn generic_stop_text_keeps_pythons_spacing() {
        let cases = [
            (Some("X"), Some("why"), "Task stopped (X)  - why"),
            (Some("X"), None, "Task stopped (X) "),
            (None, Some("why"), "Task stopped  - why"),
            (Some(""), Some("why"), "Task stopped  - why"),
        ];
        for (code, reason, text) in cases {
            assert_eq!(
                analyze_task_failure(code, reason).text(),
                text,
                "{code:?} {reason:?}"
            );
        }
    }

    #[test]
    fn tone_follows_the_variant() {
        let named = |exit| FailureAnalysis::ContainerExit {
            container: "c".to_owned(),
            exit,
        };
        let cases = [
            (FailureAnalysis::Running, Tone::Success),
            (FailureAnalysis::Completed, Tone::Success),
            (
                FailureAnalysis::InTransition {
                    status: "PENDING".to_owned(),
                },
                Tone::Warning,
            ),
            (
                FailureAnalysis::SchedulerStopped { reason: None },
                Tone::Warning,
            ),
            (FailureAnalysis::SpotInterruption, Tone::Warning),
            (FailureAnalysis::UserStopped, Tone::Warning),
            (named(KnownExit::Sigterm), Tone::Warning),
            (
                FailureAnalysis::OutOfMemory {
                    container: "c".to_owned(),
                },
                Tone::Failure,
            ),
            (
                FailureAnalysis::ContainerFailed {
                    container: "c".to_owned(),
                    exit_code: 2,
                    reason: None,
                },
                Tone::Failure,
            ),
            (named(KnownExit::Sigkill), Tone::Failure),
            (named(KnownExit::Segfault), Tone::Failure),
            (named(KnownExit::AppError), Tone::Failure),
            (FailureAnalysis::ImagePullFailed, Tone::Failure),
            (FailureAnalysis::InsufficientResources, Tone::Failure),
            (
                FailureAnalysis::FailedToStart { reason: None },
                Tone::Failure,
            ),
            (
                FailureAnalysis::HealthCheckFailed {
                    reason: "x".to_owned(),
                },
                Tone::Failure,
            ),
            (
                FailureAnalysis::Stopped {
                    stop_code: None,
                    reason: None,
                },
                Tone::Failure,
            ),
        ];
        for (analysis, tone) in cases {
            assert_eq!(analysis.tone(), tone, "{analysis:?}");
        }
    }

    #[test]
    fn a_container_name_containing_failed_does_not_change_the_tone() {
        let analysis = analyze_container_failure("failed-proxy", 143, None);
        assert_eq!(analysis.tone(), Tone::Warning);
    }

    #[test]
    fn exit_143_is_described_as_stopped_by_sigterm() {
        assert_eq!(
            analyze_container_failure("web", 143, None).text(),
            "Container 'web' stopped by SIGTERM (exit code 143)"
        );
    }

    fn stopped_with_exit(stop_code: &str, reason: &str, exit_code: i32) -> Task {
        Task {
            containers: vec![container(Some(exit_code), None)],
            ..stopped(Some(stop_code), Some(reason))
        }
    }

    #[test]
    fn failed_health_checks_are_named_whatever_the_containers_exited_with() {
        let reason = "Task failed ELB health checks in (target-group arn:x)";
        let task = stopped_with_exit("ServiceSchedulerInitiated", reason, 143);
        let analysis = failure_analysis(&task);
        assert_eq!(
            analysis,
            FailureAnalysis::HealthCheckFailed {
                reason: reason.to_owned()
            }
        );
        assert_eq!(analysis.text(), reason);
        assert_eq!(analysis.tone(), Tone::Failure);
        assert_eq!(
            brief_failure_reason(&task).as_deref(),
            Some("health check failed")
        );
    }

    #[test]
    fn health_check_match_ignores_letter_case() {
        let task = stopped_with_exit("ServiceSchedulerInitiated", "Failed Health Check", 143);
        assert!(matches!(
            failure_analysis(&task),
            FailureAnalysis::HealthCheckFailed { .. }
        ));
    }

    #[test]
    fn a_scheduler_stop_shows_its_reason_and_outranks_the_container_exit() {
        let reason = "Scaling activity initiated by (deployment ecs-svc/1)";
        let task = stopped_with_exit("ServiceSchedulerInitiated", reason, 137);
        let analysis = failure_analysis(&task);
        assert_eq!(
            analysis,
            FailureAnalysis::SchedulerStopped {
                reason: Some(reason.to_owned())
            }
        );
        assert_eq!(
            analysis.text(),
            format!("Task stopped by service scheduler - {reason}")
        );
        assert_eq!(analysis.tone(), Tone::Warning);
        assert_eq!(
            brief_failure_reason(&task).as_deref(),
            Some("scheduler stopped")
        );
    }

    #[test]
    fn a_user_stop_outranks_the_container_exit() {
        let task = stopped_with_exit("UserInitiated", "Stopped by admin", 143);
        assert_eq!(failure_analysis(&task), FailureAnalysis::UserStopped);
    }

    #[test]
    fn every_external_stop_code_outranks_an_out_of_memory_container() {
        let codes = [
            "ServiceSchedulerInitiated",
            "UserInitiated",
            "SpotInterruption",
            "TerminationNotice",
            "InfrastructureHealth",
        ];
        for code in codes {
            let task = Task {
                containers: vec![
                    container(Some(0), None),
                    container(Some(137), Some("OutOfMemoryError: killed")),
                ],
                ..stopped(Some(code), Some("x"))
            };
            assert_eq!(
                failure_analysis(&task),
                analyze_task_failure(Some(code), Some("x")),
                "{code}"
            );
            assert_eq!(
                brief_failure_reason(&task),
                brief_stop_reason(Some(code), Some("x")),
                "{code}"
            );
            let failed = failure_view(&task, &TimeZone::UTC).failed_containers;
            assert_eq!(
                failed.iter().map(|c| c.exit_code).collect::<Vec<_>>(),
                [137],
                "{code}"
            );
        }
    }

    #[test]
    fn an_external_stop_on_a_running_task_stays_running() {
        let mut running = stopped_with_exit("UserInitiated", "x", 143);
        running.last_status = "RUNNING".to_owned();
        assert_eq!(failure_analysis(&running), FailureAnalysis::Running);
    }

    #[test]
    fn an_essential_container_exit_keeps_the_container_analysis() {
        let task = stopped_with_exit("EssentialContainerExited", "Essential container exited", 1);
        let analysis = failure_analysis(&task);
        assert!(matches!(analysis, FailureAnalysis::ContainerExit { .. }));
        assert_eq!(analysis.tone(), Tone::Failure);
    }

    #[test]
    fn failure_analysis_for_running_task() {
        let analysis = failure_analysis(&task("RUNNING", Vec::new()));
        assert_eq!(analysis, FailureAnalysis::Running);
        assert!(analysis.text().to_lowercase().contains("running"));
    }

    #[test]
    fn a_task_in_transition_without_a_reason_is_not_completed() {
        let analysis = failure_analysis(&task("PENDING", Vec::new()));
        assert_eq!(
            analysis,
            FailureAnalysis::InTransition {
                status: "PENDING".to_owned()
            }
        );
        assert_eq!(analysis.text(), "Task is PENDING");
        assert_eq!(analysis.tone(), Tone::Warning);
        assert_eq!(
            failure_analysis(&task("", Vec::new())).text(),
            "Task status is unknown"
        );
        assert_eq!(
            failure_analysis(&task("STOPPED", Vec::new())),
            FailureAnalysis::Completed
        );
    }

    #[test]
    fn a_stopping_task_is_analysed_by_its_reason_whatever_its_status() {
        let mut stopping = task("DEACTIVATING", Vec::new());
        stopping.stop_code = Some("ServiceSchedulerInitiated".to_owned());
        assert_eq!(
            failure_analysis(&stopping),
            FailureAnalysis::SchedulerStopped { reason: None }
        );
        let mut reason_only = task("PENDING", Vec::new());
        reason_only.stopped_reason = Some("why".to_owned());
        assert_eq!(
            failure_analysis(&reason_only),
            FailureAnalysis::Stopped {
                stop_code: None,
                reason: Some("why".to_owned())
            }
        );
        let failed = task("PENDING", vec![container(Some(1), None)]);
        assert!(matches!(
            failure_analysis(&failed),
            FailureAnalysis::ContainerExit { .. }
        ));
    }

    #[test]
    fn failure_analysis_container_failure() {
        let mut failed = stopped(
            Some("TaskFailedToStart"),
            Some("Essential container exited"),
        );
        failed.containers = vec![container(Some(1), Some("App crashed"))];
        let analysis = failure_analysis(&failed);
        assert_eq!(
            analysis,
            FailureAnalysis::ContainerExit {
                container: "web".to_owned(),
                exit: KnownExit::AppError
            }
        );
        assert!(analysis.text().to_lowercase().contains("application error"));
    }

    #[test]
    fn failure_analysis_task_level_failure() {
        let mut failed = stopped(Some("TaskFailedToStart"), Some("CannotPullContainerError"));
        failed.containers = vec![container(None, None)];
        let analysis = failure_analysis(&failed);
        assert_eq!(analysis, FailureAnalysis::ImagePullFailed);
        assert!(
            analysis
                .text()
                .to_lowercase()
                .contains("pull container image")
        );
    }

    #[test]
    fn failure_analysis_uses_the_first_failed_container_and_skips_zero_and_missing() {
        let mut first = container(Some(0), None);
        first.name = "ok".to_owned();
        let mut second = container(None, None);
        second.name = "unknown".to_owned();
        let mut third = container(Some(143), None);
        third.name = "bad".to_owned();
        let mut fourth = container(Some(1), None);
        fourth.name = "later".to_owned();
        let analysis = failure_analysis(&task("STOPPED", vec![first, second, third, fourth]));
        assert_eq!(
            analysis,
            FailureAnalysis::ContainerExit {
                container: "bad".to_owned(),
                exit: KnownExit::Sigterm
            }
        );
    }

    #[test]
    fn history_row_of_a_stopped_task_with_stop_code() {
        let mut stopped_task = stopped(
            Some("TaskFailedToStart"),
            Some("Essential container in task exited"),
        );
        stopped_task.created_at = Some(ts("2024-01-15T10:25:00Z"));
        stopped_task.containers = vec![container(Some(137), Some(OOM))];
        let row = history_row(&stopped_task, &TimeZone::UTC);
        assert_eq!(row.last_status, "STOPPED");
        assert_eq!(row.task_id, "abc123def456");
        assert_eq!(row.revision, "5");
        assert_eq!(row.created.as_deref(), Some("01/15 10:25"));
        assert_eq!(
            row.analysis,
            FailureAnalysis::OutOfMemory {
                container: "web".to_owned()
            }
        );
        assert_eq!(row.analysis.tone(), Tone::Failure);
    }

    #[test]
    fn history_row_of_a_running_task_has_no_failure_info() {
        let row = history_row(
            &task("RUNNING", vec![container(None, None)]),
            &TimeZone::UTC,
        );
        assert_eq!(row.created, None);
        assert_eq!(row.analysis, FailureAnalysis::Running);
        assert_eq!(row.analysis.tone(), Tone::Success);
    }

    #[test]
    fn failure_view_times_use_the_zone_and_list_only_failed_containers() {
        let mut stopped_task = stopped(Some("UserInitiated"), None);
        stopped_task.created_at = Some(ts("2024-01-15T10:25:00Z"));
        stopped_task.stopped_at = Some(ts("2024-01-15T10:30:00Z"));
        let mut failed = container(Some(42), Some("boom"));
        failed.name = "bad".to_owned();
        let mut silent = container(Some(2), Some(""));
        silent.name = "silent".to_owned();
        stopped_task.containers = vec![container(Some(0), None), failed, silent];
        let tokyo = TimeZone::fixed(jiff::tz::offset(9));
        let view = failure_view(&stopped_task, &tokyo);
        assert_eq!(view.created.as_deref(), Some("2024-01-15 19:25:00 +09:00"));
        assert_eq!(view.stopped.as_deref(), Some("2024-01-15 19:30:00 +09:00"));
        assert_eq!(
            view.failed_containers,
            [
                FailedContainer {
                    name: "bad".to_owned(),
                    exit_code: 42,
                    reason: Some("boom".to_owned())
                },
                FailedContainer {
                    name: "silent".to_owned(),
                    exit_code: 2,
                    reason: None
                },
            ]
        );
        assert_eq!(view.task_id, "abc123def456");
        assert_eq!(view.revision, "5");
        assert_eq!(view.stop_code.as_deref(), Some("UserInitiated"));
        assert_eq!(view.stopped_reason, None);
    }

    #[test]
    fn failure_view_names_the_health_check_above_a_container_exit() {
        let reason = "Task failed ELB health checks in (target-group arn:x)";
        let mut health = stopped(Some("ServiceSchedulerInitiated"), Some(reason));
        health.containers = vec![container(Some(143), None)];
        let view = failure_view(&health, &TimeZone::UTC);
        assert_eq!(view.analysis.text(), reason);
        assert_eq!(view.stop_code.as_deref(), Some("ServiceSchedulerInitiated"));
        assert_eq!(view.stopped_reason.as_deref(), Some(reason));
        let empty = failure_view(&stopped(Some(""), Some("")), &TimeZone::UTC);
        assert_eq!((empty.stop_code, empty.stopped_reason), (None, None));
    }

    #[test]
    fn recent_history_is_newest_first_and_stable_on_ties() {
        let tasks = [
            created("old", "STOPPED", Some("2024-01-15T10:01:00Z")),
            created("new", "STOPPED", Some("2024-01-15T10:05:00Z")),
            created("tie-a", "STOPPED", Some("2024-01-15T10:03:00Z")),
            created("tie-b", "STOPPED", Some("2024-01-15T10:03:00Z")),
        ];
        assert_eq!(order(&tasks), ["new", "tie-a", "tie-b", "old"]);
    }

    #[test]
    fn recent_history_returns_every_task() {
        let many: Vec<Task> = (0..12)
            .map(|i| {
                created(
                    &format!("t{i:02}"),
                    "STOPPED",
                    Some(&format!("2024-01-15T10:{i:02}:00Z")),
                )
            })
            .collect();
        let recent = recent_history(&many);
        assert_eq!(recent.len(), 12);
        assert_eq!(recent.first().map(|t| t.arn.as_str()), Some("t11"));
        assert_eq!(recent.last().map(|t| t.arn.as_str()), Some("t00"));
    }

    #[test]
    fn a_task_created_long_ago_that_stopped_last_sorts_first() {
        let mut long_lived = created("long-lived", "STOPPED", Some("2024-01-01T00:00:00Z"));
        long_lived.stopped_at = Some(ts("2024-01-15T10:09:00Z"));
        let mut quick = created("quick", "STOPPED", Some("2024-01-15T10:05:00Z"));
        quick.stopped_at = Some(ts("2024-01-15T10:06:00Z"));
        let running = created("running", "RUNNING", Some("2024-01-15T10:07:00Z"));
        assert_eq!(
            order(&[quick, running, long_lived]),
            ["long-lived", "running", "quick"]
        );
    }

    #[test]
    fn tasks_without_any_time_sort_last() {
        let tasks = [
            created("none", "STOPPED", None),
            created("timed", "STOPPED", Some("2024-01-15T10:01:00Z")),
        ];
        assert_eq!(order(&tasks), ["timed", "none"]);
    }

    #[test]
    fn history_summary_counts_running_stopped_and_in_transition() {
        let tasks = [
            created("a", "RUNNING", None),
            created("b", "STOPPED", None),
            created("c", "PENDING", None),
            created("d", "DEPROVISIONING", None),
            created("e", "STOPPED", None),
        ];
        let refs: Vec<&Task> = tasks.iter().collect();
        assert_eq!(
            history_summary(&refs),
            HistorySummary {
                running: 1,
                stopped: 2,
                in_transition: 2
            }
        );
    }

    #[test]
    fn task_details_projects_the_definition_containers() {
        let definition = TaskDefinition {
            arn: TASK_DEF_ARN.to_owned(),
            family: "web".to_owned(),
            revision: 5,
            cpu: None,
            memory: None,
            containers: vec![ContainerDefinition {
                name: "web".to_owned(),
                image: "nginx:latest".to_owned(),
                cpu: Some(256),
                memory: None,
                memory_reservation: Some(128),
                environment: BTreeMap::new(),
                secrets: BTreeMap::new(),
                port_mappings: Vec::new(),
                mount_points: Vec::new(),
                command: None,
                entry_point: None,
                log_driver: None,
                log_options: BTreeMap::new(),
            }],
            volumes: Vec::new(),
        };
        let mut running = task("RUNNING", Vec::new());
        running.created_at = Some(ts("2024-03-10T12:34:56Z"));
        running.started_at = Some(ts("2024-03-10T12:35:00Z"));
        let kolkata = TimeZone::get("Asia/Kolkata").unwrap();
        let details = task_details(&running, &definition, Some(TASK_DEF_ARN), &kolkata);
        assert_eq!(details.arn, TASK_ARN);
        assert_eq!(details.family, "web");
        assert_eq!(details.revision, "5");
        assert!(details.is_desired_version);
        assert_eq!(details.status, "RUNNING");
        assert_eq!(
            details.created.as_deref(),
            Some("2024-03-10 18:04:56 +05:30")
        );
        assert_eq!(
            details.started.as_deref(),
            Some("2024-03-10 18:05:00 +05:30")
        );
        assert_eq!(
            details.containers,
            [DetailContainer {
                name: "web".to_owned(),
                image: "nginx:latest".to_owned(),
                cpu: Some(256),
                memory: None,
                memory_reservation: Some(128),
            }]
        );
        let outdated = task_details(&running, &definition, None, &TimeZone::UTC);
        assert!(!outdated.is_desired_version);
    }
}
