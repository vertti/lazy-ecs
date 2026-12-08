use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDefinition {
    pub arn: String,
    pub family: String,
    pub revision: i32,
    pub cpu: Option<String>,
    pub memory: Option<String>,
    pub containers: Vec<ContainerDefinition>,
    pub volumes: Vec<Volume>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerDefinition {
    pub name: String,
    pub image: String,
    pub cpu: Option<i32>,
    pub memory: Option<i32>,
    pub memory_reservation: Option<i32>,
    pub environment: BTreeMap<String, String>,
    pub secrets: BTreeMap<String, String>,
    pub port_mappings: Vec<PortMapping>,
    pub mount_points: Vec<MountPoint>,
    pub command: Option<Vec<String>>,
    pub entry_point: Option<Vec<String>>,
    pub log_driver: Option<String>,
    pub log_options: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortMapping {
    pub container_port: Option<i32>,
    pub host_port: Option<i32>,
    pub protocol: Option<String>,
    pub name: Option<String>,
    pub app_protocol: Option<String>,
    pub container_port_range: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountPoint {
    pub source_volume: String,
    pub container_path: String,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub name: String,
    pub host_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskDefChange {
    TaskCpuChanged {
        old: Option<String>,
        new: Option<String>,
    },
    TaskMemoryChanged {
        old: Option<String>,
        new: Option<String>,
    },
    ImageChanged {
        container: String,
        old: String,
        new: String,
    },
    ContainerCpuChanged {
        container: String,
        old: Option<i32>,
        new: Option<i32>,
    },
    ContainerMemoryChanged {
        container: String,
        old: Option<i32>,
        new: Option<i32>,
    },
    Env {
        container: String,
        change: KeyChange,
    },
    Secret {
        container: String,
        change: KeyChange,
    },
    PortsChanged {
        container: String,
        old: Vec<PortMapping>,
        new: Vec<PortMapping>,
    },
    CommandChanged {
        container: String,
        old: Option<Vec<String>>,
        new: Option<Vec<String>>,
    },
    EntrypointChanged {
        container: String,
        old: Option<Vec<String>>,
        new: Option<Vec<String>>,
    },
    VolumesChanged {
        container: String,
        old: Vec<MountPoint>,
        new: Vec<MountPoint>,
    },
    ContainerRemoved {
        container: String,
        image: String,
    },
    ContainerAdded {
        container: String,
        image: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyChange {
    Removed {
        key: String,
        value: String,
    },
    Changed {
        key: String,
        old: String,
        new: String,
    },
    Added {
        key: String,
        value: String,
    },
}

fn differ<T: Clone + PartialEq>(source: &T, target: &T) -> Option<(T, T)> {
    (source != target).then(|| (source.clone(), target.clone()))
}

#[must_use]
pub fn compare_task_definitions(
    source: &TaskDefinition,
    target: &TaskDefinition,
) -> Vec<TaskDefChange> {
    let mut changes: Vec<TaskDefChange> = [
        differ(&source.cpu, &target.cpu)
            .map(|(old, new)| TaskDefChange::TaskCpuChanged { old, new }),
        differ(&source.memory, &target.memory)
            .map(|(old, new)| TaskDefChange::TaskMemoryChanged { old, new }),
    ]
    .into_iter()
    .flatten()
    .collect();
    for source_container in &source.containers {
        if let Some(target_container) = target
            .containers
            .iter()
            .find(|candidate| candidate.name == source_container.name)
        {
            changes.extend(compare_container(source_container, target_container));
        } else {
            changes.push(TaskDefChange::ContainerRemoved {
                container: source_container.name.clone(),
                image: source_container.image.clone(),
            });
        }
    }
    changes.extend(
        target
            .containers
            .iter()
            .filter(|added| !source.containers.iter().any(|c| c.name == added.name))
            .map(|added| TaskDefChange::ContainerAdded {
                container: added.name.clone(),
                image: added.image.clone(),
            }),
    );
    changes
}

fn compare_container(
    source: &ContainerDefinition,
    target: &ContainerDefinition,
) -> Vec<TaskDefChange> {
    let container = || source.name.clone();
    let leading = [
        differ(&source.image, &target.image).map(|(old, new)| TaskDefChange::ImageChanged {
            container: container(),
            old,
            new,
        }),
        differ(&source.cpu, &target.cpu).map(|(old, new)| TaskDefChange::ContainerCpuChanged {
            container: container(),
            old,
            new,
        }),
        differ(&source.memory, &target.memory).map(|(old, new)| {
            TaskDefChange::ContainerMemoryChanged {
                container: container(),
                old,
                new,
            }
        }),
    ];
    let env = compare_maps(&source.environment, &target.environment)
        .into_iter()
        .map(|change| TaskDefChange::Env {
            container: container(),
            change,
        });
    let secrets = compare_maps(&source.secrets, &target.secrets)
        .into_iter()
        .map(|change| TaskDefChange::Secret {
            container: container(),
            change,
        });
    leading
        .into_iter()
        .flatten()
        .chain(env)
        .chain(secrets)
        .chain(compare_launch_settings(source, target))
        .collect()
}

fn compare_launch_settings(
    source: &ContainerDefinition,
    target: &ContainerDefinition,
) -> Vec<TaskDefChange> {
    let container = || source.name.clone();
    [
        differ(&source.port_mappings, &target.port_mappings).map(|(old, new)| {
            TaskDefChange::PortsChanged {
                container: container(),
                old,
                new,
            }
        }),
        differ(&source.command, &target.command).map(|(old, new)| TaskDefChange::CommandChanged {
            container: container(),
            old,
            new,
        }),
        differ(&source.entry_point, &target.entry_point).map(|(old, new)| {
            TaskDefChange::EntrypointChanged {
                container: container(),
                old,
                new,
            }
        }),
        differ(&source.mount_points, &target.mount_points).map(|(old, new)| {
            TaskDefChange::VolumesChanged {
                container: container(),
                old,
                new,
            }
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn compare_maps(
    source: &BTreeMap<String, String>,
    target: &BTreeMap<String, String>,
) -> Vec<KeyChange> {
    let mut out = Vec::new();
    for (key, value) in source {
        match target.get(key) {
            None => out.push(KeyChange::Removed {
                key: key.clone(),
                value: value.clone(),
            }),
            Some(new) if new != value => {
                out.push(KeyChange::Changed {
                    key: key.clone(),
                    old: value.clone(),
                    new: new.clone(),
                });
            }
            Some(_) => {}
        }
    }
    for (key, value) in target {
        if !source.contains_key(key) {
            out.push(KeyChange::Added {
                key: key.clone(),
                value: value.clone(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(name: &str, image: &str) -> ContainerDefinition {
        ContainerDefinition {
            name: name.to_owned(),
            image: image.to_owned(),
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

    fn definition(containers: Vec<ContainerDefinition>) -> TaskDefinition {
        TaskDefinition {
            arn: String::new(),
            family: "app".to_owned(),
            revision: 1,
            cpu: None,
            memory: None,
            containers,
            volumes: Vec::new(),
        }
    }

    #[test]
    fn test_compare_task_definitions_no_changes() {
        let task = definition(vec![container("web", "nginx:1")]);
        assert_eq!(compare_task_definitions(&task, &task.clone()), Vec::new());
    }

    #[test]
    fn test_compare_task_definitions_detects_image_change() {
        let source = definition(vec![container("web", "nginx:1")]);
        let target = definition(vec![container("web", "nginx:2")]);
        assert_eq!(
            compare_task_definitions(&source, &target),
            vec![TaskDefChange::ImageChanged {
                container: "web".to_owned(),
                old: "nginx:1".to_owned(),
                new: "nginx:2".to_owned(),
            }]
        );
    }

    fn removed(name: &str, image: &str) -> TaskDefChange {
        TaskDefChange::ContainerRemoved {
            container: name.to_owned(),
            image: image.to_owned(),
        }
    }

    fn added(name: &str, image: &str) -> TaskDefChange {
        TaskDefChange::ContainerAdded {
            container: name.to_owned(),
            image: image.to_owned(),
        }
    }

    #[test]
    fn a_container_only_in_the_target_is_added() {
        let source = definition(vec![container("web", "a")]);
        let target = definition(vec![container("web", "a"), container("sidecar", "b")]);
        assert_eq!(
            compare_task_definitions(&source, &target),
            vec![added("sidecar", "b")]
        );
    }

    #[test]
    fn a_container_only_in_the_source_is_removed() {
        let source = definition(vec![container("web", "a"), container("sidecar", "b")]);
        let target = definition(vec![container("web", "a")]);
        assert_eq!(
            compare_task_definitions(&source, &target),
            vec![removed("sidecar", "b")]
        );
    }

    #[test]
    fn removed_containers_keep_source_order_and_added_ones_come_last() {
        let source = definition(vec![
            container("a", "a:1"),
            container("gone", "g:1"),
            container("c", "c:1"),
        ]);
        let target = definition(vec![
            container("new2", "n:2"),
            container("c", "c:2"),
            container("a", "a:2"),
            container("new1", "n:1"),
        ]);
        assert_eq!(
            compare_task_definitions(&source, &target),
            vec![
                TaskDefChange::ImageChanged {
                    container: "a".to_owned(),
                    old: "a:1".to_owned(),
                    new: "a:2".to_owned(),
                },
                removed("gone", "g:1"),
                TaskDefChange::ImageChanged {
                    container: "c".to_owned(),
                    old: "c:1".to_owned(),
                    new: "c:2".to_owned(),
                },
                added("new2", "n:2"),
                added("new1", "n:1"),
            ]
        );
    }
}
