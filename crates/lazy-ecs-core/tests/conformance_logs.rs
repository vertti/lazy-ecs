#[cfg(test)]
pub mod common;

#[cfg(test)]
mod tests {
    use lazy_ecs_core::logs::{
        LogEvent, LogEventKey, rank_log_groups, score_log_group_name, tokenize_match_terms,
    };
    use lazy_ecs_core::time::TimeZone;
    use serde_json::Value;

    use super::common::{Case, replay, str_arg};

    fn opt_str(case: &Case, index: usize) -> Result<Option<&str>, String> {
        match case.args.get(index) {
            Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            _ => Err(format!("argument {index} is not a string or null")),
        }
    }

    fn event(case: &Case) -> Result<LogEvent, String> {
        let timestamp_ms = match case.args.first() {
            Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().ok_or("timestamp is not an integer")?),
            None => return Err("missing timestamp".to_owned()),
        };
        Ok(LogEvent {
            timestamp_ms,
            message: str_arg(case, 1).to_owned(),
            event_id: opt_str(case, 2)?.map(str::to_owned),
        })
    }

    fn strings(case: &Case) -> Result<Vec<String>, String> {
        case.args
            .first()
            .and_then(Value::as_array)
            .ok_or("argument 0 is not an array")?
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| "not a string".to_owned())
            })
            .collect()
    }

    fn run(case: &Case) -> Result<Value, String> {
        match case.function.as_str() {
            "tokenize_match_terms" => Ok(tokenize_match_terms(str_arg(case, 0))
                .into_iter()
                .map(Value::String)
                .collect()),
            "score_log_group_name" => Ok(Value::from(score_log_group_name(
                str_arg(case, 0),
                str_arg(case, 1),
                str_arg(case, 2),
                opt_str(case, 3)?,
                opt_str(case, 4)?,
            ))),
            "rank_log_groups" => Ok(rank_log_groups(
                &strings(case)?,
                str_arg(case, 1),
                str_arg(case, 2),
                opt_str(case, 3)?,
                opt_str(case, 4)?,
            )
            .into_iter()
            .map(Value::String)
            .collect()),
            "log_event_key" => Ok(match event(case)?.key() {
                LogEventKey::Id(id) => Value::String(id),
                LogEventKey::Content(timestamp, message) => Value::Array(vec![
                    timestamp.map_or(Value::Null, Value::from),
                    Value::String(message),
                ]),
            }),
            "format_without_clock" => Ok(Value::String(event(case)?.format(&TimeZone::UTC))),
            other => Err(format!("unknown function {other}")),
        }
    }

    #[test]
    fn logs_match_python() {
        replay("logs", run);
    }
}
