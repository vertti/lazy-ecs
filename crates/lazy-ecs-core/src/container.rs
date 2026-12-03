use std::collections::BTreeMap;

use crate::arn::{account_id, task_id};
use crate::taskdef::{ContainerDefinition, PortMapping, TaskDefinition};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTarget {
    pub group: String,
    pub group_arn: String,
    pub stream: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretSource {
    SecretsManager,
    ParameterStore,
}

impl SecretSource {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SecretsManager => "Secrets Manager",
            Self::ParameterStore => "Parameter Store",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretRow<'a> {
    pub name: &'a str,
    pub source: Option<SecretSource>,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeMount {
    pub source_volume: String,
    pub container_path: String,
    pub read_only: bool,
    pub host_path: Option<String>,
}

#[must_use]
pub fn build_log_group_arn(region: &str, account_id: &str, log_group: &str) -> String {
    format!("arn:aws:logs:{region}:{account_id}:log-group:{log_group}")
}

#[must_use]
pub fn build_log_stream_name(stream_prefix: &str, container_name: &str, task_id: &str) -> String {
    format!("{stream_prefix}/{container_name}/{task_id}")
}

#[must_use]
pub fn container_definition<'a>(
    task_definition: &'a TaskDefinition,
    container_name: &str,
) -> Option<&'a ContainerDefinition> {
    task_definition
        .containers
        .iter()
        .find(|container| container.name == container_name)
}

#[must_use]
pub fn log_target(
    container: &ContainerDefinition,
    task_arn: &str,
    region: &str,
) -> Option<LogTarget> {
    if container.log_driver.as_deref() != Some("awslogs") {
        return None;
    }
    let group = container
        .log_options
        .get("awslogs-group")
        .filter(|group| !group.is_empty())?;
    let prefix = container
        .log_options
        .get("awslogs-stream-prefix")
        .map_or("ecs", String::as_str);
    let account = account_id(task_arn)?;
    Some(LogTarget {
        group: group.clone(),
        group_arn: build_log_group_arn(region, account, group),
        stream: build_log_stream_name(prefix, &container.name, task_id(task_arn)),
    })
}

#[must_use]
pub fn environment_variables(container: &ContainerDefinition) -> Vec<(&str, &str)> {
    pairs(&container.environment)
}

#[must_use]
pub fn secrets(container: &ContainerDefinition) -> Vec<SecretRow<'_>> {
    pairs(&container.secrets)
        .into_iter()
        .map(|(name, value_from)| {
            let (source, display_name) = parse_secret_source(value_from);
            SecretRow {
                name,
                source,
                display_name,
            }
        })
        .collect()
}

#[must_use]
pub fn parse_secret_source(value_from: &str) -> (Option<SecretSource>, String) {
    if value_from.contains("secretsmanager") {
        let parts: Vec<&str> = value_from.split(':').collect();
        let display = match (parts.get(6), parts.get(7)) {
            (Some(name), Some(suffix)) => format!("{name}-{suffix}"),
            (Some(name), None) => (*name).to_owned(),
            (None, _) => value_from.to_owned(),
        };
        return (Some(SecretSource::SecretsManager), display);
    }
    if let Some((_, parameter)) = value_from.split_once(":parameter/") {
        return (Some(SecretSource::ParameterStore), parameter.to_owned());
    }
    if value_from.contains("ssm") || value_from.contains("parameter") {
        return (Some(SecretSource::ParameterStore), value_from.to_owned());
    }
    (None, value_from.to_owned())
}

#[must_use]
pub fn port_mappings(container: &ContainerDefinition) -> &[PortMapping] {
    &container.port_mappings
}

#[must_use]
pub fn volume_mounts(
    task_definition: &TaskDefinition,
    container: &ContainerDefinition,
) -> Vec<VolumeMount> {
    let host_paths: BTreeMap<&str, Option<&str>> = task_definition
        .volumes
        .iter()
        .map(|volume| (volume.name.as_str(), volume.host_path.as_deref()))
        .collect();
    container
        .mount_points
        .iter()
        .map(|mount| VolumeMount {
            source_volume: mount.source_volume.clone(),
            container_path: mount.container_path.clone(),
            read_only: mount.read_only,
            host_path: host_paths
                .get(mount.source_volume.as_str())
                .copied()
                .flatten()
                .filter(|path| !path.is_empty())
                .map(str::to_owned),
        })
        .collect()
}

fn pairs(map: &BTreeMap<String, String>) -> Vec<(&str, &str)> {
    map.iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskdef::{MountPoint, Volume};

    const TASK_ARN: &str = "arn:aws:ecs:us-east-1:123:task/cluster/abc123";

    fn container(name: &str) -> ContainerDefinition {
        ContainerDefinition {
            name: name.to_owned(),
            image: format!("{name}:latest"),
            cpu: None,
            memory: None,
            memory_reservation: None,
            environment: BTreeMap::new(),
            secrets: BTreeMap::new(),
            port_mappings: Vec::new(),
            mount_points: Vec::new(),
            command: None,
            entry_point: None,
            log_driver: None,
            log_options: BTreeMap::new(),
        }
    }

    fn task_definition(
        containers: Vec<ContainerDefinition>,
        volumes: Vec<Volume>,
    ) -> TaskDefinition {
        TaskDefinition {
            arn: String::new(),
            family: "app".to_owned(),
            revision: 1,
            cpu: None,
            memory: None,
            containers,
            volumes,
        }
    }

    fn awslogs(name: &str, options: &[(&str, &str)]) -> ContainerDefinition {
        ContainerDefinition {
            log_driver: Some("awslogs".to_owned()),
            log_options: map(options),
            ..container(name)
        }
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn mount(volume: &str, path: &str, read_only: bool) -> MountPoint {
        MountPoint {
            source_volume: volume.to_owned(),
            container_path: path.to_owned(),
            read_only,
        }
    }

    fn volume(name: &str, host_path: Option<&str>) -> Volume {
        Volume {
            name: name.to_owned(),
            host_path: host_path.map(str::to_owned),
        }
    }

    fn port(container_port: Option<i32>, host_port: Option<i32>) -> PortMapping {
        PortMapping {
            container_port,
            host_port,
            protocol: None,
            name: None,
            app_protocol: None,
            container_port_range: None,
        }
    }

    #[test]
    fn test_build_log_group_arn() {
        assert_eq!(
            build_log_group_arn("us-east-1", "123456789012", "my-log-group"),
            "arn:aws:logs:us-east-1:123456789012:log-group:my-log-group"
        );
    }

    #[test]
    fn test_build_log_stream_name() {
        assert_eq!(
            build_log_stream_name("ecs", "web-container", "abc123def456"),
            "ecs/web-container/abc123def456"
        );
    }

    #[test]
    fn test_build_log_stream_name_with_custom_prefix() {
        assert_eq!(
            build_log_stream_name("my-app", "worker", "task-id-123"),
            "my-app/worker/task-id-123"
        );
    }

    #[test]
    fn test_get_container_definition_not_found() {
        let td = task_definition(vec![container("web")], Vec::new());
        assert_eq!(container_definition(&td, "missing"), None);
    }

    #[test]
    fn test_get_container_definition_success() {
        let td = task_definition(vec![container("web"), container("worker")], Vec::new());
        let found = container_definition(&td, "worker");
        assert_eq!(found.map(|c| c.image.as_str()), Some("worker:latest"));
    }

    #[test]
    fn test_get_log_config_returns_none_for_non_awslogs_driver() {
        let mut splunk = awslogs("web", &[("awslogs-group", "/ecs/my-app")]);
        splunk.log_driver = Some("splunk".to_owned());
        assert_eq!(log_target(&splunk, TASK_ARN, "us-east-1"), None);
        assert_eq!(log_target(&container("web"), TASK_ARN, "us-east-1"), None);
    }

    #[test]
    fn test_get_log_config_returns_none_when_no_log_group() {
        for options in [&[][..], &[("awslogs-group", "")][..]] {
            let web = awslogs("web", options);
            assert_eq!(log_target(&web, TASK_ARN, "us-east-1"), None, "{options:?}");
        }
    }

    #[test]
    fn test_get_log_config_success_with_defaults() {
        let web = awslogs("web", &[("awslogs-group", "/ecs/my-app")]);
        assert_eq!(
            log_target(&web, TASK_ARN, "us-east-1"),
            Some(LogTarget {
                group: "/ecs/my-app".to_owned(),
                group_arn: "arn:aws:logs:us-east-1:123:log-group:/ecs/my-app".to_owned(),
                stream: "ecs/web/abc123".to_owned(),
            })
        );
    }

    #[test]
    fn test_get_log_config_success_with_custom_prefix() {
        let worker = awslogs(
            "worker",
            &[
                ("awslogs-group", "/ecs/workers"),
                ("awslogs-stream-prefix", "app"),
            ],
        );
        let arn = "arn:aws:ecs:us-east-1:123:task/cluster/task-id-456";
        let target = log_target(&worker, arn, "us-east-1");
        assert_eq!(
            target.map(|t| (t.group, t.stream)),
            Some((
                "/ecs/workers".to_owned(),
                "app/worker/task-id-456".to_owned()
            ))
        );
    }

    #[test]
    fn log_target_needs_an_account_id_in_the_task_arn() {
        let web = awslogs("web", &[("awslogs-group", "/ecs/my-app")]);
        assert_eq!(log_target(&web, "not-an-arn/abc", "us-east-1"), None);
    }

    #[test]
    fn environment_variables_are_sorted_by_name() {
        let mut web = container("web");
        web.environment = map(&[("ZED", "1"), ("ALPHA", "2"), ("Mid", "")]);
        assert_eq!(
            environment_variables(&web),
            [("ALPHA", "2"), ("Mid", ""), ("ZED", "1")]
        );
        assert_eq!(environment_variables(&container("web")), Vec::new());
    }

    #[test]
    fn parse_secret_source_table() {
        use SecretSource::{ParameterStore as P, SecretsManager as S};
        let cases = [
            (
                "arn:aws:secretsmanager:us-east-1:123:secret:test",
                Some(S),
                "test",
            ),
            (
                "arn:aws:secretsmanager:us-east-1:123:secret:test-AbCdEf",
                Some(S),
                "test-AbCdEf",
            ),
            (
                "arn:aws:secretsmanager:us-east-1:123:secret:test-AbCdEf:key::",
                Some(S),
                "test-AbCdEf-key",
            ),
            ("secretsmanager", Some(S), "secretsmanager"),
            (
                "arn:aws:ssm:us-east-1:123:parameter/app/db",
                Some(P),
                "app/db",
            ),
            (
                "arn:aws:ssm:us-east-1:123:other",
                Some(P),
                "arn:aws:ssm:us-east-1:123:other",
            ),
            ("my-parameter", Some(P), "my-parameter"),
            ("plain", None, "plain"),
            ("", None, ""),
        ];
        for (value_from, source, display) in cases {
            assert_eq!(
                parse_secret_source(value_from),
                (source, display.to_owned()),
                "{value_from}"
            );
        }
    }

    #[test]
    fn secrets_are_sorted_and_carry_no_value() {
        let mut web = container("web");
        web.secrets = map(&[
            (
                "SECRET_KEY",
                "arn:aws:secretsmanager:us-east-1:123:secret:test",
            ),
            ("PARAM_KEY", "arn:aws:ssm:us-east-1:123:parameter/test"),
            ("PLAIN", "x"),
        ]);
        let rows: Vec<_> = secrets(&web)
            .into_iter()
            .map(|row| (row.name, row.source, row.display_name))
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "PARAM_KEY",
                    Some(SecretSource::ParameterStore),
                    "test".to_owned()
                ),
                ("PLAIN", None, "x".to_owned()),
                (
                    "SECRET_KEY",
                    Some(SecretSource::SecretsManager),
                    "test".to_owned()
                ),
            ]
        );
        assert_eq!(SecretSource::SecretsManager.label(), "Secrets Manager");
        assert_eq!(SecretSource::ParameterStore.label(), "Parameter Store");
    }

    #[test]
    fn port_mappings_keep_task_definition_order() {
        let mut web = container("web");
        web.port_mappings = vec![port(Some(8080), Some(80)), port(Some(53), None)];
        assert_eq!(port_mappings(&web), web.port_mappings.as_slice());
    }

    #[test]
    fn volume_mounts_join_host_paths_by_volume_name() {
        let mut web = container("web");
        web.mount_points = vec![
            mount("data", "/data", false),
            mount("cache", "/cache", true),
            mount("missing", "/m", false),
            mount("empty", "/e", false),
        ];
        let td = task_definition(
            vec![web.clone()],
            vec![
                volume("data", Some("/host/data")),
                volume("cache", None),
                volume("empty", Some("")),
            ],
        );
        let got: Vec<_> = volume_mounts(&td, &web)
            .into_iter()
            .map(|m| (m.source_volume, m.container_path, m.read_only, m.host_path))
            .collect();
        let expected = [
            ("data", "/data", false, Some("/host/data")),
            ("cache", "/cache", true, None),
            ("missing", "/m", false, None),
            ("empty", "/e", false, None),
        ]
        .map(|(v, p, ro, h)| (v.to_owned(), p.to_owned(), ro, h.map(str::to_owned)));
        assert_eq!(got, expected);
    }

    #[test]
    fn volume_mounts_are_empty_without_mount_points() {
        let td = task_definition(vec![container("web")], vec![volume("data", Some("/d"))]);
        assert_eq!(volume_mounts(&td, &container("web")), Vec::new());
    }
}
