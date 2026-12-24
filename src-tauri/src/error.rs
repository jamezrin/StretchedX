use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A stable error envelope for commands and domain validation.
#[derive(Clone, Debug, Deserialize, Error, PartialEq, Eq, Serialize)]
#[error("{code}: {message}")]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub category: ErrorCategory,
    code: String,
    #[serde(serialize_with = "serialize_ui_message")]
    pub message: String,
    pub platform_code: Option<i64>,
}

fn serialize_ui_message<S>(message: &str, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&redact_home_prefixes(message))
}

fn redact_home_prefixes(message: &str) -> String {
    let mut homes = ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|home| home.to_string_lossy().into_owned())
        .filter(|home| home.len() > 1)
        .collect::<Vec<_>>();
    homes.sort_by_key(|home| std::cmp::Reverse(home.len()));
    homes.dedup();
    homes
        .into_iter()
        .fold(message.to_owned(), |redacted, home| {
            redacted.replace(&home, "~")
        })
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

    /// The message as it may be shown or copied: the home folder, and with it the person's user
    /// name, becomes `~`.
    pub fn shown_message(&self) -> String {
        redact_home_prefixes(&self.message)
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

    #[test]
    fn serialized_command_errors_redact_the_home_directory_prefix() {
        let Some(home) = std::env::var_os("HOME") else {
            return;
        };
        let home = home.to_string_lossy();
        let error = AppError::storage(
            "read_failed",
            format!("Could not access {home}/.config/stretchedx/profiles.json"),
        );

        let json = serde_json::to_value(error).unwrap();

        assert_eq!(
            json["message"],
            "Could not access ~/.config/stretchedx/profiles.json"
        );
        assert!(!json["message"].as_str().unwrap().contains(home.as_ref()));
    }
}
