use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A stable error envelope for commands and domain validation.
#[derive(Clone, Debug, Deserialize, Error, PartialEq, Eq, Serialize)]
#[error("{code}: {message}")]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub category: ErrorCategory,
    code: String,
    pub message: String,
    pub platform_code: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCategory {
    Validation,
    Unsupported,
    Storage,
    Backend,
    Recovery,
    Internal,
}

impl AppError {
    pub fn validation(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::Validation, code, message, None)
    }

    pub fn unsupported(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::Unsupported, code, message, None)
    }

    pub fn storage(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::Storage, code, message, None)
    }

    pub fn recovery(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::Recovery, code, message, None)
    }

    pub fn backend(
        code: impl Into<String>,
        message: impl Into<String>,
        platform_code: Option<i64>,
    ) -> Self {
        Self::new(ErrorCategory::Backend, code, message, platform_code)
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    fn new(
        category: ErrorCategory,
        code: impl Into<String>,
        message: impl Into<String>,
        platform_code: Option<i64>,
    ) -> Self {
        Self {
            category,
            code: code.into(),
            message: message.into(),
            platform_code,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AppError, ErrorCategory};

    #[test]
    fn backend_errors_preserve_the_platform_code() {
        let error = AppError::backend("display_config_failed", "DisplayConfig failed", Some(87));

        assert_eq!(error.category, ErrorCategory::Backend);
        assert_eq!(error.code(), "display_config_failed");
        assert_eq!(error.platform_code, Some(87));
    }
}
