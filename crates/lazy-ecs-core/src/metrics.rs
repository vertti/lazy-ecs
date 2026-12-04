use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq)]
pub struct MetricPoint {
    pub at: Timestamp,
    pub average: Option<f64>,
    pub maximum: Option<f64>,
    pub minimum: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServiceMetrics {
    pub cpu: Vec<MetricPoint>,
    pub memory: Vec<MetricPoint>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricStatistics {
    pub current: f64,
    pub average: f64,
    pub maximum: f64,
    pub minimum: f64,
}

#[must_use]
pub fn metric_statistics(points: &[MetricPoint]) -> Option<MetricStatistics> {
    let first = points.first()?;
    let newest = points.iter().fold(
        first,
        |best, point| if point.at > best.at { point } else { best },
    );

    let averages: Vec<f64> = points.iter().filter_map(|p| p.average).collect();
    let average = if averages.is_empty() {
        0.0
    } else {
        let count = u32::try_from(averages.len()).map_or(f64::NAN, f64::from);
        compensated_sum(&averages) / count
    };
    let maximum = points
        .iter()
        .filter_map(|p| p.maximum)
        .reduce(|best, x| if x > best { x } else { best })
        .unwrap_or(0.0);
    let minimum = points
        .iter()
        .filter_map(|p| p.minimum)
        .reduce(|best, x| if x < best { x } else { best })
        .unwrap_or(0.0);

    Some(MetricStatistics {
        current: newest.average.unwrap_or(0.0),
        average,
        maximum,
        minimum,
    })
}

// Matches CPython's float `sum` (Neumaier summation, Python/bltinmodule.c).
fn compensated_sum(values: &[f64]) -> f64 {
    let (total, compensation) = values.iter().fold((0.0_f64, 0.0_f64), |(total, c), &x| {
        let t = total + x;
        let lost = if total.abs() >= x.abs() {
            (total - t) + x
        } else {
            (x - t) + total
        };
        (t, c + lost)
    });
    if compensation != 0.0 && compensation.is_finite() {
        total + compensation
    } else {
        total
    }
}

#[must_use]
pub fn format_metrics_display(cpu: &MetricStatistics, memory: &MetricStatistics) -> Vec<String> {
    vec![format_line("CPU:   ", cpu), format_line("Memory:", memory)]
}

fn format_line(label: &str, stats: &MetricStatistics) -> String {
    format!(
        "{label} Current: {}%  |  Avg: {}%  |  Peak: {}%  |  Low: {}%",
        percent(stats.current),
        percent(stats.average),
        percent(stats.maximum),
        percent(stats.minimum)
    )
}

fn percent(value: f64) -> String {
    if value.is_nan() {
        "  nan".to_owned()
    } else {
        format!("{value:5.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(
        second: i64,
        average: Option<f64>,
        maximum: Option<f64>,
        minimum: Option<f64>,
    ) -> MetricPoint {
        MetricPoint {
            at: Timestamp::from_second(second).unwrap(),
            average,
            maximum,
            minimum,
        }
    }

    fn stats(current: f64, average: f64, maximum: f64, minimum: f64) -> MetricStatistics {
        MetricStatistics {
            current,
            average,
            maximum,
            minimum,
        }
    }

    #[test]
    fn an_infinite_average_stays_infinite() {
        let points = [
            point(0, Some(f64::INFINITY), None, None),
            point(300, Some(1.0), None, None),
        ];
        let average = metric_statistics(&points).map(|stats| stats.average);
        assert_eq!(average, Some(f64::INFINITY));
    }

    #[test]
    fn no_datapoints_give_nothing() {
        assert_eq!(metric_statistics(&[]), None);
    }

    #[test]
    fn statistics_cover_the_series() {
        let points = [
            point(0, Some(10.0), Some(20.0), Some(5.0)),
            point(300, Some(30.0), Some(40.0), Some(1.0)),
            point(600, Some(50.0), Some(60.0), Some(8.0)),
        ];
        assert_eq!(
            metric_statistics(&points),
            Some(stats(50.0, 30.0, 60.0, 1.0))
        );
    }

    #[test]
    fn a_point_without_statistics_is_skipped_except_as_current() {
        let points = [
            point(0, Some(10.0), Some(20.0), Some(5.0)),
            point(300, None, None, None),
        ];
        assert_eq!(
            metric_statistics(&points),
            Some(stats(0.0, 10.0, 20.0, 5.0))
        );
    }

    #[test]
    fn a_series_with_no_statistics_is_all_zero() {
        let points = [point(0, None, None, None)];
        assert_eq!(metric_statistics(&points), Some(stats(0.0, 0.0, 0.0, 0.0)));
    }

    #[test]
    fn display_returns_cpu_and_memory_lines() {
        let lines = format_metrics_display(
            &stats(45.2, 42.1, 78.5, 12.3),
            &stats(82.7, 75.0, 95.8, 60.2),
        );
        assert_eq!(
            lines,
            [
                "CPU:    Current:  45.2%  |  Avg:  42.1%  |  Peak:  78.5%  |  Low:  12.3%",
                "Memory: Current:  82.7%  |  Avg:  75.0%  |  Peak:  95.8%  |  Low:  60.2%",
            ]
        );
    }

    #[test]
    fn extrema_keep_the_first_value_unless_strictly_beaten() {
        let series = |values: [f64; 2]| {
            [
                point(0, None, Some(values[0]), Some(values[0])),
                point(300, None, Some(values[1]), Some(values[1])),
            ]
        };
        let run = |values| metric_statistics(&series(values)).unwrap();
        let first_nan = run([f64::NAN, 1.0]);
        assert!(first_nan.maximum.is_nan() && first_nan.minimum.is_nan());
        let later_nan = run([1.0, f64::NAN]);
        assert!((later_nan.maximum - 1.0).abs() < f64::EPSILON);
        assert!((later_nan.minimum - 1.0).abs() < f64::EPSILON);
        let pos_first = run([0.0, -0.0]);
        assert!(pos_first.maximum.is_sign_positive() && pos_first.minimum.is_sign_positive());
        let neg_first = run([-0.0, 0.0]);
        assert!(neg_first.maximum.is_sign_negative() && neg_first.minimum.is_sign_negative());
    }

    #[test]
    fn display_spells_non_finite_values_like_python() {
        let lines = format_metrics_display(
            &stats(f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1.0),
            &stats(1.0, 1.0, 1.0, 1.0),
        );
        assert_eq!(
            lines.first().map(String::as_str),
            Some("CPU:    Current:   nan%  |  Avg:   inf%  |  Peak:  -inf%  |  Low:   1.0%")
        );
    }

    #[test]
    fn display_rounds_to_one_decimal() {
        let lines = format_metrics_display(
            &stats(45.234_567, 1.0, 1.0, 1.0),
            &stats(1.0, 1.0, 1.0, 1.0),
        );
        assert!(lines.first().is_some_and(|l| l.contains("45.2%")));
    }
}
