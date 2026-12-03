use lazy_ecs_core::taskdef::{ContainerDefinition, Volume};

stub_screen!(VolumesScreen, "Volumes", (container: ContainerDefinition, _volumes: Vec<Volume>), container.name);
