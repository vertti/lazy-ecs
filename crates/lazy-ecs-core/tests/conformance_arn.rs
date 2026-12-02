#[cfg(test)]
pub mod common;

#[cfg(test)]
mod tests {
    use lazy_ecs_core::arn::{
        extract_name_from_arn, extract_task_def_family, extract_task_def_revision, extract_task_id,
        short_task_id, task_id,
    };
    use serde_json::Value;

    use super::common::{Case, replay, str_arg};

    fn run(case: &Case) -> Result<Value, String> {
        let arg = str_arg(case, 0);
        let text = match case.function.as_str() {
            "extract_name_from_arn" => extract_name_from_arn(arg).to_owned(),
            "extract_task_id" => {
                let Some(length) = case
                    .args
                    .get(1)
                    .and_then(Value::as_u64)
                    .and_then(|n| usize::try_from(n).ok())
                else {
                    return Err("extract_task_id needs a length".to_owned());
                };
                extract_task_id(arg, length)
            }
            "task_id" => task_id(arg).to_owned(),
            "short_task_id" => short_task_id(arg),
            "extract_task_def_family" => extract_task_def_family(arg).to_owned(),
            "extract_task_def_revision" => extract_task_def_revision(arg).to_owned(),
            other => return Err(format!("unknown function {other}")),
        };
        Ok(Value::String(text))
    }

    #[test]
    fn arn_matches_python() {
        replay("arn", run);
    }
}
