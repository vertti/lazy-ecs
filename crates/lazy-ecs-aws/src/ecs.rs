use std::cmp::Reverse;

use aws_sdk_ecs::types::{DesiredStatus, Failure, SortOrder};
use futures_util::future::{try_join, try_join_all};
use lazy_ecs_core::arn::{Cluster, extract_name_from_arn, extract_task_def_revision};
use lazy_ecs_core::service::Service;
use lazy_ecs_core::task::Task;
use lazy_ecs_core::taskdef::TaskDefinition;

use crate::config::Aws;
use crate::ecs_convert;
use crate::error::{self, AwsError, AwsErrorKind};

const DESCRIBE_SERVICES_BATCH: usize = 10;
const DESCRIBE_TASKS_BATCH: usize = 100;

impl Aws {
    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn clusters(&self) -> Result<Vec<Cluster>, AwsError> {
        fetch_clusters(&self.ecs).await
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn services(&self, cluster: &str) -> Result<Vec<Service>, AwsError> {
        fetch_services(&self.ecs, cluster).await
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn service(&self, cluster: &str, service: &str) -> Result<Option<Service>, AwsError> {
        fetch_service(&self.ecs, cluster, service).await
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn tasks(&self, cluster: &str, service: &str) -> Result<Vec<Task>, AwsError> {
        fetch_tasks(&self.ecs, cluster, service).await
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn task_history(
        &self,
        cluster: &str,
        service: &str,
        stopped_limit: usize,
    ) -> Result<Vec<Task>, AwsError> {
        fetch_task_history(&self.ecs, cluster, service, stopped_limit).await
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn task_with_definition(
        &self,
        cluster: &str,
        task_arn: &str,
    ) -> Result<Option<(Task, TaskDefinition)>, AwsError> {
        fetch_task_with_definition(&self.ecs, cluster, task_arn).await
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn task_definition(&self, arn: &str) -> Result<TaskDefinition, AwsError> {
        fetch_task_definition(&self.ecs, arn).await?.ok_or_else(|| {
            AwsError::new(
                "DescribeTaskDefinition",
                AwsErrorKind::Service,
                "The response contained no task definition.",
            )
        })
    }

    /// # Errors
    ///
    /// Returns the mapped SDK error.
    pub async fn task_definition_revisions(
        &self,
        family: &str,
        limit: usize,
    ) -> Result<Vec<String>, AwsError> {
        fetch_task_definition_revisions(&self.ecs, family, limit).await
    }
}

async fn fetch_clusters(client: &aws_sdk_ecs::Client) -> Result<Vec<Cluster>, AwsError> {
    let arns: Vec<String> = client
        .list_clusters()
        .into_paginator()
        .items()
        .send()
        .try_collect()
        .await
        .map_err(|err| error::from_sdk("ListClusters", err))?;
    Ok(arns.iter().map(|arn| ecs_convert::cluster(arn)).collect())
}

async fn list_service_names(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
) -> Result<Vec<String>, AwsError> {
    let arns: Vec<String> = client
        .list_services()
        .cluster(cluster)
        .into_paginator()
        .items()
        .send()
        .try_collect()
        .await
        .map_err(|err| error::from_sdk("ListServices", err))?;
    Ok(arns
        .iter()
        .map(|arn| extract_name_from_arn(arn).to_owned())
        .collect())
}

fn present(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

fn check_failures(operation: &str, failures: &[Failure]) -> Result<(), AwsError> {
    let mut real = failures
        .iter()
        .filter(|failure| failure.reason() != Some("MISSING"));
    let Some(first) = real.next() else {
        return Ok(());
    };
    let detail = present(first.detail()).map_or_else(String::new, |detail| format!(" ({detail})"));
    let more = match real.count() {
        0 => String::new(),
        count => format!(", and {count} more failed"),
    };
    let message = format!(
        "ECS could not describe {}: {}{detail}{more}",
        present(first.arn()).unwrap_or("unknown resource"),
        present(first.reason()).unwrap_or("no reason given")
    );
    Err(AwsError::new(operation, AwsErrorKind::Service, &message))
}

async fn describe_services_batch(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    names: &[String],
) -> Result<Vec<Service>, AwsError> {
    let output = client
        .describe_services()
        .cluster(cluster)
        .set_services(Some(names.to_vec()))
        .send()
        .await
        .map_err(|err| error::from_sdk("DescribeServices", err))?;
    check_failures("DescribeServices", output.failures())?;
    Ok(output.services().iter().map(ecs_convert::service).collect())
}

async fn fetch_services(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
) -> Result<Vec<Service>, AwsError> {
    let names = list_service_names(client, cluster).await?;
    let batches = try_join_all(
        names
            .chunks(DESCRIBE_SERVICES_BATCH)
            .map(|batch| describe_services_batch(client, cluster, batch)),
    )
    .await?;
    Ok(batches.into_iter().flatten().collect())
}

async fn fetch_service(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    service: &str,
) -> Result<Option<Service>, AwsError> {
    let services = describe_services_batch(client, cluster, &[service.to_owned()]).await?;
    Ok(services.into_iter().next())
}

async fn describe_tasks_batch(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    arns: &[String],
) -> Result<Vec<Task>, AwsError> {
    let output = client
        .describe_tasks()
        .cluster(cluster)
        .set_tasks(Some(arns.to_vec()))
        .send()
        .await
        .map_err(|err| error::from_sdk("DescribeTasks", err))?;
    check_failures("DescribeTasks", output.failures())?;
    Ok(output.tasks().iter().map(ecs_convert::task).collect())
}

async fn describe_tasks(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    arns: &[String],
) -> Result<Vec<Task>, AwsError> {
    let batches = try_join_all(
        arns.chunks(DESCRIBE_TASKS_BATCH)
            .map(|batch| describe_tasks_batch(client, cluster, batch)),
    )
    .await?;
    Ok(batches.into_iter().flatten().collect())
}

async fn list_task_arns(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    service: &str,
    status: Option<DesiredStatus>,
    limit: usize,
) -> Result<Vec<String>, AwsError> {
    let mut stream = client
        .list_tasks()
        .cluster(cluster)
        .service_name(service)
        .set_desired_status(status)
        .into_paginator()
        .items()
        .send();
    let mut arns = Vec::new();
    while arns.len() < limit {
        let Some(arn) = stream.next().await else {
            break;
        };
        arns.push(arn.map_err(|err| error::from_sdk("ListTasks", err))?);
    }
    Ok(arns)
}

async fn fetch_tasks(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    service: &str,
) -> Result<Vec<Task>, AwsError> {
    let arns = list_task_arns(client, cluster, service, None, usize::MAX).await?;
    describe_tasks(client, cluster, &arns).await
}

async fn fetch_task_history(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    service: &str,
    stopped_limit: usize,
) -> Result<Vec<Task>, AwsError> {
    let (mut arns, stopped) = try_join(
        list_task_arns(
            client,
            cluster,
            service,
            Some(DesiredStatus::Running),
            usize::MAX,
        ),
        list_task_arns(
            client,
            cluster,
            service,
            Some(DesiredStatus::Stopped),
            stopped_limit,
        ),
    )
    .await?;
    arns.extend(stopped);
    describe_tasks(client, cluster, &arns).await
}

async fn fetch_task_definition(
    client: &aws_sdk_ecs::Client,
    arn: &str,
) -> Result<Option<TaskDefinition>, AwsError> {
    let output = client
        .describe_task_definition()
        .task_definition(arn)
        .send()
        .await
        .map_err(|err| error::from_sdk("DescribeTaskDefinition", err))?;
    Ok(output.task_definition().map(ecs_convert::task_definition))
}

async fn fetch_task_with_definition(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    task_arn: &str,
) -> Result<Option<(Task, TaskDefinition)>, AwsError> {
    let tasks = describe_tasks_batch(client, cluster, &[task_arn.to_owned()]).await?;
    let Some(task) = tasks.into_iter().next() else {
        return Ok(None);
    };
    let definition = fetch_task_definition(client, &task.task_definition_arn).await?;
    Ok(definition.map(|definition| (task, definition)))
}

async fn fetch_task_definition_revisions(
    client: &aws_sdk_ecs::Client,
    family: &str,
    limit: usize,
) -> Result<Vec<String>, AwsError> {
    let output = client
        .list_task_definitions()
        .family_prefix(family)
        .sort(SortOrder::Desc)
        .send()
        .await
        .map_err(|err| error::from_sdk("ListTaskDefinitions", err))?;
    let mut arns = output.task_definition_arns().to_vec();
    arns.sort_by_key(|arn| Reverse(extract_task_def_revision(arn).parse::<u64>().ok()));
    arns.truncate(limit);
    Ok(arns)
}

#[cfg(test)]
mod tests {
    use aws_sdk_ecs::Client;
    use aws_sdk_ecs::config::retry::RetryConfig;
    use aws_sdk_ecs::error::ErrorMetadata;
    use aws_sdk_ecs::operation::describe_services::{
        DescribeServicesError, DescribeServicesOutput,
    };
    use aws_sdk_ecs::operation::describe_task_definition::{
        DescribeTaskDefinitionError, DescribeTaskDefinitionOutput,
    };
    use aws_sdk_ecs::operation::describe_tasks::{DescribeTasksError, DescribeTasksOutput};
    use aws_sdk_ecs::operation::list_clusters::{ListClustersError, ListClustersOutput};
    use aws_sdk_ecs::operation::list_services::{ListServicesError, ListServicesOutput};
    use aws_sdk_ecs::operation::list_task_definitions::{
        ListTaskDefinitionsError, ListTaskDefinitionsOutput,
    };
    use aws_sdk_ecs::operation::list_tasks::{ListTasksError, ListTasksOutput};
    use aws_sdk_ecs::types::{
        Service as SdkService, Task as SdkTask, TaskDefinition as SdkTaskDefinition,
    };
    use aws_smithy_mocks::{Rule, RuleMode, mock, mock_client};

    use super::*;

    fn client(rules: &[&Rule]) -> Client {
        mock_client!(aws_sdk_ecs, RuleMode::MatchAny, rules, |config| {
            config.retry_config(RetryConfig::disabled())
        })
    }

    fn denied() -> ErrorMetadata {
        ErrorMetadata::builder()
            .code("AccessDeniedException")
            .message("not allowed")
            .build()
    }

    fn assert_denied(err: &AwsError, operation: &str) {
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
        assert_eq!(err.operation, operation);
        assert_eq!(err.message, "AccessDeniedException: not allowed");
    }

    fn pages_with_tokens(
        pages: impl IntoIterator<Item = Vec<String>>,
    ) -> Vec<(Vec<String>, Option<String>)> {
        let pages: Vec<Vec<String>> = pages.into_iter().collect();
        let tokens = pages
            .iter()
            .skip(1)
            .map(|_| Some("next".to_owned()))
            .chain(std::iter::once(None));
        pages.iter().cloned().zip(tokens).collect()
    }

    fn cluster_arn(name: &str) -> String {
        format!("arn:aws:ecs:us-east-1:123456789012:cluster/{name}")
    }

    fn service_name(index: usize) -> String {
        format!("svc-{index:02}")
    }

    fn service_arn(name: &str) -> String {
        format!("arn:aws:ecs:us-east-1:123456789012:service/c/{name}")
    }

    fn task_arn(index: usize) -> String {
        format!("arn:aws:ecs:us-east-1:123456789012:task/c/{index:03}")
    }

    fn definition_arn(revision: u32) -> String {
        format!("arn:aws:ecs:us-east-1:123456789012:task-definition/web:{revision}")
    }

    fn sdk_task(arn: &str) -> SdkTask {
        SdkTask::builder()
            .task_arn(arn)
            .task_definition_arn(definition_arn(1))
            .last_status("RUNNING")
            .build()
    }

    fn list_clusters_rule(pages: impl IntoIterator<Item = Vec<String>>) -> Rule {
        let mut sequence = mock!(Client::list_clusters).sequence();
        for (page, token) in pages_with_tokens(pages) {
            sequence = sequence.output(move || {
                ListClustersOutput::builder()
                    .set_cluster_arns(Some(page.clone()))
                    .set_next_token(token.clone())
                    .build()
            });
        }
        sequence.build()
    }

    fn list_services_rule(pages: impl IntoIterator<Item = Vec<String>>) -> Rule {
        let mut sequence = mock!(Client::list_services)
            .match_requests(|req| req.cluster() == Some("c"))
            .sequence();
        for (page, token) in pages_with_tokens(pages) {
            sequence = sequence.output(move || {
                ListServicesOutput::builder()
                    .set_service_arns(Some(page.clone()))
                    .set_next_token(token.clone())
                    .build()
            });
        }
        sequence.build()
    }

    fn describe_services_rule(batch: Vec<String>) -> Rule {
        let expected = batch.clone();
        mock!(Client::describe_services)
            .match_requests(move |req| {
                req.cluster() == Some("c") && req.services() == expected.as_slice()
            })
            .then_output(move || {
                DescribeServicesOutput::builder()
                    .set_services(Some(
                        batch
                            .iter()
                            .map(|name| {
                                SdkService::builder()
                                    .service_name(name)
                                    .running_count(1)
                                    .build()
                            })
                            .collect(),
                    ))
                    .build()
            })
    }

    fn list_tasks_rule(
        status: Option<DesiredStatus>,
        pages: impl IntoIterator<Item = Vec<String>>,
    ) -> Rule {
        let mut sequence = mock!(Client::list_tasks)
            .match_requests(move |req| {
                req.cluster() == Some("c")
                    && req.service_name() == Some("web")
                    && req.desired_status() == status.as_ref()
            })
            .sequence();
        for (page, token) in pages_with_tokens(pages) {
            sequence = sequence.output(move || {
                ListTasksOutput::builder()
                    .set_task_arns(Some(page.clone()))
                    .set_next_token(token.clone())
                    .build()
            });
        }
        sequence.build()
    }

    fn describe_tasks_rule(batch: Vec<String>) -> Rule {
        let expected = batch.clone();
        mock!(Client::describe_tasks)
            .match_requests(move |req| {
                req.cluster() == Some("c") && req.tasks() == expected.as_slice()
            })
            .then_output(move || {
                DescribeTasksOutput::builder()
                    .set_tasks(Some(batch.iter().map(|arn| sdk_task(arn)).collect()))
                    .build()
            })
    }

    fn describe_tasks_error_rule() -> Rule {
        mock!(Client::describe_tasks).then_error(|| DescribeTasksError::generic(denied()))
    }

    #[tokio::test]
    async fn clusters_follow_every_page() {
        let rule = list_clusters_rule(vec![
            vec![cluster_arn("alpha"), cluster_arn("beta")],
            vec![cluster_arn("gamma")],
        ]);
        let found = fetch_clusters(&client(&[&rule])).await.unwrap();
        let names: Vec<&str> = found.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["alpha", "beta", "gamma"]);
        assert_eq!(found.first().unwrap().arn, cluster_arn("alpha"));
        assert_eq!(rule.num_calls(), 2);
    }

    #[tokio::test]
    async fn clusters_empty() {
        let rule = list_clusters_rule(vec![vec![]]);
        assert_eq!(fetch_clusters(&client(&[&rule])).await.unwrap(), vec![]);
    }

    #[tokio::test]
    async fn clusters_service_error() {
        let rule = mock!(Client::list_clusters).then_error(|| ListClustersError::generic(denied()));
        let err = fetch_clusters(&client(&[&rule])).await.unwrap_err();
        assert_denied(&err, "ListClusters");
    }

    #[tokio::test]
    async fn services_split_eleven_names_into_batches_of_ten_and_keep_order() {
        let names: Vec<String> = (0..11).map(service_name).collect();
        let arns: Vec<String> = names.iter().map(|n| service_arn(n)).collect();
        let list = list_services_rule(vec![
            arns.iter().take(6).cloned().collect(),
            arns.iter().skip(6).cloned().collect(),
        ]);
        let first = describe_services_rule(names.iter().take(10).cloned().collect());
        let second = describe_services_rule(names.iter().skip(10).cloned().collect());

        let found = fetch_services(&client(&[&list, &first, &second]), "c")
            .await
            .unwrap();

        let found_names: Vec<String> = found.into_iter().map(|s| s.name).collect();
        assert_eq!(found_names, names);
        assert_eq!(
            (list.num_calls(), first.num_calls(), second.num_calls()),
            (2, 1, 1)
        );
    }

    #[tokio::test]
    async fn services_empty_makes_no_describe_call() {
        let list = list_services_rule(vec![vec![]]);
        assert_eq!(
            fetch_services(&client(&[&list]), "c").await.unwrap(),
            vec![]
        );
    }

    #[tokio::test]
    async fn services_list_error() {
        let rule = mock!(Client::list_services).then_error(|| ListServicesError::generic(denied()));
        let err = fetch_services(&client(&[&rule]), "c").await.unwrap_err();
        assert_denied(&err, "ListServices");
    }

    #[tokio::test]
    async fn services_describe_error() {
        let list = list_services_rule(vec![vec![service_arn("web")]]);
        let describe = mock!(Client::describe_services)
            .then_error(|| DescribeServicesError::generic(denied()));
        let err = fetch_services(&client(&[&list, &describe]), "c")
            .await
            .unwrap_err();
        assert_denied(&err, "DescribeServices");
    }

    #[tokio::test]
    async fn service_returns_the_first_match() {
        let rule = describe_services_rule(vec!["web".to_owned()]);
        let found = fetch_service(&client(&[&rule]), "c", "web").await.unwrap();
        assert_eq!(found.unwrap().name, "web");
    }

    #[tokio::test]
    async fn service_missing_is_none() {
        let rule = mock!(Client::describe_services)
            .then_output(|| DescribeServicesOutput::builder().build());
        let found = fetch_service(&client(&[&rule]), "c", "gone").await.unwrap();
        assert_eq!(found, None);
    }

    #[tokio::test]
    async fn service_error() {
        let rule = mock!(Client::describe_services)
            .then_error(|| DescribeServicesError::generic(denied()));
        let err = fetch_service(&client(&[&rule]), "c", "web")
            .await
            .unwrap_err();
        assert_denied(&err, "DescribeServices");
    }

    #[tokio::test]
    async fn tasks_follow_pages_and_split_101_arns_into_batches_of_100() {
        let arns: Vec<String> = (0..101).map(task_arn).collect();
        let list = list_tasks_rule(
            None,
            vec![
                arns.iter().take(100).cloned().collect(),
                arns.iter().skip(100).cloned().collect(),
            ],
        );
        let first = describe_tasks_rule(arns.iter().take(100).cloned().collect());
        let second = describe_tasks_rule(arns.iter().skip(100).cloned().collect());

        let found = fetch_tasks(&client(&[&list, &first, &second]), "c", "web")
            .await
            .unwrap();

        let found_arns: Vec<String> = found.into_iter().map(|t| t.arn).collect();
        assert_eq!(found_arns, arns);
        assert_eq!(
            (list.num_calls(), first.num_calls(), second.num_calls()),
            (2, 1, 1)
        );
    }

    #[tokio::test]
    async fn tasks_empty_makes_no_describe_call() {
        let list = list_tasks_rule(None, vec![vec![]]);
        assert_eq!(
            fetch_tasks(&client(&[&list]), "c", "web").await.unwrap(),
            vec![]
        );
    }

    #[tokio::test]
    async fn tasks_list_error() {
        let rule = mock!(Client::list_tasks).then_error(|| ListTasksError::generic(denied()));
        let err = fetch_tasks(&client(&[&rule]), "c", "web")
            .await
            .unwrap_err();
        assert_denied(&err, "ListTasks");
    }

    #[tokio::test]
    async fn tasks_describe_error() {
        let list = list_tasks_rule(None, vec![vec![task_arn(1)]]);
        let describe = describe_tasks_error_rule();
        let err = fetch_tasks(&client(&[&list, &describe]), "c", "web")
            .await
            .unwrap_err();
        assert_denied(&err, "DescribeTasks");
    }

    #[tokio::test]
    async fn history_lists_running_then_stopped_and_stops_at_the_limit() {
        let running = list_tasks_rule(
            Some(DesiredStatus::Running),
            vec![vec![task_arn(1)], vec![task_arn(2)]],
        );
        let stopped = list_tasks_rule(
            Some(DesiredStatus::Stopped),
            vec![
                vec![task_arn(10), task_arn(11)],
                vec![task_arn(12), task_arn(13)],
                vec![task_arn(14)],
            ],
        );
        let wanted = [1, 2, 10, 11, 12].map(task_arn).to_vec();
        let describe = describe_tasks_rule(wanted.clone());

        let found = fetch_task_history(&client(&[&running, &stopped, &describe]), "c", "web", 3)
            .await
            .unwrap();

        let found_arns: Vec<String> = found.into_iter().map(|t| t.arn).collect();
        assert_eq!(found_arns, wanted);
        assert_eq!((running.num_calls(), stopped.num_calls()), (2, 2));
    }

    #[tokio::test]
    async fn history_with_zero_stopped_limit_never_lists_stopped_tasks() {
        let running = list_tasks_rule(Some(DesiredStatus::Running), vec![vec![task_arn(1)]]);
        let stopped = list_tasks_rule(Some(DesiredStatus::Stopped), vec![vec![task_arn(9)]]);
        let describe = describe_tasks_rule(vec![task_arn(1)]);

        let found = fetch_task_history(&client(&[&running, &stopped, &describe]), "c", "web", 0)
            .await
            .unwrap();

        assert_eq!(found.len(), 1);
        assert_eq!(stopped.num_calls(), 0);
    }

    #[tokio::test]
    async fn history_splits_101_tasks_into_two_describe_calls_in_order() {
        let arns: Vec<String> = (0..101).map(task_arn).collect();
        let running = list_tasks_rule(
            Some(DesiredStatus::Running),
            vec![arns.iter().take(100).cloned().collect()],
        );
        let stopped = list_tasks_rule(
            Some(DesiredStatus::Stopped),
            vec![arns.iter().skip(100).cloned().collect()],
        );
        let first = describe_tasks_rule(arns.iter().take(100).cloned().collect());
        let second = describe_tasks_rule(arns.iter().skip(100).cloned().collect());

        let found = fetch_task_history(
            &client(&[&running, &stopped, &first, &second]),
            "c",
            "web",
            50,
        )
        .await
        .unwrap();

        let found_arns: Vec<String> = found.into_iter().map(|t| t.arn).collect();
        assert_eq!(found_arns, arns);
    }

    #[tokio::test]
    async fn history_empty_makes_no_describe_call() {
        let running = list_tasks_rule(Some(DesiredStatus::Running), vec![vec![]]);
        let stopped = list_tasks_rule(Some(DesiredStatus::Stopped), vec![vec![]]);
        let found = fetch_task_history(&client(&[&running, &stopped]), "c", "web", 50)
            .await
            .unwrap();
        assert_eq!(found, vec![]);
    }

    fn list_tasks_error_rule(status: DesiredStatus) -> Rule {
        mock!(Client::list_tasks)
            .match_requests(move |req| {
                req.cluster() == Some("c")
                    && req.service_name() == Some("web")
                    && req.desired_status() == Some(&status)
            })
            .then_error(|| ListTasksError::generic(denied()))
    }

    #[tokio::test]
    async fn history_fails_when_only_the_stopped_list_fails() {
        let running = list_tasks_rule(Some(DesiredStatus::Running), vec![vec![task_arn(1)]]);
        let stopped = list_tasks_error_rule(DesiredStatus::Stopped);
        let describe = describe_tasks_rule(vec![task_arn(1)]);
        let err = fetch_task_history(&client(&[&running, &stopped, &describe]), "c", "web", 50)
            .await
            .unwrap_err();
        assert_denied(&err, "ListTasks");
    }

    #[tokio::test]
    async fn history_fails_when_only_the_running_list_fails() {
        let running = list_tasks_error_rule(DesiredStatus::Running);
        let stopped = list_tasks_rule(Some(DesiredStatus::Stopped), vec![vec![task_arn(9)]]);
        let describe = describe_tasks_rule(vec![task_arn(9)]);
        let err = fetch_task_history(&client(&[&running, &stopped, &describe]), "c", "web", 50)
            .await
            .unwrap_err();
        assert_denied(&err, "ListTasks");
    }

    #[tokio::test]
    async fn history_list_error() {
        let rule = mock!(Client::list_tasks).then_error(|| ListTasksError::generic(denied()));
        let err = fetch_task_history(&client(&[&rule]), "c", "web", 50)
            .await
            .unwrap_err();
        assert_denied(&err, "ListTasks");
    }

    #[tokio::test]
    async fn history_describe_error() {
        let running = list_tasks_rule(Some(DesiredStatus::Running), vec![vec![task_arn(1)]]);
        let stopped = list_tasks_rule(Some(DesiredStatus::Stopped), vec![vec![]]);
        let describe = describe_tasks_error_rule();
        let err = fetch_task_history(&client(&[&running, &stopped, &describe]), "c", "web", 50)
            .await
            .unwrap_err();
        assert_denied(&err, "DescribeTasks");
    }

    fn describe_definition_rule(arn: &'static str) -> Rule {
        mock!(Client::describe_task_definition)
            .match_requests(move |req| req.task_definition() == Some(arn))
            .then_output(move || {
                DescribeTaskDefinitionOutput::builder()
                    .task_definition(
                        SdkTaskDefinition::builder()
                            .task_definition_arn(arn)
                            .family("web")
                            .revision(1)
                            .build(),
                    )
                    .build()
            })
    }

    #[tokio::test]
    async fn task_with_definition_fetches_the_definition_the_task_names() {
        let describe = describe_tasks_rule(vec![task_arn(1)]);
        let definition =
            describe_definition_rule("arn:aws:ecs:us-east-1:123456789012:task-definition/web:1");

        let (task, definition) =
            fetch_task_with_definition(&client(&[&describe, &definition]), "c", &task_arn(1))
                .await
                .unwrap()
                .unwrap();

        assert_eq!(task.arn, task_arn(1));
        assert_eq!(definition.family, "web");
    }

    #[tokio::test]
    async fn task_with_definition_returns_none_when_no_task() {
        let describe =
            mock!(Client::describe_tasks).then_output(|| DescribeTasksOutput::builder().build());
        let found = fetch_task_with_definition(&client(&[&describe]), "c", "gone")
            .await
            .unwrap();
        assert_eq!(found, None);
    }

    #[tokio::test]
    async fn task_with_definition_returns_none_when_no_definition() {
        let describe = describe_tasks_rule(vec![task_arn(1)]);
        let definition = mock!(Client::describe_task_definition)
            .then_output(|| DescribeTaskDefinitionOutput::builder().build());
        let found =
            fetch_task_with_definition(&client(&[&describe, &definition]), "c", &task_arn(1))
                .await
                .unwrap();
        assert_eq!(found, None);
    }

    #[tokio::test]
    async fn task_with_definition_task_error() {
        let describe = describe_tasks_error_rule();
        let err = fetch_task_with_definition(&client(&[&describe]), "c", "t")
            .await
            .unwrap_err();
        assert_denied(&err, "DescribeTasks");
    }

    #[tokio::test]
    async fn task_with_definition_definition_error() {
        let describe = describe_tasks_rule(vec![task_arn(1)]);
        let definition = mock!(Client::describe_task_definition)
            .then_error(|| DescribeTaskDefinitionError::generic(denied()));
        let err = fetch_task_with_definition(&client(&[&describe, &definition]), "c", &task_arn(1))
            .await
            .unwrap_err();
        assert_denied(&err, "DescribeTaskDefinition");
    }

    #[tokio::test]
    async fn task_definition_found_missing_and_error() {
        let arn = "arn:aws:ecs:us-east-1:123456789012:task-definition/web:1";
        let found = describe_definition_rule(arn);
        let fetched = fetch_task_definition(&client(&[&found]), arn)
            .await
            .unwrap();
        assert_eq!(fetched.unwrap().revision, 1);

        let empty = mock!(Client::describe_task_definition)
            .then_output(|| DescribeTaskDefinitionOutput::builder().build());
        assert_eq!(
            fetch_task_definition(&client(&[&empty]), arn)
                .await
                .unwrap(),
            None
        );

        let failing = mock!(Client::describe_task_definition)
            .then_error(|| DescribeTaskDefinitionError::generic(denied()));
        let err = fetch_task_definition(&client(&[&failing]), arn)
            .await
            .unwrap_err();
        assert_denied(&err, "DescribeTaskDefinition");
    }

    fn failure(arn: &str, reason: Option<&str>, detail: Option<&str>) -> Failure {
        Failure::builder()
            .arn(arn)
            .set_reason(reason.map(str::to_owned))
            .set_detail(detail.map(str::to_owned))
            .build()
    }

    #[test]
    fn no_failures_is_ok() {
        assert_eq!(check_failures("DescribeTasks", &[]), Ok(()));
    }

    #[test]
    fn missing_failures_are_ignored() {
        let failures = [failure("a", Some("MISSING"), None)];
        assert_eq!(check_failures("DescribeTasks", &failures), Ok(()));
    }

    #[test]
    fn a_failure_names_its_resource_and_reason() {
        let failures = [failure("arn-1", Some("RESOURCE_NOT_READY"), None)];
        let err = check_failures("DescribeTasks", &failures).unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::Service);
        assert_eq!(err.operation, "DescribeTasks");
        assert_eq!(
            err.message,
            "ECS could not describe arn-1: RESOURCE_NOT_READY"
        );
    }

    #[test]
    fn a_failure_includes_its_detail() {
        let failures = [failure(
            "arn-1",
            Some("RESOURCE_NOT_READY"),
            Some("try later"),
        )];
        let err = check_failures("DescribeServices", &failures).unwrap_err();
        assert_eq!(err.operation, "DescribeServices");
        assert_eq!(
            err.message,
            "ECS could not describe arn-1: RESOURCE_NOT_READY (try later)"
        );
    }

    #[test]
    fn several_failures_report_the_first_and_count_the_rest() {
        let failures = [
            failure("arn-1", Some("MISSING"), None),
            failure("arn-2", Some("A"), None),
            failure("arn-3", Some("B"), None),
            failure("arn-4", Some("C"), None),
        ];
        let err = check_failures("DescribeTasks", &failures).unwrap_err();
        assert_eq!(
            err.message,
            "ECS could not describe arn-2: A, and 2 more failed"
        );
    }

    #[test]
    fn a_failure_without_a_reason_is_not_missing() {
        let failures = [failure("arn-1", None, None)];
        let err = check_failures("DescribeTasks", &failures).unwrap_err();
        assert_eq!(err.message, "ECS could not describe arn-1: no reason given");
    }

    #[test]
    fn empty_failure_fields_read_as_absent() {
        let failures = [failure("", Some(""), Some(""))];
        let err = check_failures("DescribeTasks", &failures).unwrap_err();
        assert_eq!(
            err.message,
            "ECS could not describe unknown resource: no reason given"
        );
    }

    fn describe_services_failure_rule(reason: &'static str) -> Rule {
        mock!(Client::describe_services).then_output(move || {
            DescribeServicesOutput::builder()
                .services(SdkService::builder().service_name("web").build())
                .failures(failure("arn-x", Some(reason), None))
                .build()
        })
    }

    fn describe_tasks_failure_rule(reason: &'static str) -> Rule {
        mock!(Client::describe_tasks).then_output(move || {
            DescribeTasksOutput::builder()
                .tasks(sdk_task(&task_arn(1)))
                .failures(failure("arn-x", Some(reason), None))
                .build()
        })
    }

    #[tokio::test]
    async fn services_with_a_describe_failure_are_an_error() {
        let list = list_services_rule(vec![vec![service_arn("web")]]);
        let describe = describe_services_failure_rule("OTHER");
        let err = fetch_services(&client(&[&list, &describe]), "c")
            .await
            .unwrap_err();
        assert_eq!(err.operation, "DescribeServices");
        assert_eq!(err.message, "ECS could not describe arn-x: OTHER");
    }

    #[tokio::test]
    async fn service_with_a_describe_failure_is_an_error() {
        let rule = describe_services_failure_rule("OTHER");
        let err = fetch_service(&client(&[&rule]), "c", "web")
            .await
            .unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::Service);
    }

    #[tokio::test]
    async fn service_reported_missing_is_none() {
        let rule = mock!(Client::describe_services).then_output(|| {
            DescribeServicesOutput::builder()
                .failures(failure("arn-x", Some("MISSING"), None))
                .build()
        });
        let found = fetch_service(&client(&[&rule]), "c", "gone").await.unwrap();
        assert_eq!(found, None);
    }

    #[tokio::test]
    async fn services_reported_missing_are_dropped() {
        let list = list_services_rule(vec![vec![service_arn("web")]]);
        let describe = mock!(Client::describe_services).then_output(|| {
            DescribeServicesOutput::builder()
                .failures(failure("arn-x", Some("MISSING"), None))
                .build()
        });
        let found = fetch_services(&client(&[&list, &describe]), "c")
            .await
            .unwrap();
        assert_eq!(found, vec![]);
    }

    #[tokio::test]
    async fn tasks_with_a_describe_failure_are_an_error() {
        let list = list_tasks_rule(None, vec![vec![task_arn(1)]]);
        let describe = describe_tasks_failure_rule("OTHER");
        let err = fetch_tasks(&client(&[&list, &describe]), "c", "web")
            .await
            .unwrap_err();
        assert_eq!(err.operation, "DescribeTasks");
        assert_eq!(err.message, "ECS could not describe arn-x: OTHER");
    }

    #[tokio::test]
    async fn task_with_definition_with_a_describe_failure_is_an_error() {
        let describe = describe_tasks_failure_rule("OTHER");
        let err = fetch_task_with_definition(&client(&[&describe]), "c", &task_arn(1))
            .await
            .unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::Service);
    }

    #[tokio::test]
    async fn tasks_reported_missing_are_dropped() {
        let list = list_tasks_rule(None, vec![vec![task_arn(1)]]);
        let describe = mock!(Client::describe_tasks).then_output(|| {
            DescribeTasksOutput::builder()
                .failures(failure(&task_arn(1), Some("MISSING"), None))
                .build()
        });
        let found = fetch_tasks(&client(&[&list, &describe]), "c", "web")
            .await
            .unwrap();
        assert_eq!(found, vec![]);
    }

    #[tokio::test]
    async fn task_with_definition_reported_missing_is_none() {
        let describe = mock!(Client::describe_tasks).then_output(|| {
            DescribeTasksOutput::builder()
                .failures(failure("arn-x", Some("MISSING"), None))
                .build()
        });
        let found = fetch_task_with_definition(&client(&[&describe]), "c", "gone")
            .await
            .unwrap();
        assert_eq!(found, None);
    }

    fn list_definitions_rule(arns: Vec<String>) -> Rule {
        mock!(Client::list_task_definitions)
            .match_requests(|req| {
                req.family_prefix() == Some("web") && req.sort() == Some(&SortOrder::Desc)
            })
            .then_output(move || {
                ListTaskDefinitionsOutput::builder()
                    .set_task_definition_arns(Some(arns.clone()))
                    .build()
            })
    }

    #[tokio::test]
    async fn revisions_sort_numerically_descending_and_honour_the_limit() {
        let rule = list_definitions_rule(vec![
            definition_arn(9),
            definition_arn(10),
            definition_arn(2),
        ]);
        let c = client(&[&rule]);

        let all = fetch_task_definition_revisions(&c, "web", 10)
            .await
            .unwrap();
        assert_eq!(all, [10, 9, 2].map(definition_arn));

        let limited = fetch_task_definition_revisions(&c, "web", 2).await.unwrap();
        assert_eq!(limited, [10, 9].map(definition_arn));
    }

    #[tokio::test]
    async fn revisions_empty() {
        let rule = list_definitions_rule(vec![]);
        let found = fetch_task_definition_revisions(&client(&[&rule]), "web", 10)
            .await
            .unwrap();
        assert_eq!(found, Vec::<String>::new());
    }

    #[tokio::test]
    async fn revisions_service_error() {
        let rule = mock!(Client::list_task_definitions)
            .then_error(|| ListTaskDefinitionsError::generic(denied()));
        let err = fetch_task_definition_revisions(&client(&[&rule]), "web", 10)
            .await
            .unwrap_err();
        assert_denied(&err, "ListTaskDefinitions");
    }
}
