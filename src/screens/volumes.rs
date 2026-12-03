use lazy_ecs_core::taskdef::{ContainerDefinition, TaskDefinition};

stub_screen!(VolumesScreen, "Volumes", (container: ContainerDefinition, _definition: TaskDefinition), container.name);
