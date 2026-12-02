from __future__ import annotations

import json
from pathlib import Path
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from collections.abc import Callable

CASES_DIR = Path(__file__).resolve().parents[2] / "crates" / "lazy-ecs-core" / "tests" / "conformance"


def _outcome(fn: Callable[..., object], args: tuple[object, ...]) -> dict[str, Any]:
    try:
        return {"ok": fn(*args)}
    except Exception as exc:
        return {"err": type(exc).__name__}


def call_case(fn: Callable[..., object], *args: object) -> dict[str, Any]:
    first = _outcome(fn, args)
    second = _outcome(fn, args)
    if first != second:
        msg = f"{fn.__name__}{args!r} is not deterministic: {first!r} then {second!r}"
        raise RuntimeError(msg)
    return {"fn": fn.__name__, "args": list(args), **first}


def write_cases(module: str, cases: list[dict[str, Any]]) -> Path:
    CASES_DIR.mkdir(parents=True, exist_ok=True)
    path = CASES_DIR / f"{module}.jsonl"
    lines = [json.dumps(case, sort_keys=True, ensure_ascii=False) for case in cases]
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path
