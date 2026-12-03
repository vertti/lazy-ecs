use lazy_ecs_core::taskdef::ContainerDefinition;

stub_screen!(LogsScreen, "Logs", (_cluster: String, _service: String, _task_arn: String, container: ContainerDefinition), container.name);
