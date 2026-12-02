---
name: rust-aws
description: How the lazy-ecs-aws crate talks to AWS. Read it before touching crates/lazy-ecs-aws or anything about credentials, regions or SDK calls. Covers the operation pattern, pagination and batching, conversions, error mapping, mock-based tests, live tail and credential safety.
---

# The AWS layer

`lazy-ecs-aws` is a thin adapter. Each method calls the SDK, converts the result to `lazy-ecs-core` types and maps errors. It formats nothing for display and decides nothing about the UI. It is the only crate that may name an `aws_*` type.

## Safety rules

- Never run code against real AWS. No aws-vault, no named profiles, no `aws` CLI. Tests use mocks.
- Never read, print, log or store credential material. Do not write a credential provider. Configure the ones `aws-config` has.
- Read environment variables in one place, the auth resolver, and pass the result down.
- The method signatures in ARCHITECTURE.md are a contract. If one is wrong, stop and report it.

## Check the SDK before you use it

Builder and field names differ between services and change between versions. Before you call an operation for the first time, read its docs for the version in `Cargo.lock`, either on docs.rs or in the crate source under `~/.cargo/registry/src`. Do not guess a name and iterate on compiler errors.

## Shape of an operation

```rust
pub async fn clusters(&self) -> Result<Vec<Cluster>, AwsError> {
    let arns: Vec<String> = self
        .ecs
        .list_clusters()
        .into_paginator()
        .items()
        .send()
        .try_collect()
        .await
        .map_err(|err| AwsError::from_sdk("ListClusters", err))?;
    Ok(arns.into_iter().map(cluster_from_arn).collect())
}
```

- List operations use the SDK paginator. No hand-written token loops, except where Python caps the page count (`log_groups` stops after 20 pages).
- `describe_services` takes at most 10 names and `describe_tasks` at most 100 ARNs. Split the input, run the batches concurrently with `try_join_all`, and return results in input order.
- Independent calls run concurrently. CPU and memory metrics are two calls; join them.

## Conversions

Each SDK type has one pure function that turns it into the core type. Keep those functions out of the async methods so they can be tested with values built from the SDK's own builders.

- A missing field becomes `None` or an empty collection. Do not invent defaults; the screens choose what to show.
- Timestamps go through the one helper that turns `aws_smithy_types::DateTime` into `jiff::Timestamp`.
- Keep the order AWS returned, except where the contract says sorted.

## Errors

Use `AwsError::from_sdk(operation, err)` everywhere. It keeps the service's error code and message and classifies the kind. Never match on message text. Never show a `Debug` rendering of an SDK error.

## Tests

Use `aws-smithy-mocks`. Check the crate docs for the exact macro syntax in the pinned version.

Every operation has tests for:

- two or more pages, to prove pagination is followed
- an input one over the batch limit (11 services, 101 tasks), to prove the split and the order
- an empty result
- a service error, asserting on the `AwsError` kind (`AccessDenied`, `ExpiredToken`, `Throttled`)

Every conversion has plain unit tests, including one with all optional fields absent.

The auth resolver is a pure function of `(args, environment snapshot)`. Test every row of the tables in ARCHITECTURE.md, and these two in particular: an explicit `--profile` ignores credentials in the environment, and `AWS_DEFAULT_PROFILE` beats `AWS_PROFILE`.

## Live tail

`start_live_tail` returns an event stream. Ignore the session-start event, turn each session-update event into a batch of `LogEvent`, and end the stream when the SDK stream ends or errors. The method returns a stream and holds no task; the runtime owns the task and aborts it. Dropping the stream must be enough to close the session.

The log group identifier is an ARN. Build it from the region and the account id parsed out of the task ARN (PORTING.md D07). Do not call STS.

## Verify

```sh
mise run ci
rg 'aws_sdk|aws_config|aws_smithy' --glob '*.rs' src crates/lazy-ecs-core    # must print nothing
```
