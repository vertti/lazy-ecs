use std::collections::BTreeMap;

use aws_sdk_ecs::primitives::DateTime;
use aws_sdk_ecs::types as sdk;
use lazy_ecs_core::arn::{Cluster, extract_name_from_arn};
use lazy_ecs_core::service::{Service, ServiceEvent};
use lazy_ecs_core::task::{Task, TaskContainer};
use lazy_ecs_core::taskdef::{
    ContainerDefinition, MountPoint, PortMapping, TaskDefinition, Volume,
};
use lazy_ecs_core::time::Timestamp;

pub(crate) fn timestamp(value: &DateTime) -> Option<Timestamp> {
    Timestamp::from_nanosecond(value.as_nanos()).ok()
}

fn optional_timestamp(value: Option<&DateTime>) -> Option<Timestamp> {
    value.and_then(timestamp)
}

fn owned(value: Option<&str>) -> String {
    value.unwrap_or_default().to_owned()
}

pub(crate) fn cluster(arn: &str) -> Cluster {
    Cluster {
        arn: arn.to_owned(),
        name: extract_name_from_arn(arn).to_owned(),
    }
}

pub(crate) fn service(service: &sdk::Service) -> Service {
    Service {
        name: owned(service.service_name()),
        running: service.running_count(),
        desired: service.desired_count(),
        pending: service.pending_count(),
        task_definition_arn: service.task_definition().map(str::to_owned),
        events: service.events().iter().map(service_event).collect(),
    }
}

fn service_event(event: &sdk::ServiceEvent) -> ServiceEvent {
    ServiceEvent {
        id: owned(event.id()),
        created_at: optional_timestamp(event.created_at()),
        message: owned(event.message()),
    }
}

pub(crate) fn task(task: &sdk::Task) -> Task {
    Task {
        arn: owned(task.task_arn()),
        task_definition_arn: owned(task.task_definition_arn()),
        last_status: owned(task.last_status()),
        desired_status: owned(task.desired_status()),
        stop_code: task.stop_code().map(|code| code.as_str().to_owned()),
        stopped_reason: task.stopped_reason().map(str::to_owned),
        created_at: optional_timestamp(task.created_at()),
        started_at: optional_timestamp(task.started_at()),
        stopped_at: optional_timestamp(task.stopped_at()),
        containers: task.containers().iter().map(task_container).collect(),
    }
}

fn task_container(container: &sdk::Container) -> TaskContainer {
    TaskContainer {
        name: owned(container.name()),
        image: container.image().map(str::to_owned),
        exit_code: container.exit_code(),
        reason: container.reason().map(str::to_owned),
        health_status: container
            .health_status()
            .map(|status| status.as_str().to_owned()),
        last_status: container.last_status().map(str::to_owned),
    }
}

pub(crate) fn task_definition(definition: &sdk::TaskDefinition) -> TaskDefinition {
    TaskDefinition {
        arn: owned(definition.task_definition_arn()),
        family: owned(definition.family()),
        revision: definition.revision(),
        cpu: definition.cpu().map(str::to_owned),
        memory: definition.memory().map(str::to_owned),
        containers: definition
            .container_definitions()
            .iter()
            .map(container_definition)
            .collect(),
        volumes: definition.volumes().iter().map(volume).collect(),
    }
}

fn container_definition(definition: &sdk::ContainerDefinition) -> ContainerDefinition {
    let log = definition.log_configuration();
    ContainerDefinition {
        name: owned(definition.name()),
        image: owned(definition.image()),
        cpu: Some(definition.cpu),
        memory: definition.memory(),
        memory_reservation: definition.memory_reservation(),
        environment: definition
            .environment()
            .iter()
            .filter_map(|pair| Some((pair.name()?.to_owned(), owned(pair.value()))))
            .collect(),
        secrets: definition
            .secrets()
            .iter()
            .map(|secret| (secret.name().to_owned(), secret.value_from().to_owned()))
            .collect(),
        port_mappings: definition
            .port_mappings()
            .iter()
            .map(port_mapping)
            .collect(),
        mount_points: definition.mount_points().iter().map(mount_point).collect(),
        command: definition.command.clone(),
        entry_point: definition.entry_point.clone(),
        log_driver: log.map(|log| log.log_driver().as_str().to_owned()),
        log_options: log
            .and_then(sdk::LogConfiguration::options)
            .map_or_default(|options| {
                options
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<BTreeMap<_, _>>()
            }),
    }
}

fn port_mapping(port: &sdk::PortMapping) -> PortMapping {
    PortMapping {
        container_port: port.container_port(),
        host_port: port.host_port(),
        protocol: port.protocol().map(|value| value.as_str().to_owned()),
        name: port.name().map(str::to_owned),
        app_protocol: port.app_protocol().map(|value| value.as_str().to_owned()),
        container_port_range: port.container_port_range().map(str::to_owned),
    }
}

fn mount_point(mount: &sdk::MountPoint) -> MountPoint {
    MountPoint {
        source_volume: owned(mount.source_volume()),
        container_path: owned(mount.container_path()),
        read_only: mount.read_only().unwrap_or(false),
    }
}

fn volume(volume: &sdk::Volume) -> Volume {
    Volume {
        name: owned(volume.name()),
        host_path: volume
            .host()
            .and_then(sdk::HostVolumeProperties::source_path)
            .map(str::to_owned),
    }
}

#[cfg(test)]
mod tests {
    use aws_sdk_ecs::types::{
        ApplicationProtocol, Container, ContainerDefinition as SdkContainerDefinition,
        HealthStatus, HostVolumeProperties, KeyValuePair, LogConfiguration, LogDriver,
        MountPoint as SdkMountPoint, PortMapping as SdkPortMapping, Secret, Service as SdkService,
        ServiceEvent as SdkServiceEvent, Task as SdkTask, TaskDefinition as SdkTaskDefinition,
        TaskStopCode, TransportProtocol, Volume as SdkVolume,
    };

    use super::*;

    fn ts(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn at(seconds: i64) -> DateTime {
        DateTime::from_secs(seconds)
    }

    #[test]
    fn timestamp_keeps_seconds_and_subseconds() {
        let value = DateTime::from_secs_and_nanos(1_700_000_000, 500_000_000);
        assert_eq!(timestamp(&value), Some(ts("2023-11-14T22:13:20.5Z")));
        assert_eq!(timestamp(&at(0)), Some(ts("1970-01-01T00:00:00Z")));
        assert_eq!(timestamp(&at(-1)), Some(ts("1969-12-31T23:59:59Z")));
    }

    #[test]
    fn timestamp_out_of_range_is_none() {
        assert_eq!(timestamp(&DateTime::from_secs(i64::MAX)), None);
    }

    #[test]
    fn cluster_name_is_the_last_arn_segment() {
        let arn = "arn:aws:ecs:us-east-1:123456789012:cluster/production";
        assert_eq!(
            cluster(arn),
            Cluster {
                arn: arn.to_owned(),
                name: "production".to_owned()
            }
        );
        assert_eq!(cluster("bare").name, "bare");
    }

    #[test]
    fn service_copies_counts_definition_and_events() {
        let sdk_service = SdkService::builder()
            .service_name("web-api")
            .running_count(2)
            .desired_count(3)
            .pending_count(1)
            .task_definition("arn:aws:ecs:us-east-1:1:task-definition/web-api:5")
            .events(
                SdkServiceEvent::builder()
                    .id("e1")
                    .created_at(at(1_700_000_000))
                    .message("(service web-api) has reached a steady state.")
                    .build(),
            )
            .events(SdkServiceEvent::builder().id("e2").build())
            .build();

        let converted = service(&sdk_service);

        assert_eq!(converted.name, "web-api");
        assert_eq!(
            (converted.running, converted.desired, converted.pending),
            (2, 3, 1)
        );
        assert_eq!(
            converted.task_definition_arn.as_deref(),
            Some("arn:aws:ecs:us-east-1:1:task-definition/web-api:5")
        );
        assert_eq!(
            converted.events,
            vec![
                ServiceEvent {
                    id: "e1".to_owned(),
                    created_at: Some(ts("2023-11-14T22:13:20Z")),
                    message: "(service web-api) has reached a steady state.".to_owned(),
                },
                ServiceEvent {
                    id: "e2".to_owned(),
                    created_at: None,
                    message: String::new(),
                },
            ]
        );
    }

    #[test]
    fn service_with_every_optional_field_absent() {
        assert_eq!(
            service(&SdkService::builder().build()),
            Service {
                name: String::new(),
                running: 0,
                desired: 0,
                pending: 0,
                task_definition_arn: None,
                events: vec![],
            }
        );
    }

    #[test]
    fn task_copies_every_field() {
        let sdk_task = SdkTask::builder()
            .task_arn("arn:aws:ecs:us-east-1:1:task/c/abc")
            .task_definition_arn("arn:aws:ecs:us-east-1:1:task-definition/web-api:5")
            .last_status("STOPPED")
            .desired_status("STOPPED")
            .stop_code(TaskStopCode::TaskFailedToStart)
            .stopped_reason("Essential container in task exited")
            .created_at(at(1_700_000_000))
            .started_at(at(1_700_000_060))
            .stopped_at(at(1_700_000_120))
            .containers(
                Container::builder()
                    .name("web-api")
                    .image("repo/web-api:v1")
                    .exit_code(137)
                    .reason("OutOfMemoryError: Container killed")
                    .health_status(HealthStatus::Unhealthy)
                    .last_status("STOPPED")
                    .build(),
            )
            .build();

        assert_eq!(
            task(&sdk_task),
            Task {
                arn: "arn:aws:ecs:us-east-1:1:task/c/abc".to_owned(),
                task_definition_arn: "arn:aws:ecs:us-east-1:1:task-definition/web-api:5".to_owned(),
                last_status: "STOPPED".to_owned(),
                desired_status: "STOPPED".to_owned(),
                stop_code: Some("TaskFailedToStart".to_owned()),
                stopped_reason: Some("Essential container in task exited".to_owned()),
                created_at: Some(ts("2023-11-14T22:13:20Z")),
                started_at: Some(ts("2023-11-14T22:14:20Z")),
                stopped_at: Some(ts("2023-11-14T22:15:20Z")),
                containers: vec![TaskContainer {
                    name: "web-api".to_owned(),
                    image: Some("repo/web-api:v1".to_owned()),
                    exit_code: Some(137),
                    reason: Some("OutOfMemoryError: Container killed".to_owned()),
                    health_status: Some("UNHEALTHY".to_owned()),
                    last_status: Some("STOPPED".to_owned()),
                }],
            }
        );
    }

    #[test]
    fn running_task_has_no_stop_fields() {
        let sdk_task = SdkTask::builder()
            .task_arn("t")
            .task_definition_arn("d")
            .last_status("RUNNING")
            .desired_status("RUNNING")
            .containers(
                Container::builder()
                    .name("web-api")
                    .health_status(HealthStatus::Healthy)
                    .last_status("RUNNING")
                    .build(),
            )
            .build();
        let converted = task(&sdk_task);
        assert_eq!(converted.stop_code, None);
        assert_eq!(converted.stopped_reason, None);
        assert_eq!(converted.stopped_at, None);
        let container = converted.containers.first().unwrap();
        assert_eq!(container.exit_code, None);
        assert_eq!(container.reason, None);
        assert_eq!(container.image, None);
        assert_eq!(container.health_status.as_deref(), Some("HEALTHY"));
    }

    #[test]
    fn task_with_every_optional_field_absent() {
        assert_eq!(
            task(&SdkTask::builder().build()),
            Task {
                arn: String::new(),
                task_definition_arn: String::new(),
                last_status: String::new(),
                desired_status: String::new(),
                stop_code: None,
                stopped_reason: None,
                created_at: None,
                started_at: None,
                stopped_at: None,
                containers: vec![],
            }
        );
        assert_eq!(
            task_container(&Container::builder().build()),
            TaskContainer {
                name: String::new(),
                image: None,
                exit_code: None,
                reason: None,
                health_status: None,
                last_status: None,
            }
        );
    }

    fn full_container() -> SdkContainerDefinition {
        SdkContainerDefinition::builder()
            .name("web")
            .image("repo/web:1")
            .cpu(256)
            .memory(512)
            .memory_reservation(128)
            .environment(KeyValuePair::builder().name("B").value("2").build())
            .environment(KeyValuePair::builder().name("A").value("1").build())
            .secrets(
                Secret::builder()
                    .name("DB_PASSWORD")
                    .value_from("arn:aws:secretsmanager:us-east-1:1:secret:db-AbCdEf")
                    .build()
                    .unwrap(),
            )
            .port_mappings(
                SdkPortMapping::builder()
                    .container_port(8080)
                    .host_port(80)
                    .protocol(TransportProtocol::Tcp)
                    .name("http")
                    .app_protocol(ApplicationProtocol::Http2)
                    .container_port_range("8080-8090")
                    .build(),
            )
            .mount_points(
                SdkMountPoint::builder()
                    .source_volume("data")
                    .container_path("/data")
                    .read_only(true)
                    .build(),
            )
            .command("run")
            .command("--fast")
            .entry_point("/entry")
            .log_configuration(
                LogConfiguration::builder()
                    .log_driver(LogDriver::Awslogs)
                    .options("awslogs-group", "/ecs/web")
                    .options("awslogs-region", "us-east-1")
                    .build()
                    .unwrap(),
            )
            .build()
    }

    #[test]
    fn container_definition_copies_every_field() {
        let converted = container_definition(&full_container());

        assert_eq!(converted.name, "web");
        assert_eq!(converted.image, "repo/web:1");
        assert_eq!(converted.cpu, Some(256));
        assert_eq!(converted.memory, Some(512));
        assert_eq!(converted.memory_reservation, Some(128));
        assert_eq!(
            converted.environment,
            BTreeMap::from([
                ("A".to_owned(), "1".to_owned()),
                ("B".to_owned(), "2".to_owned())
            ])
        );
        assert_eq!(
            converted.secrets,
            BTreeMap::from([(
                "DB_PASSWORD".to_owned(),
                "arn:aws:secretsmanager:us-east-1:1:secret:db-AbCdEf".to_owned()
            )])
        );
        assert_eq!(
            converted.port_mappings,
            vec![PortMapping {
                container_port: Some(8080),
                host_port: Some(80),
                protocol: Some("tcp".to_owned()),
                name: Some("http".to_owned()),
                app_protocol: Some("http2".to_owned()),
                container_port_range: Some("8080-8090".to_owned()),
            }]
        );
        assert_eq!(
            converted.mount_points,
            vec![MountPoint {
                source_volume: "data".to_owned(),
                container_path: "/data".to_owned(),
                read_only: true,
            }]
        );
        assert_eq!(
            converted.command,
            Some(vec!["run".to_owned(), "--fast".to_owned()])
        );
        assert_eq!(converted.entry_point, Some(vec!["/entry".to_owned()]));
        assert_eq!(converted.log_driver.as_deref(), Some("awslogs"));
        assert_eq!(
            converted.log_options,
            BTreeMap::from([
                ("awslogs-group".to_owned(), "/ecs/web".to_owned()),
                ("awslogs-region".to_owned(), "us-east-1".to_owned())
            ])
        );
    }

    #[test]
    fn container_definition_with_every_optional_field_absent() {
        assert_eq!(
            container_definition(&SdkContainerDefinition::builder().build()),
            ContainerDefinition {
                name: String::new(),
                image: String::new(),
                cpu: Some(0),
                memory: None,
                memory_reservation: None,
                environment: BTreeMap::new(),
                secrets: BTreeMap::new(),
                port_mappings: vec![],
                mount_points: vec![],
                command: None,
                entry_point: None,
                log_driver: None,
                log_options: BTreeMap::new(),
            }
        );
    }

    #[test]
    fn an_empty_command_list_differs_from_an_absent_one() {
        let empty = SdkContainerDefinition::builder()
            .set_command(Some(vec![]))
            .set_entry_point(Some(vec![]))
            .build();
        let converted = container_definition(&empty);
        assert_eq!(converted.command, Some(vec![]));
        assert_eq!(converted.entry_point, Some(vec![]));
    }

    #[test]
    fn a_zero_exit_code_is_kept() {
        let zero = Container::builder().exit_code(0).build();
        assert_eq!(task_container(&zero).exit_code, Some(0));
    }

    #[test]
    fn environment_entry_without_a_name_is_dropped() {
        let definition = SdkContainerDefinition::builder()
            .environment(KeyValuePair::builder().value("orphan").build())
            .environment(KeyValuePair::builder().name("EMPTY").build())
            .build();
        assert_eq!(
            container_definition(&definition).environment,
            BTreeMap::from([("EMPTY".to_owned(), String::new())])
        );
    }

    #[test]
    fn port_mapping_and_mount_point_with_every_optional_field_absent() {
        assert_eq!(
            port_mapping(&SdkPortMapping::builder().build()),
            PortMapping {
                container_port: None,
                host_port: None,
                protocol: None,
                name: None,
                app_protocol: None,
                container_port_range: None,
            }
        );
        assert_eq!(
            mount_point(&SdkMountPoint::builder().build()),
            MountPoint {
                source_volume: String::new(),
                container_path: String::new(),
                read_only: false,
            }
        );
    }

    #[test]
    fn mount_point_read_only_false_equals_absent() {
        let explicit = SdkMountPoint::builder()
            .source_volume("v")
            .container_path("/p")
            .read_only(false)
            .build();
        let omitted = SdkMountPoint::builder()
            .source_volume("v")
            .container_path("/p")
            .build();
        assert_eq!(mount_point(&explicit), mount_point(&omitted));
    }

    #[test]
    fn volumes_keep_the_host_path_when_there_is_one() {
        let with_host = SdkVolume::builder()
            .name("data")
            .host(
                HostVolumeProperties::builder()
                    .source_path("/mnt/data")
                    .build(),
            )
            .build();
        assert_eq!(
            volume(&with_host),
            Volume {
                name: "data".to_owned(),
                host_path: Some("/mnt/data".to_owned())
            }
        );
        assert_eq!(
            volume(&SdkVolume::builder().build()),
            Volume {
                name: String::new(),
                host_path: None
            }
        );
    }

    #[test]
    fn task_definition_copies_every_field() {
        let definition = SdkTaskDefinition::builder()
            .task_definition_arn("arn:aws:ecs:us-east-1:1:task-definition/web:7")
            .family("web")
            .revision(7)
            .cpu("256")
            .memory("512")
            .container_definitions(full_container())
            .volumes(SdkVolume::builder().name("data").build())
            .build();

        let converted = task_definition(&definition);

        assert_eq!(
            converted.arn,
            "arn:aws:ecs:us-east-1:1:task-definition/web:7"
        );
        assert_eq!(converted.family, "web");
        assert_eq!(converted.revision, 7);
        assert_eq!(converted.cpu.as_deref(), Some("256"));
        assert_eq!(converted.memory.as_deref(), Some("512"));
        assert_eq!(converted.containers.len(), 1);
        assert_eq!(converted.volumes.len(), 1);
    }

    #[test]
    fn task_definition_with_every_optional_field_absent() {
        assert_eq!(
            task_definition(&SdkTaskDefinition::builder().build()),
            TaskDefinition {
                arn: String::new(),
                family: String::new(),
                revision: 0,
                cpu: None,
                memory: None,
                containers: vec![],
                volumes: vec![],
            }
        );
    }
}
