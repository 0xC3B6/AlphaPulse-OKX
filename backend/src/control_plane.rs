use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub use crate::tenancy::MembershipRole;
use crate::tenancy::{UserId, WorkspaceId};

#[derive(Debug, thiserror::Error)]
pub enum ControlPlaneError {
    #[error("control-plane record already exists")]
    Conflict,
    #[error("control-plane record was not found: {0}")]
    NotFound(&'static str),
    #[error("invalid stored {field} value: {value}")]
    InvalidStoredValue { field: &'static str, value: String },
    #[error("control-plane database operation failed")]
    Database(#[source] sqlx::Error),
}

impl ControlPlaneError {
    fn database(error: sqlx::Error) -> Self {
        if error
            .as_database_error()
            .is_some_and(|database_error| database_error.is_unique_violation())
        {
            Self::Conflict
        } else {
            Self::Database(error)
        }
    }

    fn stored(field: &'static str, value: impl Into<String>) -> Self {
        Self::InvalidStoredValue {
            field,
            value: value.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserStatus {
    PendingClaim,
    Active,
    Suspended,
    Deleted,
}

impl UserStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PendingClaim => "pending_claim",
            Self::Active => "active",
            Self::Suspended => "suspended",
            Self::Deleted => "deleted",
        }
    }

    pub fn from_database(value: &str) -> Result<Self, ControlPlaneError> {
        match value {
            "pending_claim" => Ok(Self::PendingClaim),
            "active" => Ok(Self::Active),
            "suspended" => Ok(Self::Suspended),
            "deleted" => Ok(Self::Deleted),
            _ => Err(ControlPlaneError::stored("user status", value)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceStatus {
    Active,
    Suspended,
    Deleted,
}

impl WorkspaceStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Suspended => "suspended",
            Self::Deleted => "deleted",
        }
    }

    pub fn from_database(value: &str) -> Result<Self, ControlPlaneError> {
        match value {
            "active" => Ok(Self::Active),
            "suspended" => Ok(Self::Suspended),
            "deleted" => Ok(Self::Deleted),
            _ => Err(ControlPlaneError::stored("workspace status", value)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceKind {
    Personal,
    Organization,
}

impl WorkspaceKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Organization => "organization",
        }
    }

    fn from_database(value: &str) -> Result<Self, ControlPlaneError> {
        match value {
            "personal" => Ok(Self::Personal),
            "organization" => Ok(Self::Organization),
            _ => Err(ControlPlaneError::stored("workspace kind", value)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformRole {
    PlatformAdmin,
    AuditReader,
}

impl PlatformRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PlatformAdmin => "platform_admin",
            Self::AuditReader => "audit_reader",
        }
    }

    pub fn from_database(value: &str) -> Result<Self, ControlPlaneError> {
        match value {
            "platform_admin" => Ok(Self::PlatformAdmin),
            "audit_reader" => Ok(Self::AuditReader),
            _ => Err(ControlPlaneError::stored("platform role", value)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvitationStatus {
    Pending,
    Accepted,
    Revoked,
    Expired,
}

impl InvitationStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Revoked => "revoked",
            Self::Expired => "expired",
        }
    }
}

#[derive(Clone)]
pub struct InvitationTokenDigest([u8; 32]);

impl InvitationTokenDigest {
    pub const fn from_bytes(value: [u8; 32]) -> Self {
        Self(value)
    }

    pub fn from_invitation_code(code: &InvitationCode) -> Self {
        let mut value = [0_u8; 32];
        value.copy_from_slice(&Sha256::digest(code.as_str().as_bytes()));
        Self(value)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Debug for InvitationTokenDigest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("InvitationTokenDigest([REDACTED])")
    }
}

const INVITATION_CODE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum InvitationCodeError {
    #[error("invitation code must use XXXX-XXXX-XXXX-XXXX format")]
    InvalidFormat,
}

#[derive(Clone, PartialEq, Eq)]
pub struct InvitationCode(String);

impl InvitationCode {
    pub fn parse(value: &str) -> Result<Self, InvitationCodeError> {
        let normalized = value.trim().to_ascii_uppercase();
        let parts = normalized.split('-').collect::<Vec<_>>();
        if parts.len() != 4
            || parts.iter().any(|part| {
                part.len() != 4
                    || !part
                        .as_bytes()
                        .iter()
                        .all(|character| INVITATION_CODE_ALPHABET.contains(character))
            })
        {
            return Err(InvitationCodeError::InvalidFormat);
        }
        Ok(Self(normalized))
    }

    pub fn generate() -> Self {
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let random_bytes = first
            .as_bytes()
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 6 && *index != 8)
            .map(|(_, value)| *value)
            .chain(
                second
                    .as_bytes()
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| *index != 6 && *index != 8)
                    .map(|(_, value)| *value),
            )
            .take(16)
            .collect::<Vec<_>>();
        let characters = random_bytes
            .into_iter()
            .map(|value| INVITATION_CODE_ALPHABET[(value & 0b0001_1111) as usize] as char)
            .collect::<Vec<_>>();
        Self(format!(
            "{}{}{}{}-{}{}{}{}-{}{}{}{}-{}{}{}{}",
            characters[0],
            characters[1],
            characters[2],
            characters[3],
            characters[4],
            characters[5],
            characters[6],
            characters[7],
            characters[8],
            characters[9],
            characters[10],
            characters[11],
            characters[12],
            characters[13],
            characters[14],
            characters[15],
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for InvitationCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("InvitationCode([REDACTED])")
    }
}

#[derive(Debug, Clone)]
pub struct NewPersonalWorkspace {
    pub user_id: UserId,
    pub workspace_id: WorkspaceId,
    pub identity_id: Uuid,
    pub issuer: String,
    pub subject: String,
    pub email: String,
    pub email_verified: bool,
    pub display_name: String,
    pub locale: String,
    pub workspace_name: String,
    pub now_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UserRecord {
    pub id: UserId,
    pub status: UserStatus,
    pub display_name: String,
    pub default_locale: String,
    pub suspended_reason: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IdentityRecord {
    pub id: Uuid,
    pub user_id: UserId,
    pub issuer: String,
    pub subject: String,
    pub email: String,
    pub email_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceRecord {
    pub id: WorkspaceId,
    pub kind: WorkspaceKind,
    pub status: WorkspaceStatus,
    pub name: String,
    pub suspended_reason: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MembershipRecord {
    pub workspace_id: WorkspaceId,
    pub user_id: UserId,
    pub role: MembershipRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProvisionedPersonalWorkspace {
    pub user: UserRecord,
    pub workspace: WorkspaceRecord,
    pub membership: MembershipRecord,
}

#[derive(Debug, Clone)]
pub struct NewInvitation {
    pub invitation_id: Uuid,
    pub token_digest: InvitationTokenDigest,
    pub email: Option<String>,
    pub created_by: UserId,
    pub expires_at_ms: i64,
    pub now_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InvitationSummary {
    pub id: Uuid,
    pub email: Option<String>,
    pub status: InvitationStatus,
    pub created_by: UserId,
    pub expires_at_ms: i64,
    pub created_at_ms: i64,
}

#[derive(Clone)]
pub struct ControlPlaneRepository {
    pool: PgPool,
}

impl ControlPlaneRepository {
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn provision_personal_workspace(
        &self,
        input: NewPersonalWorkspace,
    ) -> Result<ProvisionedPersonalWorkspace, ControlPlaneError> {
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(ControlPlaneError::database)?;
        insert_user(&mut transaction, &input).await?;
        insert_identity(&mut transaction, &input).await?;
        insert_preferences(&mut transaction, &input).await?;
        insert_workspace(&mut transaction, &input).await?;
        insert_owner_membership(&mut transaction, &input).await?;
        transaction
            .commit()
            .await
            .map_err(ControlPlaneError::database)?;

        Ok(ProvisionedPersonalWorkspace {
            user: UserRecord {
                id: input.user_id,
                status: UserStatus::Active,
                display_name: input.display_name,
                default_locale: input.locale,
                suspended_reason: None,
                created_at_ms: input.now_ms,
                updated_at_ms: input.now_ms,
            },
            workspace: WorkspaceRecord {
                id: input.workspace_id,
                kind: WorkspaceKind::Personal,
                status: WorkspaceStatus::Active,
                name: input.workspace_name,
                suspended_reason: None,
                created_at_ms: input.now_ms,
                updated_at_ms: input.now_ms,
            },
            membership: MembershipRecord {
                workspace_id: input.workspace_id,
                user_id: input.user_id,
                role: MembershipRole::Owner,
            },
        })
    }

    pub async fn find_user(
        &self,
        user_id: UserId,
    ) -> Result<Option<UserRecord>, ControlPlaneError> {
        let row = sqlx::query_as::<_, (Uuid, String, String, String, Option<String>, i64, i64)>(
            "SELECT id, status, display_name, default_locale, suspended_reason, \
             created_at_ms, updated_at_ms FROM users WHERE id = $1",
        )
        .bind(user_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(ControlPlaneError::database)?;

        row.map(|row| {
            Ok(UserRecord {
                id: row.0.into(),
                status: UserStatus::from_database(&row.1)?,
                display_name: row.2,
                default_locale: row.3,
                suspended_reason: row.4,
                created_at_ms: row.5,
                updated_at_ms: row.6,
            })
        })
        .transpose()
    }

    pub async fn find_identity(
        &self,
        issuer: &str,
        subject: &str,
    ) -> Result<Option<IdentityRecord>, ControlPlaneError> {
        let row = sqlx::query_as::<_, (Uuid, Uuid, String, String, String, bool)>(
            "SELECT id, user_id, issuer, subject, email, email_verified \
             FROM identities WHERE issuer = $1 AND subject = $2",
        )
        .bind(issuer)
        .bind(subject)
        .fetch_optional(&self.pool)
        .await
        .map_err(ControlPlaneError::database)?;

        Ok(row.map(|row| IdentityRecord {
            id: row.0,
            user_id: row.1.into(),
            issuer: row.2,
            subject: row.3,
            email: row.4,
            email_verified: row.5,
        }))
    }

    pub async fn find_workspace(
        &self,
        workspace_id: WorkspaceId,
    ) -> Result<Option<WorkspaceRecord>, ControlPlaneError> {
        let row = sqlx::query_as::<_, (Uuid, String, String, String, Option<String>, i64, i64)>(
            "SELECT id, kind, status, name, suspended_reason, created_at_ms, updated_at_ms \
             FROM workspaces WHERE id = $1",
        )
        .bind(workspace_id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(ControlPlaneError::database)?;

        row.map(|row| {
            Ok(WorkspaceRecord {
                id: row.0.into(),
                kind: WorkspaceKind::from_database(&row.1)?,
                status: WorkspaceStatus::from_database(&row.2)?,
                name: row.3,
                suspended_reason: row.4,
                created_at_ms: row.5,
                updated_at_ms: row.6,
            })
        })
        .transpose()
    }

    pub async fn set_user_status(
        &self,
        user_id: UserId,
        status: UserStatus,
        reason: Option<&str>,
        now_ms: i64,
    ) -> Result<(), ControlPlaneError> {
        let result = sqlx::query(
            "UPDATE users SET status = $2, suspended_reason = $3, updated_at_ms = $4 \
             WHERE id = $1",
        )
        .bind(user_id.as_uuid())
        .bind(status.as_str())
        .bind(if status == UserStatus::Suspended {
            reason
        } else {
            None
        })
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(ControlPlaneError::database)?;
        if result.rows_affected() == 0 {
            return Err(ControlPlaneError::NotFound("user"));
        }
        Ok(())
    }

    pub async fn set_workspace_status(
        &self,
        workspace_id: WorkspaceId,
        status: WorkspaceStatus,
        reason: Option<&str>,
        now_ms: i64,
    ) -> Result<(), ControlPlaneError> {
        let result = sqlx::query(
            "UPDATE workspaces SET status = $2, suspended_reason = $3, updated_at_ms = $4 \
             WHERE id = $1",
        )
        .bind(workspace_id.as_uuid())
        .bind(status.as_str())
        .bind(if status == WorkspaceStatus::Suspended {
            reason
        } else {
            None
        })
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(ControlPlaneError::database)?;
        if result.rows_affected() == 0 {
            return Err(ControlPlaneError::NotFound("workspace"));
        }
        Ok(())
    }

    pub async fn grant_platform_role(
        &self,
        user_id: UserId,
        role: PlatformRole,
        granted_by: UserId,
        granted_at_ms: i64,
    ) -> Result<(), ControlPlaneError> {
        sqlx::query(
            "INSERT INTO platform_roles (user_id, role, granted_by, granted_at_ms) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (user_id, role) DO UPDATE SET \
             granted_by = EXCLUDED.granted_by, granted_at_ms = EXCLUDED.granted_at_ms",
        )
        .bind(user_id.as_uuid())
        .bind(role.as_str())
        .bind(granted_by.as_uuid())
        .bind(granted_at_ms)
        .execute(&self.pool)
        .await
        .map_err(ControlPlaneError::database)?;
        Ok(())
    }

    pub async fn has_platform_role(
        &self,
        user_id: UserId,
        role: PlatformRole,
    ) -> Result<bool, ControlPlaneError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM platform_roles WHERE user_id = $1 AND role = $2)",
        )
        .bind(user_id.as_uuid())
        .bind(role.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(ControlPlaneError::database)
    }

    pub async fn create_invitation(
        &self,
        input: NewInvitation,
    ) -> Result<InvitationSummary, ControlPlaneError> {
        sqlx::query(
            "INSERT INTO invitations \
             (id, token_hash, email, status, created_by, expires_at_ms, created_at_ms) \
             VALUES ($1, $2, $3, 'pending', $4, $5, $6)",
        )
        .bind(input.invitation_id)
        .bind(input.token_digest.as_bytes().as_slice())
        .bind(input.email.as_deref())
        .bind(input.created_by.as_uuid())
        .bind(input.expires_at_ms)
        .bind(input.now_ms)
        .execute(&self.pool)
        .await
        .map_err(ControlPlaneError::database)?;

        Ok(InvitationSummary {
            id: input.invitation_id,
            email: input.email,
            status: InvitationStatus::Pending,
            created_by: input.created_by,
            expires_at_ms: input.expires_at_ms,
            created_at_ms: input.now_ms,
        })
    }
}

async fn insert_user(
    transaction: &mut Transaction<'_, Postgres>,
    input: &NewPersonalWorkspace,
) -> Result<(), ControlPlaneError> {
    sqlx::query(
        "INSERT INTO users \
         (id, status, display_name, default_locale, created_at_ms, updated_at_ms) \
         VALUES ($1, 'active', $2, $3, $4, $4)",
    )
    .bind(input.user_id.as_uuid())
    .bind(&input.display_name)
    .bind(&input.locale)
    .bind(input.now_ms)
    .execute(&mut **transaction)
    .await
    .map_err(ControlPlaneError::database)?;
    Ok(())
}

async fn insert_identity(
    transaction: &mut Transaction<'_, Postgres>,
    input: &NewPersonalWorkspace,
) -> Result<(), ControlPlaneError> {
    sqlx::query(
        "INSERT INTO identities \
         (id, user_id, issuer, subject, email, email_verified, created_at_ms, last_login_at_ms) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
    )
    .bind(input.identity_id)
    .bind(input.user_id.as_uuid())
    .bind(&input.issuer)
    .bind(&input.subject)
    .bind(&input.email)
    .bind(input.email_verified)
    .bind(input.now_ms)
    .execute(&mut **transaction)
    .await
    .map_err(ControlPlaneError::database)?;
    Ok(())
}

async fn insert_preferences(
    transaction: &mut Transaction<'_, Postgres>,
    input: &NewPersonalWorkspace,
) -> Result<(), ControlPlaneError> {
    sqlx::query(
        "INSERT INTO user_preferences (user_id, locale, updated_at_ms) VALUES ($1, $2, $3)",
    )
    .bind(input.user_id.as_uuid())
    .bind(&input.locale)
    .bind(input.now_ms)
    .execute(&mut **transaction)
    .await
    .map_err(ControlPlaneError::database)?;
    sqlx::query(
        "INSERT INTO user_notification_preferences (user_id, updated_at_ms) VALUES ($1, $2)",
    )
    .bind(input.user_id.as_uuid())
    .bind(input.now_ms)
    .execute(&mut **transaction)
    .await
    .map_err(ControlPlaneError::database)?;
    Ok(())
}

async fn insert_workspace(
    transaction: &mut Transaction<'_, Postgres>,
    input: &NewPersonalWorkspace,
) -> Result<(), ControlPlaneError> {
    sqlx::query(
        "INSERT INTO workspaces (id, kind, status, name, created_at_ms, updated_at_ms) \
         VALUES ($1, 'personal', 'active', $2, $3, $3)",
    )
    .bind(input.workspace_id.as_uuid())
    .bind(&input.workspace_name)
    .bind(input.now_ms)
    .execute(&mut **transaction)
    .await
    .map_err(ControlPlaneError::database)?;
    Ok(())
}

async fn insert_owner_membership(
    transaction: &mut Transaction<'_, Postgres>,
    input: &NewPersonalWorkspace,
) -> Result<(), ControlPlaneError> {
    sqlx::query(
        "INSERT INTO memberships \
         (workspace_id, user_id, role, status, created_at_ms, updated_at_ms) \
         VALUES ($1, $2, 'owner', 'active', $3, $3)",
    )
    .bind(input.workspace_id.as_uuid())
    .bind(input.user_id.as_uuid())
    .bind(input.now_ms)
    .execute(&mut **transaction)
    .await
    .map_err(ControlPlaneError::database)?;
    Ok(())
}
