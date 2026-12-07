#[cfg(test)]
pub mod common;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lazy_ecs_core::taskdef::{
        ContainerDefinition, KeyChange, MountPoint, PortMapping, TaskDefChange, TaskDefinition,
        compare_task_definitions,
    };
    use serde_json::{Map, Value, json};

    use super::common::{Case, replay};

    fn text(value: &Value, key: &str) -> Option<String> {
        value.get(key).and_then(Value::as_str).map(str::to_owned)
    }

    fn number(value: &Value, key: &str) -> Option<i32> {
        value
            .get(key)
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
    }

    fn list(value: &Value, key: &str) -> Vec<Value> {
        value
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    fn strings(value: &Value, key: &str) -> Option<Vec<String>> {
        value.get(key).and_then(Value::as_array).map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
    }

    fn pairs(value: &Value, key: &str, value_key: &str) -> BTreeMap<String, String> {
        list(value, key)
            .iter()
            .filter_map(|item| Some((text(item, "name")?, text(item, value_key)?)))
            .collect()
    }

    fn container(value: &Value) -> ContainerDefinition {
        ContainerDefinition {
            name: text(value, "name").unwrap_or_default(),
            image: text(value, "image").unwrap_or_default(),
            cpu: number(value, "cpu"),
            memory: number(value, "memory"),
            memory_reservation: number(value, "memoryReservation"),
            environment: pairs(value, "environment", "value"),
            secrets: pairs(value, "secrets", "valueFrom"),
            port_mappings: list(value, "portMappings")
                .iter()
                .map(|port| PortMapping {
                    container_port: number(port, "containerPort"),
                    host_port: number(port, "hostPort"),
                    protocol: text(port, "protocol"),
                    name: text(port, "name"),
                    app_protocol: text(port, "appProtocol"),
                    container_port_range: text(port, "containerPortRange"),
                })
                .collect(),
            mount_points: list(value, "mountPoints")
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
            command: strings(value, "command"),
            entry_point: strings(value, "entryPoint"),
            log_driver: value
                .get("logConfiguration")
                .and_then(|config| text(config, "logDriver")),
            log_options: BTreeMap::new(),
        }
    }

    fn task_definition(value: &Value) -> TaskDefinition {
        TaskDefinition {
            arn: String::new(),
            family: text(value, "family").unwrap_or_default(),
            revision: number(value, "revision").unwrap_or_default(),
            cpu: text(value, "cpu"),
            memory: text(value, "memory"),
            containers: list(value, "containerDefinitions")
                .iter()
                .map(container)
                .collect(),
            volumes: Vec::new(),
        }
    }

    fn port_json(port: &PortMapping) -> Value {
        let mut map = Map::new();
        if let Some(n) = port.container_port {
            map.insert("containerPort".to_owned(), json!(n));
        }
        if let Some(n) = port.host_port {
            map.insert("hostPort".to_owned(), json!(n));
        }
        for (key, value) in [
            ("protocol", &port.protocol),
            ("name", &port.name),
            ("appProtocol", &port.app_protocol),
            ("containerPortRange", &port.container_port_range),
        ] {
            if let Some(value) = value {
                map.insert(key.to_owned(), json!(value));
            }
        }
        Value::Object(map)
    }

    fn mount_json(mount: &MountPoint) -> Value {
        json!({
            "sourceVolume": mount.source_volume,
            "containerPath": mount.container_path,
            "readOnly": mount.read_only,
        })
    }

    fn ports_json(ports: &[PortMapping]) -> Value {
        ports.iter().map(port_json).collect()
    }

    fn mounts_json(mounts: &[MountPoint]) -> Value {
        mounts.iter().map(mount_json).collect()
    }

    fn changed(kind: &str, container: &str, old: &Value, new: &Value) -> Value {
        json!({"type": kind, "container": container, "old": old, "new": new})
    }

    fn key_change_json(prefix: &str, container: &str, change: &KeyChange) -> Value {
        match change {
            KeyChange::Removed { key, value } => {
                json!({"type": format!("{prefix}_removed"), "container": container, "key": key, "value": value})
            }
            KeyChange::Changed { key, old, new } => {
                json!({"type": format!("{prefix}_changed"), "container": container, "key": key, "old": old, "new": new})
            }
            KeyChange::Added { key, value } => {
                json!({"type": format!("{prefix}_added"), "container": container, "key": key, "value": value})
            }
        }
    }

    fn scalar_change_json(change: &TaskDefChange) -> Value {
        use TaskDefChange as C;
        match change {
            C::ImageChanged {
                container,
                old,
                new,
            } => changed("image_changed", container, &json!(old), &json!(new)),
            C::ContainerCpuChanged {
                container,
                old,
                new,
            } => changed("container_cpu_changed", container, &json!(old), &json!(new)),
            C::ContainerMemoryChanged {
                container,
                old,
                new,
            } => changed(
                "container_memory_changed",
                container,
                &json!(old),
                &json!(new),
            ),
            C::CommandChanged {
                container,
                old,
                new,
            } => changed("command_changed", container, &json!(old), &json!(new)),
            C::EntrypointChanged {
                container,
                old,
                new,
            } => changed("entrypoint_changed", container, &json!(old), &json!(new)),
            _ => Value::Null,
        }
    }

    fn change_json(change: &TaskDefChange) -> Value {
        use TaskDefChange as C;
        match change {
            C::TaskCpuChanged { old, new } => {
                json!({"type": "task_cpu_changed", "old": old, "new": new})
            }
            C::TaskMemoryChanged { old, new } => {
                json!({"type": "task_memory_changed", "old": old, "new": new})
            }
            C::ImageChanged { .. }
            | C::ContainerCpuChanged { .. }
            | C::ContainerMemoryChanged { .. }
            | C::CommandChanged { .. }
            | C::EntrypointChanged { .. } => scalar_change_json(change),
            C::Env { container, change } => key_change_json("env", container, change),
            C::Secret { container, change } => key_change_json("secret", container, change),
            C::PortsChanged {
                container,
                old,
                new,
            } => changed(
                "ports_changed",
                container,
                &ports_json(old),
                &ports_json(new),
            ),
            C::VolumesChanged {
                container,
                old,
                new,
            } => changed(
                "volumes_changed",
                container,
                &mounts_json(old),
                &mounts_json(new),
            ),
            C::ContainerRemoved { container, image } => {
                json!({"type": "container_removed", "container": container, "image": image})
            }
            C::ContainerAdded { container, image } => {
                json!({"type": "container_added", "container": container, "image": image})
            }
        }
    }

    fn run(case: &Case) -> Result<Value, String> {
        if case.function != "compare_task_definitions" {
            return Err(format!("unknown function {}", case.function));
        }
        let (Some(source), Some(target)) = (case.args.first(), case.args.get(1)) else {
            return Err("expected two arguments".to_owned());
        };
        let changes = compare_task_definitions(&task_definition(source), &task_definition(target));
        Ok(changes.iter().map(change_json).collect())
    }

    #[test]
    fn taskdef_matches_python() {
        replay("taskdef", run);
    }
}
