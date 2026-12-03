#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process::{Command, Output};

    struct Sandbox {
        dir: PathBuf,
    }

    impl Sandbox {
        fn new(name: &str, config: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("lazy-ecs-cli-{}-{name}", std::process::id()));
            fs::create_dir_all(&dir).expect("create sandbox");
            fs::write(dir.join("config"), config).expect("write config");
            fs::write(dir.join("credentials"), "").expect("write credentials");
            Self { dir }
        }

        fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
            let mut command = Command::new(env!("CARGO_BIN_EXE_lazy-ecs"));
            command.args(args).env_clear();
            if let Some(profile_file) = std::env::var_os("LLVM_PROFILE_FILE") {
                command.env("LLVM_PROFILE_FILE", profile_file);
            }
            command
                .env("HOME", &self.dir)
                .env("AWS_CONFIG_FILE", self.dir.join("config"))
                .env("AWS_SHARED_CREDENTIALS_FILE", self.dir.join("credentials"))
                .env("AWS_EC2_METADATA_DISABLED", "true")
                .envs(env.iter().copied())
                .output()
                .expect("run lazy-ecs")
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            drop(fs::remove_dir_all(&self.dir));
        }
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    const NO_CREDENTIALS: &str = "error: No AWS credentials found. Make sure your AWS credentials are configured: pass --profile NAME, set AWS_PROFILE, or run under aws-vault.\n";
    const ENV_CREDENTIALS: [(&str, &str); 2] = [
        ("AWS_ACCESS_KEY_ID", "AKIAEXAMPLE"),
        ("AWS_SECRET_ACCESS_KEY", "s3cr3t-value"),
    ];

    #[test]
    fn version_prints_name_and_version() {
        let sandbox = Sandbox::new("version", "");
        let output = sandbox.run(&["--version"], &[]);
        assert!(output.status.success());
        assert_eq!(
            text(&output.stdout),
            format!("lazy-ecs {}\n", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn help_lists_profile_and_region() {
        let sandbox = Sandbox::new("help", "");
        let output = sandbox.run(&["--help"], &[]);
        let stdout = text(&output.stdout);
        assert!(output.status.success());
        assert!(stdout.contains("--profile <NAME>"), "{stdout}");
        assert!(stdout.contains("--region <REGION>"), "{stdout}");
    }

    #[test]
    fn missing_region_exits_2_and_names_the_flag_and_both_variables() {
        let sandbox = Sandbox::new("no-region", "");
        let output = sandbox.run(&[], &ENV_CREDENTIALS);
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(text(&output.stdout), "");
        assert_eq!(
            stderr,
            "error: No AWS region is configured. Pass --region or set AWS_REGION or AWS_DEFAULT_REGION.\n"
        );
        assert!(!stderr.contains("s3cr3t-value"));
    }

    #[test]
    fn missing_credentials_exits_2_with_guidance() {
        let sandbox = Sandbox::new("no-credentials", "");
        let output = sandbox.run(&["--region", "eu-west-1"], &[]);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(text(&output.stdout), "");
        assert_eq!(text(&output.stderr), NO_CREDENTIALS);
    }

    #[test]
    fn explicit_profile_ignores_credentials_in_the_environment() {
        let sandbox = Sandbox::new("explicit-profile", "[profile empty]\nregion = eu-west-1\n");
        let output = sandbox.run(&["--profile", "empty"], &ENV_CREDENTIALS);
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert_eq!(stderr, NO_CREDENTIALS);
    }

    #[test]
    fn region_comes_from_the_profile_when_no_flag_or_variable_is_set() {
        let sandbox = Sandbox::new("profile-region", "[profile empty]\nregion = eu-west-1\n");
        let output = sandbox.run(&["--profile", "empty"], &[]);
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert!(!stderr.contains("region"), "{stderr}");
    }

    const NO_REGION: &str = "error: No AWS region is configured. Pass --region or set AWS_REGION or AWS_DEFAULT_REGION.\n";
    const PROD_PROFILE: &str = "[profile prod]\nregion = eu-west-1\naws_access_key_id = AKIAEXAMPLE\naws_secret_access_key = s3cr3t-value\n";

    #[test]
    fn empty_default_profile_variable_does_not_fall_through_to_aws_profile() {
        let sandbox = Sandbox::new("empty-default-profile", PROD_PROFILE);
        let env = [("AWS_DEFAULT_PROFILE", ""), ("AWS_PROFILE", "prod")];
        let output = sandbox.run(&[], &env);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(text(&output.stdout), "");
        assert_eq!(
            text(&output.stderr),
            "error: AWS_DEFAULT_PROFILE is set but empty. Unset it or give it a profile name.\n"
        );
    }

    #[test]
    fn empty_aws_profile_variable_is_a_startup_error() {
        let sandbox = Sandbox::new("empty-profile", PROD_PROFILE);
        let output = sandbox.run(&[], &[("AWS_PROFILE", "")]);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(
            text(&output.stderr),
            "error: AWS_PROFILE is set but empty. Unset it or give it a profile name.\n"
        );
    }

    #[test]
    fn empty_region_variables_are_a_startup_error() {
        for variable in ["AWS_REGION", "AWS_DEFAULT_REGION"] {
            let sandbox = Sandbox::new(&format!("empty-{variable}"), "");
            let mut env = ENV_CREDENTIALS.to_vec();
            env.push((variable, ""));
            let output = sandbox.run(&[], &env);
            assert_eq!(output.status.code(), Some(2), "{variable}");
            assert_eq!(text(&output.stderr), NO_REGION, "{variable}");
        }
    }

    #[test]
    fn empty_region_variable_replaces_the_profile_region() {
        let sandbox = Sandbox::new("empty-region-profile", PROD_PROFILE);
        let output = sandbox.run(&["--profile", "prod"], &[("AWS_REGION", "")]);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(text(&output.stderr), NO_REGION);
    }

    #[test]
    fn refuses_to_start_when_stdout_is_not_a_terminal() {
        let config = "[default]\nregion = eu-west-1\naws_access_key_id = AKIAEXAMPLE\naws_secret_access_key = s3cr3t-value\n";
        let sandbox = Sandbox::new("not-a-terminal", config);
        let output = sandbox.run(&[], &[]);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(text(&output.stdout), "");
        assert_eq!(
            text(&output.stderr),
            "error: lazy-ecs needs a terminal; stdout is not one.\n"
        );
    }
}
