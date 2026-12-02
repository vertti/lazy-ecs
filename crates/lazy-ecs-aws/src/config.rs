use aws_config::{BehaviorVersion, Region};
use lazy_ecs_core::AuthOptions;

use crate::error::{AwsError, AwsErrorKind};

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
    /// Returns a `Credentials` error when no region can be resolved.
    pub async fn connect(auth: &AuthOptions) -> Result<Self, AwsError> {
        let mut loader = aws_config::defaults(BehaviorVersion::latest());
        if let Some(profile) = &auth.profile {
            loader = loader.profile_name(profile);
        }
        if let Some(region) = &auth.region {
            loader = loader.region(Region::new(region.clone()));
        }
        let config = loader.load().await;
        let region = config.region().map(ToString::to_string).ok_or_else(|| {
            AwsError::new(
                "Connect",
                AwsErrorKind::Credentials,
                "No AWS region is configured. Pass --region or set AWS_REGION.",
            )
        })?;
        Ok(Self {
            ecs: aws_sdk_ecs::Client::new(&config),
            logs: aws_sdk_cloudwatchlogs::Client::new(&config),
            metrics: aws_sdk_cloudwatch::Client::new(&config),
            profile_label: auth.profile.clone().unwrap_or_else(|| "default".to_owned()),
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
