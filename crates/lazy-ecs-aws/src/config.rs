use aws_config::profile::{self, ProfileFileCredentialsProvider};
use aws_config::provider_config::ProviderConfig;
use aws_config::retry::RetryConfig;
use aws_config::{BehaviorVersion, Region, SdkConfig};
use aws_credential_types::provider::ProvideCredentials as _;
use aws_credential_types::provider::SharedCredentialsProvider;
use aws_credential_types::provider::error::CredentialsError;
use lazy_ecs_core::AuthOptions;

use crate::error::{AwsError, AwsErrorKind};

const MAX_ATTEMPTS: u32 = 3;
const NO_REGION: &str =
    "No AWS region is configured. Pass --region or set AWS_REGION or AWS_DEFAULT_REGION.";
const NO_CREDENTIALS: &str = "No AWS credentials found. Make sure your AWS credentials are configured: pass --profile NAME, set AWS_PROFILE, or run under aws-vault.";
const CREDENTIALS_FAILED: &str = "AWS credentials could not be loaded. Check the profile configuration, and sign in again if the profile uses SSO.";
const CREDENTIALS_TIMED_OUT: &str =
    "Loading AWS credentials timed out. Check the credential source of your profile.";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct EnvSnapshot {
    pub(crate) default_profile: Option<String>,
    pub(crate) profile: Option<String>,
    pub(crate) region: Option<String>,
    pub(crate) default_region: Option<String>,
    pub(crate) vault: Option<String>,
}

impl EnvSnapshot {
    fn capture() -> Self {
        let var = |name: &str| std::env::var(name).ok();
        Self {
            default_profile: var("AWS_DEFAULT_PROFILE"),
            profile: var("AWS_PROFILE"),
            region: var("AWS_REGION"),
            default_region: var("AWS_DEFAULT_REGION"),
            vault: var("AWS_VAULT").filter(|value| !value.is_empty()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProfileSelection {
    Explicit(String),
    FromEnv(String),
    EmptyVariable(&'static str),
    Default,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RegionSource {
    Flag,
    AwsRegion,
    AwsDefaultRegion,
    SdkChain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resolution {
    pub(crate) profile: ProfileSelection,
    pub(crate) region: Option<String>,
    pub(crate) region_source: RegionSource,
    pub(crate) profile_label: String,
}

fn non_empty(value: Option<&String>) -> Option<&String> {
    value.filter(|value| !value.is_empty())
}

pub(crate) fn resolve(auth: &AuthOptions, env: &EnvSnapshot) -> Resolution {
    let from_env = match (&env.default_profile, &env.profile) {
        (Some(name), _) => Some(("AWS_DEFAULT_PROFILE", name)),
        (None, Some(name)) => Some(("AWS_PROFILE", name)),
        (None, None) => None,
    };
    let profile = match (non_empty(auth.profile.as_ref()), from_env) {
        (Some(name), _) => ProfileSelection::Explicit(name.clone()),
        (None, Some((variable, name))) if name.is_empty() => {
            ProfileSelection::EmptyVariable(variable)
        }
        (None, Some((_, name))) => ProfileSelection::FromEnv(name.clone()),
        (None, None) => ProfileSelection::Default,
    };
    let (region, region_source) = match (
        non_empty(auth.region.as_ref()),
        env.region.as_ref(),
        env.default_region.as_ref(),
    ) {
        (Some(region), _, _) => (Some(region.clone()), RegionSource::Flag),
        (None, Some(region), _) => (Some(region.clone()), RegionSource::AwsRegion),
        (None, None, Some(region)) => (Some(region.clone()), RegionSource::AwsDefaultRegion),
        (None, None, None) => (None, RegionSource::SdkChain),
    };
    let profile_label = match &profile {
        ProfileSelection::Explicit(name) => name.clone(),
        ProfileSelection::FromEnv(name) => env.vault.clone().unwrap_or_else(|| name.clone()),
        ProfileSelection::EmptyVariable(_) | ProfileSelection::Default => {
            env.vault.clone().unwrap_or_else(|| "default".to_owned())
        }
    };
    Resolution {
        profile,
        region,
        region_source,
        profile_label,
    }
}

fn credentials_error(err: &CredentialsError) -> AwsError {
    let message = match err {
        CredentialsError::CredentialsNotLoaded(_) => NO_CREDENTIALS,
        CredentialsError::ProviderTimedOut(_) => CREDENTIALS_TIMED_OUT,
        _ => CREDENTIALS_FAILED,
    };
    AwsError::new("Connect", AwsErrorKind::Credentials, message)
}

fn check_selection(resolution: &Resolution) -> Result<(), AwsError> {
    match resolution.profile {
        ProfileSelection::EmptyVariable(variable) => Err(AwsError::new(
            "Connect",
            AwsErrorKind::Credentials,
            &format!("{variable} is set but empty. Unset it or give it a profile name."),
        )),
        _ => Ok(()),
    }
}

async fn load_config(resolution: &Resolution) -> SdkConfig {
    let mut loader = aws_config::defaults(BehaviorVersion::latest())
        .retry_config(RetryConfig::standard().with_max_attempts(MAX_ATTEMPTS));
    match &resolution.profile {
        ProfileSelection::Explicit(name) | ProfileSelection::FromEnv(name) => {
            loader = loader.profile_name(name);
        }
        ProfileSelection::EmptyVariable(_) | ProfileSelection::Default => {}
    }
    if let Some(region) = &resolution.region {
        loader = loader.region(Region::new(region.clone()));
    }
    loader.load().await
}

fn profile_provider_builder(
    base: &ProviderConfig,
    name: &str,
    region: &str,
) -> profile::credentials::Builder {
    let provider_config = base
        .clone()
        .with_region(Some(Region::new(region.to_owned())));
    ProfileFileCredentialsProvider::builder()
        .configure(&provider_config)
        .profile_name(name)
}

fn with_explicit_profile(config: SdkConfig, profile: &ProfileSelection, region: &str) -> SdkConfig {
    let ProfileSelection::Explicit(name) = profile else {
        return config;
    };
    let provider =
        profile_provider_builder(&ProviderConfig::without_region(), name, region).build();
    config
        .into_builder()
        .credentials_provider(SharedCredentialsProvider::new(provider))
        .build()
}

async fn check_credentials(config: &SdkConfig) -> Result<(), AwsError> {
    let Some(provider) = config.credentials_provider() else {
        return Err(AwsError::new(
            "Connect",
            AwsErrorKind::Credentials,
            NO_CREDENTIALS,
        ));
    };
    provider
        .provide_credentials()
        .await
        .map(drop)
        .map_err(|err| credentials_error(&err))
}

#[derive(Clone, Debug)]
#[expect(dead_code, reason = "clients are unused until units A2, A3 and A4")]
pub struct Aws {
    pub(crate) ecs: aws_sdk_ecs::Client,
    pub(crate) logs: aws_sdk_cloudwatchlogs::Client,
    pub(crate) metrics: aws_sdk_cloudwatch::Client,
    profile_label: String,
    region: String,
}

impl Aws {
    /// # Errors
    ///
    /// Returns a `Credentials` error when no region can be resolved or the credentials cannot be
    /// loaded.
    pub async fn connect(auth: &AuthOptions) -> Result<Self, AwsError> {
        let resolution = resolve(auth, &EnvSnapshot::capture());
        check_selection(&resolution)?;
        let config = load_config(&resolution).await;
        let region = config
            .region()
            .map(ToString::to_string)
            .filter(|region| !region.is_empty())
            .ok_or_else(|| AwsError::new("Connect", AwsErrorKind::Credentials, NO_REGION))?;
        let config = with_explicit_profile(config, &resolution.profile, &region);
        check_credentials(&config).await?;
        Ok(Self {
            ecs: aws_sdk_ecs::Client::new(&config),
            logs: aws_sdk_cloudwatchlogs::Client::new(&config),
            metrics: aws_sdk_cloudwatch::Client::new(&config),
            profile_label: resolution.profile_label,
            region,
        })
    }

    #[must_use]
    pub fn profile_label(&self) -> &str {
        &self.profile_label
    }

    #[must_use]
    pub fn region(&self) -> &str {
        &self.region
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    #[expect(
        deprecated,
        reason = "no non-deprecated way to feed a profile file to the provider"
    )]
    use aws_config::profile::profile_file::{ProfileFileKind, ProfileFiles};
    use aws_credential_types::Credentials;
    use aws_smithy_http_client::test_util::capture_request;

    use super::*;

    fn auth(profile: Option<&str>, region: Option<&str>) -> AuthOptions {
        AuthOptions {
            profile: profile.map(str::to_owned),
            region: region.map(str::to_owned),
        }
    }

    fn text(value: &str) -> String {
        value.to_owned()
    }

    #[test]
    fn explicit_profile_beats_every_environment_variable() {
        let env = EnvSnapshot {
            default_profile: Some(text("from-default")),
            profile: Some(text("from-profile")),
            vault: Some(text("vault")),
            ..EnvSnapshot::default()
        };
        let resolution = resolve(&auth(Some("flag"), None), &env);
        assert_eq!(
            resolution.profile,
            ProfileSelection::Explicit("flag".into())
        );
        assert_eq!(resolution.profile_label, "flag");
    }

    #[test]
    fn default_profile_beats_profile() {
        let env = EnvSnapshot {
            default_profile: Some(text("from-default")),
            profile: Some(text("from-profile")),
            ..EnvSnapshot::default()
        };
        let resolution = resolve(&auth(None, None), &env);
        assert_eq!(
            resolution.profile,
            ProfileSelection::FromEnv("from-default".into())
        );
        assert_eq!(resolution.profile_label, "from-default");
    }

    #[test]
    fn profile_is_used_when_default_profile_is_unset() {
        let env = EnvSnapshot {
            profile: Some(text("from-profile")),
            ..EnvSnapshot::default()
        };
        let resolution = resolve(&auth(None, None), &env);
        assert_eq!(
            resolution.profile,
            ProfileSelection::FromEnv("from-profile".into())
        );
    }

    #[test]
    fn no_profile_means_default() {
        let resolution = resolve(&auth(None, None), &EnvSnapshot::default());
        assert_eq!(resolution.profile, ProfileSelection::Default);
        assert_eq!(resolution.profile_label, "default");
    }

    #[test]
    fn empty_profile_flag_is_treated_as_unset() {
        let resolution = resolve(&auth(Some(""), None), &EnvSnapshot::default());
        assert_eq!(resolution.profile, ProfileSelection::Default);
    }

    #[test]
    fn vault_names_the_header_when_no_profile_is_given() {
        let env = EnvSnapshot {
            vault: Some(text("prod")),
            ..EnvSnapshot::default()
        };
        assert_eq!(resolve(&auth(None, None), &env).profile_label, "prod");
    }

    #[test]
    fn region_follows_flag_then_region_then_default_region_then_sdk_chain() {
        let env = EnvSnapshot {
            region: Some(text("eu-west-1")),
            default_region: Some(text("us-east-2")),
            ..EnvSnapshot::default()
        };
        let cases = [
            (
                auth(None, Some("ap-south-1")),
                env.clone(),
                Some(text("ap-south-1")),
                RegionSource::Flag,
            ),
            (
                auth(None, None),
                env,
                Some(text("eu-west-1")),
                RegionSource::AwsRegion,
            ),
            (
                auth(None, None),
                EnvSnapshot {
                    default_region: Some(text("us-east-2")),
                    ..EnvSnapshot::default()
                },
                Some(text("us-east-2")),
                RegionSource::AwsDefaultRegion,
            ),
            (
                auth(None, None),
                EnvSnapshot::default(),
                None,
                RegionSource::SdkChain,
            ),
        ];
        for (auth, env, region, source) in cases {
            let resolution = resolve(&auth, &env);
            assert_eq!(resolution.region, region, "{auth:?} {env:?}");
            assert_eq!(resolution.region_source, source, "{auth:?} {env:?}");
        }
    }

    #[test]
    fn credential_errors_map_to_fixed_messages_of_kind_credentials() {
        let cases = [
            (CredentialsError::not_loaded_no_source(), NO_CREDENTIALS),
            (
                CredentialsError::provider_timed_out(Duration::from_secs(1)),
                CREDENTIALS_TIMED_OUT,
            ),
            (
                CredentialsError::provider_error("secret-value"),
                CREDENTIALS_FAILED,
            ),
            (
                CredentialsError::invalid_configuration("secret-value"),
                CREDENTIALS_FAILED,
            ),
            (
                CredentialsError::unhandled("secret-value"),
                CREDENTIALS_FAILED,
            ),
        ];
        for (err, message) in cases {
            let mapped = credentials_error(&err);
            assert_eq!(mapped.kind, AwsErrorKind::Credentials, "{err:?}");
            assert_eq!(mapped.message, message, "{err:?}");
        }
    }

    #[tokio::test]
    #[expect(
        deprecated,
        reason = "ProfileFiles is the only public way to feed a profile file to the provider"
    )]
    async fn explicit_assume_role_profile_calls_sts_in_the_resolved_region() {
        let profiles = "[profile base]\naws_access_key_id = AKIAEXAMPLE\naws_secret_access_key = secret\n\
            [profile role]\nrole_arn = arn:aws:iam::123456789012:role/r\nsource_profile = base\nregion = eu-west-1\n";
        let files = ProfileFiles::builder()
            .with_contents(ProfileFileKind::Config, profiles)
            .build();
        let (client, request) = capture_request(None);
        let base = ProviderConfig::empty().with_http_client(client);
        let provider = profile_provider_builder(&base, "role", "eu-west-1")
            .profile_files(files)
            .build();
        drop(provider.provide_credentials().await);
        assert_eq!(
            request.expect_request().uri().to_string(),
            "https://sts.eu-west-1.amazonaws.com/"
        );
    }

    #[test]
    fn empty_profile_variables_are_selected_and_never_fall_through() {
        let cases = [
            (
                EnvSnapshot {
                    default_profile: Some(String::new()),
                    profile: Some(text("prod")),
                    ..EnvSnapshot::default()
                },
                ProfileSelection::EmptyVariable("AWS_DEFAULT_PROFILE"),
            ),
            (
                EnvSnapshot {
                    profile: Some(String::new()),
                    ..EnvSnapshot::default()
                },
                ProfileSelection::EmptyVariable("AWS_PROFILE"),
            ),
        ];
        for (env, expected) in cases {
            let resolution = resolve(&auth(None, None), &env);
            assert_eq!(resolution.profile, expected, "{env:?}");
        }
    }

    #[test]
    fn empty_profile_flag_wins_over_an_empty_variable() {
        let env = EnvSnapshot {
            profile: Some(String::new()),
            ..EnvSnapshot::default()
        };
        let resolution = resolve(&auth(Some("flag"), None), &env);
        assert_eq!(resolution.profile, ProfileSelection::Explicit(text("flag")));
    }

    #[test]
    fn empty_profile_variable_is_a_startup_error_naming_the_variable() {
        let resolution = resolve(
            &auth(None, None),
            &EnvSnapshot {
                default_profile: Some(String::new()),
                ..EnvSnapshot::default()
            },
        );
        let err = check_selection(&resolution).unwrap_err();
        assert_eq!(err.kind, AwsErrorKind::Credentials);
        assert_eq!(
            err.message,
            "AWS_DEFAULT_PROFILE is set but empty. Unset it or give it a profile name."
        );
    }

    #[test]
    fn empty_region_variables_are_selected_and_never_fall_through() {
        let cases = [
            (
                EnvSnapshot {
                    region: Some(String::new()),
                    default_region: Some(text("eu-west-1")),
                    ..EnvSnapshot::default()
                },
                RegionSource::AwsRegion,
            ),
            (
                EnvSnapshot {
                    default_region: Some(String::new()),
                    ..EnvSnapshot::default()
                },
                RegionSource::AwsDefaultRegion,
            ),
        ];
        for (env, source) in cases {
            let resolution = resolve(&auth(None, None), &env);
            assert_eq!(resolution.region, Some(String::new()), "{env:?}");
            assert_eq!(resolution.region_source, source, "{env:?}");
        }
    }

    #[test]
    fn empty_region_flag_counts_as_not_given() {
        let env = EnvSnapshot {
            region: Some(text("eu-west-1")),
            ..EnvSnapshot::default()
        };
        let resolution = resolve(&auth(None, Some("")), &env);
        assert_eq!(resolution.region_source, RegionSource::AwsRegion);
    }

    #[tokio::test]
    async fn check_credentials_accepts_a_working_provider() {
        let provider = SharedCredentialsProvider::new(Credentials::new(
            "AKIAEXAMPLE",
            "secret",
            None,
            None,
            "test",
        ));
        let config = SdkConfig::builder().credentials_provider(provider).build();
        assert_eq!(check_credentials(&config).await, Ok(()));
    }
}
