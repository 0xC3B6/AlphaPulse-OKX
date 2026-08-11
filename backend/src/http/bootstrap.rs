use std::sync::Arc;

use axum::{
    extract::{Extension, State},
    middleware::from_fn_with_state,
    routing::get,
    Json, Router,
};
use serde::Serialize;

use crate::{
    authorization::{AuthorizationContext, Capability, QuotaSnapshot},
    control_plane::PlatformRole,
    entitlements::{EntitlementSnapshot, EntitlementStatus},
    http::middleware::{
        authenticate_request, AccountSecurity, RequestAuthServices, RequestMetadata,
    },
    tenancy::MembershipRole,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperAccessMode {
    Active,
    CloseOnly,
    ReadOnly,
    Unavailable,
}

#[derive(Debug, Serialize)]
pub struct ProductAvailability {
    pub paper_mode: PaperAccessMode,
    pub strategy_actions_enabled: bool,
    pub alerts_enabled: bool,
    pub workspace_suspended: bool,
}

#[derive(Debug, Serialize)]
pub struct MembershipSummary {
    pub role: MembershipRole,
}

#[derive(Debug, Serialize)]
pub struct BootstrapResponse {
    pub user: crate::authorization::AuthenticatedUser,
    pub workspace: crate::authorization::WorkspaceAccess,
    pub membership: Option<MembershipSummary>,
    pub platform_roles: Vec<PlatformRole>,
    pub capabilities: Vec<Capability>,
    pub entitlement: EntitlementSnapshot,
    pub quotas: QuotaSnapshot,
    pub preferences: crate::authorization::UserPreferences,
    pub account_security: AccountSecurity,
    pub csrf_token: String,
    pub product_availability: ProductAvailability,
}

pub fn router(services: Arc<RequestAuthServices>) -> Router {
    Router::new()
        .route("/api/bootstrap", get(bootstrap))
        .with_state(services.clone())
        .route_layer(from_fn_with_state(services, authenticate_request))
}

async fn bootstrap(
    State(services): State<Arc<RequestAuthServices>>,
    Extension(context): Extension<AuthorizationContext>,
    Extension(metadata): Extension<RequestMetadata>,
) -> Result<Json<BootstrapResponse>, crate::http::errors::ApiError> {
    let account_security = services
        .load_account_security(context.user.id, &metadata.request_id)
        .await?;
    let capabilities = context.effective_capabilities();
    let product_availability = ProductAvailability {
        paper_mode: match (
            context.workspace.status,
            context.entitlements.status,
            capabilities.contains(&Capability::PaperRead),
            capabilities.contains(&Capability::PaperTrade),
        ) {
            (
                crate::control_plane::WorkspaceStatus::Active,
                EntitlementStatus::Active,
                true,
                true,
            ) => PaperAccessMode::Active,
            (crate::control_plane::WorkspaceStatus::Active, EntitlementStatus::Grace, true, _) => {
                PaperAccessMode::CloseOnly
            }
            (
                crate::control_plane::WorkspaceStatus::Active,
                EntitlementStatus::Expired,
                true,
                _,
            ) => PaperAccessMode::ReadOnly,
            _ => PaperAccessMode::Unavailable,
        },
        strategy_actions_enabled: capabilities.contains(&Capability::StrategyRun),
        alerts_enabled: capabilities.contains(&Capability::AlertsManage),
        workspace_suspended: context.workspace.status
            == crate::control_plane::WorkspaceStatus::Suspended,
    };
    Ok(Json(BootstrapResponse {
        user: context.user.clone(),
        workspace: context.workspace.clone(),
        membership: context
            .workspace
            .membership_role
            .map(|role| MembershipSummary { role }),
        platform_roles: context.platform_roles.clone(),
        capabilities: capabilities.into_iter().collect(),
        entitlement: context.entitlements.clone(),
        quotas: context.quotas.clone(),
        preferences: context.preferences.clone(),
        account_security,
        csrf_token: metadata.csrf_token,
        product_availability,
    }))
}
