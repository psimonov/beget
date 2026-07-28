use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Clone, Copy)]
#[repr(u8)]
pub enum ExitCode {
    Success = 0,
    Validation = 2,
    Credentials = 3,
    Authentication = 4,
    Network = 5,
    Api = 6,
    Conflict = 7,
    Confirmation = 8,
    RolledBack = 9,
    RollbackIncomplete = 10,
    DnsVerification = 11,
    Update = 12,
    Internal = 70,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Credentials(String),
    #[error("Beget authentication failed: {0}")]
    Authentication(String),
    #[error("network request failed: {0}")]
    Network(String),
    #[error("Beget API error ({code}): {message}")]
    Api { code: String, message: String },
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Confirmation(String),
    #[error("{0}")]
    Update(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    #[must_use]
    pub const fn exit_code(&self) -> ExitCode {
        match self {
            Self::Validation(_) => ExitCode::Validation,
            Self::Credentials(_) => ExitCode::Credentials,
            Self::Authentication(_) => ExitCode::Authentication,
            Self::Network(_) => ExitCode::Network,
            Self::Api { .. } => ExitCode::Api,
            Self::Conflict(_) => ExitCode::Conflict,
            Self::Confirmation(_) => ExitCode::Confirmation,
            Self::Update(_) => ExitCode::Update,
            Self::Internal(_) => ExitCode::Internal,
        }
    }

    #[must_use]
    pub fn stable_code(&self) -> &'static str {
        match self {
            Self::Validation(_) => "VALIDATION_ERROR",
            Self::Credentials(_) => "CREDENTIALS_ERROR",
            Self::Authentication(_) => "AUTHENTICATION_ERROR",
            Self::Network(_) => "NETWORK_ERROR",
            Self::Api { .. } => "BEGET_API_ERROR",
            Self::Conflict(_) => "CONFLICT",
            Self::Confirmation(_) => "CONFIRMATION_REQUIRED",
            Self::Update(_) => "UPDATE_ERROR",
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonEnvelope<T: Serialize> {
    pub schema_version: u8,
    pub status: &'static str,
    pub changed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonError>,
}

#[derive(Debug, Serialize)]
pub struct JsonError {
    pub code: &'static str,
    pub message: String,
}
