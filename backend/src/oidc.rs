use std::sync::Arc;

use async_trait::async_trait;
use openidconnect::{
    core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata},
    reqwest, AccessTokenHash, AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndUserEmail,
    IssuerUrl, Nonce, OAuth2TokenResponse, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope,
    TokenResponse,
};
use redis::AsyncCommands;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::config::AppConfig;

#[derive(Debug, thiserror::Error)]
pub enum OidcError {
    #[error("OIDC configuration is incomplete")]
    Configuration,
    #[error("OIDC provider operation failed: {0}")]
    Provider(String),
    #[error("OIDC callback state is missing, expired, or already used")]
    InvalidState,
    #[error("OIDC provider did not return a verified email")]
    UnverifiedEmail,
    #[error("OIDC transient-state backend failed: {0}")]
    Backend(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OidcAuthorization {
    pub authorization_url: String,
    pub state: String,
    pub nonce: String,
    pub pkce_verifier: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedIdentity {
    pub issuer: String,
    pub subject: String,
    pub email: String,
    pub email_verified: bool,
    pub display_name: String,
}

#[async_trait]
pub trait OidcProvider: Send + Sync {
    fn authorization_request(&self) -> Result<OidcAuthorization, OidcError>;

    async fn exchange_code(
        &self,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
    ) -> Result<VerifiedIdentity, OidcError>;
}

pub struct DiscoveryOidcProvider {
    metadata: CoreProviderMetadata,
    client_id: String,
    client_secret: String,
    redirect_url: String,
    issuer: String,
    http_client: reqwest::Client,
}

impl DiscoveryOidcProvider {
    pub async fn discover(config: &AppConfig) -> Result<Self, OidcError> {
        let issuer = config.oidc_issuer.clone().ok_or(OidcError::Configuration)?;
        let http_client = reqwest::ClientBuilder::new()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| OidcError::Provider(error.to_string()))?;
        let metadata = CoreProviderMetadata::discover_async(
            IssuerUrl::new(issuer.clone())
                .map_err(|error| OidcError::Provider(error.to_string()))?,
            &http_client,
        )
        .await
        .map_err(|error| OidcError::Provider(error.to_string()))?;
        Ok(Self {
            metadata,
            client_id: config
                .oidc_client_id
                .clone()
                .ok_or(OidcError::Configuration)?,
            client_secret: config
                .oidc_client_secret
                .clone()
                .ok_or(OidcError::Configuration)?,
            redirect_url: config
                .oidc_callback_url
                .clone()
                .ok_or(OidcError::Configuration)?,
            issuer,
            http_client,
        })
    }
}

#[async_trait]
impl OidcProvider for DiscoveryOidcProvider {
    fn authorization_request(&self) -> Result<OidcAuthorization, OidcError> {
        let client = CoreClient::from_provider_metadata(
            self.metadata.clone(),
            ClientId::new(self.client_id.clone()),
            Some(ClientSecret::new(self.client_secret.clone())),
        )
        .set_redirect_uri(
            RedirectUrl::new(self.redirect_url.clone())
                .map_err(|error| OidcError::Provider(error.to_string()))?,
        );
        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();
        let (authorization_url, state, nonce) = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .add_scope(Scope::new("email".to_string()))
            .add_scope(Scope::new("profile".to_string()))
            .set_pkce_challenge(pkce_challenge)
            .url();
        Ok(OidcAuthorization {
            authorization_url: authorization_url.to_string(),
            state: state.secret().to_string(),
            nonce: nonce.secret().to_string(),
            pkce_verifier: pkce_verifier.secret().to_string(),
        })
    }

    async fn exchange_code(
        &self,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
    ) -> Result<VerifiedIdentity, OidcError> {
        let client = CoreClient::from_provider_metadata(
            self.metadata.clone(),
            ClientId::new(self.client_id.clone()),
            Some(ClientSecret::new(self.client_secret.clone())),
        )
        .set_redirect_uri(
            RedirectUrl::new(self.redirect_url.clone())
                .map_err(|error| OidcError::Provider(error.to_string()))?,
        );
        let token_response = client
            .exchange_code(AuthorizationCode::new(code.to_string()))
            .map_err(|error| OidcError::Provider(error.to_string()))?
            .set_pkce_verifier(PkceCodeVerifier::new(pkce_verifier.to_string()))
            .request_async(&self.http_client)
            .await
            .map_err(|error| OidcError::Provider(error.to_string()))?;
        let id_token = token_response.id_token().ok_or_else(|| {
            OidcError::Provider("provider response did not include an ID token".to_string())
        })?;
        let verifier = client.id_token_verifier();
        let claims = id_token
            .claims(&verifier, &Nonce::new(nonce.to_string()))
            .map_err(|error| OidcError::Provider(error.to_string()))?;
        if let Some(expected_hash) = claims.access_token_hash() {
            let actual_hash = AccessTokenHash::from_token(
                token_response.access_token(),
                id_token
                    .signing_alg()
                    .map_err(|error| OidcError::Provider(error.to_string()))?,
                id_token
                    .signing_key(&verifier)
                    .map_err(|error| OidcError::Provider(error.to_string()))?,
            )
            .map_err(|error| OidcError::Provider(error.to_string()))?;
            if actual_hash != *expected_hash {
                return Err(OidcError::Provider(
                    "access token hash did not match the ID token".to_string(),
                ));
            }
        }
        let email: &EndUserEmail = claims.email().ok_or(OidcError::UnverifiedEmail)?;
        if claims.email_verified() != Some(true) {
            return Err(OidcError::UnverifiedEmail);
        }
        let email = email.as_str().trim().to_ascii_lowercase();
        let display_name = email.split('@').next().unwrap_or("User").to_string();
        Ok(VerifiedIdentity {
            issuer: self.issuer.clone(),
            subject: claims.subject().as_str().to_string(),
            email,
            email_verified: true,
            display_name,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcFlowRecord {
    pub nonce: String,
    pub pkce_verifier: String,
    pub pending_invite_handle: Option<String>,
    pub expires_at_ms: i64,
}

#[async_trait]
pub trait OidcFlowStore: Send + Sync {
    async fn put(&self, state: &str, record: &OidcFlowRecord) -> Result<(), OidcError>;
    async fn take(&self, state: &str, now_ms: i64) -> Result<OidcFlowRecord, OidcError>;
}

#[derive(Clone)]
pub struct RedisOidcFlowStore {
    client: redis::Client,
    prefix: String,
}

impl RedisOidcFlowStore {
    pub fn new(client: redis::Client, prefix: impl Into<String>) -> Self {
        Self {
            client,
            prefix: prefix.into(),
        }
    }

    fn key(&self, state: &str) -> String {
        format!("{}:oidc:{}", self.prefix, hash_secret(state))
    }
}

#[async_trait]
impl OidcFlowStore for RedisOidcFlowStore {
    async fn put(&self, state: &str, record: &OidcFlowRecord) -> Result<(), OidcError> {
        let mut connection = self
            .client
            .get_multiplexed_async_connection()
            .await
            .map_err(|error| OidcError::Backend(error.to_string()))?;
        let value =
            serde_json::to_string(record).map_err(|error| OidcError::Backend(error.to_string()))?;
        let ttl_seconds =
            ((record.expires_at_ms - chrono::Utc::now().timestamp_millis()).max(1) + 999) / 1_000;
        let _: () = connection
            .set_ex(self.key(state), value, ttl_seconds as u64)
            .await
            .map_err(|error| OidcError::Backend(error.to_string()))?;
        Ok(())
    }

    async fn take(&self, state: &str, now_ms: i64) -> Result<OidcFlowRecord, OidcError> {
        let mut connection = self
            .client
            .get_multiplexed_async_connection()
            .await
            .map_err(|error| OidcError::Backend(error.to_string()))?;
        let value: Option<String> = redis::cmd("GETDEL")
            .arg(self.key(state))
            .query_async(&mut connection)
            .await
            .map_err(|error| OidcError::Backend(error.to_string()))?;
        let value = value.ok_or(OidcError::InvalidState)?;
        let record: OidcFlowRecord =
            serde_json::from_str(&value).map_err(|error| OidcError::Backend(error.to_string()))?;
        if now_ms >= record.expires_at_ms {
            return Err(OidcError::InvalidState);
        }
        Ok(record)
    }
}

pub struct OidcLoginService {
    provider: Arc<dyn OidcProvider>,
    store: Arc<dyn OidcFlowStore>,
    flow_ttl_ms: i64,
}

impl OidcLoginService {
    pub fn new(
        provider: Arc<dyn OidcProvider>,
        store: Arc<dyn OidcFlowStore>,
        flow_ttl_ms: i64,
    ) -> Self {
        Self {
            provider,
            store,
            flow_ttl_ms,
        }
    }

    pub async fn begin(
        &self,
        pending_invite_handle: Option<String>,
        now_ms: i64,
    ) -> Result<String, OidcError> {
        let authorization = self.provider.authorization_request()?;
        self.store
            .put(
                &authorization.state,
                &OidcFlowRecord {
                    nonce: authorization.nonce,
                    pkce_verifier: authorization.pkce_verifier,
                    pending_invite_handle,
                    expires_at_ms: now_ms.saturating_add(self.flow_ttl_ms),
                },
            )
            .await?;
        Ok(authorization.authorization_url)
    }

    pub async fn complete(
        &self,
        code: &str,
        state: &str,
        now_ms: i64,
    ) -> Result<(VerifiedIdentity, Option<String>), OidcError> {
        let flow = self.store.take(state, now_ms).await?;
        let identity = self
            .provider
            .exchange_code(code, &flow.pkce_verifier, &flow.nonce)
            .await?;
        Ok((identity, flow.pending_invite_handle))
    }
}

fn hash_secret(secret: &str) -> String {
    format!("{:x}", Sha256::digest(secret.as_bytes()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingInviteRecord {
    pub invitation_id: Uuid,
    pub expires_at_ms: i64,
}

#[derive(Clone)]
pub struct PendingInviteStore {
    client: redis::Client,
    prefix: String,
    ttl_ms: i64,
}

impl PendingInviteStore {
    pub fn new(client: redis::Client, prefix: impl Into<String>, ttl_ms: i64) -> Self {
        Self {
            client,
            prefix: prefix.into(),
            ttl_ms,
        }
    }

    pub async fn create(&self, invitation_id: Uuid, now_ms: i64) -> Result<String, OidcError> {
        let handle = random_secret();
        let record = PendingInviteRecord {
            invitation_id,
            expires_at_ms: now_ms.saturating_add(self.ttl_ms),
        };
        let mut connection = self
            .client
            .get_multiplexed_async_connection()
            .await
            .map_err(|error| OidcError::Backend(error.to_string()))?;
        let value = serde_json::to_string(&record)
            .map_err(|error| OidcError::Backend(error.to_string()))?;
        let ttl_seconds = u64::try_from((self.ttl_ms.max(1) + 999) / 1_000).unwrap_or(1);
        let _: () = connection
            .set_ex(self.pending_key(&handle), value, ttl_seconds)
            .await
            .map_err(|error| OidcError::Backend(error.to_string()))?;
        Ok(handle)
    }

    pub async fn take(&self, handle: &str, now_ms: i64) -> Result<PendingInviteRecord, OidcError> {
        let mut connection = self
            .client
            .get_multiplexed_async_connection()
            .await
            .map_err(|error| OidcError::Backend(error.to_string()))?;
        let value: Option<String> = redis::cmd("GETDEL")
            .arg(self.pending_key(handle))
            .query_async(&mut connection)
            .await
            .map_err(|error| OidcError::Backend(error.to_string()))?;
        let value = value.ok_or(OidcError::InvalidState)?;
        let record: PendingInviteRecord =
            serde_json::from_str(&value).map_err(|error| OidcError::Backend(error.to_string()))?;
        if now_ms >= record.expires_at_ms {
            return Err(OidcError::InvalidState);
        }
        Ok(record)
    }

    fn pending_key(&self, handle: &str) -> String {
        format!("{}:pending-invite:{}", self.prefix, hash_secret(handle))
    }
}

fn random_secret() -> String {
    format!("{}.{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
