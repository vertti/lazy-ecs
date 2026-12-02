use aws_sdk_ecs::error::{ProvideErrorMetadata, SdkError};
pub use lazy_ecs_core::error::{AwsError, AwsErrorKind};

#[expect(
    clippy::needless_pass_by_value,
    reason = "callers hand over the error in map_err(|err| from_sdk(op, err))"
)]
pub fn from_sdk<E, R>(operation: &str, err: SdkError<E, R>) -> AwsError
where
    E: ProvideErrorMetadata,
{
    match &err {
        SdkError::ServiceError(_) => {
            let kind = err.code().map_or(AwsErrorKind::Service, kind_for_code);
            AwsError::new(operation, kind, &service_message(err.code(), err.message()))
        }
        SdkError::TimeoutError(_) => network(operation),
        SdkError::DispatchFailure(failure) => match failure.as_connector_error() {
            Some(connector) if connector.is_other() => AwsError::new(
                operation,
                AwsErrorKind::Credentials,
                "Could not sign the request. Check your AWS credentials.",
            ),
            _ => network(operation),
        },
        _ => AwsError::new(operation, AwsErrorKind::Service, "The request failed."),
    }
}

fn network(operation: &str) -> AwsError {
    AwsError::new(
        operation,
        AwsErrorKind::Network,
        "Could not reach AWS. Check your network connection.",
    )
}

fn kind_for_code(code: &str) -> AwsErrorKind {
    match code {
        "AccessDeniedException" | "AccessDenied" | "UnauthorizedOperation" => {
            AwsErrorKind::AccessDenied
        }
        "ExpiredTokenException" | "ExpiredToken" | "RequestExpired" => AwsErrorKind::ExpiredToken,
        "UnrecognizedClientException"
        | "InvalidClientTokenId"
        | "InvalidSignatureException"
        | "SignatureDoesNotMatch"
        | "MissingAuthenticationToken" => AwsErrorKind::Credentials,
        "ThrottlingException"
        | "Throttling"
        | "ThrottledException"
        | "TooManyRequestsException"
        | "RequestLimitExceeded"
        | "LimitExceededException" => AwsErrorKind::Throttled,
        _ if code.ends_with("NotFoundException") || code.ends_with("NotFound") => {
            AwsErrorKind::NotFound
        }
        _ => AwsErrorKind::Service,
    }
}

fn service_message(code: Option<&str>, message: Option<&str>) -> String {
    match (code, message) {
        (Some(code), Some(message)) => format!("{code}: {message}"),
        (Some(code), None) => code.to_owned(),
        (None, Some(message)) => message.to_owned(),
        (None, None) => "The service returned an error.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use aws_sdk_ecs::config::retry::RetryConfig;
    use aws_sdk_ecs::error::{ConnectorError, ErrorMetadata};
    use aws_sdk_ecs::operation::list_clusters::ListClustersError;
    use aws_smithy_mocks::{RuleMode, create_mock_http_client, mock, mock_client};

    use super::*;

    type ListError = SdkError<ListClustersError, ()>;

    async fn from_service_error(code: Option<&str>, message: Option<&str>) -> AwsError {
        let mut metadata = ErrorMetadata::builder();
        if let Some(code) = code {
            metadata = metadata.code(code);
        }
        if let Some(message) = message {
            metadata = metadata.message(message);
        }
        let metadata = metadata.build();
        let rule = mock!(aws_sdk_ecs::Client::list_clusters)
            .then_error(move || ListClustersError::generic(metadata.clone()));
        let client = mock_client!(aws_sdk_ecs, RuleMode::Sequential, &[&rule], |config| {
            config.retry_config(RetryConfig::disabled())
        });
        let err = client.list_clusters().send().await.unwrap_err();
        from_sdk("ListClusters", err)
    }

    #[tokio::test]
    async fn service_error_codes_map_to_kinds() {
        let cases = [
            ("AccessDeniedException", AwsErrorKind::AccessDenied),
            ("UnauthorizedOperation", AwsErrorKind::AccessDenied),
            ("ExpiredTokenException", AwsErrorKind::ExpiredToken),
            ("RequestExpired", AwsErrorKind::ExpiredToken),
            ("UnrecognizedClientException", AwsErrorKind::Credentials),
            ("InvalidSignatureException", AwsErrorKind::Credentials),
            ("ClusterNotFoundException", AwsErrorKind::NotFound),
            ("ServiceNotFoundException", AwsErrorKind::NotFound),
            ("ResourceNotFoundException", AwsErrorKind::NotFound),
            ("ThrottlingException", AwsErrorKind::Throttled),
            ("TooManyRequestsException", AwsErrorKind::Throttled),
            ("ServerException", AwsErrorKind::Service),
            ("InvalidParameterException", AwsErrorKind::Service),
        ];
        for (code, kind) in cases {
            let err = from_service_error(Some(code), Some("boom")).await;
            assert_eq!(err.kind, kind, "{code}");
            assert_eq!(err.operation, "ListClusters", "{code}");
            assert_eq!(err.message, format!("{code}: boom"), "{code}");
        }
    }

    #[tokio::test]
    async fn service_error_without_code_or_message_is_a_service_error() {
        let both_missing = from_service_error(None, None).await;
        assert_eq!(both_missing.kind, AwsErrorKind::Service);
        assert_eq!(both_missing.message, "The service returned an error.");

        let only_code = from_service_error(Some("ServerException"), None).await;
        assert_eq!(only_code.message, "ServerException");

        let only_message = from_service_error(None, Some("boom")).await;
        assert_eq!(only_message.message, "boom");
    }

    #[test]
    fn timeouts_and_io_failures_are_network_errors() {
        let timeout = ListError::timeout_error("timed out");
        assert_eq!(
            from_sdk("ListClusters", timeout).kind,
            AwsErrorKind::Network
        );

        let io = ListError::dispatch_failure(ConnectorError::io("reset".into()));
        assert_eq!(from_sdk("ListClusters", io).kind, AwsErrorKind::Network);

        let timed_out = ListError::dispatch_failure(ConnectorError::timeout("slow".into()));
        assert_eq!(
            from_sdk("ListClusters", timed_out).kind,
            AwsErrorKind::Network
        );
    }

    #[test]
    fn other_sdk_failures_are_service_errors() {
        let construction = ListError::construction_failure("bad request");
        assert_eq!(
            from_sdk("ListClusters", construction).kind,
            AwsErrorKind::Service
        );

        let response = ListError::response_error("bad body", ());
        assert_eq!(
            from_sdk("ListClusters", response).kind,
            AwsErrorKind::Service
        );
    }

    #[tokio::test]
    async fn a_client_without_credentials_gives_a_credentials_error() {
        let config = aws_sdk_ecs::Config::builder()
            .behavior_version_latest()
            .region(aws_sdk_ecs::config::Region::new("us-east-1"))
            .http_client(create_mock_http_client())
            .build();
        let client = aws_sdk_ecs::Client::from_conf(config);
        let err = client.list_clusters().send().await.unwrap_err();
        assert_eq!(
            from_sdk("ListClusters", err).kind,
            AwsErrorKind::Credentials
        );
    }
}
