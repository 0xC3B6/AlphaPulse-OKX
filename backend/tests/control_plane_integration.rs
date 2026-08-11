use std::{collections::BTreeMap, str::FromStr};

use alphapulse_okx_backend::{
    audit::{AuditOutcome, AuditRepository, NewAuditEvent},
    config::AppConfig,
    control_plane::{
        ControlPlaneRepository, InvitationTokenDigest, MembershipRole, NewInvitation,
        NewPersonalWorkspace, PlatformRole, UserStatus, WorkspaceStatus,
    },
    entitlements::{
        EntitlementRepository, ManualSubscriptionGrant, NewEntitlementOverride, NewUsageEvent,
    },
    persistence::PersistenceLayer,
    tenancy::{UserId, WorkspaceId},
};
use serde_json::json;

const USER_ID: &str = "11111111-1111-4111-8111-111111111111";
const WORKSPACE_ID: &str = "22222222-2222-4222-8222-222222222222";

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn provisions_personal_workspace_and_controls_user_access() {
    let pool = migrated_pool().await;
    reset_control_plane(&pool).await;
    let repository = ControlPlaneRepository::new(pool.clone());
    let user_id = UserId::from_str(USER_ID).unwrap();
    let workspace_id = WorkspaceId::from_str(WORKSPACE_ID).unwrap();

    let provisioned = repository
        .provision_personal_workspace(NewPersonalWorkspace {
            user_id,
            workspace_id,
            identity_id: uuid::Uuid::parse_str("44444444-4444-4444-8444-444444444444").unwrap(),
            issuer: "https://identity.example.test".to_string(),
            subject: "subject-1".to_string(),
            email: "owner@example.test".to_string(),
            email_verified: false,
            display_name: "Owner".to_string(),
            locale: "zh".to_string(),
            workspace_name: "Owner Workspace".to_string(),
            now_ms: 1_721_520_000_000,
        })
        .await
        .unwrap();

    assert_eq!(provisioned.user.status, UserStatus::Active);
    assert_eq!(provisioned.workspace.id, workspace_id);
    assert_eq!(provisioned.membership.role, MembershipRole::Owner);
    assert_eq!(
        repository
            .find_workspace(workspace_id)
            .await
            .unwrap()
            .unwrap()
            .status
            .as_str(),
        "active"
    );
    assert_eq!(
        repository
            .find_identity("https://identity.example.test", "subject-1")
            .await
            .unwrap()
            .unwrap()
            .user_id,
        user_id
    );

    repository
        .set_user_status(
            user_id,
            UserStatus::Suspended,
            Some("security review"),
            1_721_520_100_000,
        )
        .await
        .unwrap();
    assert_eq!(
        repository.find_user(user_id).await.unwrap().unwrap().status,
        UserStatus::Suspended
    );

    repository
        .set_workspace_status(
            workspace_id,
            WorkspaceStatus::Suspended,
            Some("maintenance"),
            1_721_520_150_000,
        )
        .await
        .unwrap();
    assert_eq!(
        repository
            .find_workspace(workspace_id)
            .await
            .unwrap()
            .unwrap()
            .status,
        WorkspaceStatus::Suspended
    );

    repository
        .grant_platform_role(
            user_id,
            PlatformRole::PlatformAdmin,
            user_id,
            1_721_520_200_000,
        )
        .await
        .unwrap();
    assert!(repository
        .has_platform_role(user_id, PlatformRole::PlatformAdmin)
        .await
        .unwrap());
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn seeds_beta_plan_and_applies_manual_entitlements_and_idempotent_usage() {
    let pool = migrated_pool().await;
    reset_control_plane(&pool).await;
    let control = ControlPlaneRepository::new(pool.clone());
    let entitlements = EntitlementRepository::new(pool.clone());
    let workspace_id = provision_owner(&control).await;
    let admin_id = UserId::from_str(USER_ID).unwrap();

    assert!(entitlements.find_plan("beta").await.unwrap().is_some());
    entitlements
        .grant_manual_subscription(ManualSubscriptionGrant {
            subscription_id: uuid::Uuid::parse_str("55555555-5555-4555-8555-555555555555").unwrap(),
            workspace_id,
            plan_code: "beta".to_string(),
            starts_at_ms: 1_721_520_000_000,
            ends_at_ms: 1_724_112_000_000,
            granted_by: admin_id,
            now_ms: 1_721_520_000_000,
        })
        .await
        .unwrap();
    entitlements
        .add_override(NewEntitlementOverride {
            override_id: uuid::Uuid::parse_str("66666666-6666-4666-8666-666666666666").unwrap(),
            workspace_id,
            entitlement_key: "max_active_strategies".to_string(),
            value: json!(3),
            starts_at_ms: 1_721_520_000_000,
            ends_at_ms: 1_724_112_000_000,
            reason: "beta extension".to_string(),
            created_by: admin_id,
            now_ms: 1_721_520_000_000,
        })
        .await
        .unwrap();

    let snapshot = entitlements
        .resolve(workspace_id, 1_721_520_100_000)
        .await
        .unwrap();
    assert_eq!(snapshot.plan_code.as_deref(), Some("beta"));
    assert_eq!(snapshot.values["can_paper_trade"].as_bool(), Some(true));
    assert_eq!(snapshot.values["max_active_strategies"].as_i64(), Some(3));

    let usage = NewUsageEvent {
        event_id: uuid::Uuid::parse_str("77777777-7777-4777-8777-777777777777").unwrap(),
        workspace_id,
        event_type: "strategy_run".to_string(),
        quantity: 1,
        idempotency_key: "run:one".to_string(),
        occurred_at_ms: 1_721_520_100_000,
    };
    assert!(entitlements.record_usage(usage.clone()).await.unwrap());
    assert!(!entitlements.record_usage(usage).await.unwrap());
}

#[tokio::test]
#[ignore = "requires docker compose PostgreSQL"]
async fn invitation_hashes_are_not_returned_and_audit_events_are_append_only() {
    let pool = migrated_pool().await;
    reset_control_plane(&pool).await;
    let control = ControlPlaneRepository::new(pool.clone());
    let audit = AuditRepository::new(pool.clone());
    let workspace_id = provision_owner(&control).await;
    let actor_id = UserId::from_str(USER_ID).unwrap();

    let invitation = control
        .create_invitation(NewInvitation {
            invitation_id: uuid::Uuid::parse_str("88888888-8888-4888-8888-888888888888").unwrap(),
            token_digest: InvitationTokenDigest::from_bytes([9; 32]),
            email: Some("invitee@example.test".to_string()),
            created_by: actor_id,
            expires_at_ms: 1_722_124_800_000,
            now_ms: 1_721_520_000_000,
        })
        .await
        .unwrap();
    let serialized = serde_json::to_value(&invitation).unwrap();
    assert!(serialized.get("token_digest").is_none());
    assert!(serialized.get("token_hash").is_none());

    let audit_id = uuid::Uuid::parse_str("99999999-9999-4999-8999-999999999999").unwrap();
    audit
        .append(NewAuditEvent {
            event_id: audit_id,
            actor_user_id: Some(actor_id),
            workspace_id: Some(workspace_id),
            action: "admin.invitation.create".to_string(),
            target_type: "invitation".to_string(),
            target_id: Some(invitation.id.to_string()),
            outcome: AuditOutcome::Success,
            reason: Some("beta access".to_string()),
            request_id: Some("request-1".to_string()),
            metadata: BTreeMap::from([("source".to_string(), json!("admin"))]),
            created_at_ms: 1_721_520_000_000,
        })
        .await
        .unwrap();
    assert_eq!(
        audit
            .list_for_workspace(workspace_id, 10)
            .await
            .unwrap()
            .len(),
        1
    );

    let update = sqlx::query("UPDATE audit_events SET action = 'tampered' WHERE id = $1")
        .bind(audit_id)
        .execute(&pool)
        .await;
    assert!(update.is_err());
}

async fn provision_owner(repository: &ControlPlaneRepository) -> WorkspaceId {
    let user_id = UserId::from_str(USER_ID).unwrap();
    let workspace_id = WorkspaceId::from_str(WORKSPACE_ID).unwrap();
    repository
        .provision_personal_workspace(NewPersonalWorkspace {
            user_id,
            workspace_id,
            identity_id: uuid::Uuid::parse_str("44444444-4444-4444-8444-444444444444").unwrap(),
            issuer: "https://identity.example.test".to_string(),
            subject: "subject-1".to_string(),
            email: "owner@example.test".to_string(),
            email_verified: false,
            display_name: "Owner".to_string(),
            locale: "zh".to_string(),
            workspace_name: "Owner Workspace".to_string(),
            now_ms: 1_721_520_000_000,
        })
        .await
        .unwrap();
    workspace_id
}

async fn migrated_pool() -> sqlx::PgPool {
    let database_url = std::env::var("ALPHAPULSE_TEST_DATABASE_URL").unwrap();
    let config = AppConfig::from_env_pairs([
        ("ALPHAPULSE_DATABASE_URL", database_url.as_str()),
        ("ALPHAPULSE_REQUIRE_DATABASE", "true"),
    ]);
    PersistenceLayer::connect_required(&config)
        .await
        .unwrap()
        .initialize()
        .await
        .unwrap();
    sqlx::PgPool::connect(&database_url).await.unwrap()
}

async fn reset_control_plane(pool: &sqlx::PgPool) {
    sqlx::query(
        "TRUNCATE audit_events, usage_events, subscription_overrides, workspace_subscriptions, \
         data_requests, legal_acceptances, invitations, platform_roles, memberships, \
         user_notification_preferences, user_preferences, identities, workspaces, users \
         RESTART IDENTITY CASCADE",
    )
    .execute(pool)
    .await
    .unwrap();
}
