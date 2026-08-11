use crate::quality::UniversePolicy;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEnvironment {
    Development,
    Production,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMode {
    Disabled,
    Oidc,
    Local,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("production requires ALPHAPULSE_AUTH_MODE=local or oidc")]
    ProductionRequiresAuthentication,
    #[error("production authentication requires {0}")]
    Missing(&'static str),
    #[error("production authentication URL must use https: {0}")]
    InsecureUrl(&'static str),
    #[error("OIDC callback URL must share the public application origin")]
    CallbackOriginMismatch,
    #[error("invalid URL in {0}")]
    InvalidUrl(&'static str),
    #[error("ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD must be 12-128 non-blank characters")]
    WeakBootstrapAdminPassword,
}

#[derive(Clone)]
pub struct AppConfig {
    pub environment: AppEnvironment,
    pub auth_mode: AuthMode,
    pub public_base_url: Option<String>,
    pub oidc_issuer: Option<String>,
    pub oidc_client_id: Option<String>,
    pub oidc_client_secret: Option<String>,
    pub oidc_callback_url: Option<String>,
    pub bootstrap_admin_password: Option<String>,
    pub session_idle_timeout_ms: i64,
    pub session_absolute_timeout_ms: i64,
    pub beta_entitlement_days: i64,
    pub host: String,
    pub port: u16,
    pub coinglass_api_key: Option<String>,
    pub database_url: Option<String>,
    pub redis_url: Option<String>,
    pub require_database: bool,
    pub redis_ttl_secs: u64,
    pub market_data_max_lag_ms: i64,
    pub scan_interval_secs: u64,
    pub dynamic_pool_size: usize,
    pub trend_alert_threshold: u8,
    pub range_alert_threshold: u8,
    pub watch_threshold: u8,
    pub min_listing_age_days: f64,
    pub new_listing_days: f64,
    pub min_history_days: f64,
    pub thin_history_days: f64,
    pub fixed_watchlist: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            environment: AppEnvironment::Development,
            auth_mode: AuthMode::Disabled,
            public_base_url: None,
            oidc_issuer: None,
            oidc_client_id: None,
            oidc_client_secret: None,
            oidc_callback_url: None,
            bootstrap_admin_password: None,
            session_idle_timeout_ms: 24 * 60 * 60 * 1_000,
            session_absolute_timeout_ms: 30 * 24 * 60 * 60 * 1_000,
            beta_entitlement_days: 90,
            host: "127.0.0.1".to_string(),
            port: 8787,
            coinglass_api_key: None,
            database_url: None,
            redis_url: None,
            require_database: false,
            redis_ttl_secs: 30,
            market_data_max_lag_ms: 5_000,
            scan_interval_secs: 30,
            dynamic_pool_size: 40,
            trend_alert_threshold: 80,
            range_alert_threshold: 80,
            watch_threshold: 65,
            min_listing_age_days: 3.0,
            new_listing_days: 14.0,
            min_history_days: 3.0,
            thin_history_days: 7.0,
            fixed_watchlist: vec![
                "BTC-USDT-SWAP",
                "ETH-USDT-SWAP",
                "SOL-USDT-SWAP",
                "XRP-USDT-SWAP",
                "DOGE-USDT-SWAP",
                "LAB-USDT-SWAP",
                "RAVE-USDT-SWAP",
                "BEAT-USDT-SWAP",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let _ = dotenvy::from_filename(".env.local");
        let _ = dotenvy::dotenv();
        Self::from_env()
    }

    pub fn from_env() -> Self {
        Self::from_env_pairs(std::env::vars())
    }

    pub fn from_env_pairs<I, K, V>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: Into<String>,
    {
        let mut config = Self::default();
        for (key, value) in pairs {
            let value = value.into();
            match key.as_ref() {
                "ALPHAPULSE_ENV" if value.trim().eq_ignore_ascii_case("production") => {
                    config.environment = AppEnvironment::Production;
                }
                "ALPHAPULSE_AUTH_MODE" if value.trim().eq_ignore_ascii_case("oidc") => {
                    config.auth_mode = AuthMode::Oidc;
                }
                "ALPHAPULSE_AUTH_MODE" if value.trim().eq_ignore_ascii_case("local") => {
                    config.auth_mode = AuthMode::Local;
                }
                "ALPHAPULSE_PUBLIC_BASE_URL" => {
                    config.public_base_url = non_empty(&value);
                }
                "ALPHAPULSE_OIDC_ISSUER" => {
                    config.oidc_issuer = non_empty(&value);
                }
                "ALPHAPULSE_OIDC_CLIENT_ID" => {
                    config.oidc_client_id = non_empty(&value);
                }
                "ALPHAPULSE_OIDC_CLIENT_SECRET" => {
                    config.oidc_client_secret = non_empty(&value);
                }
                "ALPHAPULSE_OIDC_CALLBACK_URL" => {
                    config.oidc_callback_url = non_empty(&value);
                }
                "ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD" => {
                    config.bootstrap_admin_password = non_empty(&value);
                }
                "ALPHAPULSE_SESSION_IDLE_SECS" => {
                    if let Ok(seconds) = value.trim().parse::<i64>() {
                        config.session_idle_timeout_ms = seconds.max(60).saturating_mul(1_000);
                    }
                }
                "ALPHAPULSE_SESSION_ABSOLUTE_DAYS" => {
                    if let Ok(days) = value.trim().parse::<i64>() {
                        config.session_absolute_timeout_ms =
                            days.max(1).saturating_mul(24 * 60 * 60 * 1_000);
                    }
                }
                "ALPHAPULSE_BETA_ENTITLEMENT_DAYS" => {
                    if let Ok(days) = value.trim().parse::<i64>() {
                        config.beta_entitlement_days = days.clamp(1, 365);
                    }
                }
                "COINGLASS_API_KEY" => {
                    let trimmed = value.trim();
                    if !trimmed.is_empty() {
                        config.coinglass_api_key = Some(trimmed.to_string());
                    }
                }
                "DATABASE_URL" | "ALPHAPULSE_DATABASE_URL" => {
                    let trimmed = value.trim();
                    if !trimmed.is_empty() {
                        config.database_url = Some(trimmed.to_string());
                    }
                }
                "REDIS_URL" | "ALPHAPULSE_REDIS_URL" => {
                    let trimmed = value.trim();
                    if !trimmed.is_empty() {
                        config.redis_url = Some(trimmed.to_string());
                    }
                }
                "ALPHAPULSE_REQUIRE_DATABASE" => {
                    config.require_database = matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "1" | "true" | "yes" | "on"
                    );
                }
                "ALPHAPULSE_REDIS_TTL_SECS" => {
                    if let Ok(ttl) = value.trim().parse::<u64>() {
                        config.redis_ttl_secs = ttl.max(1);
                    }
                }
                "ALPHAPULSE_MARKET_DATA_MAX_LAG_MS" => {
                    if let Ok(max_lag_ms) = value.trim().parse::<i64>() {
                        config.market_data_max_lag_ms = max_lag_ms.max(0);
                    }
                }
                _ => {}
            }
        }
        config
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.environment != AppEnvironment::Production {
            return Ok(());
        }
        if self.auth_mode == AuthMode::Disabled {
            return Err(ConfigError::ProductionRequiresAuthentication);
        }
        if self.database_url.is_none() {
            return Err(ConfigError::Missing("ALPHAPULSE_DATABASE_URL"));
        }
        if self.redis_url.is_none() {
            return Err(ConfigError::Missing("ALPHAPULSE_REDIS_URL"));
        }
        let public_base_url = required_url(
            self.public_base_url.as_deref(),
            "ALPHAPULSE_PUBLIC_BASE_URL",
        )?;
        if public_base_url.scheme() != "https" {
            return Err(ConfigError::InsecureUrl("ALPHAPULSE_PUBLIC_BASE_URL"));
        }
        match self.auth_mode {
            AuthMode::Oidc => {
                let issuer = required_url(self.oidc_issuer.as_deref(), "ALPHAPULSE_OIDC_ISSUER")?;
                require_value(self.oidc_client_id.as_deref(), "ALPHAPULSE_OIDC_CLIENT_ID")?;
                require_value(
                    self.oidc_client_secret.as_deref(),
                    "ALPHAPULSE_OIDC_CLIENT_SECRET",
                )?;
                let callback = required_url(
                    self.oidc_callback_url.as_deref(),
                    "ALPHAPULSE_OIDC_CALLBACK_URL",
                )?;
                for (name, url) in [
                    ("ALPHAPULSE_OIDC_ISSUER", &issuer),
                    ("ALPHAPULSE_OIDC_CALLBACK_URL", &callback),
                ] {
                    if url.scheme() != "https" {
                        return Err(ConfigError::InsecureUrl(name));
                    }
                }
                if public_base_url.origin() != callback.origin() {
                    return Err(ConfigError::CallbackOriginMismatch);
                }
            }
            AuthMode::Local => {
                let bootstrap_password = require_value(
                    self.bootstrap_admin_password.as_deref(),
                    "ALPHAPULSE_BOOTSTRAP_ADMIN_PASSWORD",
                )?;
                if !(12..=128).contains(&bootstrap_password.chars().count())
                    || bootstrap_password.trim().is_empty()
                {
                    return Err(ConfigError::WeakBootstrapAdminPassword);
                }
            }
            AuthMode::Disabled => unreachable!("disabled production auth was rejected above"),
        }
        Ok(())
    }

    pub fn universe_policy(&self) -> UniversePolicy {
        UniversePolicy {
            min_listing_age_days: self.min_listing_age_days,
            new_listing_days: self.new_listing_days,
            min_history_days: self.min_history_days,
            thin_history_days: self.thin_history_days,
        }
    }
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn require_value<'a>(value: Option<&'a str>, name: &'static str) -> Result<&'a str, ConfigError> {
    value
        .filter(|value| !value.trim().is_empty())
        .ok_or(ConfigError::Missing(name))
}

fn required_url(value: Option<&str>, name: &'static str) -> Result<url::Url, ConfigError> {
    let value = require_value(value, name)?;
    url::Url::parse(value).map_err(|_| ConfigError::InvalidUrl(name))
}
