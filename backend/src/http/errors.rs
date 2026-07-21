use std::collections::BTreeMap;

use axum::{
    http::{HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;
use serde_json::Value;

use crate::authorization::{AuthorizationFailure, Capability};

pub const REQUEST_ID_HEADER: HeaderName = HeaderName::from_static("x-request-id");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiErrorCode {
    InvalidRequest,
    AuthRequired,
    AccountSuspended,
    WorkspaceForbidden,
    CapabilityForbidden,
    PlanRequired,
    QuotaExceeded,
    VersionConflict,
    RateLimited,
    UpstreamUnavailable,
}

impl ApiErrorCode {
    pub const ALL: [Self; 10] = [
        Self::InvalidRequest,
        Self::AuthRequired,
        Self::AccountSuspended,
        Self::WorkspaceForbidden,
        Self::CapabilityForbidden,
        Self::PlanRequired,
        Self::QuotaExceeded,
        Self::VersionConflict,
        Self::RateLimited,
        Self::UpstreamUnavailable,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "INVALID_REQUEST",
            Self::AuthRequired => "AUTH_REQUIRED",
            Self::AccountSuspended => "ACCOUNT_SUSPENDED",
            Self::WorkspaceForbidden => "WORKSPACE_FORBIDDEN",
            Self::CapabilityForbidden => "CAPABILITY_FORBIDDEN",
            Self::PlanRequired => "PLAN_REQUIRED",
            Self::QuotaExceeded => "QUOTA_EXCEEDED",
            Self::VersionConflict => "VERSION_CONFLICT",
            Self::RateLimited => "RATE_LIMITED",
            Self::UpstreamUnavailable => "UPSTREAM_UNAVAILABLE",
        }
    }

    pub const fn message_key(self) -> &'static str {
        match self {
            Self::InvalidRequest => "errors.invalidRequest",
            Self::AuthRequired => "errors.authRequired",
            Self::AccountSuspended => "errors.accountSuspended",
            Self::WorkspaceForbidden => "errors.workspaceForbidden",
            Self::CapabilityForbidden => "errors.capabilityForbidden",
            Self::PlanRequired => "errors.planRequired",
            Self::QuotaExceeded => "errors.quotaExceeded",
            Self::VersionConflict => "errors.versionConflict",
            Self::RateLimited => "errors.rateLimited",
            Self::UpstreamUnavailable => "errors.upstreamUnavailable",
        }
    }

    pub const fn status(self) -> StatusCode {
        match self {
            Self::InvalidRequest => StatusCode::BAD_REQUEST,
            Self::AuthRequired => StatusCode::UNAUTHORIZED,
            Self::AccountSuspended
            | Self::WorkspaceForbidden
            | Self::CapabilityForbidden
            | Self::PlanRequired => StatusCode::FORBIDDEN,
            Self::QuotaExceeded | Self::VersionConflict => StatusCode::CONFLICT,
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::UpstreamUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ApiError {
    code: ApiErrorCode,
    request_id: String,
    details: BTreeMap<String, Value>,
}

impl ApiError {
    pub fn new(code: ApiErrorCode, request_id: impl Into<String>) -> Self {
        Self {
            code,
            request_id: request_id.into(),
            details: BTreeMap::new(),
        }
    }

    pub fn with_detail(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.details.insert(key.into(), value.into());
        self
    }

    pub fn from_authorization(
        failure: AuthorizationFailure,
        request_id: impl Into<String>,
    ) -> Self {
        let request_id = request_id.into();
        match failure {
            AuthorizationFailure::AccountSuspended { reason } => {
                let mut error = Self::new(ApiErrorCode::AccountSuspended, request_id);
                if let Some(reason) = reason {
                    error = error.with_detail("reason", reason);
                }
                error
            }
            AuthorizationFailure::WorkspaceForbidden => {
                Self::new(ApiErrorCode::WorkspaceForbidden, request_id)
            }
            AuthorizationFailure::CapabilityForbidden { capability } => {
                Self::new(ApiErrorCode::CapabilityForbidden, request_id)
                    .with_detail("capability", capability.as_str())
            }
            AuthorizationFailure::PlanRequired { entitlement } => {
                Self::new(ApiErrorCode::PlanRequired, request_id)
                    .with_detail("entitlement", entitlement)
            }
            AuthorizationFailure::QuotaExceeded { quota, limit, used } => {
                Self::new(ApiErrorCode::QuotaExceeded, request_id)
                    .with_detail("quota", quota)
                    .with_detail("limit", limit)
                    .with_detail("used", used)
            }
        }
    }

    pub fn capability_forbidden(capability: Capability, request_id: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::CapabilityForbidden, request_id)
            .with_detail("capability", capability.as_str())
    }
}

#[derive(Serialize)]
struct ErrorEnvelope<'a> {
    error: ErrorPayload<'a>,
}

#[derive(Serialize)]
struct ErrorPayload<'a> {
    code: &'static str,
    message_key: &'static str,
    request_id: &'a str,
    details: &'a BTreeMap<String, Value>,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.code.status();
        let mut response = (
            status,
            Json(ErrorEnvelope {
                error: ErrorPayload {
                    code: self.code.as_str(),
                    message_key: self.code.message_key(),
                    request_id: &self.request_id,
                    details: &self.details,
                },
            }),
        )
            .into_response();
        if let Ok(request_id) = HeaderValue::from_str(&self.request_id) {
            response.headers_mut().insert(REQUEST_ID_HEADER, request_id);
        }
        response
    }
}
