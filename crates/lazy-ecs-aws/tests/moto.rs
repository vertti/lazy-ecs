#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::env;
    use std::time::{SystemTime, UNIX_EPOCH};

    use aws_config::BehaviorVersion;
    use aws_sdk_cloudwatchlogs::types::InputLogEvent;
    use aws_sdk_ecs::types::{
        ContainerDefinition, DesiredStatus, LaunchType, LogConfiguration, LogDriver,
        Task as SdkTask,
    };
    use futures_util::StreamExt as _;
    use futures_util::future::join_all;
    use lazy_ecs_aws::{Aws, AwsErrorKind};
    use lazy_ecs_core::AuthOptions;
    use lazy_ecs_core::container::LogTarget;

    const CLUSTER_PAGE_LIMIT: usize = 100;
    const SERVICE_BATCH_LIMIT: usize = 10;
    const TASK_BATCH_LIMIT: i32 = 100;
    const RUN_TASK_MAX_COUNT: i32 = 10;
    const ACCOUNT: &str = "123456789012";

    struct Harness {
        aws: Aws,
        ecs: aws_sdk_ecs::Client,
        logs: aws_sdk_cloudwatchlogs::Client,
    }

    fn assert_local_endpoint() {
        let endpoint = env::var("AWS_ENDPOINT_URL")
            .expect("AWS_ENDPOINT_URL is not set; run these tests with `mise run integration`");
        let host = endpoint
            .strip_prefix("http://")
            .and_then(|rest| rest.split(['/', ':']).next())
            .unwrap_or_default();
        assert!(
            host == "127.0.0.1" || host == "localhost",
            "refusing to run: AWS_ENDPOINT_URL={endpoint} is not a loopback address"
        );
        let overrides: Vec<String> = env::vars()
            .map(|(name, _)| name)
            .filter(|name| name.starts_with("AWS_ENDPOINT_URL_"))
            .collect();
        assert!(
            overrides.is_empty(),
            "refusing to run: service endpoint overrides are set: {overrides:?}"
        );
    }

    async fn harness() -> Harness {
        assert_local_endpoint();
        let auth = AuthOptions {
            profile: None,
            region: None,
        };
        let aws = Aws::connect(&auth).await.expect("connect to moto");
        let config = aws_config::defaults(BehaviorVersion::latest()).load().await;
        Harness {
            aws,
            ecs: aws_sdk_ecs::Client::new(&config),
            logs: aws_sdk_cloudwatchlogs::Client::new(&config),
        }
    }

    fn unique(label: &str) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        format!("{label}-{nanos}-{}", std::process::id())
    }

    fn names(count: usize, prefix: &str) -> Vec<String> {
        (0..count)
            .map(|index| format!("{prefix}-{index:03}"))
            .collect()
    }

    // moto drops log events older than 14 days, so seeded events carry the current time.
    fn now_millis() -> i64 {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_millis();
        i64::try_from(millis).expect("millis fit in i64")
    }

    fn log_group_name(family: &str) -> String {
        format!("/ecs/{family}")
    }

    fn task_arn(task: &SdkTask) -> String {
        task.task_arn().expect("task arn").to_owned()
    }

    fn set(values: impl IntoIterator<Item = String>) -> BTreeSet<String> {
        values.into_iter().collect()
    }

    fn missing_task_arn(cluster: &str) -> String {
        format!("arn:aws:ecs:eu-west-1:{ACCOUNT}:task/{cluster}/ghost")
    }

    impl Harness {
        async fn cluster(&self, name: &str) {
            self.ecs
                .create_cluster()
                .cluster_name(name)
                .send()
                .await
                .expect("create cluster");
        }

        async fn task_definition(&self, family: &str) -> String {
            let container = ContainerDefinition::builder()
                .name("app")
                .image("nginx:1")
                .memory(128)
                .log_configuration(
                    LogConfiguration::builder()
                        .log_driver(LogDriver::Awslogs)
                        .options("awslogs-group", log_group_name(family))
                        .options("awslogs-stream-prefix", "ecs")
                        .build()
                        .expect("log configuration"),
                )
                .build();
            let output = self
                .ecs
                .register_task_definition()
                .family(family)
                .container_definitions(container)
                .send()
                .await
                .expect("register task definition");
            output
                .task_definition()
                .and_then(|definition| definition.task_definition_arn())
                .expect("task definition arn")
                .to_owned()
        }

        async fn service(&self, cluster: &str, name: &str, task_definition: &str, desired: i32) {
            self.ecs
                .create_service()
                .cluster(cluster)
                .service_name(name)
                .task_definition(task_definition)
                .desired_count(desired)
                .send()
                .await
                .expect("create service");
        }

        async fn run_tasks(&self, cluster: &str, task_definition: &str, total: i32) -> Vec<String> {
            let mut arns = Vec::new();
            let mut remaining = total;
            while remaining > 0 {
                let count = remaining.min(RUN_TASK_MAX_COUNT);
                let output = self
                    .ecs
                    .run_task()
                    .cluster(cluster)
                    .task_definition(task_definition)
                    .launch_type(LaunchType::Fargate)
                    .count(count)
                    .send()
                    .await
                    .expect("run task");
                arns.extend(output.tasks().iter().map(task_arn));
                remaining = remaining.saturating_sub(count);
            }
            arns
        }

        async fn log_group(&self, name: &str) {
            self.logs
                .create_log_group()
                .log_group_name(name)
                .send()
                .await
                .expect("create log group");
        }

        async fn log_stream(&self, group: &str, stream: &str, messages: &[&str]) -> i64 {
            self.log_group(group).await;
            self.logs
                .create_log_stream()
                .log_group_name(group)
                .log_stream_name(stream)
                .send()
                .await
                .expect("create log stream");
            let first = now_millis();
            let events: Vec<InputLogEvent> = messages
                .iter()
                .zip(first..)
                .map(|(message, timestamp)| {
                    InputLogEvent::builder()
                        .timestamp(timestamp)
                        .message(*message)
                        .build()
                        .expect("log event")
                })
                .collect();
            self.logs
                .put_log_events()
                .log_group_name(group)
                .log_stream_name(stream)
                .set_log_events(Some(events))
                .send()
                .await
                .expect("put log events");
            first
        }
    }

    fn target(group: &str, stream: &str) -> LogTarget {
        LogTarget {
            group: group.to_owned(),
            group_arn: format!("arn:aws:logs:eu-west-1:{ACCOUNT}:log-group:{group}"),
            stream: stream.to_owned(),
        }
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn connect_reads_region_from_the_environment() {
        let harness = harness().await;
        assert_eq!(harness.aws.region(), "eu-west-1");
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn clusters_lists_every_cluster_past_one_hundred() {
        let harness = harness().await;
        let prefix = unique("clusters");
        let expected = names(CLUSTER_PAGE_LIMIT + 5, &prefix);
        join_all(expected.iter().map(|name| harness.cluster(name))).await;

        // moto returns every ECS list result in one page, so this does not exercise paging.
        let clusters = harness.aws.clusters().await.expect("clusters");

        let found = set(clusters.iter().map(|cluster| cluster.name.clone()));
        assert!(
            expected.iter().all(|name| found.contains(name)),
            "missing clusters among {} returned",
            clusters.len()
        );
        let seeded = clusters
            .iter()
            .filter(|cluster| cluster.name.starts_with(&prefix))
            .count();
        assert_eq!(seeded, expected.len());
        let first = clusters
            .iter()
            .find(|cluster| cluster.name == expected[0])
            .expect("first seeded cluster");
        assert!(first.arn.ends_with(&format!("cluster/{}", first.name)));
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn services_returns_every_service_past_one_batch() {
        let harness = harness().await;
        let cluster = unique("services");
        harness.cluster(&cluster).await;
        let definition = harness.task_definition(&unique("family")).await;
        let mut want = names(SERVICE_BATCH_LIMIT * 10 + 5, "svc");
        want.push("scaled".to_owned());
        join_all(want.iter().map(|name| {
            let desired = if name == "scaled" { 2 } else { 0 };
            harness.service(&cluster, name, &definition, desired)
        }))
        .await;

        // moto neither pages ListServices nor enforces the batch limit of DescribeServices.
        let services = harness.aws.services(&cluster).await.expect("services");

        assert_eq!(
            set(services.iter().map(|service| service.name.clone())),
            set(want.clone())
        );
        assert_eq!(services.len(), want.len(), "no service is returned twice");
        let scaled = services
            .iter()
            .find(|service| service.name == "scaled")
            .expect("scaled");
        assert_eq!((scaled.desired, scaled.running), (2, 0));
        assert_eq!(
            scaled.task_definition_arn.as_deref(),
            Some(definition.as_str())
        );
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn services_of_an_empty_cluster_are_empty() {
        let harness = harness().await;
        let cluster = unique("empty");
        harness.cluster(&cluster).await;
        let services = harness.aws.services(&cluster).await.expect("services");
        assert_eq!(services, Vec::new());
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn services_of_a_missing_cluster_is_not_found() {
        let harness = harness().await;
        let err = harness
            .aws
            .services(&unique("no-such-cluster"))
            .await
            .expect_err("missing cluster");
        assert_eq!(err.kind, AwsErrorKind::NotFound, "{err}");
        assert_eq!(err.operation, "ListServices");
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn service_returns_the_named_service() {
        let harness = harness().await;
        let cluster = unique("service");
        harness.cluster(&cluster).await;
        let definition = harness.task_definition(&unique("family")).await;
        harness.service(&cluster, "web", &definition, 3).await;

        let service = harness
            .aws
            .service(&cluster, "web")
            .await
            .expect("service")
            .expect("service exists");

        assert_eq!(service.name, "web");
        assert_eq!(service.desired, 3);
        assert_eq!(
            service.task_definition_arn.as_deref(),
            Some(definition.as_str())
        );
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn service_that_does_not_exist_is_none() {
        let harness = harness().await;
        let cluster = unique("service-none");
        harness.cluster(&cluster).await;
        let found = harness
            .aws
            .service(&cluster, "ghost")
            .await
            .expect("service");
        assert_eq!(found, None);
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn service_in_a_missing_cluster_is_not_found() {
        let harness = harness().await;
        let err = harness
            .aws
            .service(&unique("no-such-cluster"), "web")
            .await
            .expect_err("missing cluster");
        assert_eq!(err.kind, AwsErrorKind::NotFound, "{err}");
        assert_eq!(err.operation, "DescribeServices");
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn tasks_returns_every_task_past_one_hundred() {
        let harness = harness().await;
        let cluster = unique("tasks");
        harness.cluster(&cluster).await;
        let definition = harness.task_definition(&unique("family")).await;
        harness.service(&cluster, "web", &definition, 0).await;
        let seeded = harness
            .run_tasks(&cluster, &definition, TASK_BATCH_LIMIT + 5)
            .await;

        let tasks = harness.aws.tasks(&cluster, "web").await.expect("tasks");

        // moto lists every task in the cluster for a service name and does not enforce the batch
        // limit of DescribeTasks, so equality with the seeded set holds only in this cluster.
        assert_eq!(
            set(tasks.iter().map(|task| task.arn.clone())),
            set(seeded.clone())
        );
        assert_eq!(tasks.len(), seeded.len(), "no task is returned twice");
        let task = tasks.first().expect("a task");
        assert_eq!(task.task_definition_arn, definition);
        assert_eq!(task.desired_status, "RUNNING");
        assert_eq!(task.stopped_at, None);
        assert_eq!(
            task.containers
                .first()
                .map(|container| container.name.as_str()),
            Some("app")
        );
        // moto does not set createdAt on tasks.
        assert_eq!(task.created_at, None);
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn tasks_of_a_missing_cluster_is_not_found() {
        let harness = harness().await;
        let err = harness
            .aws
            .tasks(&unique("no-such-cluster"), "web")
            .await
            .expect_err("missing cluster");
        assert_eq!(err.kind, AwsErrorKind::NotFound, "{err}");
        assert_eq!(err.operation, "ListTasks");
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn task_history_lists_running_and_limits_stopped_tasks() {
        let harness = harness().await;
        let cluster = unique("history");
        harness.cluster(&cluster).await;
        let definition = harness.task_definition(&unique("family")).await;
        harness.service(&cluster, "web", &definition, 0).await;
        let arns = harness.run_tasks(&cluster, &definition, 6).await;
        let (stopped, running) = arns.split_at(4);
        for arn in stopped {
            harness
                .aws
                .stop_task(&cluster, arn, "history test")
                .await
                .expect("stop task");
        }

        let history = harness
            .aws
            .task_history(&cluster, "web", 2)
            .await
            .expect("history");

        let with_status = |status: &str| {
            history
                .iter()
                .filter(|task| task.desired_status == status)
                .map(|task| task.arn.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(set(with_status("RUNNING")), set(running.to_vec()));
        let stopped_found = with_status("STOPPED");
        assert_eq!(
            stopped_found.len(),
            2,
            "stopped tasks are capped at the limit"
        );
        assert!(stopped_found.iter().all(|arn| stopped.contains(arn)));
        let stopped_task = history
            .iter()
            .find(|task| task.desired_status == "STOPPED")
            .expect("stopped task");
        assert_eq!(stopped_task.stopped_reason.as_deref(), Some("history test"));
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn task_with_definition_pairs_the_task_with_its_definition() {
        let harness = harness().await;
        let cluster = unique("pair");
        harness.cluster(&cluster).await;
        let definition = harness.task_definition(&unique("family")).await;
        let arns = harness.run_tasks(&cluster, &definition, 1).await;
        let arn = arns.first().expect("task");

        let (task, task_definition) = harness
            .aws
            .task_with_definition(&cluster, arn)
            .await
            .expect("task with definition")
            .expect("task exists");

        assert_eq!(&task.arn, arn);
        assert_eq!(task_definition.arn, definition);
        let container = task_definition.containers.first().expect("container");
        assert_eq!(container.name, "app");
        assert_eq!(container.image, "nginx:1");
        assert_eq!(container.memory, Some(128));
        assert_eq!(container.log_driver.as_deref(), Some("awslogs"));
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn task_with_definition_of_an_unknown_task_is_none() {
        let harness = harness().await;
        let cluster = unique("pair-none");
        harness.cluster(&cluster).await;

        let found = harness
            .aws
            .task_with_definition(&cluster, &missing_task_arn(&cluster))
            .await
            .expect("task with definition");

        assert_eq!(found, None);
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn task_with_definition_in_a_missing_cluster_is_not_found() {
        let harness = harness().await;
        let cluster = unique("no-such-cluster");
        let err = harness
            .aws
            .task_with_definition(&cluster, &missing_task_arn(&cluster))
            .await
            .expect_err("missing cluster");
        assert_eq!(err.kind, AwsErrorKind::NotFound, "{err}");
        assert_eq!(err.operation, "DescribeTasks");
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn task_definition_converts_the_registered_definition() {
        let harness = harness().await;
        let family = unique("family");
        let arn = harness.task_definition(&family).await;

        let definition = harness.aws.task_definition(&arn).await.expect("definition");

        assert_eq!(definition.arn, arn);
        assert_eq!(definition.family, family);
        assert_eq!(definition.revision, 1);
        let container = definition.containers.first().expect("container");
        assert_eq!(
            container.log_options.get("awslogs-group"),
            Some(&log_group_name(&family))
        );
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn task_definition_that_does_not_exist_is_an_error() {
        let harness = harness().await;
        let arn = format!(
            "arn:aws:ecs:eu-west-1:{ACCOUNT}:task-definition/{}:1",
            unique("family")
        );
        let err = harness
            .aws
            .task_definition(&arn)
            .await
            .expect_err("missing");
        assert_eq!(err.operation, "DescribeTaskDefinition");
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn task_definition_revisions_are_newest_first_and_capped() {
        let harness = harness().await;
        let family = unique("revisions");
        let mut arns = Vec::new();
        for _ in 0..3 {
            arns.push(harness.task_definition(&family).await);
        }

        let revisions = harness
            .aws
            .task_definition_revisions(&family, 2)
            .await
            .expect("revisions");

        assert_eq!(revisions, vec![arns[2].clone(), arns[1].clone()]);
        let none = harness
            .aws
            .task_definition_revisions(&unique("no-such-family"), 5)
            .await
            .expect("revisions");
        assert_eq!(none, Vec::<String>::new());
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn recent_logs_return_the_latest_events_and_honour_a_filter() {
        let harness = harness().await;
        let group = format!("/{}", unique("logs"));
        let first = harness
            .log_stream(&group, "app", &["one", "two error", "three"])
            .await;
        let target = target(&group, "app");
        let messages = |events: &[lazy_ecs_core::logs::LogEvent]| -> Vec<String> {
            events.iter().map(|event| event.message.clone()).collect()
        };

        let all = harness
            .aws
            .recent_logs(&target, None, 10)
            .await
            .expect("logs");
        assert_eq!(messages(&all), ["one", "two error", "three"]);
        assert_eq!(
            all.first().and_then(|event| event.timestamp_ms),
            Some(first)
        );

        let last_two = harness
            .aws
            .recent_logs(&target, None, 2)
            .await
            .expect("logs");
        assert_eq!(messages(&last_two), ["two error", "three"]);

        let filtered = harness
            .aws
            .recent_logs(&target, Some("error"), 10)
            .await
            .expect("filtered logs");
        assert_eq!(messages(&filtered), ["two error"]);
        assert!(
            filtered
                .first()
                .is_some_and(|event| event.event_id.is_some())
        );
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn recent_logs_of_a_missing_group_is_not_found() {
        let harness = harness().await;
        let target = target(&format!("/{}", unique("no-such-group")), "app");
        let err = harness
            .aws
            .recent_logs(&target, None, 10)
            .await
            .expect_err("missing group");
        assert_eq!(err.kind, AwsErrorKind::NotFound, "{err}");
        assert_eq!(err.operation, "GetLogEvents");
        let err = harness
            .aws
            .recent_logs(&target, Some("error"), 10)
            .await
            .expect_err("missing group");
        assert_eq!(err.kind, AwsErrorKind::NotFound, "{err}");
        assert_eq!(err.operation, "FilterLogEvents");
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn log_groups_follow_pagination_by_prefix() {
        let harness = harness().await;
        let prefix = format!("/{}", unique("groups"));
        let expected = names(55, &prefix);
        join_all(expected.iter().map(|name| harness.log_group(name))).await;

        let groups = harness.aws.log_groups(&prefix).await.expect("log groups");

        assert_eq!(set(groups.clone()), set(expected.clone()));
        assert_eq!(groups.len(), expected.len(), "no group is returned twice");
        let none = harness
            .aws
            .log_groups(&format!("/{}", unique("no-such-prefix")))
            .await
            .expect("log groups");
        assert_eq!(none, Vec::<String>::new());
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn live_tail_ends_with_an_error_because_moto_has_no_start_live_tail() {
        let harness = harness().await;
        let group = format!("/{}", unique("tail"));
        harness.log_stream(&group, "app", &["one"]).await;
        let mut stream = Box::pin(harness.aws.live_tail(target(&group, "app"), None));

        let first = stream.next().await.expect("one item");
        let err = first.expect_err("moto does not implement StartLiveTail");

        assert_eq!(err.operation, "StartLiveTail");
        assert!(
            stream.next().await.is_none(),
            "the stream ends after the error"
        );
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn service_metrics_without_datapoints_are_empty() {
        let harness = harness().await;
        let metrics = harness
            .aws
            .service_metrics(&unique("cluster"), "web", 1)
            .await
            .expect("metrics");
        // moto's CloudWatch holds no ECS service metrics, so both series come back empty.
        assert_eq!(metrics.cpu, Vec::new());
        assert_eq!(metrics.memory, Vec::new());
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn force_new_deployment_succeeds_for_an_existing_service() {
        let harness = harness().await;
        let cluster = unique("deploy");
        harness.cluster(&cluster).await;
        let definition = harness.task_definition(&unique("family")).await;
        harness.service(&cluster, "web", &definition, 0).await;

        harness
            .aws
            .force_new_deployment(&cluster, "web")
            .await
            .expect("force new deployment");
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn force_new_deployment_of_a_missing_service_or_cluster_is_not_found() {
        let harness = harness().await;
        let cluster = unique("deploy-missing");
        harness.cluster(&cluster).await;
        let missing_service = harness
            .aws
            .force_new_deployment(&cluster, "ghost")
            .await
            .expect_err("missing service");
        assert_eq!(
            missing_service.kind,
            AwsErrorKind::NotFound,
            "{missing_service}"
        );
        assert_eq!(missing_service.operation, "UpdateService");
        let missing_cluster = harness
            .aws
            .force_new_deployment(&unique("no-such-cluster"), "web")
            .await
            .expect_err("missing cluster");
        assert_eq!(
            missing_cluster.kind,
            AwsErrorKind::NotFound,
            "{missing_cluster}"
        );
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn stop_task_marks_the_task_stopped_with_the_reason() {
        let harness = harness().await;
        let cluster = unique("stop");
        harness.cluster(&cluster).await;
        let definition = harness.task_definition(&unique("family")).await;
        let arns = harness.run_tasks(&cluster, &definition, 1).await;
        let arn = arns.first().expect("task");

        harness
            .aws
            .stop_task(&cluster, arn, "stopped by test")
            .await
            .expect("stop task");

        let described = harness
            .ecs
            .describe_tasks()
            .cluster(&cluster)
            .tasks(arn)
            .send()
            .await
            .expect("describe task");
        let task = described.tasks().first().expect("task");
        assert_eq!(task.desired_status(), Some("STOPPED"));
        assert_eq!(task.stopped_reason(), Some("stopped by test"));
        let stopped = harness
            .ecs
            .list_tasks()
            .cluster(&cluster)
            .desired_status(DesiredStatus::Stopped)
            .send()
            .await
            .expect("list stopped");
        assert_eq!(stopped.task_arns(), std::slice::from_ref(arn));
    }

    #[tokio::test]
    #[ignore = "needs the moto server from `mise run integration`"]
    async fn stop_task_in_a_missing_cluster_or_for_a_missing_task_fails() {
        let harness = harness().await;
        let missing = unique("no-such-cluster");
        let err = harness
            .aws
            .stop_task(&missing, &missing_task_arn(&missing), "r")
            .await
            .expect_err("missing cluster");
        assert_eq!(err.kind, AwsErrorKind::NotFound, "{err}");
        assert_eq!(err.operation, "StopTask");
        let cluster = unique("stop-missing");
        harness.cluster(&cluster).await;
        let err = harness
            .aws
            .stop_task(&cluster, &missing_task_arn(&cluster), "r")
            .await
            .expect_err("missing task");
        assert_eq!(err.operation, "StopTask");
    }
}
