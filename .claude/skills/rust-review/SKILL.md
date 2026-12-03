---
name: rust-review
description: Review checklist for pull requests of the lazy-ecs Rust rewrite. Used by the reviewing agent on every unit PR into the rust branch. Covers what to read, what to check in order of importance, what not to report, and the findings file format.
---

# Reviewing a rewrite PR

You review one PR. You are read-only. Do not edit files, commit, push, switch branches or merge. Read the diff with `gh pr diff <n>` and full files with `git show origin/<branch>:<path>`.

Your job is to find places where the Rust code does something the Python code does not, and tests that would not notice. rustfmt and clippy already ran in CI, so style is not your concern.

## Read

1. The PR body. It lists what was ported and which differences the author claims.
2. The unit's row in docs/rust/PLAN.md, for scope and owned files.
3. The Python source and tests that row names. Read them before the Rust.
4. docs/rust/PORTING.md, for the approved differences and kept quirks.
5. The parts of docs/rust/ARCHITECTURE.md the unit touches.
6. The diff.

## Check, in this order

1. Parity. For each Python function in scope, walk its branches and find the Rust code for each one. Look for an input where the two disagree: empty and missing values, strings without the expected separator, non-ASCII text, zero and negative numbers, values AWS can send that the code does not list. A difference that PORTING.md does not approve is at least P1, even when the Rust behaviour looks better.
2. Tests. Does every Python test in scope have a counterpart or a stated reason? Does each Rust test assert a real value, or would it still pass if the function returned something else? Does the conformance input list take every branch of the Python function? Was any `.jsonl` case file edited by hand, or any recorded value special-cased in the port? Do the snapshots show what the Python app would show for the same data?
3. Contract and layering. Only owned files changed. Contract signatures unchanged. No `aws_*` type outside `lazy-ecs-aws`. No I/O, clock, environment or task spawning in `src/app`, `src/screens` or `src/ui`.
4. Lint integrity. No change to lint configuration. No `#[allow]`. Each `#[expect]` has a reason that holds and is listed in the PR.
5. Panics. Lints catch most. Look for what they miss: `debug_assert`, slicing through a helper, arithmetic on `u16` terminal sizes, a `saturating_sub` that hides a wrong result.
6. Security. Nothing reads or prints credentials. Secret values are never fetched. A URL handed to the opener is built only from validated names and never passes through a shell. Both write actions go through the confirm dialog.
7. Weight. No new dependency or feature flag. Nothing that would grow the binary noticeably.
8. Simplicity. Code that mirrors a Python class for no reason, an abstraction with one user, Rust more than three times the size of the Python it replaces.

## Do not report

- Formatting, naming taste, or anything clippy would have flagged.
- Improvements beyond parity. Put them under "Ideas" at the end; they become follow-ups.
- A suspicion without a concrete input or scenario that shows the problem.

## Findings file

Write to `target/reviews/pr-<n>.md`.

```markdown
# PR <n>, unit <id>

Verdict: APPROVE | CHANGES

## Findings

### P1 <one-line title>

File: <path>:<line>
Python: <path>:<line>
Scenario: <the input or sequence of events, and what each implementation does>
Fix: <what to change>

## Not verified

<what you could not check and why>

## Ideas

<improvements outside this PR's scope>
```

Severity:

- P0: wrong data shown, or a write action that hits the wrong target or skips confirmation, or anything touching credentials.
- P1: behaviour differs from Python without approval, or a test that cannot fail.
- P2: missing test for a branch, contract or layering breach, an unjustified `#[expect]`.
- P3: simplification, or a difference from Python that only appears on input AWS cannot send (a non-finite metric value, a control character in a resource name, a timestamp outside the calendar range). List those together under one heading, "Unreachable inputs", each with its cheapest fix. A crash or wrong data on input AWS can send is never P3.

`APPROVE` means no P0, P1 or P2 findings.
