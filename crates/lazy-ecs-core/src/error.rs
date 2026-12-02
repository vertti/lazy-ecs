#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwsErrorKind {
    Credentials,
    ExpiredToken,
    AccessDenied,
    NotFound,
    Throttled,
    Network,
    Service,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{operation}: {message}")]
pub struct AwsError {
    pub operation: String,
    pub kind: AwsErrorKind,
    pub message: String,
}

impl AwsError {
    #[must_use]
    pub fn new(operation: &str, kind: AwsErrorKind, message: &str) -> Self {
        Self {
            operation: operation.to_owned(),
            kind,
            message: message.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_the_operation_and_message() {
        let err = AwsError::new(
            "ListClusters",
            AwsErrorKind::AccessDenied,
            "AccessDenied: no",
        );
        assert_eq!(err.to_string(), "ListClusters: AccessDenied: no");
        assert_eq!(err.kind, AwsErrorKind::AccessDenied);
    }
}
