use lazy_ecs_core::metrics::{ServiceMetrics, format_metrics_display, metric_statistics};
use ratatui::text::Line;

use super::text::{Lines, TextScreen};
use crate::app::{Request, Response, ScreenId};
use crate::ui::theme;

const REASONS: [&str; 3] = [
    "  - The service has no running tasks",
    "  - CloudWatch metrics are not yet available",
    "  - The service was recently created",
];

pub(crate) fn screen(id: ScreenId, cluster: String, service: String) -> TextScreen {
    let request = Request::ServiceMetrics {
        cluster,
        service: service.clone(),
        hours: 1,
    };
    TextScreen::loaded_by(
        id,
        "Metrics".to_owned(),
        request,
        move |response, _ctx| match response {
            Response::ServiceMetrics(Ok(metrics)) => Some(Ok(metric_lines(&service, &metrics))),
            Response::ServiceMetrics(Err(err)) => Some(Err(err.message)),
            _ => None,
        },
    )
}

fn metric_lines(service: &str, metrics: &ServiceMetrics) -> Lines {
    let Some((cpu, memory)) =
        metric_statistics(&metrics.cpu).zip(metric_statistics(&metrics.memory))
    else {
        let mut lines = vec![
            Line::styled(
                format!("No metrics available for service '{service}'"),
                theme::STATUS,
            ),
            Line::styled("This could mean:", theme::DIM),
        ];
        lines.extend(REASONS.map(|reason| Line::styled(reason, theme::DIM)));
        return lines;
    };
    let mut lines = vec![Line::styled(
        format!("Metrics for service '{service}' (last hour):"),
        theme::HEADER,
    )];
    lines.extend(
        format_metrics_display(&cpu, &memory)
            .into_iter()
            .map(Line::from),
    );
    lines
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::metrics::MetricPoint;
    use lazy_ecs_core::time::Timestamp;

    use super::*;
    use crate::app::{Effect, Screen as _};
    use crate::ui::testing::{render, test_context};

    fn point(second: i64, average: f64, maximum: f64, minimum: f64) -> MetricPoint {
        MetricPoint {
            at: Timestamp::from_second(second).expect("timestamp"),
            average: Some(average),
            maximum: Some(maximum),
            minimum: Some(minimum),
        }
    }

    fn metrics() -> ServiceMetrics {
        ServiceMetrics {
            cpu: vec![point(0, 35.0, 40.0, 30.0), point(60, 45.5, 78.0, 35.0)],
            memory: vec![point(0, 50.0, 60.0, 50.0), point(60, 62.3, 85.0, 55.0)],
        }
    }

    fn none() -> ServiceMetrics {
        ServiceMetrics {
            cpu: Vec::new(),
            memory: Vec::new(),
        }
    }

    fn fresh() -> TextScreen {
        screen(
            ScreenId::next(),
            "production".to_owned(),
            "web-api".to_owned(),
        )
    }

    fn answered(response: Response) -> TextScreen {
        let mut screen = fresh();
        screen.on_enter(&test_context());
        screen.on_response(response, &test_context());
        screen
    }

    fn loaded(metrics: ServiceMetrics) -> TextScreen {
        answered(Response::ServiceMetrics(Ok(metrics)))
    }

    fn texts(lines: &[Line<'static>]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn entering_requests_one_hour_of_metrics() {
        let mut screen = fresh();
        assert_eq!(
            screen.on_enter(&test_context()),
            vec![Effect::Aws {
                origin: screen.id(),
                request: Request::ServiceMetrics {
                    cluster: "production".to_owned(),
                    service: "web-api".to_owned(),
                    hours: 1
                }
            }]
        );
        assert_eq!(screen.title(), "Metrics");
    }

    #[test]
    fn a_heading_precedes_the_cpu_and_memory_lines() {
        assert_eq!(
            texts(&metric_lines("web-api", &metrics())),
            [
                "Metrics for service 'web-api' (last hour):",
                "CPU:    Current:  45.5%  |  Avg:  40.2%  |  Peak:  78.0%  |  Low:  30.0%",
                "Memory: Current:  62.3%  |  Avg:  56.1%  |  Peak:  85.0%  |  Low:  50.0%",
            ]
        );
    }

    #[test]
    fn either_series_empty_means_no_metrics() {
        let cpu_only = ServiceMetrics {
            memory: Vec::new(),
            ..metrics()
        };
        let memory_only = ServiceMetrics {
            cpu: Vec::new(),
            ..metrics()
        };
        for case in [none(), cpu_only, memory_only] {
            let lines = texts(&metric_lines("web-api", &case));
            assert_eq!(
                lines.first().map(String::as_str),
                Some("No metrics available for service 'web-api'")
            );
            assert_eq!(lines.len(), 5);
        }
    }

    #[test]
    fn an_ok_response_renders_the_metrics() {
        let mut screen = loaded(metrics());
        assert!(!screen.is_busy());
        assert!(render(&mut screen, 80, 3).starts_with("Metrics for service 'web-api'"));
    }

    #[test]
    fn an_ok_response_without_datapoints_renders_the_empty_text() {
        let mut screen = loaded(none());
        assert!(render(&mut screen, 80, 6).contains("No metrics available for service 'web-api'"));
    }

    #[test]
    fn an_error_response_shows_the_aws_message() {
        let err = AwsError::new(
            "GetMetricStatistics",
            AwsErrorKind::AccessDenied,
            "AccessDenied: not allowed",
        );
        let mut screen = answered(Response::ServiceMetrics(Err(err)));
        assert!(render(&mut screen, 80, 3).starts_with("AccessDenied: not allowed"));
    }

    #[test]
    fn responses_for_other_requests_are_ignored() {
        let screen = answered(Response::Clusters(Ok(Vec::new())));
        assert!(screen.is_busy());
    }

    #[test]
    fn empty_snapshot() {
        insta::assert_snapshot!("empty_80x24", render(&mut loaded(none()), 80, 24));
    }

    #[test]
    fn ready_snapshots() {
        insta::assert_snapshot!("ready_80x24", render(&mut loaded(metrics()), 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut loaded(metrics()), 20, 5));
    }
}
