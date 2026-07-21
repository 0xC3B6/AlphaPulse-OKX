use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    control_plane::{PlatformRole, UserStatus, WorkspaceStatus},
    entitlements::{EntitlementSnapshot, EntitlementStatus, EntitlementValue},
    tenancy::{MembershipRole, UserId, WorkspaceId},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Capability {
    #[serde(rename = "market.read")]
    MarketRead,
    #[serde(rename = "macro.read")]
    MacroRead,
    #[serde(rename = "paper.read")]
    PaperRead,
    #[serde(rename = "paper.trade")]
    PaperTrade,
    #[serde(rename = "strategy.read")]
    StrategyRead,
    #[serde(rename = "strategy.run")]
    StrategyRun,
    #[serde(rename = "strategy.reset")]
    StrategyReset,
    #[serde(rename = "review.read")]
    ReviewRead,
    #[serde(rename = "watchlist.manage")]
    WatchlistManage,
    #[serde(rename = "alerts.manage")]
    AlertsManage,
    #[serde(rename = "account.manage")]
    AccountManage,
    #[serde(rename = "workspace.manage")]
    WorkspaceManage,
    #[serde(rename = "admin.invites.manage")]
    AdminInvitesManage,
    #[serde(rename = "admin.users.suspend")]
    AdminUsersSuspend,
    #[serde(rename = "admin.entitlements.grant")]
    AdminEntitlementsGrant,
    #[serde(rename = "admin.audit.read")]
    AdminAuditRead,
}

impl Capability {
    pub const ALL: [Self; 16] = [
        Self::MarketRead,
        Self::MacroRead,
        Self::PaperRead,
        Self::PaperTrade,
        Self::StrategyRead,
        Self::StrategyRun,
        Self::StrategyReset,
        Self::ReviewRead,
        Self::WatchlistManage,
        Self::AlertsManage,
        Self::AccountManage,
        Self::WorkspaceManage,
        Self::AdminInvitesManage,
        Self::AdminUsersSuspend,
        Self::AdminEntitlementsGrant,
        Self::AdminAuditRead,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MarketRead => "market.read",
            Self::MacroRead => "macro.read",
            Self::PaperRead => "paper.read",
            Self::PaperTrade => "paper.trade",
            Self::StrategyRead => "strategy.read",
            Self::StrategyRun => "strategy.run",
            Self::StrategyReset => "strategy.reset",
            Self::ReviewRead => "review.read",
            Self::WatchlistManage => "watchlist.manage",
            Self::AlertsManage => "alerts.manage",
            Self::AccountManage => "account.manage",
            Self::WorkspaceManage => "workspace.manage",
            Self::AdminInvitesManage => "admin.invites.manage",
            Self::AdminUsersSuspend => "admin.users.suspend",
            Self::AdminEntitlementsGrant => "admin.entitlements.grant",
            Self::AdminAuditRead => "admin.audit.read",
        }
    }

    const fn required_entitlement(self) -> Option<&'static str> {
        match self {
            Self::PaperTrade => Some("can_paper_trade"),
            Self::StrategyRun | Self::StrategyReset => Some("can_run_strategy"),
            Self::AlertsManage => Some("alerts_enabled"),
            _ => None,
        }
    }

    const fn is_platform_capability(self) -> bool {
        matches!(
            self,
            Self::AdminInvitesManage
                | Self::AdminUsersSuspend
                | Self::AdminEntitlementsGrant
                | Self::AdminAuditRead
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuthenticatedUser {
    pub id: UserId,
    pub display_name: String,
    pub email: String,
    pub status: UserStatus,
    pub suspended_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceAccess {
    pub id: WorkspaceId,
    pub name: String,
    pub status: WorkspaceStatus,
    pub suspended_reason: Option<String>,
    pub membership_role: Option<MembershipRole>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UserPreferences {
    pub locale: String,
    pub theme: String,
    pub timezone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuotaUsage {
    pub limit: i64,
    pub used: i64,
    pub remaining: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct QuotaSnapshot {
    pub max_active_strategies: Option<QuotaUsage>,
}

#[derive(Debug, Clone)]
pub struct AuthorizationContext {
    pub user: AuthenticatedUser,
    pub workspace: WorkspaceAccess,
    pub preferences: UserPreferences,
    pub platform_roles: Vec<PlatformRole>,
    pub entitlements: EntitlementSnapshot,
    pub quotas: QuotaSnapshot,
}

impl AuthorizationContext {
    pub fn authorize(
        &self,
        capability: Capability,
        resource_workspace_id: Option<WorkspaceId>,
    ) -> Result<(), AuthorizationFailure> {
        if self.user.status != UserStatus::Active {
            return Err(AuthorizationFailure::AccountSuspended {
                reason: self.user.suspended_reason.clone(),
            });
        }
        if self.workspace.status != WorkspaceStatus::Active
            && !capability.is_platform_capability()
            && capability != Capability::AccountManage
        {
            return Err(AuthorizationFailure::WorkspaceForbidden);
        }
        let base_capabilities = self.base_capabilities();
        if !base_capabilities.contains(&capability) {
            if self.workspace.membership_role.is_none() && !capability.is_platform_capability() {
                return Err(AuthorizationFailure::WorkspaceForbidden);
            }
            return Err(AuthorizationFailure::CapabilityForbidden { capability });
        }
        if let Some(entitlement) = capability.required_entitlement() {
            let enabled = self
                .entitlements
                .values
                .get(entitlement)
                .and_then(EntitlementValue::as_bool)
                == Some(true);
            if self.entitlements.status != EntitlementStatus::Active || !enabled {
                return Err(AuthorizationFailure::PlanRequired { entitlement });
            }
        }
        if capability == Capability::StrategyRun {
            if let Some(quota) = &self.quotas.max_active_strategies {
                if quota.used >= quota.limit {
                    return Err(AuthorizationFailure::QuotaExceeded {
                        quota: "max_active_strategies",
                        limit: quota.limit,
                        used: quota.used,
                    });
                }
            }
        }
        if resource_workspace_id.is_some_and(|id| id != self.workspace.id) {
            return Err(AuthorizationFailure::WorkspaceForbidden);
        }
        Ok(())
    }

    pub fn effective_capabilities(&self) -> BTreeSet<Capability> {
        Capability::ALL
            .into_iter()
            .filter(|capability| self.authorize(*capability, None).is_ok())
            .collect()
    }

    pub fn entitlement_values(&self) -> BTreeMap<String, EntitlementValue> {
        self.entitlements.values.clone()
    }

    fn base_capabilities(&self) -> BTreeSet<Capability> {
        let mut capabilities = BTreeSet::new();
        if let Some(role) = self.workspace.membership_role {
            capabilities.extend(workspace_role_capabilities(role));
        }
        for role in &self.platform_roles {
            capabilities.extend(platform_role_capabilities(*role));
        }
        capabilities
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorizationFailure {
    AccountSuspended {
        reason: Option<String>,
    },
    WorkspaceForbidden,
    CapabilityForbidden {
        capability: Capability,
    },
    PlanRequired {
        entitlement: &'static str,
    },
    QuotaExceeded {
        quota: &'static str,
        limit: i64,
        used: i64,
    },
}

fn workspace_role_capabilities(role: MembershipRole) -> &'static [Capability] {
    use Capability::*;
    match role {
        MembershipRole::Owner => &[
            MarketRead,
            MacroRead,
            PaperRead,
            PaperTrade,
            StrategyRead,
            StrategyRun,
            StrategyReset,
            ReviewRead,
            WatchlistManage,
            AlertsManage,
            AccountManage,
            WorkspaceManage,
        ],
        MembershipRole::Admin => &[
            MarketRead,
            MacroRead,
            PaperRead,
            PaperTrade,
            StrategyRead,
            StrategyRun,
            StrategyReset,
            ReviewRead,
            WatchlistManage,
            AlertsManage,
            AccountManage,
            WorkspaceManage,
        ],
        MembershipRole::Operator => &[
            MarketRead,
            MacroRead,
            PaperRead,
            PaperTrade,
            StrategyRead,
            StrategyRun,
            StrategyReset,
            ReviewRead,
            WatchlistManage,
            AlertsManage,
        ],
        MembershipRole::Viewer => &[MarketRead, MacroRead, PaperRead, StrategyRead, ReviewRead],
    }
}

fn platform_role_capabilities(role: PlatformRole) -> &'static [Capability] {
    use Capability::*;
    match role {
        PlatformRole::PlatformAdmin => &[
            AdminInvitesManage,
            AdminUsersSuspend,
            AdminEntitlementsGrant,
            AdminAuditRead,
        ],
        PlatformRole::AuditReader => &[AdminAuditRead],
    }
}
