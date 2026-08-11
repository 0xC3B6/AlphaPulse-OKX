use std::{collections::BTreeMap, path::PathBuf};

use alphapulse_okx_backend::{
    config::AppConfig,
    control_plane::{InvitationCode, InvitationTokenDigest},
    persistence::PersistenceLayer,
    risk_safety::AccountScope,
    strategy_identity::StrategyIdentity,
};
use anyhow::Context;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{types::Json, PgPool};
use uuid::Uuid;

const LEGACY_USER_ID: &str = "00000000-0000-4000-8000-000000000001";
const LEGACY_WORKSPACE_ID: &str = "00000000-0000-4000-8000-000000000002";
const WORKSPACE_TABLES: &[&str] = &[
    "trading_accounts",
    "strategy_runs",
    "order_intents",
    "fills",
    "positions",
    "closed_trades",
    "equity_snapshots",
    "ledger_entries",
    "domain_event_log",
    "workspace_recovery_snapshots",
    "strategy_candidate_events",
    "position_context_events",
    "equity_candles",
    "account_state_current",
    "account_state_backups",
];

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let command = parse_command(std::env::args().skip(1))?;
    let config = AppConfig::load();
    let persistence_layer = PersistenceLayer::connect_required(&config).await?;
    persistence_layer.initialize().await?;
    let persistence = persistence_layer.for_workspace(AccountScope::legacy());

    match command {
        Command::Backup { output } => {
            let backup = persistence
                .export_strategy_backup(&output, &["v0.1.3", "v0.1.4"])
                .await?;
            println!(
                "verified strategy backup: {}",
                backup.manifest_path.display()
            );
        }
        Command::ResetRestoredV3 { backup_manifest } => {
            persistence
                .reset_restored_v3(&backup_manifest, &StrategyIdentity::restored_v3())
                .await?;
            println!(
                "restored v0.1.3 reset committed after verifying {}",
                backup_manifest.display()
            );
        }
        Command::CreateBootstrapInvitation { expires_at_ms } => {
            let pool = admin_pool(&config).await?;
            let token = create_bootstrap_invitation(&pool, expires_at_ms).await?;
            println!("{token}");
        }
        Command::CreateInvitation { expires_at_ms } => {
            let pool = admin_pool(&config).await?;
            let token = create_invitation(&pool, expires_at_ms).await?;
            println!("{token}");
        }
        Command::WorkspaceManifest { output } => {
            let pool = admin_pool(&config).await?;
            export_workspace_manifest(&pool, &output).await?;
            println!("workspace verification manifest: {}", output.display());
        }
    }
    Ok(())
}

enum Command {
    Backup { output: PathBuf },
    ResetRestoredV3 { backup_manifest: PathBuf },
    CreateBootstrapInvitation { expires_at_ms: i64 },
    CreateInvitation { expires_at_ms: i64 },
    WorkspaceManifest { output: PathBuf },
}

fn parse_command(mut args: impl Iterator<Item = String>) -> anyhow::Result<Command> {
    let command = args.next().ok_or_else(|| anyhow::anyhow!(usage()))?;
    let flag = args.next().ok_or_else(|| anyhow::anyhow!(usage()))?;
    let value = args.next().ok_or_else(|| anyhow::anyhow!(usage()))?;
    anyhow::ensure!(args.next().is_none(), usage());
    match (command.as_str(), flag.as_str()) {
        ("backup", "--output") => Ok(Command::Backup {
            output: PathBuf::from(value),
        }),
        ("reset-restored-v3", "--backup-manifest") => Ok(Command::ResetRestoredV3 {
            backup_manifest: PathBuf::from(value),
        }),
        ("create-bootstrap-invitation", "--expires-at-ms") => {
            Ok(Command::CreateBootstrapInvitation {
                expires_at_ms: value.parse().context("invalid --expires-at-ms")?,
            })
        }
        ("create-invitation", "--expires-at-ms") => Ok(Command::CreateInvitation {
            expires_at_ms: value.parse().context("invalid --expires-at-ms")?,
        }),
        ("workspace-manifest", "--output") => Ok(Command::WorkspaceManifest {
            output: PathBuf::from(value),
        }),
        _ => anyhow::bail!(usage()),
    }
}

fn usage() -> &'static str {
    "usage: strategy_admin backup --output <directory> | strategy_admin reset-restored-v3 --backup-manifest <manifest.json> | strategy_admin create-bootstrap-invitation --expires-at-ms <unix-ms> | strategy_admin create-invitation --expires-at-ms <unix-ms> | strategy_admin workspace-manifest --output <manifest.json>"
}

async fn admin_pool(config: &AppConfig) -> anyhow::Result<PgPool> {
    let database_url = config
        .database_url
        .as_deref()
        .context("ALPHAPULSE_DATABASE_URL is required")?;
    PgPool::connect(database_url)
        .await
        .context("failed to connect administration pool")
}

async fn create_bootstrap_invitation(pool: &PgPool, expires_at_ms: i64) -> anyhow::Result<String> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    anyhow::ensure!(
        expires_at_ms > now_ms,
        "bootstrap invitation must expire in the future"
    );
    let legacy_user_id = Uuid::parse_str(LEGACY_USER_ID)?;
    let legacy_workspace_id = Uuid::parse_str(LEGACY_WORKSPACE_ID)?;
    let owner = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT membership.user_id, users.status \
         FROM memberships membership \
         JOIN users ON users.id = membership.user_id \
         WHERE membership.workspace_id = $1 AND membership.role = 'owner' \
           AND membership.status = 'active'",
    )
    .bind(legacy_workspace_id)
    .fetch_optional(pool)
    .await?;
    anyhow::ensure!(
        owner == Some((legacy_user_id, "pending_claim".to_string())),
        "Legacy Workspace is missing or already has a real owner; refusing bootstrap claim"
    );

    let mut transaction = pool.begin().await?;
    sqlx::query(
        "UPDATE invitations SET status = 'expired' \
         WHERE claim_workspace_id = $1 AND grant_platform_admin = TRUE \
           AND status = 'pending' AND expires_at_ms <= $2",
    )
    .bind(legacy_workspace_id)
    .bind(now_ms)
    .execute(&mut *transaction)
    .await?;
    let pending_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM invitations \
         WHERE claim_workspace_id = $1 AND grant_platform_admin = TRUE AND status = 'pending')",
    )
    .bind(legacy_workspace_id)
    .fetch_one(&mut *transaction)
    .await?;
    anyhow::ensure!(
        !pending_exists,
        "an active bootstrap invitation already exists"
    );

    let invitation_code = InvitationCode::generate();
    let digest = InvitationTokenDigest::from_invitation_code(&invitation_code);
    sqlx::query(
        "INSERT INTO invitations \
         (id, token_hash, status, created_by, expires_at_ms, created_at_ms, \
          claim_workspace_id, grant_platform_admin) \
         VALUES ($1, $2, 'pending', NULL, $3, $4, $5, TRUE)",
    )
    .bind(Uuid::new_v4())
    .bind(digest.as_bytes().as_slice())
    .bind(expires_at_ms)
    .bind(now_ms)
    .bind(legacy_workspace_id)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(invitation_code.as_str().to_string())
}

async fn create_invitation(pool: &PgPool, expires_at_ms: i64) -> anyhow::Result<String> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    anyhow::ensure!(
        expires_at_ms > now_ms,
        "invitation must expire in the future"
    );
    let invitation_code = InvitationCode::generate();
    let digest = InvitationTokenDigest::from_invitation_code(&invitation_code);
    sqlx::query(
        "INSERT INTO invitations \
         (id, token_hash, status, created_by, expires_at_ms, created_at_ms, \
          claim_workspace_id, grant_platform_admin) \
         VALUES ($1, $2, 'pending', NULL, $3, $4, NULL, FALSE)",
    )
    .bind(Uuid::new_v4())
    .bind(digest.as_bytes().as_slice())
    .bind(expires_at_ms)
    .bind(now_ms)
    .execute(pool)
    .await?;
    Ok(invitation_code.as_str().to_string())
}

#[derive(Serialize)]
struct WorkspaceMigrationManifest {
    format_version: u32,
    legacy_workspace_id: String,
    legacy_owner_status: Option<String>,
    tables: BTreeMap<String, WorkspaceTableManifest>,
}

#[derive(Serialize)]
struct WorkspaceTableManifest {
    row_count: i64,
    unowned_rows: i64,
    workspace_ids: Vec<String>,
    content_sha256_without_workspace_id: String,
}

async fn export_workspace_manifest(pool: &PgPool, output: &PathBuf) -> anyhow::Result<()> {
    let legacy_workspace_id = Uuid::parse_str(LEGACY_WORKSPACE_ID)?;
    let mut transaction = pool.begin().await?;
    sqlx::query("SELECT set_config('app.workspace_id', $1, true)")
        .bind(legacy_workspace_id.to_string())
        .execute(&mut *transaction)
        .await?;
    let legacy_owner_status = sqlx::query_scalar::<_, String>(
        "SELECT users.status FROM memberships \
         JOIN users ON users.id = memberships.user_id \
         WHERE memberships.workspace_id = $1 AND memberships.role = 'owner' \
           AND memberships.status = 'active'",
    )
    .bind(legacy_workspace_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let mut tables = BTreeMap::new();
    for table in WORKSPACE_TABLES {
        let summary_statement =
            format!("SELECT COUNT(*), COUNT(*) FILTER (WHERE workspace_id IS NULL) FROM {table}");
        let (row_count, unowned_rows): (i64, i64) = sqlx::query_as(&summary_statement)
            .fetch_one(&mut *transaction)
            .await?;
        let workspaces_statement = format!(
            "SELECT workspace_id::TEXT FROM {table} WHERE workspace_id IS NOT NULL \
             GROUP BY workspace_id ORDER BY workspace_id"
        );
        let workspace_ids = sqlx::query_scalar::<_, String>(&workspaces_statement)
            .fetch_all(&mut *transaction)
            .await?;
        let content_statement = format!(
            "SELECT COALESCE(jsonb_agg(row_data ORDER BY row_data::TEXT), '[]'::JSONB) \
             FROM (SELECT to_jsonb(source_row) - 'workspace_id' row_data FROM {table} source_row) rows"
        );
        let Json(content) = sqlx::query_scalar::<_, Json<Value>>(&content_statement)
            .fetch_one(&mut *transaction)
            .await?;
        let content_sha256_without_workspace_id =
            format!("{:x}", Sha256::digest(content.to_string()));
        tables.insert(
            (*table).to_string(),
            WorkspaceTableManifest {
                row_count,
                unowned_rows,
                workspace_ids,
                content_sha256_without_workspace_id,
            },
        );
    }
    transaction.commit().await?;
    let manifest = WorkspaceMigrationManifest {
        format_version: 1,
        legacy_workspace_id: legacy_workspace_id.to_string(),
        legacy_owner_status,
        tables,
    };
    let bytes = serde_json::to_vec_pretty(&manifest)?;
    std::fs::write(output, bytes)
        .with_context(|| format!("failed to write {}", output.display()))?;
    Ok(())
}
