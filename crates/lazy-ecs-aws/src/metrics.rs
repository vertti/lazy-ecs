use aws_sdk_cloudwatch::operation::get_metric_statistics::builders::GetMetricStatisticsFluentBuilder;
use aws_sdk_cloudwatch::primitives::DateTime;
use aws_sdk_cloudwatch::types::{Datapoint, Dimension, Statistic};
use futures_util::future::try_join;
use lazy_ecs_core::metrics::{MetricPoint, ServiceMetrics};
use lazy_ecs_core::time::Timestamp;

use crate::config::Aws;
use crate::ecs_convert;
use crate::error::{self, AwsError};

const NAMESPACE: &str = "AWS/ECS";
const PERIOD_SECONDS: i32 = 300;
const SECONDS_PER_HOUR: i64 = 3600;

impl Aws {
    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn service_metrics(
        &self,
        cluster: &str,
        service: &str,
        hours: u32,
    ) -> Result<ServiceMetrics, AwsError> {
        let query = Query {
            cluster,
            service,
            hours,
            now: Timestamp::now(),
        };
        fetch(&self.metrics, &query).await
    }
}

struct Query<'a> {
    cluster: &'a str,
    service: &'a str,
    hours: u32,
    now: Timestamp,
}

async fn fetch(
    client: &aws_sdk_cloudwatch::Client,
    query: &Query<'_>,
) -> Result<ServiceMetrics, AwsError> {
    let (cpu, memory) = try_join(
        fetch_metric(client, query, "CPUUtilization"),
        fetch_metric(client, query, "MemoryUtilization"),
    )
    .await?;
    Ok(ServiceMetrics { cpu, memory })
}

async fn fetch_metric(
    client: &aws_sdk_cloudwatch::Client,
    query: &Query<'_>,
    metric: &str,
) -> Result<Vec<MetricPoint>, AwsError> {
    let output = metric_request(client, query, metric)
        .send()
        .await
        .map_err(|err| error::from_sdk("GetMetricStatistics", err))?;
    Ok(sorted_points(output.datapoints()))
}

fn metric_request(
    client: &aws_sdk_cloudwatch::Client,
    query: &Query<'_>,
    metric: &str,
) -> GetMetricStatisticsFluentBuilder {
    let now = query.now;
    let (cluster, service) = (query.cluster, query.service);
    let start_secs = now
        .as_second()
        .saturating_sub(i64::from(query.hours).saturating_mul(SECONDS_PER_HOUR));
    let nanos = u32::try_from(now.subsec_nanosecond()).unwrap_or_default();
    client
        .get_metric_statistics()
        .namespace(NAMESPACE)
        .metric_name(metric)
        .dimensions(dimension("ClusterName", cluster))
        .dimensions(dimension("ServiceName", service))
        .start_time(DateTime::from_secs_and_nanos(start_secs, nanos))
        .end_time(DateTime::from_secs_and_nanos(now.as_second(), nanos))
        .period(PERIOD_SECONDS)
        .statistics(Statistic::Average)
        .statistics(Statistic::Maximum)
        .statistics(Statistic::Minimum)
}

fn dimension(name: &str, value: &str) -> Dimension {
    Dimension::builder().name(name).value(value).build()
}

fn point_from_sdk(datapoint: &Datapoint) -> MetricPoint {
    MetricPoint {
        at: datapoint
            .timestamp()
            .and_then(ecs_convert::timestamp)
            .unwrap_or(Timestamp::MIN),
        average: datapoint.average(),
        maximum: datapoint.maximum(),
        minimum: datapoint.minimum(),
    }
}

fn sorted_points(datapoints: &[Datapoint]) -> Vec<MetricPoint> {
    let mut points: Vec<MetricPoint> = datapoints.iter().map(point_from_sdk).collect();
    points.sort_by_key(|point| point.at);
    points
}

#[cfg(test)]
mod tests {
    use aws_sdk_cloudwatch::config::retry::RetryConfig;
    use aws_sdk_cloudwatch::error::ErrorMetadata;
    use aws_sdk_cloudwatch::operation::get_metric_statistics::{
        GetMetricStatisticsError, GetMetricStatisticsInput, GetMetricStatisticsOutput,
    };
    use aws_smithy_mocks::{RuleMode, mock, mock_client};
    use lazy_ecs_core::error::AwsErrorKind;

    use super::*;

    fn now() -> Timestamp {
        Timestamp::new(1_700_000_000, 0).unwrap()
    }

    fn query(hours: u32) -> Query<'static> {
        Query {
            cluster: "prod",
            service: "web",
            hours,
            now: now(),
        }
    }

    fn datapoint(secs: i64, average: Option<f64>) -> Datapoint {
        let mut builder = Datapoint::builder().timestamp(DateTime::from_secs(secs));
        if let Some(average) = average {
            builder = builder
                .average(average)
                .maximum(average + 1.0)
                .minimum(average - 1.0);
        }
        builder.build()
    }

    fn output(datapoints: Vec<Datapoint>) -> GetMetricStatisticsOutput {
        GetMetricStatisticsOutput::builder()
            .set_datapoints(Some(datapoints))
            .build()
    }

    fn is_metric(request: &GetMetricStatisticsInput, name: &str) -> bool {
        request.metric_name() == Some(name)
    }

    #[test]
    fn request_carries_namespace_dimensions_period_statistics_and_window() {
        let client = mock_client!(aws_sdk_cloudwatch, RuleMode::Sequential, &[]);
        let request = metric_request(&client, &query(3), "CPUUtilization");
        let input = request.as_input();
        assert_eq!(input.get_namespace().as_deref(), Some("AWS/ECS"));
        assert_eq!(input.get_metric_name().as_deref(), Some("CPUUtilization"));
        let dimensions: Vec<(Option<&str>, Option<&str>)> = input
            .get_dimensions()
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|d| (d.name(), d.value()))
            .collect();
        assert_eq!(
            dimensions,
            [
                (Some("ClusterName"), Some("prod")),
                (Some("ServiceName"), Some("web"))
            ]
        );
        assert_eq!(input.get_period(), &Some(300));
        assert_eq!(
            input.get_statistics().as_deref(),
            Some(&[Statistic::Average, Statistic::Maximum, Statistic::Minimum][..])
        );
        assert_eq!(
            input.get_end_time(),
            &Some(DateTime::from_secs(1_700_000_000))
        );
        assert_eq!(
            input.get_start_time(),
            &Some(DateTime::from_secs(1_700_000_000 - 3 * 3600))
        );
    }

    #[test]
    fn both_requests_carry_the_same_window_with_fractional_seconds() {
        let client = mock_client!(aws_sdk_cloudwatch, RuleMode::Sequential, &[]);
        let query = Query {
            cluster: "prod",
            service: "web",
            hours: 3,
            now: "2023-11-14T22:15:00.5Z".parse().unwrap(),
        };
        let start: Timestamp = "2023-11-14T19:15:00.5Z".parse().unwrap();
        let end: Timestamp = "2023-11-14T22:15:00.5Z".parse().unwrap();
        for metric in ["CPUUtilization", "MemoryUtilization"] {
            let request = metric_request(&client, &query, metric);
            let input = request.as_input();
            let window = (
                input
                    .get_start_time()
                    .as_ref()
                    .and_then(ecs_convert::timestamp),
                input
                    .get_end_time()
                    .as_ref()
                    .and_then(ecs_convert::timestamp),
            );
            assert_eq!(window, (Some(start), Some(end)), "{metric}");
        }
    }

    fn access_denied() -> GetMetricStatisticsError {
        GetMetricStatisticsError::generic(
            ErrorMetadata::builder()
                .code("AccessDenied")
                .message("no")
                .build(),
        )
    }

    #[tokio::test]
    async fn memory_failure_after_cpu_success_is_an_error() {
        let cpu = mock!(aws_sdk_cloudwatch::Client::get_metric_statistics)
            .match_requests(|r| is_metric(r, "CPUUtilization"))
            .then_output(|| output(vec![datapoint(100, Some(10.0))]));
        let memory = mock!(aws_sdk_cloudwatch::Client::get_metric_statistics)
            .match_requests(|r| is_metric(r, "MemoryUtilization"))
            .then_error(access_denied);
        let client = mock_client!(
            aws_sdk_cloudwatch,
            RuleMode::MatchAny,
            &[&cpu, &memory],
            |c| { c.retry_config(RetryConfig::disabled()) }
        );
        let err = fetch(&client, &query(1)).await.unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
    }

    #[tokio::test]
    async fn cpu_failure_after_memory_success_is_an_error() {
        let cpu = mock!(aws_sdk_cloudwatch::Client::get_metric_statistics)
            .match_requests(|r| is_metric(r, "CPUUtilization"))
            .then_error(access_denied);
        let memory = mock!(aws_sdk_cloudwatch::Client::get_metric_statistics)
            .match_requests(|r| is_metric(r, "MemoryUtilization"))
            .then_output(|| output(vec![datapoint(100, Some(50.0))]));
        let client = mock_client!(
            aws_sdk_cloudwatch,
            RuleMode::MatchAny,
            &[&cpu, &memory],
            |c| { c.retry_config(RetryConfig::disabled()) }
        );
        let err = fetch(&client, &query(1)).await.unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
    }

    #[tokio::test]
    async fn both_metrics_are_returned() {
        let cpu = mock!(aws_sdk_cloudwatch::Client::get_metric_statistics)
            .match_requests(|r| is_metric(r, "CPUUtilization"))
            .then_output(|| output(vec![datapoint(100, Some(10.0))]));
        let memory = mock!(aws_sdk_cloudwatch::Client::get_metric_statistics)
            .match_requests(|r| is_metric(r, "MemoryUtilization"))
            .then_output(|| output(vec![datapoint(100, Some(50.0))]));
        let client = mock_client!(aws_sdk_cloudwatch, RuleMode::MatchAny, &[&cpu, &memory]);
        let metrics = fetch(&client, &query(1)).await.unwrap();
        assert_eq!(metrics.cpu.len(), 1);
        assert_eq!(metrics.cpu.first().and_then(|p| p.average), Some(10.0));
        assert_eq!(metrics.cpu.first().and_then(|p| p.maximum), Some(11.0));
        assert_eq!(metrics.cpu.first().and_then(|p| p.minimum), Some(9.0));
        assert_eq!(metrics.memory.first().and_then(|p| p.average), Some(50.0));
    }

    #[tokio::test]
    async fn empty_result_gives_empty_series() {
        let rule =
            mock!(aws_sdk_cloudwatch::Client::get_metric_statistics).then_output(|| output(vec![]));
        let client = mock_client!(aws_sdk_cloudwatch, RuleMode::MatchAny, &[&rule]);
        let metrics = fetch(&client, &query(1)).await.unwrap();
        assert_eq!(metrics.cpu, []);
        assert_eq!(metrics.memory, []);
    }

    #[tokio::test]
    async fn unsorted_datapoints_come_back_oldest_first() {
        let rule = mock!(aws_sdk_cloudwatch::Client::get_metric_statistics).then_output(|| {
            output(vec![
                datapoint(300, Some(3.0)),
                datapoint(100, Some(1.0)),
                datapoint(200, Some(2.0)),
            ])
        });
        let client = mock_client!(aws_sdk_cloudwatch, RuleMode::MatchAny, &[&rule]);
        let metrics = fetch(&client, &query(1)).await.unwrap();
        let averages: Vec<Option<f64>> = metrics.cpu.iter().map(|p| p.average).collect();
        assert_eq!(averages, [Some(1.0), Some(2.0), Some(3.0)]);
    }

    #[test]
    fn datapoint_without_statistics_keeps_none() {
        let points = sorted_points(&[datapoint(100, None)]);
        assert_eq!(
            points,
            [MetricPoint {
                at: Timestamp::new(100, 0).unwrap(),
                average: None,
                maximum: None,
                minimum: None,
            }]
        );
    }

    #[test]
    fn datapoint_without_timestamp_sorts_first() {
        let bare = Datapoint::builder().average(1.0).build();
        let points = sorted_points(&[datapoint(100, Some(2.0)), bare]);
        assert_eq!(points.first().map(|p| p.at), Some(Timestamp::MIN));
    }

    #[tokio::test]
    async fn service_error_is_mapped() {
        let rule = mock!(aws_sdk_cloudwatch::Client::get_metric_statistics).then_error(|| {
            GetMetricStatisticsError::generic(
                ErrorMetadata::builder()
                    .code("AccessDenied")
                    .message("no")
                    .build(),
            )
        });
        let client = mock_client!(aws_sdk_cloudwatch, RuleMode::MatchAny, &[&rule], |config| {
            config.retry_config(RetryConfig::disabled())
        });
        let err = fetch(&client, &query(1)).await.unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
        assert_eq!(err.operation, "GetMetricStatistics");
    }
}
