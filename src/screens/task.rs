stub_screen!(TaskScreen, "Task", (_cluster: String, _service: String, task_arn: String), lazy_ecs_core::arn::short_task_id(&task_arn));
