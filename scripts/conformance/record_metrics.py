#!/usr/bin/env python3
from __future__ import annotations

from datetime import UTC, datetime, timedelta
from typing import Any
from unittest.mock import Mock

from _common import call_case, write_cases

from lazy_ecs.features.service import metrics

START = datetime(2024, 3, 10, 12, 0, tzinfo=UTC)


def _avg(value: float) -> dict[str, float]:
    return {"Average": value, "Maximum": value, "Minimum": value}


FULL = {"Average": 40.0, "Maximum": 60.0, "Minimum": 20.0}
SERIES: dict[str, list[dict[str, float]]] = {
    "empty": [],
    "one": [FULL],
    "three_rising": [
        {"Average": 10.0, "Maximum": 20.0, "Minimum": 5.0},
        {"Average": 30.0, "Maximum": 40.0, "Minimum": 1.0},
        {"Average": 50.0, "Maximum": 60.0, "Minimum": 8.0},
    ],
    "newest_is_lowest": [
        {"Average": 90.0, "Maximum": 95.0, "Minimum": 80.0},
        {"Average": 70.5, "Maximum": 75.25, "Minimum": 60.0},
        {"Average": 2.5, "Maximum": 3.0, "Minimum": 0.25},
    ],
    "newest_lacks_average": [
        {"Average": 10.0, "Maximum": 20.0, "Minimum": 5.0},
        {"Maximum": 40.0, "Minimum": 1.0},
    ],
    "oldest_lacks_average": [
        {"Maximum": 40.0, "Minimum": 1.0},
        {"Average": 10.0, "Maximum": 20.0, "Minimum": 5.0},
    ],
    "no_averages": [{"Maximum": 40.0, "Minimum": 1.0}, {"Maximum": 41.0, "Minimum": 2.0}],
    "no_maximums": [{"Average": 4.0, "Minimum": 1.0}, {"Average": 6.0, "Minimum": 2.0}],
    "no_minimums": [{"Average": 4.0, "Maximum": 9.0}, {"Average": 6.0, "Maximum": 7.0}],
    "no_statistics": [{}, {}],
    "all_zero": [{"Average": 0.0, "Maximum": 0.0, "Minimum": 0.0}] * 2,
    "negative": [
        {"Average": -2.5, "Maximum": -1.0, "Minimum": -9.0},
        {"Average": -4.5, "Maximum": -3.0, "Minimum": -8.0},
    ],
    "above_hundred": [{"Average": 100.0, "Maximum": 250.75, "Minimum": 100.0}],
    "ten_tenths": [_avg(0.1)] * 10,
    "inexact_order_a": [_avg(v) for v in (45.3, 12.7, 88.9, 33.3, 71.1)],
    "inexact_order_b": [_avg(v) for v in (88.9, 45.3, 71.1, 12.7, 33.3)],
    "inexact_order_c": [_avg(v) for v in (12.7, 33.3, 45.3, 71.1, 88.9)],
    "long_series": [_avg(round(20 + (i * 7.3) % 61, 1)) for i in range(120)],
    "mixed_magnitudes": [_avg(v) for v in (1e16, 1.0, -1e16, 0.3, 1e-9, 2.7, 1e15, -1e15)],
    "four_quarters": [{"Average": v, "Maximum": v, "Minimum": v} for v in (0.25, 0.5, 0.75, 1.0)],
}
TIE_SERIES = [
    {"Average": 1.0, "Maximum": 2.0, "Minimum": 0.5},
    {"Average": 3.0, "Maximum": 4.0, "Minimum": 0.5},
]

STATS = {"current": 45.2, "average": 42.1, "maximum": 78.5, "minimum": 12.3}
OTHER_STATS = {"current": 82.7, "average": 75.0, "maximum": 95.8, "minimum": 60.2}
DISPLAY_VALUES = [0.0, -0.0, 0.04, -0.04, 0.05, 0.25, 0.35, 99.95, 100.0, 100.04, 1234.56, -12.34, 5.0, 45.234567]


def _datapoints(points: list[dict[str, float]], *, same_time: bool) -> list[dict[str, Any]]:
    return [
        {"Timestamp": START if same_time else START + timedelta(minutes=5 * i), **point}
        for i, point in enumerate(points)
    ]


def metric_statistics(points: list[dict[str, Any]]) -> dict[str, float] | None:
    datapoints = [
        {**{k: v for k, v in p.items() if k != "at"}, "Timestamp": datetime.fromisoformat(p["at"])} for p in points
    ]
    client = Mock()
    client.get_metric_statistics.return_value = {"Datapoints": datapoints}
    return metrics._get_metric_statistics(client, "cluster", "service", "CPUUtilization", START, START)


def format_metrics_display(cpu: dict[str, float], memory: dict[str, float]) -> list[str]:
    return metrics.format_metrics_display({"cpu": cpu, "memory": memory})  # type: ignore[typeddict-item]


def _case_points(points: list[dict[str, float]], *, same_time: bool = False) -> list[dict[str, Any]]:
    return [
        {"at": d["Timestamp"].isoformat(), **{k: v for k, v in d.items() if k != "Timestamp"}}
        for d in _datapoints(points, same_time=same_time)
    ]


def main() -> None:
    cases = [call_case(metric_statistics, _case_points(series)) for series in SERIES.values()]
    cases.append(call_case(metric_statistics, _case_points(TIE_SERIES, same_time=True)))

    cases.append(call_case(format_metrics_display, STATS, OTHER_STATS))
    for name in STATS:
        cases.extend(call_case(format_metrics_display, {**STATS, name: value}, OTHER_STATS) for value in DISPLAY_VALUES)
    cases.extend(call_case(format_metrics_display, STATS, {**OTHER_STATS, "current": v}) for v in DISPLAY_VALUES)

    path = write_cases("metrics", cases)
    print(f"{path.name}: {len(cases)} cases")


if __name__ == "__main__":
    main()
