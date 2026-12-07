use std::collections::HashSet;

use aws_sdk_cloudwatchlogs::Client;
use aws_sdk_cloudwatchlogs::primitives::event_stream::EventReceiver;
use aws_sdk_cloudwatchlogs::types::error::StartLiveTailResponseStreamError;
use aws_sdk_cloudwatchlogs::types::{
    FilteredLogEvent, LiveTailSessionLogEvent, LogGroup, OutputLogEvent,
    StartLiveTailResponseStream,
};
use futures_util::{Stream, stream};
use lazy_ecs_core::container::LogTarget;
use lazy_ecs_core::logs::LogEvent;

use crate::config::Aws;
use crate::error::{AwsError, from_sdk};

const LOG_GROUP_PAGE_SIZE: i32 = 50;
const LOG_GROUP_MAX_PAGES: usize = 20;
const FILTER_MAX_PAGES: usize = 20;
// AWS rejects a newest-first request with an earlier start time.
const NEWEST_FIRST_MIN_START_MS: i64 = 1_704_067_200_000;

type TailReceiver = EventReceiver<StartLiveTailResponseStream, StartLiveTailResponseStreamError>;

enum Tail {
    Pending {
        client: Client,
        target: LogTarget,
        filter: Option<String>,
    },
    Open(TailReceiver),
    Done,
}

impl Aws {
    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn recent_logs(
        &self,
        target: &LogTarget,
        filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<LogEvent>, AwsError> {
        fetch_recent(&self.logs, target, filter, limit).await
    }

    pub fn live_tail(
        &self,
        target: LogTarget,
        filter: Option<String>,
    ) -> impl Stream<Item = Result<Vec<LogEvent>, AwsError>> + Send + 'static {
        tail(self.logs.clone(), target, filter)
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn log_groups(&self, prefix: &str) -> Result<Vec<String>, AwsError> {
        list_groups(&self.logs, prefix).await
    }
}

fn non_empty(filter: Option<&str>) -> Option<&str> {
    filter.filter(|pattern| !pattern.is_empty())
}

fn clamp_limit(limit: usize) -> i32 {
    i32::try_from(limit).unwrap_or(i32::MAX)
}

async fn fetch_recent(
    client: &Client,
    target: &LogTarget,
    filter: Option<&str>,
    limit: usize,
) -> Result<Vec<LogEvent>, AwsError> {
    if let Some(pattern) = non_empty(filter) {
        return fetch_filtered(client, target, pattern, limit).await;
    }
    let output = client
        .get_log_events()
        .log_group_name(&target.group)
        .log_stream_name(&target.stream)
        .limit(clamp_limit(limit))
        .start_from_head(false)
        .send()
        .await
        .map_err(|err| from_sdk("GetLogEvents", err))?;
    Ok(output.events().iter().map(output_event).collect())
}

async fn fetch_filtered(
    client: &Client,
    target: &LogTarget,
    pattern: &str,
    limit: usize,
) -> Result<Vec<LogEvent>, AwsError> {
    let mut events: Vec<LogEvent> = Vec::new();
    let mut seen_tokens = HashSet::new();
    let mut token: Option<String> = None;
    for _ in 0..FILTER_MAX_PAGES {
        let missing = limit.saturating_sub(events.len());
        if missing == 0 {
            break;
        }
        let output = client
            .filter_log_events()
            .log_group_name(&target.group)
            .log_stream_names(&target.stream)
            .filter_pattern(pattern)
            .limit(clamp_limit(missing))
            .start_from_head(false)
            .start_time(NEWEST_FIRST_MIN_START_MS)
            .set_next_token(token.clone())
            .send()
            .await
            .map_err(|err| from_sdk("FilterLogEvents", err))?;
        events.extend(output.events().iter().map(filtered_event));
        token = output
            .next_token()
            .filter(|next| !next.is_empty())
            .map(str::to_owned);
        if token
            .as_ref()
            .is_none_or(|next| !seen_tokens.insert(next.clone()))
        {
            break;
        }
    }
    // Pages arrive newest first, and the stable sort keeps this order within one millisecond.
    events.reverse();
    events.sort_by_key(|event| event.timestamp_ms);
    events.drain(..events.len().saturating_sub(limit));
    Ok(events)
}

async fn list_groups(client: &Client, prefix: &str) -> Result<Vec<String>, AwsError> {
    let mut pages = client
        .describe_log_groups()
        .log_group_name_prefix(prefix)
        .into_paginator()
        .page_size(LOG_GROUP_PAGE_SIZE)
        .send();
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    let mut seen_tokens = HashSet::new();
    for _ in 0..LOG_GROUP_MAX_PAGES {
        let Some(page) = pages.next().await else {
            break;
        };
        let page = page.map_err(|err| from_sdk("DescribeLogGroups", err))?;
        for name in page
            .log_groups()
            .iter()
            .filter_map(LogGroup::log_group_name)
        {
            if !name.is_empty() && seen.insert(name.to_owned()) {
                names.push(name.to_owned());
            }
        }
        if page
            .next_token()
            .is_some_and(|token| !token.is_empty() && !seen_tokens.insert(token.to_owned()))
        {
            break;
        }
    }
    Ok(names)
}

fn tail(
    client: Client,
    target: LogTarget,
    filter: Option<String>,
) -> impl Stream<Item = Result<Vec<LogEvent>, AwsError>> + Send + 'static {
    stream::unfold(
        Tail::Pending {
            client,
            target,
            filter,
        },
        |state| async move {
            let mut receiver = match state {
                Tail::Done => return None,
                Tail::Open(receiver) => receiver,
                Tail::Pending {
                    client,
                    target,
                    filter,
                } => match start_tail(&client, &target, filter.as_deref()).await {
                    Ok(receiver) => receiver,
                    Err(err) => return Some((Err(err), Tail::Done)),
                },
            };
            loop {
                match receiver.recv().await {
                    Ok(Some(event)) => {
                        if let Some(batch) = session_batch(&event) {
                            return Some((Ok(batch), Tail::Open(receiver)));
                        }
                    }
                    Ok(None) => return None,
                    Err(err) => return Some((Err(from_sdk("StartLiveTail", err)), Tail::Done)),
                }
            }
        },
    )
}

async fn start_tail(
    client: &Client,
    target: &LogTarget,
    filter: Option<&str>,
) -> Result<TailReceiver, AwsError> {
    let mut request = client
        .start_live_tail()
        .log_group_identifiers(&target.group_arn)
        .log_stream_names(&target.stream);
    if let Some(pattern) = non_empty(filter) {
        request = request.log_event_filter_pattern(pattern);
    }
    let output = request
        .send()
        .await
        .map_err(|err| from_sdk("StartLiveTail", err))?;
    Ok(output.response_stream)
}

/// `None` for every event that carries no log lines: session start, empty updates, unknown kinds.
fn session_batch(event: &StartLiveTailResponseStream) -> Option<Vec<LogEvent>> {
    let update = event.as_session_update().ok()?;
    let batch: Vec<LogEvent> = update.session_results().iter().map(live_event).collect();
    (!batch.is_empty()).then_some(batch)
}

fn output_event(event: &OutputLogEvent) -> LogEvent {
    LogEvent {
        timestamp_ms: event.timestamp(),
        message: event.message().unwrap_or_default().to_owned(),
        event_id: None,
    }
}

fn filtered_event(event: &FilteredLogEvent) -> LogEvent {
    LogEvent {
        timestamp_ms: event.timestamp(),
        message: event.message().unwrap_or_default().to_owned(),
        event_id: event.event_id().map(str::to_owned),
    }
}

fn live_event(event: &LiveTailSessionLogEvent) -> LogEvent {
    LogEvent {
        timestamp_ms: event.timestamp(),
        message: event.message().unwrap_or_default().to_owned(),
        event_id: None,
    }
}

#[cfg(test)]
mod tests {
    use aws_sdk_cloudwatchlogs::config::retry::RetryConfig;
    use aws_sdk_cloudwatchlogs::error::ErrorMetadata;
    use aws_sdk_cloudwatchlogs::operation::describe_log_groups::{
        DescribeLogGroupsError, DescribeLogGroupsOutput,
    };
    use aws_sdk_cloudwatchlogs::operation::filter_log_events::{
        FilterLogEventsError, FilterLogEventsOutput,
    };
    use aws_sdk_cloudwatchlogs::operation::get_log_events::{
        GetLogEventsError, GetLogEventsOutput,
    };
    use aws_sdk_cloudwatchlogs::operation::start_live_tail::StartLiveTailError;
    use aws_sdk_cloudwatchlogs::types::{LiveTailSessionStart, LiveTailSessionUpdate};
    use aws_smithy_mocks::{Rule, RuleMode, mock, mock_client};
    use futures_util::StreamExt as _;

    use super::*;
    use crate::error::AwsErrorKind;

    fn client(rules: &[&Rule]) -> Client {
        mock_client!(
            aws_sdk_cloudwatchlogs,
            RuleMode::Sequential,
            rules,
            |config| { config.retry_config(RetryConfig::disabled()) }
        )
    }

    fn target() -> LogTarget {
        LogTarget {
            group: "/ecs/app".to_owned(),
            group_arn: "arn:aws:logs:us-east-1:123456789012:log-group:/ecs/app".to_owned(),
            stream: "web/web/abc".to_owned(),
        }
    }

    fn metadata(code: &str) -> ErrorMetadata {
        ErrorMetadata::builder()
            .code(code)
            .message("denied")
            .build()
    }

    fn group(name: &str) -> LogGroup {
        LogGroup::builder().log_group_name(name).build()
    }

    fn groups_page(names: &[&str], next: Option<&str>) -> DescribeLogGroupsOutput {
        let mut page = DescribeLogGroupsOutput::builder();
        for name in names {
            page = page.log_groups(group(name));
        }
        if let Some(next) = next {
            page = page.next_token(next);
        }
        page.build()
    }

    fn log_event(ts: i64, message: &str) -> OutputLogEvent {
        OutputLogEvent::builder()
            .timestamp(ts)
            .message(message)
            .build()
    }

    fn live(ts: i64, message: &str) -> LiveTailSessionLogEvent {
        LiveTailSessionLogEvent::builder()
            .timestamp(ts)
            .message(message)
            .build()
    }

    fn plain(ts: i64, message: &str) -> LogEvent {
        LogEvent {
            timestamp_ms: Some(ts),
            message: message.to_owned(),
            event_id: None,
        }
    }

    #[tokio::test]
    async fn recent_logs_without_filter_reads_the_tail_of_the_stream_in_order() {
        let rule = mock!(Client::get_log_events)
            .match_requests(|req| {
                req.log_group_name() == Some("/ecs/app")
                    && req.log_stream_name() == Some("web/web/abc")
                    && req.limit() == Some(25)
                    && req.start_from_head() == Some(false)
            })
            .then_output(|| {
                GetLogEventsOutput::builder()
                    .events(log_event(1, "first"))
                    .events(log_event(2, "second"))
                    .build()
            });
        let events = fetch_recent(&client(&[&rule]), &target(), None, 25)
            .await
            .unwrap();
        assert_eq!(events, vec![plain(1, "first"), plain(2, "second")]);
        assert_eq!(rule.num_calls(), 1);
    }

    #[tokio::test]
    async fn an_empty_filter_reads_unfiltered() {
        let rule = mock!(Client::get_log_events).then_output(|| {
            GetLogEventsOutput::builder()
                .events(log_event(1, "only"))
                .build()
        });
        let events = fetch_recent(&client(&[&rule]), &target(), Some(""), 50)
            .await
            .unwrap();
        assert_eq!(events, vec![plain(1, "only")]);
    }

    #[tokio::test]
    async fn recent_logs_with_filter_searches_the_one_stream() {
        let rule = mock!(Client::filter_log_events)
            .match_requests(|req| {
                req.log_group_name() == Some("/ecs/app")
                    && req.log_stream_names() == ["web/web/abc"]
                    && req.filter_pattern() == Some("ERROR")
                    && req.limit() == Some(25)
                    && req.start_from_head() == Some(false)
                    && req.start_time() == Some(NEWEST_FIRST_MIN_START_MS)
            })
            .then_output(|| {
                FilterLogEventsOutput::builder()
                    .events(
                        FilteredLogEvent::builder()
                            .timestamp(7)
                            .message("ERROR: failed")
                            .event_id("evt-1")
                            .build(),
                    )
                    .build()
            });
        let events = fetch_recent(&client(&[&rule]), &target(), Some("ERROR"), 25)
            .await
            .unwrap();
        assert_eq!(
            events,
            vec![LogEvent {
                timestamp_ms: Some(7),
                message: "ERROR: failed".to_owned(),
                event_id: Some("evt-1".to_owned()),
            }]
        );
    }

    fn filtered(ts: i64, message: &str) -> FilteredLogEvent {
        FilteredLogEvent::builder()
            .timestamp(ts)
            .message(message)
            .build()
    }

    fn filtered_page(events: &[(i64, &str)], next: Option<&str>) -> FilterLogEventsOutput {
        let mut page = FilterLogEventsOutput::builder();
        for (ts, message) in events {
            page = page.events(filtered(*ts, message));
        }
        if let Some(next) = next {
            page = page.next_token(next);
        }
        page.build()
    }

    #[tokio::test]
    async fn a_filter_skips_an_empty_page_and_follows_its_token() {
        let first = mock!(Client::filter_log_events)
            .match_requests(|req| req.next_token().is_none())
            .then_output(|| filtered_page(&[], Some("t1")));
        let second = mock!(Client::filter_log_events)
            .match_requests(|req| req.next_token() == Some("t1"))
            .then_output(|| filtered_page(&[(5, "hit")], None));
        let events = fetch_recent(&client(&[&first, &second]), &target(), Some("x"), 10)
            .await
            .unwrap();
        assert_eq!(events, vec![plain(5, "hit")]);
    }

    #[tokio::test]
    async fn a_filter_over_two_pages_keeps_the_newest_in_ascending_order() {
        let first = mock!(Client::filter_log_events)
            .match_requests(|req| req.limit() == Some(3))
            .then_output(|| filtered_page(&[(30, "c"), (20, "b")], Some("t1")));
        let second = mock!(Client::filter_log_events)
            .match_requests(|req| req.limit() == Some(1))
            .then_output(|| filtered_page(&[(10, "a"), (40, "d")], None));
        let events = fetch_recent(&client(&[&first, &second]), &target(), Some("x"), 3)
            .await
            .unwrap();
        assert_eq!(events, vec![plain(20, "b"), plain(30, "c"), plain(40, "d")]);
    }

    #[tokio::test]
    async fn events_of_one_millisecond_keep_the_order_they_were_logged_in() {
        let newest_first = mock!(Client::filter_log_events)
            .then_output(|| filtered_page(&[(7, "third"), (7, "second"), (7, "first")], None));
        let events = fetch_recent(&client(&[&newest_first]), &target(), Some("x"), 10)
            .await
            .unwrap();
        assert_eq!(
            events,
            vec![plain(7, "first"), plain(7, "second"), plain(7, "third")]
        );
    }

    #[tokio::test]
    async fn a_filter_stops_paging_once_the_limit_is_collected() {
        let first = mock!(Client::filter_log_events)
            .then_output(|| filtered_page(&[(1, "a"), (2, "b")], Some("t1")));
        let second =
            mock!(Client::filter_log_events).then_output(|| filtered_page(&[(3, "c")], None));
        let events = fetch_recent(&client(&[&first, &second]), &target(), Some("x"), 2)
            .await
            .unwrap();
        assert_eq!(events, vec![plain(1, "a"), plain(2, "b")]);
        assert_eq!(second.num_calls(), 0);
    }

    #[tokio::test]
    async fn a_filter_stops_on_a_token_seen_before() {
        let rules: Vec<Rule> = [(1, "A"), (2, "B"), (3, "A")]
            .into_iter()
            .map(|(ts, token)| {
                mock!(Client::filter_log_events)
                    .then_output(move || filtered_page(&[(ts, "m")], Some(token)))
            })
            .chain([mock!(Client::filter_log_events)
                .then_error(|| FilterLogEventsError::generic(metadata("ThrottlingException")))])
            .collect();
        let refs: Vec<&Rule> = rules.iter().collect();
        let events = fetch_recent(&client(&refs), &target(), Some("x"), 10)
            .await
            .unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(rules.iter().map(Rule::num_calls).sum::<usize>(), 3);
    }

    #[tokio::test]
    async fn a_filter_stops_after_the_page_cap() {
        let rules: Vec<Rule> = (0..25)
            .map(|n| {
                mock!(Client::filter_log_events)
                    .then_output(move || filtered_page(&[(n, "m")], Some(&format!("token-{n}"))))
            })
            .collect();
        let refs: Vec<&Rule> = rules.iter().collect();
        let events = fetch_recent(&client(&refs), &target(), Some("x"), 100)
            .await
            .unwrap();
        assert_eq!(events.len(), FILTER_MAX_PAGES);
        assert_eq!(
            rules.iter().map(Rule::num_calls).sum::<usize>(),
            FILTER_MAX_PAGES
        );
    }

    #[tokio::test]
    async fn a_failing_later_filter_page_returns_the_error() {
        let first =
            mock!(Client::filter_log_events).then_output(|| filtered_page(&[(1, "a")], Some("t1")));
        let second = mock!(Client::filter_log_events)
            .then_error(|| FilterLogEventsError::generic(metadata("AccessDeniedException")));
        let err = fetch_recent(&client(&[&first, &second]), &target(), Some("x"), 10)
            .await
            .unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
        assert_eq!(err.operation, "FilterLogEvents");
    }

    #[tokio::test]
    async fn recent_logs_of_an_empty_stream_is_empty() {
        let unfiltered =
            mock!(Client::get_log_events).then_output(|| GetLogEventsOutput::builder().build());
        let filtered = mock!(Client::filter_log_events)
            .then_output(|| FilterLogEventsOutput::builder().build());
        let c = client(&[&unfiltered, &filtered]);
        assert_eq!(
            fetch_recent(&c, &target(), None, 10).await.unwrap(),
            Vec::<LogEvent>::new()
        );
        assert_eq!(
            fetch_recent(&c, &target(), Some("x"), 10).await.unwrap(),
            Vec::<LogEvent>::new()
        );
    }

    #[tokio::test]
    async fn recent_logs_service_errors_keep_their_kind_and_operation() {
        let unfiltered = mock!(Client::get_log_events)
            .then_error(|| GetLogEventsError::generic(metadata("AccessDeniedException")));
        let filtered = mock!(Client::filter_log_events)
            .then_error(|| FilterLogEventsError::generic(metadata("ThrottlingException")));
        let c = client(&[&unfiltered, &filtered]);

        let err = fetch_recent(&c, &target(), None, 10).await.unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
        assert_eq!(err.operation, "GetLogEvents");

        let err = fetch_recent(&c, &target(), Some("x"), 10)
            .await
            .unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::Throttled);
        assert_eq!(err.operation, "FilterLogEvents");
    }

    #[test]
    fn events_with_every_optional_field_absent_convert_to_empty_values() {
        let expected = LogEvent {
            timestamp_ms: None,
            message: String::new(),
            event_id: None,
        };
        assert_eq!(output_event(&OutputLogEvent::builder().build()), expected);
        assert_eq!(
            filtered_event(&FilteredLogEvent::builder().build()),
            expected
        );
        assert_eq!(
            live_event(&LiveTailSessionLogEvent::builder().build()),
            expected
        );
    }

    #[test]
    fn limits_beyond_i32_are_clamped() {
        assert_eq!(clamp_limit(50), 50);
        assert_eq!(clamp_limit(usize::MAX), i32::MAX);
    }

    #[tokio::test]
    async fn log_groups_follow_pages_and_drop_duplicates_and_empty_names() {
        let page_one = mock!(Client::describe_log_groups)
            .match_requests(|req| {
                req.log_group_name_prefix() == Some("/ecs")
                    && req.limit() == Some(50)
                    && req.next_token().is_none()
            })
            .then_output(|| groups_page(&["/ecs/b", "/ecs/a", ""], Some("page-2")));
        let page_two = mock!(Client::describe_log_groups)
            .match_requests(|req| req.next_token() == Some("page-2"))
            .then_output(|| groups_page(&["/ecs/a", "/ecs/c"], None));
        let names = list_groups(&client(&[&page_one, &page_two]), "/ecs")
            .await
            .unwrap();
        assert_eq!(names, ["/ecs/b", "/ecs/a", "/ecs/c"]);
        assert_eq!(page_two.num_calls(), 1);
    }

    #[tokio::test]
    async fn log_groups_stop_on_a_token_seen_before() {
        let rules: Vec<Rule> = [("/ecs/a", "A"), ("/ecs/b", "B"), ("/ecs/c", "A")]
            .into_iter()
            .map(|(name, token)| {
                mock!(Client::describe_log_groups)
                    .then_output(move || groups_page(&[name], Some(token)))
            })
            .chain([mock!(Client::describe_log_groups)
                .then_error(|| DescribeLogGroupsError::generic(metadata("ThrottlingException")))])
            .collect();
        let refs: Vec<&Rule> = rules.iter().collect();
        let names = list_groups(&client(&refs), "/ecs").await.unwrap();
        assert_eq!(names, ["/ecs/a", "/ecs/b", "/ecs/c"]);
        assert_eq!(rules.iter().map(Rule::num_calls).sum::<usize>(), 3);
    }

    #[tokio::test]
    async fn log_groups_stop_after_twenty_pages() {
        let rules: Vec<Rule> = (0..25)
            .map(|n| {
                mock!(Client::describe_log_groups).then_output(move || {
                    groups_page(&[&format!("/ecs/g{n}")], Some(&format!("token-{n}")))
                })
            })
            .collect();
        let refs: Vec<&Rule> = rules.iter().collect();
        let names = list_groups(&client(&refs), "/ecs").await.unwrap();
        assert_eq!(names.len(), 20);
        assert_eq!(names.last().map(String::as_str), Some("/ecs/g19"));
        assert_eq!(rules.iter().map(Rule::num_calls).sum::<usize>(), 20);
    }

    #[tokio::test]
    async fn log_groups_with_no_match_is_empty() {
        let rule = mock!(Client::describe_log_groups).then_output(|| groups_page(&[], None));
        assert_eq!(
            list_groups(&client(&[&rule]), "/ecs").await.unwrap(),
            Vec::<String>::new()
        );
    }

    #[tokio::test]
    async fn log_groups_service_error_keeps_its_kind() {
        let rule = mock!(Client::describe_log_groups)
            .then_error(|| DescribeLogGroupsError::generic(metadata("AccessDeniedException")));
        let err = list_groups(&client(&[&rule]), "/ecs").await.unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
        assert_eq!(err.operation, "DescribeLogGroups");
        assert_eq!(err.message, "AccessDeniedException: denied");
    }

    #[tokio::test]
    async fn live_tail_asks_for_the_arn_stream_and_filter_then_reports_a_start_error() {
        let rule = mock!(Client::start_live_tail)
            .match_requests(|req| {
                req.log_group_identifiers()
                    == ["arn:aws:logs:us-east-1:123456789012:log-group:/ecs/app"]
                    && req.log_stream_names() == ["web/web/abc"]
                    && req.log_event_filter_pattern() == Some("ERROR")
            })
            .then_error(|| StartLiveTailError::generic(metadata("AccessDeniedException")));
        let items: Vec<_> = tail(client(&[&rule]), target(), Some("ERROR".to_owned()))
            .collect()
            .await;
        assert_eq!(rule.num_calls(), 1);
        assert_eq!(items.len(), 1);
        let err = items.into_iter().next().unwrap().unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
        assert_eq!(err.operation, "StartLiveTail");
    }

    #[tokio::test]
    async fn live_tail_without_a_filter_sends_none() {
        let rule = mock!(Client::start_live_tail)
            .match_requests(|req| req.log_event_filter_pattern().is_none())
            .then_error(|| StartLiveTailError::generic(metadata("ThrottlingException")));
        let items: Vec<_> = tail(client(&[&rule]), target(), Some(String::new()))
            .collect()
            .await;
        assert_eq!(rule.num_calls(), 1);
        assert_eq!(
            items.into_iter().next().unwrap().unwrap_err().kind,
            AwsErrorKind::Throttled
        );
    }

    #[test]
    fn a_session_update_becomes_a_batch_in_order() {
        let update = StartLiveTailResponseStream::SessionUpdate(
            LiveTailSessionUpdate::builder()
                .session_results(live(1, "a"))
                .session_results(live(2, "b"))
                .build(),
        );
        assert_eq!(
            session_batch(&update),
            Some(vec![plain(1, "a"), plain(2, "b")])
        );
    }

    #[test]
    fn session_start_and_empty_updates_produce_no_batch() {
        let start =
            StartLiveTailResponseStream::SessionStart(LiveTailSessionStart::builder().build());
        let empty =
            StartLiveTailResponseStream::SessionUpdate(LiveTailSessionUpdate::builder().build());
        assert_eq!(session_batch(&start), None);
        assert_eq!(session_batch(&empty), None);
    }
}
