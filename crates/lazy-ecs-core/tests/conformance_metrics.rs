#[cfg(test)]
pub mod common;

#[cfg(test)]
mod tests {
    use lazy_ecs_core::metrics::{
        MetricPoint, MetricStatistics, format_metrics_display, metric_statistics,
    };
    use lazy_ecs_core::time::Timestamp;
    use serde_json::{Map, Value, json};

    use super::common::{Case, replay};

    fn number(object: &Map<String, Value>, key: &str) -> Option<f64> {
        object.get(key).and_then(Value::as_f64)
    }

    fn points(case: &Case) -> Result<Vec<MetricPoint>, String> {
        let items = case
            .args
            .first()
            .and_then(Value::as_array)
            .ok_or("argument 0 is not an array")?;
        items
            .iter()
            .map(|item| {
                let object = item.as_object().ok_or("datapoint is not an object")?;
                let at = object
                    .get("at")
                    .and_then(Value::as_str)
                    .ok_or("datapoint has no at")?
                    .parse::<Timestamp>()
                    .map_err(|err| err.to_string())?;
                Ok(MetricPoint {
                    at,
                    average: number(object, "Average"),
                    maximum: number(object, "Maximum"),
                    minimum: number(object, "Minimum"),
                })
            })
            .collect()
    }

    fn stats_arg(case: &Case, index: usize) -> Result<MetricStatistics, String> {
        let object = case
            .args
            .get(index)
            .and_then(Value::as_object)
            .ok_or("statistics argument is not an object")?;
        let field = |key: &str| number(object, key).ok_or_else(|| format!("no {key}"));
        Ok(MetricStatistics {
            current: field("current")?,
            average: field("average")?,
            maximum: field("maximum")?,
            minimum: field("minimum")?,
        })
    }

    fn run(case: &Case) -> Result<Value, String> {
        match case.function.as_str() {
            "metric_statistics" => Ok(metric_statistics(&points(case)?).map_or(Value::Null, |s| {
                json!({
                    "current": s.current,
                    "average": s.average,
                    "maximum": s.maximum,
                    "minimum": s.minimum,
                })
            })),
            "format_metrics_display" => Ok(format_metrics_display(
                &stats_arg(case, 0)?,
                &stats_arg(case, 1)?,
            )
            .into_iter()
            .map(Value::String)
            .collect()),
            other => Err(format!("unknown function {other}")),
        }
    }

    #[test]
    fn metrics_match_python() {
        replay("metrics", run);
    }
}
