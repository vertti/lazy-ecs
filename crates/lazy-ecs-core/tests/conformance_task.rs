#[cfg(test)]
pub mod common;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lazy_ecs_core::task::{
        FailureAnalysis, Task, TaskContainer, Tone, analyze_container_failure,
        analyze_task_failure, brief_exit_reason, brief_failure_reason, brief_stop_reason,
        failure_analysis, failure_view, history_row, history_summary, recent_history, task_details,
        task_list_entry,
    };
    use lazy_ecs_core::taskdef::{ContainerDefinition, TaskDefinition};
    use lazy_ecs_core::time::{TimeZone, Timestamp};
    use serde_json::{Value, json};

    use super::common::{Case, replay, str_arg};

    type Outcome = Result<Value, String>;

    fn text(value: &Value, key: &str) -> Option<String> {
        value.get(key).and_then(Value::as_str).map(str::to_owned)
    }

    fn int(value: &Value, key: &str) -> Result<Option<i32>, String> {
        value
            .get(key)
            .and_then(Value::as_i64)
            .map_or(Ok(None), |number| {
                i32::try_from(number)
                    .map(Some)
                    .map_err(|err| format!("{key}: {err}"))
            })
    }

    fn timestamp(value: &Value, key: &str) -> Result<Option<Timestamp>, String> {
        text(value, key)
            .map(|text| text.parse().map_err(|err| format!("{key}: {err}")))
            .transpose()
    }

    fn container(value: &Value) -> Result<TaskContainer, String> {
        Ok(TaskContainer {
            name: text(value, "name").unwrap_or_default(),
            image: text(value, "image"),
            exit_code: int(value, "exitCode")?,
            reason: text(value, "reason"),
            health_status: text(value, "healthStatus"),
            last_status: text(value, "lastStatus"),
        })
    }

    fn task(value: &Value) -> Result<Task, String> {
        let containers = value
            .get("containers")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(container)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Task {
            arn: text(value, "taskArn").ok_or("no taskArn")?,
            task_definition_arn: text(value, "taskDefinitionArn").ok_or("no taskDefinitionArn")?,
            last_status: text(value, "lastStatus").unwrap_or_default(),
            desired_status: text(value, "desiredStatus").unwrap_or_default(),
            stop_code: text(value, "stopCode"),
            stopped_reason: text(value, "stoppedReason"),
            created_at: timestamp(value, "createdAt")?,
            started_at: timestamp(value, "startedAt")?,
            stopped_at: timestamp(value, "stoppedAt")?,
            containers,
        })
    }

    fn definition(value: &Value) -> Result<TaskDefinition, String> {
        let containers = value
            .get("containerDefinitions")
            .and_then(Value::as_array)
            .ok_or("no containerDefinitions")?
            .iter()
            .map(|def| {
                Ok(ContainerDefinition {
                    name: text(def, "name").ok_or("no name")?,
                    image: text(def, "image").ok_or("no image")?,
                    cpu: int(def, "cpu")?,
                    memory: int(def, "memory")?,
                    memory_reservation: int(def, "memoryReservation")?,
                    environment: BTreeMap::new(),
                    secrets: BTreeMap::new(),
                    port_mappings: Vec::new(),
                    mount_points: Vec::new(),
                    command: None,
                    entry_point: None,
                    log_driver: None,
                    log_options: BTreeMap::new(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(TaskDefinition {
            arn: String::new(),
            family: String::new(),
            revision: 0,
            cpu: None,
            memory: None,
            containers,
            volumes: Vec::new(),
        })
    }

    fn arg(case: &Case, index: usize) -> Result<&Value, String> {
        case.args
            .get(index)
            .ok_or_else(|| format!("{}: no argument {index}", case.function))
    }

    fn task_arg(case: &Case, index: usize) -> Result<Task, String> {
        task(arg(case, index)?)
    }

    fn optional_str(case: &Case, index: usize) -> Result<Option<&str>, String> {
        Ok(arg(case, index)?.as_str())
    }

    fn exit_code(case: &Case, index: usize) -> Result<i32, String> {
        arg(case, index)?
            .as_i64()
            .and_then(|number| i32::try_from(number).ok())
            .ok_or_else(|| format!("{}: argument {index} is not an i32", case.function))
    }

    fn tone_name(analysis: &FailureAnalysis) -> &'static str {
        match analysis.tone() {
            Tone::Success => "green",
            Tone::Failure => "red",
            Tone::Warning => "yellow",
        }
    }

    fn list_entry(case: &Case) -> Outcome {
        let task = task_arg(case, 0)?;
        let desired = optional_str(case, 1)?;
        let entry = task_list_entry(&task, desired, &TimeZone::UTC);
        if entry.created.is_some() {
            return Err("created time is not recorded".to_owned());
        }
        let images = if entry.images.is_empty() {
            "unknown".to_owned()
        } else {
            entry.images.join(", ")
        };
        let failure = entry
            .failure_reason
            .as_deref()
            .map_or_else(String::new, |reason| format!(" - {reason}"));
        let name = format!(
            "v{} {} ({}) - {images} - unknown{failure}",
            entry.revision, entry.family, entry.short_id
        );
        Ok(json!({
            "name": name,
            "value": entry.arn,
            "task_def_arn": entry.task_definition_arn,
            "is_desired": entry.is_desired,
            "revision": entry.revision,
            "images": entry.images,
            "failure_reason": entry.failure_reason,
        }))
    }

    fn row(case: &Case) -> Outcome {
        let row = history_row(&task_arg(case, 0)?, &TimeZone::UTC);
        Ok(json!({
            "status": row.last_status,
            "task_id": row.task_id,
            "revision": format!("v{}", row.revision),
            "tone": tone_name(&row.analysis),
            "text": row.analysis.text(),
        }))
    }

    fn failure(case: &Case) -> Outcome {
        let view = failure_view(&task_arg(case, 0)?, &TimeZone::UTC);
        let failed: Vec<Value> = view
            .failed_containers
            .iter()
            .map(|c| json!({"name": c.name, "exit_code": c.exit_code, "reason": c.reason}))
            .collect();
        Ok(json!({
            "task_id": view.task_id,
            "revision": view.revision,
            "analysis": view.analysis.text(),
            "failed_containers": failed,
        }))
    }

    fn details(case: &Case) -> Outcome {
        let task = task_arg(case, 0)?;
        let definition = definition(arg(case, 1)?)?;
        let view = task_details(&task, &definition, optional_str(case, 2)?, &TimeZone::UTC);
        let containers: Vec<Value> = view
            .containers
            .iter()
            .map(|c| {
                json!({
                    "name": c.name,
                    "image": c.image,
                    "cpu": c.cpu,
                    "memory": c.memory,
                    "memoryReservation": c.memory_reservation,
                })
            })
            .collect();
        Ok(json!({
            "task_arn": view.arn,
            "task_definition_name": view.family,
            "task_definition_revision": view.revision,
            "is_desired_version": view.is_desired_version,
            "task_status": view.status,
            "containers": containers,
        }))
    }

    fn history(case: &Case) -> Outcome {
        let tasks = arg(case, 0)?
            .as_array()
            .ok_or("history is not a list")?
            .iter()
            .map(task)
            .collect::<Result<Vec<_>, _>>()?;
        let recent = recent_history(&tasks);
        let summary = history_summary(&recent);
        let order: Vec<&str> = recent.iter().map(|t| t.arn.as_str()).collect();
        Ok(json!({
            "order": order,
            "showing": recent.len(),
            "fetched": tasks.len(),
            "running": summary.running,
            "stopped": summary.stopped,
        }))
    }

    fn run(case: &Case) -> Outcome {
        let string = |value: Option<String>| value.map_or(Value::Null, Value::String);
        match case.function.as_str() {
            "_get_brief_exit_reason" => Ok(Value::String(brief_exit_reason(exit_code(case, 0)?))),
            "_get_brief_stop_reason" => Ok(string(brief_stop_reason(optional_str(case, 0)?, None))),
            "_get_brief_failure_reason" => Ok(string(brief_failure_reason(&task_arg(case, 0)?))),
            "create_task_info" => list_entry(case),
            "get_task_failure_analysis" => {
                Ok(Value::String(failure_analysis(&task_arg(case, 0)?).text()))
            }
            "analyze_container_failure" => Ok(Value::String(
                analyze_container_failure(
                    str_arg(case, 0),
                    exit_code(case, 1)?,
                    optional_str(case, 2)?,
                )
                .text(),
            )),
            "analyze_task_failure" => Ok(Value::String(
                analyze_task_failure(optional_str(case, 0)?, optional_str(case, 1)?).text(),
            )),
            "format_task_row" => row(case),
            "display_failure_analysis" => failure(case),
            "get_task_details" => details(case),
            "display_task_history" => history(case),
            other => Err(format!("unknown function {other}")),
        }
    }

    #[test]
    fn task_matches_python() {
        replay("task", run);
    }
}
