#[cfg(test)]
pub mod common;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lazy_ecs_core::container::{
        VolumeMount, build_log_group_arn, build_log_stream_name, container_definition,
        environment_variables, log_target, parse_secret_source, port_mappings, secrets,
        volume_mounts,
    };
    use lazy_ecs_core::taskdef::{
        ContainerDefinition, MountPoint, PortMapping, TaskDefinition, Volume,
    };
    use serde_json::{Map, Value, json};

    use super::common::{Case, str_arg};

    fn text(value: &Value, key: &str) -> Option<String> {
        value.get(key).and_then(Value::as_str).map(str::to_owned)
    }

    fn items(value: &Value, key: &str) -> Vec<Value> {
        value
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    fn pairs(value: &Value, key: &str, value_key: &str) -> BTreeMap<String, String> {
        items(value, key)
            .iter()
            .filter_map(|item| Some((text(item, "name")?, text(item, value_key)?)))
            .collect()
    }

    fn log_options(value: &Value) -> BTreeMap<String, String> {
        let options = value.get("logConfiguration").and_then(|c| c.get("options"));
        options
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(key, option)| Some((key.clone(), option.as_str()?.to_owned())))
            .collect()
    }

    fn port(value: &Value) -> PortMapping {
        let number = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_i64)
                .and_then(|n| i32::try_from(n).ok())
        };
        PortMapping {
            container_port: number("containerPort"),
            host_port: number("hostPort"),
            protocol: text(value, "protocol"),
            name: text(value, "name"),
            app_protocol: text(value, "appProtocol"),
            container_port_range: text(value, "containerPortRange"),
        }
    }

    fn container(value: &Value) -> ContainerDefinition {
        ContainerDefinition {
            name: text(value, "name").unwrap_or_default(),
            image: text(value, "image").unwrap_or_default(),
            cpu: None,
            memory: None,
            memory_reservation: None,
            environment: pairs(value, "environment", "value"),
            secrets: pairs(value, "secrets", "valueFrom"),
            port_mappings: items(value, "portMappings").iter().map(port).collect(),
            mount_points: items(value, "mountPoints")
                .iter()
                .map(|mount| MountPoint {
                    source_volume: text(mount, "sourceVolume").unwrap_or_default(),
                    container_path: text(mount, "containerPath").unwrap_or_default(),
                    read_only: mount
                        .get("readOnly")
                        .and_then(Value::as_bool)
                        .unwrap_or_default(),
                })
                .collect(),
            command: None,
            entry_point: None,
            log_driver: value
                .get("logConfiguration")
                .and_then(|config| text(config, "logDriver")),
            log_options: log_options(value),
        }
    }

    fn task_definition(value: &Value) -> TaskDefinition {
        TaskDefinition {
            arn: String::new(),
            family: String::new(),
            revision: 0,
            cpu: None,
            memory: None,
            containers: items(value, "containerDefinitions")
                .iter()
                .map(container)
                .collect(),
            volumes: items(value, "volumes")
                .iter()
                .map(|volume| Volume {
                    name: text(volume, "name").unwrap_or_default(),
                    host_path: volume.get("host").and_then(|host| text(host, "sourcePath")),
                })
                .collect(),
        }
    }

    fn port_json(port: &PortMapping) -> Value {
        let mut map = Map::new();
        for (key, number) in [
            ("containerPort", port.container_port),
            ("hostPort", port.host_port),
        ] {
            if let Some(number) = number {
                map.insert(key.to_owned(), json!(number));
            }
        }
        for (key, text) in [
            ("protocol", &port.protocol),
            ("name", &port.name),
            ("appProtocol", &port.app_protocol),
            ("containerPortRange", &port.container_port_range),
        ] {
            if let Some(text) = text {
                map.insert(key.to_owned(), json!(text));
            }
        }
        Value::Object(map)
    }

    fn mount_json(mount: &VolumeMount) -> Value {
        json!({
            "source_volume": mount.source_volume,
            "container_path": mount.container_path,
            "read_only": mount.read_only,
            "host_path": mount.host_path,
        })
    }

    fn arg(case: &Case, index: usize) -> Result<&Value, String> {
        case.args
            .get(index)
            .ok_or_else(|| format!("{}: missing argument {index}", case.function))
    }

    fn run(case: &Case) -> Result<Value, String> {
        let text_result = |text: String| Ok(Value::String(text));
        match case.function.as_str() {
            "build_log_group_arn" => text_result(build_log_group_arn(
                str_arg(case, 0),
                str_arg(case, 1),
                str_arg(case, 2),
            )),
            "build_log_stream_name" => text_result(build_log_stream_name(
                str_arg(case, 0),
                str_arg(case, 1),
                str_arg(case, 2),
            )),
            "get_container_definition" => {
                let definition = task_definition(arg(case, 0)?);
                Ok(container_definition(&definition, str_arg(case, 1))
                    .map_or(Value::Null, |found| json!(found.image)))
            }
            "log_target" => Ok(log_target(
                &container(arg(case, 0)?),
                str_arg(case, 1),
                str_arg(case, 2),
            )
            .map_or(Value::Null, |target| {
                json!({"group": target.group, "group_arn": target.group_arn, "stream": target.stream})
            })),
            "get_environment_variables" => {
                Ok(environment_variables(&container(arg(case, 0)?))
                    .into_iter()
                    .map(|(name, value)| json!([name, value]))
                    .collect())
            }
            "get_secrets" => Ok(secrets(&container(arg(case, 0)?))
                .into_iter()
                .map(|row| {
                    json!([row.name, row.source.map_or("", |s| s.label()), row.display_name])
                })
                .collect()),
            "_parse_secret_source" => {
                let (source, display) = parse_secret_source(str_arg(case, 0));
                Ok(json!([source.map_or("", |s| s.label()), display]))
            }
            "get_port_mappings" => Ok(port_mappings(&container(arg(case, 0)?))
                .iter()
                .map(port_json)
                .collect()),
            "get_volume_mounts" => Ok(volume_mounts(
                &task_definition(arg(case, 0)?),
                &container(arg(case, 1)?),
            )
            .into_iter()
            .map(|mount| mount_json(&mount))
            .collect()),
            other => Err(format!("unknown function {other}")),
        }
    }

    #[test]
    fn container_matches_python() {
        super::common::replay("container", run);
    }
}
