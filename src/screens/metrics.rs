use lazy_ecs_core::metrics::{ServiceMetrics, format_metrics_display, metric_statistics};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::Line;

use crate::app::{Context, Effect, Hint, Outcome, Request, Response, Screen, ScreenId};
use crate::ui::chrome::hint;
use crate::ui::load::{self, Load};
use crate::ui::text_view::TextView;
use crate::ui::theme;

const REASONS: [&str; 3] = [
    "  - The service has no running tasks",
    "  - CloudWatch metrics are not yet available",
    "  - The service was recently created",
];

pub(crate) struct MetricsScreen {
    id: ScreenId,
    cluster: String,
    service: String,
    load: Load<TextView>,
}

impl MetricsScreen {
    pub(crate) const fn new(id: ScreenId, cluster: String, service: String) -> Self {
        Self {
            id,
            cluster,
            service,
            load: Load::Loading,
        }
    }

    fn request(&mut self) -> Vec<Effect> {
        self.load = Load::Loading;
        vec![Effect::Aws {
            origin: self.id,
            request: Request::ServiceMetrics {
                cluster: self.cluster.clone(),
                service: self.service.clone(),
                hours: 1,
            },
        }]
    }
}

fn metric_lines(service: &str, metrics: &ServiceMetrics) -> Vec<Line<'static>> {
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

impl Screen for MetricsScreen {
    fn id(&self) -> ScreenId {
        self.id
    }

    fn title(&self) -> String {
        "Metrics".to_owned()
    }

    fn hints(&self) -> Vec<Hint> {
        vec![hint("j/k", "scroll"), hint("r", "reload")]
    }

    fn is_busy(&self) -> bool {
        self.load.is_loading()
    }

    fn on_enter(&mut self, _ctx: &Context) -> Vec<Effect> {
        self.request()
    }

    fn on_key(&mut self, key: KeyEvent, _ctx: &Context) -> Outcome {
        if self.load.is_loading() {
            return Outcome::default();
        }
        if key.code == KeyCode::Char('r') {
            return Outcome::effects(self.request());
        }
        if let Load::Ready(view) = &mut self.load {
            view.on_key(key);
        }
        Outcome::default()
    }

    fn on_response(&mut self, response: Response, _ctx: &Context) -> Outcome {
        match response {
            Response::ServiceMetrics(Ok(metrics)) => {
                self.load = Load::Ready(TextView::new(metric_lines(&self.service, &metrics)));
            }
            Response::ServiceMetrics(Err(err)) => self.load = Load::Failed(err.message),
            _ => {}
        }
        Outcome::default()
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _ctx: &Context) {
        match &mut self.load {
            Load::Ready(view) => view.draw(frame, area),
            pending => load::draw_pending(frame, area, pending),
        }
    }
}

#[cfg(test)]
mod tests {
    use lazy_ecs_core::error::{AwsError, AwsErrorKind};
    use lazy_ecs_core::metrics::MetricPoint;
    use lazy_ecs_core::time::Timestamp;

    use super::*;
    use crate::app::screen::Nav;
    use crate::ui::testing::{key, render, test_context};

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

    fn fresh() -> MetricsScreen {
        MetricsScreen::new(
            ScreenId::next(),
            "production".to_owned(),
            "web-api".to_owned(),
        )
    }

    fn loaded(metrics: ServiceMetrics) -> MetricsScreen {
        let mut screen = fresh();
        screen.on_enter(&test_context());
        screen.on_response(Response::ServiceMetrics(Ok(metrics)), &test_context());
        screen
    }

    fn failed() -> MetricsScreen {
        let mut screen = fresh();
        let err = AwsError::new(
            "GetMetricStatistics",
            AwsErrorKind::AccessDenied,
            "AccessDenied: not allowed",
        );
        screen.on_response(Response::ServiceMetrics(Err(err)), &test_context());
        screen
    }

    fn press(screen: &mut MetricsScreen, code: KeyCode) -> Outcome {
        screen.on_key(key(code), &test_context())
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
        assert!(screen.is_busy());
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
        let none = ServiceMetrics {
            cpu: Vec::new(),
            memory: Vec::new(),
        };
        let cpu_only = ServiceMetrics {
            memory: Vec::new(),
            ..metrics()
        };
        let memory_only = ServiceMetrics {
            cpu: Vec::new(),
            ..metrics()
        };
        for case in [none, cpu_only, memory_only] {
            let lines = texts(&metric_lines("web-api", &case));
            assert_eq!(
                lines.first().map(String::as_str),
                Some("No metrics available for service 'web-api'")
            );
            assert_eq!(lines.len(), 5);
        }
    }

    #[test]
    fn an_error_response_shows_the_aws_message() {
        let mut screen = failed();
        assert!(render(&mut screen, 80, 3).starts_with("AccessDenied: not allowed"));
    }

    #[test]
    fn r_reloads_from_ready_and_from_failed() {
        for mut screen in [loaded(metrics()), failed()] {
            let outcome = press(&mut screen, KeyCode::Char('r'));
            assert!(matches!(
                &outcome.effects[..],
                [Effect::Aws {
                    request: Request::ServiceMetrics { hours: 1, .. },
                    ..
                }]
            ));
            assert!(screen.is_busy());
        }
    }

    #[test]
    fn keys_do_nothing_while_loading() {
        let mut screen = fresh();
        for code in [KeyCode::Char('r'), KeyCode::Down, KeyCode::Enter] {
            let outcome = press(&mut screen, code);
            assert!(outcome.effects.is_empty(), "{code:?}");
            assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
        }
    }

    #[test]
    fn other_keys_send_nothing() {
        let mut screen = loaded(metrics());
        for code in [KeyCode::Enter, KeyCode::Char('x'), KeyCode::Down] {
            let outcome = press(&mut screen, code);
            assert!(outcome.effects.is_empty(), "{code:?}");
            assert!(matches!(outcome.nav, Nav::Stay), "{code:?}");
        }
    }

    #[test]
    fn responses_for_other_requests_are_ignored() {
        let mut screen = fresh();
        screen.on_response(Response::Clusters(Ok(Vec::new())), &test_context());
        assert!(screen.is_busy());
    }

    #[test]
    fn loading_snapshots() {
        let mut screen = fresh();
        insta::assert_snapshot!("loading_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("loading_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn failed_snapshots() {
        let mut screen = failed();
        insta::assert_snapshot!("failed_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("failed_20x5", render(&mut screen, 20, 5));
    }

    #[test]
    fn empty_snapshots() {
        let mut screen = loaded(ServiceMetrics {
            cpu: Vec::new(),
            memory: Vec::new(),
        });
        insta::assert_snapshot!("empty_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!(
            "empty_20x5",
            render(
                &mut loaded(ServiceMetrics {
                    cpu: Vec::new(),
                    memory: Vec::new()
                }),
                20,
                5
            )
        );
    }

    #[test]
    fn ready_snapshots() {
        let mut screen = loaded(metrics());
        insta::assert_snapshot!("ready_80x24", render(&mut screen, 80, 24));
        insta::assert_snapshot!("ready_20x5", render(&mut loaded(metrics()), 20, 5));
    }
}
