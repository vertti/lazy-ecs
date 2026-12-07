#[cfg(test)]
pub mod common;

#[cfg(test)]
mod tests {
    use lazy_ecs_core::service::{
        EventCategory, Service, ServiceEvent, ServiceHealth, categorize_event, service_label,
        sort_events_newest_first,
    };
    use lazy_ecs_core::time::Timestamp;
    use serde_json::{Value, json};

    use super::common::{Case, replay, str_arg};

    fn int_arg(case: &Case, index: usize) -> i32 {
        case.args
            .get(index)
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or_else(|| panic!("{}: argument {index} is not an i32", case.function))
    }

    fn parse_events(case: &Case) -> Vec<ServiceEvent> {
        let list = case
            .args
            .first()
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("{}: argument 0 is not a list", case.function));
        list.iter()
            .map(|item| ServiceEvent {
                id: item[0].as_str().unwrap_or_default().to_owned(),
                created_at: item[1]
                    .as_i64()
                    .map(|s| Timestamp::from_second(s).unwrap_or_else(|err| panic!("{err}"))),
                message: String::new(),
            })
            .collect()
    }

    fn category_name(category: EventCategory) -> &'static str {
        match category {
            EventCategory::Failure => "failure",
            EventCategory::Deployment => "deployment",
            EventCategory::Scaling => "scaling",
            EventCategory::Other => "other",
        }
    }

    fn run(case: &Case) -> Result<Value, String> {
        match case.function.as_str() {
            "determine_service_status" => {
                let health = ServiceHealth::from_counts(
                    int_arg(case, 0),
                    int_arg(case, 1),
                    int_arg(case, 2),
                );
                Ok(json!(health.as_str()))
            }
            "create_service_info" => {
                let service = Service {
                    name: str_arg(case, 0).to_owned(),
                    running: int_arg(case, 1),
                    desired: int_arg(case, 2),
                    pending: int_arg(case, 3),
                    task_definition_arn: None,
                    events: Vec::new(),
                };
                let label = service_label(&service);
                Ok(json!({
                    "service_name": label.name,
                    "status": label.health.as_str(),
                    "running_count": label.running,
                    "desired_count": label.desired,
                    "pending_count": label.pending,
                }))
            }
            "_categorize_event" => Ok(json!(category_name(categorize_event(str_arg(case, 0))))),
            "sort_events" => {
                let mut events = parse_events(case);
                sort_events_newest_first(&mut events);
                Ok(json!(
                    events.iter().map(|e| e.id.as_str()).collect::<Vec<_>>()
                ))
            }
            "sort_events_aware" => {
                let mut events = parse_events(case);
                sort_events_newest_first(&mut events);
                let ids: Vec<&str> = events.iter().map(|e| e.id.as_str()).collect();
                if case.expected == Err("TypeError".to_owned()) {
                    // The reference raises on a missing time next to an aware one; Rust sorts it last.
                    return if ids == ["dated", "missing"] {
                        Err("TypeError".to_owned())
                    } else {
                        Err(format!(
                            "a missing time must sort last: expected dated, missing; got {ids:?}"
                        ))
                    };
                }
                Ok(json!(ids))
            }
            other => Err(format!("unknown function {other}")),
        }
    }

    #[test]
    fn service_matches_python() {
        replay("service", run);
    }
}
