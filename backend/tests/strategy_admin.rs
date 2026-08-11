use std::{collections::BTreeMap, process::Command, str::FromStr};

use alphapulse_okx_backend::{
    config::AppConfig,
    paper::PaperState,
    persistence::PersistenceLayer,
    risk_safety::AccountScope,
    strategy_identity::{StrategyIdentity, INITIAL_RUN_ID},
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const LEGACY_USER_ID: &str = "00000000-0000-4000-8000-000000000001";
const LEGACY_WORKSPACE_ID: &str = "00000000-0000-4000-8000-000000000002";

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL and Redis"]
async fn verified_backup_precedes_single_restored_v3_reset() -> anyhow::Result<()> {
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL")?;
    let redis_url = std::env::var("ALPHAPULSE_TEST_REDIS_URL")?;
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_DATABASE_URL", database_url.as_str()),
        ("ALPHAPULSE_REDIS_URL", redis_url.as_str()),
        ("ALPHAPULSE_REQUIRE_DATABASE", "true"),
    ]);
    let persistence = PersistenceLayer::connect_required(&config).await?;
    persistence.initialize().await?;
    let persistence = persistence.for_workspace(AccountScope::legacy());
    persistence
        .purge_strategy_data(&["v0.1.3", "v0.1.4"])
        .await?;

    let old_v3 = state_with_identity_and_run(
        StrategyIdentity {
            version_code: "v0.1.3".to_string(),
            parent_version: "v0.1.3".to_string(),
            variant_id: "baseline".to_string(),
            strategy_build_id: "simplified-v3".to_string(),
            config_hash: "old-v3-config".to_string(),
        },
        "old-simplified-v3",
    );
    persistence
        .persist_checkpoint(
            &old_v3,
            &old_v3.snapshot(&BTreeMap::<String, f64>::new()),
            1,
        )
        .await?;
    let old_v4 = state_with_identity_and_run(
        StrategyIdentity {
            version_code: "v0.1.4".to_string(),
            parent_version: "v0.1.4".to_string(),
            variant_id: "baseline".to_string(),
            strategy_build_id: "old-v4".to_string(),
            config_hash: "old-v4-config".to_string(),
        },
        "old-v4-run",
    );
    persistence
        .persist_checkpoint(
            &old_v4,
            &old_v4.snapshot(&BTreeMap::<String, f64>::new()),
            2,
        )
        .await?;

    let output_root = std::env::temp_dir().join(format!(
        "alphapulse-strategy-backup-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let backup = persistence
        .export_strategy_backup(&output_root, &["v0.1.3", "v0.1.4"])
        .await?;
    assert_eq!(
        backup.manifest.version_codes,
        vec!["v0.1.3".to_string(), "v0.1.4".to_string()]
    );
    assert!(backup
        .manifest
        .files
        .iter()
        .all(|file| file.sha256.len() == 64));
    persistence
        .reset_restored_v3(&backup.manifest_path, &StrategyIdentity::restored_v3())
        .await?;

    assert!(persistence
        .strategy_row_counts("v0.1.4", None)
        .await?
        .values()
        .all(|count| *count == 0));
    assert!(persistence
        .strategy_row_counts("v0.1.3", Some("old-simplified-v3"))
        .await?
        .values()
        .all(|count| *count == 0));
    assert_eq!(
        persistence
            .strategy_row_counts("v0.1.3", Some(INITIAL_RUN_ID))
            .await?["strategy_runs"],
        1
    );
    std::fs::remove_dir_all(output_root)?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn bootstrap_invitation_is_one_time_hashed_and_bound_to_legacy_claim() -> anyhow::Result<()> {
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL")?;
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_DATABASE_URL", database_url.as_str()),
        ("ALPHAPULSE_REQUIRE_DATABASE", "true"),
    ]);
    let persistence = PersistenceLayer::connect_required(&config).await?;
    persistence.initialize().await?;
    let pool = sqlx::PgPool::connect(&database_url).await?;
    let legacy_user_id = Uuid::from_str(LEGACY_USER_ID)?;
    let legacy_workspace_id = Uuid::from_str(LEGACY_WORKSPACE_ID)?;
    sqlx::query("DELETE FROM invitations WHERE claim_workspace_id = $1")
        .bind(legacy_workspace_id)
        .execute(&pool)
        .await?;
    sqlx::query("DELETE FROM memberships WHERE workspace_id = $1")
        .bind(legacy_workspace_id)
        .execute(&pool)
        .await?;
    sqlx::query(
        "INSERT INTO users (id, status, display_name, default_locale, created_at_ms, updated_at_ms) \
         VALUES ($1, 'pending_claim', 'Legacy Owner', 'zh', 0, 0) \
         ON CONFLICT (id) DO UPDATE SET status = 'pending_claim', suspended_reason = NULL",
    )
    .bind(legacy_user_id)
    .execute(&pool)
    .await?;
    sqlx::query(
        "INSERT INTO workspaces (id, kind, status, name, created_at_ms, updated_at_ms) \
         VALUES ($1, 'personal', 'active', 'Legacy Workspace', 0, 0) \
         ON CONFLICT (id) DO UPDATE SET status = 'active', suspended_reason = NULL",
    )
    .bind(legacy_workspace_id)
    .execute(&pool)
    .await?;
    sqlx::query(
        "INSERT INTO memberships \
         (workspace_id, user_id, role, status, created_at_ms, updated_at_ms) \
         VALUES ($1, $2, 'owner', 'active', 0, 0)",
    )
    .bind(legacy_workspace_id)
    .bind(legacy_user_id)
    .execute(&pool)
    .await?;

    let expires_at_ms = chrono::Utc::now().timestamp_millis() + 3_600_000;
    let output = strategy_admin(&database_url)
        .args([
            "create-bootstrap-invitation",
            "--expires-at-ms",
            &expires_at_ms.to_string(),
        ])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let token = String::from_utf8(output.stdout)?.trim().to_string();
    assert_eq!(token.len(), 19);
    assert!(token.chars().enumerate().all(|(index, character)| {
        (index == 4 || index == 9 || index == 14) == (character == '-')
    }));
    assert!(!token.contains(LEGACY_WORKSPACE_ID));

    let stored: (Vec<u8>, Option<Uuid>, bool, Option<Uuid>, String) = sqlx::query_as(
        "SELECT token_hash, created_by, grant_platform_admin, claim_workspace_id, status \
         FROM invitations WHERE claim_workspace_id = $1",
    )
    .bind(legacy_workspace_id)
    .fetch_one(&pool)
    .await?;
    assert_eq!(stored.0, Sha256::digest(token.as_bytes()).to_vec());
    assert_eq!(stored.1, None);
    assert!(stored.2);
    assert_eq!(stored.3, Some(legacy_workspace_id));
    assert_eq!(stored.4, "pending");

    let member_invitation = strategy_admin(&database_url)
        .args([
            "create-invitation",
            "--expires-at-ms",
            &expires_at_ms.to_string(),
        ])
        .output()?;
    assert!(
        member_invitation.status.success(),
        "{}",
        String::from_utf8_lossy(&member_invitation.stderr)
    );
    let member_token = String::from_utf8(member_invitation.stdout)?
        .trim()
        .to_string();
    let member_stored: (Vec<u8>, Option<Uuid>, bool, Option<Uuid>, String) = sqlx::query_as(
        "SELECT token_hash, created_by, grant_platform_admin, claim_workspace_id, status \
         FROM invitations WHERE token_hash = $1",
    )
    .bind(Sha256::digest(member_token.as_bytes()).to_vec())
    .fetch_one(&pool)
    .await?;
    assert_eq!(member_stored.1, None);
    assert!(!member_stored.2);
    assert_eq!(member_stored.3, None);
    assert_eq!(member_stored.4, "pending");

    let duplicate = strategy_admin(&database_url)
        .args([
            "create-bootstrap-invitation",
            "--expires-at-ms",
            &expires_at_ms.to_string(),
        ])
        .output()?;
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr)
        .contains("active bootstrap invitation already exists"));

    let manifest_path = std::env::temp_dir().join(format!(
        "alphapulse-workspace-manifest-{}.json",
        chrono::Utc::now().timestamp_millis()
    ));
    let manifest_output = strategy_admin(&database_url)
        .args([
            "workspace-manifest",
            "--output",
            manifest_path.to_str().unwrap(),
        ])
        .output()?;
    assert!(
        manifest_output.status.success(),
        "{}",
        String::from_utf8_lossy(&manifest_output.stderr)
    );
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest_path)?)?;
    assert_eq!(manifest["format_version"], 1);
    assert_eq!(manifest["legacy_workspace_id"], LEGACY_WORKSPACE_ID);
    assert!(
        manifest["tables"]["positions"]["content_sha256_without_workspace_id"]
            .as_str()
            .is_some_and(|hash| hash.len() == 64)
    );
    std::fs::remove_file(manifest_path)?;

    let real_owner_id = Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa")?;
    sqlx::query(
        "INSERT INTO users (id, status, display_name, default_locale, created_at_ms, updated_at_ms) \
         VALUES ($1, 'active', 'Real Owner', 'zh', 1, 1) ON CONFLICT (id) DO NOTHING",
    )
    .bind(real_owner_id)
    .execute(&pool)
    .await?;
    sqlx::query("DELETE FROM memberships WHERE workspace_id = $1")
        .bind(legacy_workspace_id)
        .execute(&pool)
        .await?;
    sqlx::query(
        "INSERT INTO memberships \
         (workspace_id, user_id, role, status, created_at_ms, updated_at_ms) \
         VALUES ($1, $2, 'owner', 'active', 1, 1)",
    )
    .bind(legacy_workspace_id)
    .bind(real_owner_id)
    .execute(&pool)
    .await?;
    let claimed = strategy_admin(&database_url)
        .args([
            "create-bootstrap-invitation",
            "--expires-at-ms",
            &expires_at_ms.to_string(),
        ])
        .output()?;
    assert!(!claimed.status.success());
    assert!(String::from_utf8_lossy(&claimed.stderr).contains("already has a real owner"));
    Ok(())
}

fn strategy_admin(database_url: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_strategy_admin"));
    command
        .env("ALPHAPULSE_DATABASE_URL", database_url)
        .env("ALPHAPULSE_REQUIRE_DATABASE", "true")
        .env_remove("ALPHAPULSE_REDIS_URL");
    command
}

fn state_with_identity_and_run(identity: StrategyIdentity, run_id: &str) -> PaperState {
    let mut value = serde_json::to_value(PaperState::fresh_restored_v3(identity)).unwrap();
    value["run_id"] = serde_json::Value::String(run_id.to_string());
    serde_json::from_value(value).unwrap()
}
