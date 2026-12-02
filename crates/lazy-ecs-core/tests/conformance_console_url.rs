#[cfg(test)]
pub mod common;

#[cfg(test)]
mod tests {
    use lazy_ecs_core::console_url::{build_cluster_url, build_service_url, build_task_url};
    use serde_json::Value;

    use super::common::{Case, replay, str_arg};

    fn run(case: &Case) -> Result<Value, String> {
        let url = match case.function.as_str() {
            "build_cluster_url" => build_cluster_url(str_arg(case, 0), str_arg(case, 1)),
            "build_service_url" => {
                build_service_url(str_arg(case, 0), str_arg(case, 1), str_arg(case, 2))
            }
            "build_task_url" => {
                build_task_url(str_arg(case, 0), str_arg(case, 1), str_arg(case, 2))
            }
            other => return Err(format!("unknown function {other}")),
        };
        Ok(Value::String(url))
    }

    #[test]
    fn console_url_matches_python() {
        replay("console_url", run);
    }
}
