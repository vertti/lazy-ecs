---
name: rust-port
description: How to port one unit of Python lazy-ecs to Rust in this repository. Read it before starting any unit from docs/rust/PLAN.md. Covers reading the Python source and tests, test and conformance correspondence, which differences from Python are allowed, and what the pull request must report.
---

# Porting a unit

You port behaviour. You do not port structure. `ClusterService`, `ECSNavigator` and the other Python classes exist to hold a boto3 client; in Rust their methods become functions that take data.

## Before writing code

1. Read the unit brief and the ARCHITECTURE.md sections it names.
2. Read every Python file and test file the brief lists, fully.
3. Write down the Python functions and tests that are in scope. This list becomes the "Ported" and "Test correspondence" sections of your PR.

## Order of work

Test first, as the project CLAUDE.md requires. Start with the smallest pure function.

1. Write the Rust test from the Python test. Run it and see it fail for the right reason.
2. Write the function. Run the test.
3. Repeat. Run `mise run ci` before you commit.

## Test correspondence

Every Python test in scope gets one of these.

- A Rust test with a name a reader can match to the Python one.
- A line in the PR that says why it has no counterpart. Tests that mock `questionary` or assert on `console.print` calls usually have none; a snapshot test covers what they covered.

Never compute an expected value with the code under test. Copy it from the Python test or from a conformance case.

## Conformance cases (core units)

The Python functions are the ground truth, so we record what they return and replay it in Rust. `console_url` is the worked example.

1. Write `scripts/conformance/record_<module>.py`. It imports the Python functions, calls each over a list of inputs, and writes `crates/lazy-ecs-core/tests/conformance/<module>.jsonl` through `_common.write_cases`. Each line is `{"fn": ..., "args": [...], "ok": ...}`, or `"err": <exception class name>` in place of `ok` when the Python function raises. A recorded exception is a decision, not a case to match: report it in the PR and say what the Rust function returns for that input.
2. Build the input list so that every branch of the Python function is taken at least once. Add the inputs from the Python tests. Add edge inputs: empty string, missing separators, non-ASCII text, zero and negative numbers, a `None` wherever Python accepts one. Vary one argument at a time around a base case. Do not take the cross product of the lists; it repeats the same path and buries the cases that matter.
3. Run the recorder. `_common` runs every call twice and fails if the results differ.
4. Write `crates/lazy-ecs-core/tests/conformance_<module>.rs`. It loads the file, calls the Rust function for each case, and compares. The test prints "N compared, M differences" and fails when M is above zero.

Rules:

- Never edit a `.jsonl` file by hand. Change the recorder and rerun it.
- Never branch on a recorded value in the port.
- Where an approved difference changes the output (D05 removes emoji, D06 changes time labels), strip that part in the recorder and say so in a comment there. Normalise in the case, never in the port.

## Differences from Python

The rule and the approved list are in docs/rust/PORTING.md. If your port would behave differently in a way that list does not cover, stop and report it. That includes fixing a bug you found.

Odd behaviour that you preserve goes under "Quirks kept" in the PR.

## Python behaviour that is easy to get wrong

| Python                              | What it does                                                                                                                | In Rust                                                                       |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `s[:8]`                             | First 8 characters, or fewer, never fails                                                                                   | `s.chars().take(8).collect()`. `&s[..8]` panics on short or multi-byte input. |
| `s.rsplit("/", 1)[-1]`              | Whole string when there is no `/`                                                                                           | `s.rsplit_once('/').map_or(s, \|(_, tail)\| tail)`                            |
| `s.split(":")[-1]`                  | Whole string when there is no `:`                                                                                           | `s.rsplit(':').next()`                                                        |
| `if not x`                          | True for `None`, `""`, `0`, `[]`, `{}`                                                                                      | Decide which of those the Python caller can pass, then match exactly those    |
| `d.get(k, default)`                 | Default only when the key is missing; an explicit `None` comes back as `None`                                               | Check how the code uses the value before collapsing both into `Option`        |
| `dict` iteration                    | Insertion order                                                                                                             | `Vec` of pairs to keep order, `BTreeMap` when Python sorts before output      |
| `sorted(xs, key=...)`               | Stable, ascending                                                                                                           | `sort_by` is stable; mirror tuple keys with a tuple                           |
| `f"{x:5.1f}"`                       | Width 5, one decimal, right-aligned                                                                                         | `format!("{x:5.1}")`                                                          |
| `sum(xs) / len(xs)`                 | Guarded by `if xs` in the source                                                                                            | Keep the guard                                                                |
| `datetime.strftime` on boto3 values | Local time (see D06)                                                                                                        | The time zone is passed in; never read it inside core                         |
| `"x" in s`                          | Case-sensitive unless the source lowers first                                                                               | Check for `.lower()` in the source                                            |
| `s.strip()`                         | Removes Unicode whitespace and also U+001C to U+001F                                                                        | `trim()` keeps those four; trim them too when the source strips               |
| `max(xs)`, `min(xs)`                | Keep the first value unless a later one is strictly greater or less, so a leading NaN stays and `+0.0` beats a later `-0.0` | Reduce with an explicit `>` or `<`; `f64::max` and `f64::min` drop NaN        |
| `f"{x:.1f}"` on NaN                 | `nan`                                                                                                                       | `format!` prints `NaN`; `inf` matches                                         |

## Scope limits

- Touch only the files your brief lists.
- Add no dependency.
- Change no type or signature that ARCHITECTURE.md fixes. A function your unit ports may return a new public type, defined next to it. List every new public item in the PR.
- Do not add builders, traits or generic parameters the Python code had no equivalent of.
- If your Rust is more than three times the size of the Python it replaces, something was ported that should have been dropped. Look again.

## Done

- `mise run ci` passes. Paste its last lines into the PR.
- Core units: conformance reports zero differences for your module.
- The PR body uses this template.

```markdown
## Ported

<Python function or method> -> <Rust item>, one per line

## Test correspondence

<Python test> -> <Rust test>, or the reason there is none

## Conformance

<module>: N compared, 0 differences (core units only)

## Differences from Python

<D-ids from PORTING.md that apply, or "none">

## Quirks kept

<odd Python behaviour preserved on purpose, or "none">

## Lint expectations added

<each #[expect] with its reason, or "none">

## Not verified

<what you could not run or check>

## Follow-ups

<things you noticed and left alone>
```
