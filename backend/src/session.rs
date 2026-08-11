use redis::AsyncCommands;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::tenancy::{UserId, WorkspaceId};

pub const SESSION_COOKIE_NAME: &str = "__Host-alphapulse_session";
pub const DEVELOPMENT_SESSION_COOKIE_NAME: &str = "alphapulse_session";
pub const DEFAULT_IDLE_TIMEOUT_MS: i64 = 24 * 60 * 60 * 1_000;
pub const DEFAULT_ABSOLUTE_TIMEOUT_MS: i64 = 30 * 24 * 60 * 60 * 1_000;

pub const fn session_cookie_name(production: bool) -> &'static str {
    if production {
        SESSION_COOKIE_NAME
    } else {
        DEVELOPMENT_SESSION_COOKIE_NAME
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionPolicy {
    pub idle_timeout_ms: i64,
    pub absolute_timeout_ms: i64,
}

impl Default for SessionPolicy {
    fn default() -> Self {
        Self {
            idle_timeout_ms: DEFAULT_IDLE_TIMEOUT_MS,
            absolute_timeout_ms: DEFAULT_ABSOLUTE_TIMEOUT_MS,
        }
    }
}

#[derive(Clone)]
pub struct SessionCredentials {
    pub session_token: String,
    pub csrf_token: String,
}

impl std::fmt::Debug for SessionCredentials {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SessionCredentials")
            .field("session_token", &"[REDACTED]")
            .field("csrf_token", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub user_id: UserId,
    pub workspace_id: WorkspaceId,
    pub created_at_ms: i64,
    pub last_seen_at_ms: i64,
    pub idle_expires_at_ms: i64,
    pub absolute_expires_at_ms: i64,
    csrf_hash: String,
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("session was not found")]
    NotFound,
    #[error("session has expired")]
    Expired,
    #[error("csrf token does not match the session")]
    CsrfMismatch,
    #[error("session backend failed: {0}")]
    Backend(String),
}

impl From<redis::RedisError> for SessionError {
    fn from(error: redis::RedisError) -> Self {
        Self::Backend(error.to_string())
    }
}

impl From<serde_json::Error> for SessionError {
    fn from(error: serde_json::Error) -> Self {
        Self::Backend(format!("invalid session record: {error}"))
    }
}

#[derive(Clone)]
pub struct SessionStore {
    client: redis::Client,
    prefix: String,
    policy: SessionPolicy,
}

impl SessionStore {
    pub fn new(client: redis::Client, prefix: impl Into<String>, policy: SessionPolicy) -> Self {
        Self {
            client,
            prefix: prefix.into(),
            policy,
        }
    }

    pub async fn create(
        &self,
        user_id: UserId,
        workspace_id: WorkspaceId,
        now_ms: i64,
    ) -> Result<SessionCredentials, SessionError> {
        let session_token = random_secret();
        let credentials = SessionCredentials {
            csrf_token: csrf_token_for_session(&session_token),
            session_token,
        };
        let absolute_expires_at_ms = now_ms.saturating_add(self.policy.absolute_timeout_ms);
        let idle_expires_at_ms = now_ms
            .saturating_add(self.policy.idle_timeout_ms)
            .min(absolute_expires_at_ms);
        let record = SessionRecord {
            user_id,
            workspace_id,
            created_at_ms: now_ms,
            last_seen_at_ms: now_ms,
            idle_expires_at_ms,
            absolute_expires_at_ms,
            csrf_hash: hash_secret(&credentials.csrf_token),
        };
        let session_hash = hash_secret(&credentials.session_token);
        self.write_record(&session_hash, &record, now_ms).await?;
        Ok(credentials)
    }

    pub async fn authenticate(
        &self,
        session_token: &str,
        csrf_token: Option<&str>,
        require_csrf: bool,
        now_ms: i64,
    ) -> Result<SessionRecord, SessionError> {
        let session_hash = hash_secret(session_token);
        let mut connection = self.client.get_multiplexed_async_connection().await?;
        let value: Option<String> = connection.get(self.session_key(&session_hash)).await?;
        let Some(value) = value else {
            return Err(SessionError::NotFound);
        };
        let mut record: SessionRecord = serde_json::from_str(&value)?;
        if now_ms >= record.idle_expires_at_ms || now_ms >= record.absolute_expires_at_ms {
            self.revoke_hash(&mut connection, &session_hash, record.user_id)
                .await?;
            return Err(SessionError::Expired);
        }
        if require_csrf {
            let csrf_token = csrf_token.ok_or(SessionError::CsrfMismatch)?;
            if hash_secret(csrf_token) != record.csrf_hash {
                return Err(SessionError::CsrfMismatch);
            }
        }
        record.last_seen_at_ms = now_ms;
        record.idle_expires_at_ms = now_ms
            .saturating_add(self.policy.idle_timeout_ms)
            .min(record.absolute_expires_at_ms);
        self.touch_record(&mut connection, &session_hash, &record, now_ms)
            .await?;
        Ok(record)
    }

    pub fn csrf_token(&self, session_token: &str) -> String {
        csrf_token_for_session(session_token)
    }

    pub async fn rotate(
        &self,
        session_token: &str,
        now_ms: i64,
    ) -> Result<SessionCredentials, SessionError> {
        let record = self
            .authenticate(session_token, None, false, now_ms)
            .await?;
        self.revoke(session_token).await?;
        self.create(record.user_id, record.workspace_id, now_ms)
            .await
    }

    pub async fn revoke(&self, session_token: &str) -> Result<(), SessionError> {
        let session_hash = hash_secret(session_token);
        let mut connection = self.client.get_multiplexed_async_connection().await?;
        let value: Option<String> = connection.get(self.session_key(&session_hash)).await?;
        if let Some(value) = value {
            let record: SessionRecord = serde_json::from_str(&value)?;
            self.revoke_hash(&mut connection, &session_hash, record.user_id)
                .await?;
        }
        Ok(())
    }

    pub async fn revoke_all(&self, user_id: UserId) -> Result<usize, SessionError> {
        let mut connection = self.client.get_multiplexed_async_connection().await?;
        let index_key = self.user_index_key(user_id);
        let session_key_prefix = format!("{}:session:", self.prefix);
        let revoked: usize = redis::Script::new(
            r#"
            local hashes = redis.call('SMEMBERS', KEYS[1])
            for _, hash in ipairs(hashes) do
                redis.call('DEL', ARGV[1] .. hash)
            end
            redis.call('DEL', KEYS[1])
            return #hashes
            "#,
        )
        .key(index_key)
        .arg(session_key_prefix)
        .invoke_async(&mut connection)
        .await?;
        Ok(revoked)
    }

    pub async fn clear_namespace(&self) -> Result<(), SessionError> {
        let mut connection = self.client.get_multiplexed_async_connection().await?;
        let keys: Vec<String> = connection.keys(format!("{}:*", self.prefix)).await?;
        if !keys.is_empty() {
            let _: usize = connection.del(keys).await?;
        }
        Ok(())
    }

    async fn write_record(
        &self,
        session_hash: &str,
        record: &SessionRecord,
        now_ms: i64,
    ) -> Result<(), SessionError> {
        let mut connection = self.client.get_multiplexed_async_connection().await?;
        let ttl_secs = ttl_seconds(record.idle_expires_at_ms, now_ms);
        let value = serde_json::to_string(record)?;
        let index_key = self.user_index_key(record.user_id);
        let absolute_ttl_secs = ttl_seconds(record.absolute_expires_at_ms, now_ms);
        let _: () = redis::pipe()
            .atomic()
            .cmd("SET")
            .arg(self.session_key(session_hash))
            .arg(value)
            .arg("EX")
            .arg(ttl_secs)
            .ignore()
            .cmd("SADD")
            .arg(&index_key)
            .arg(session_hash)
            .ignore()
            .cmd("EXPIRE")
            .arg(index_key)
            .arg(absolute_ttl_secs)
            .ignore()
            .query_async(&mut connection)
            .await?;
        Ok(())
    }

    async fn touch_record(
        &self,
        connection: &mut redis::aio::MultiplexedConnection,
        session_hash: &str,
        record: &SessionRecord,
        now_ms: i64,
    ) -> Result<(), SessionError> {
        let ttl_secs = ttl_seconds(record.idle_expires_at_ms, now_ms);
        let value = serde_json::to_string(record)?;
        let result: Option<String> = redis::cmd("SET")
            .arg(self.session_key(session_hash))
            .arg(value)
            .arg("EX")
            .arg(ttl_secs)
            .arg("XX")
            .query_async(connection)
            .await?;
        if result.is_none() {
            return Err(SessionError::NotFound);
        }
        Ok(())
    }

    async fn revoke_hash(
        &self,
        connection: &mut redis::aio::MultiplexedConnection,
        session_hash: &str,
        user_id: UserId,
    ) -> Result<(), SessionError> {
        let _: () = redis::pipe()
            .atomic()
            .cmd("DEL")
            .arg(self.session_key(session_hash))
            .ignore()
            .cmd("SREM")
            .arg(self.user_index_key(user_id))
            .arg(session_hash)
            .ignore()
            .query_async(connection)
            .await?;
        Ok(())
    }

    fn session_key(&self, session_hash: &str) -> String {
        format!("{}:session:{session_hash}", self.prefix)
    }

    fn user_index_key(&self, user_id: UserId) -> String {
        format!("{}:user:{user_id}:sessions", self.prefix)
    }
}

fn random_secret() -> String {
    format!("{}.{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn hash_secret(secret: &str) -> String {
    format!("{:x}", Sha256::digest(secret.as_bytes()))
}

fn csrf_token_for_session(session_token: &str) -> String {
    hash_secret(&format!("alphapulse.csrf.v1:{session_token}"))
}

fn ttl_seconds(expires_at_ms: i64, now_ms: i64) -> u64 {
    let remaining_ms = expires_at_ms.saturating_sub(now_ms).max(1);
    u64::try_from(remaining_ms.saturating_add(999) / 1_000).unwrap_or(1)
}
