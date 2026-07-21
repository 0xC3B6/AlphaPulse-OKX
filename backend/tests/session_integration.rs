use std::str::FromStr;

use alphapulse_okx_backend::{
    session::{SessionError, SessionPolicy, SessionStore},
    tenancy::{UserId, WorkspaceId},
};
use redis::AsyncCommands;

const USER_ID: &str = "11111111-1111-4111-8111-111111111111";
const WORKSPACE_ID: &str = "22222222-2222-4222-8222-222222222222";

#[tokio::test]
#[ignore = "requires docker compose Redis"]
async fn stores_only_token_hashes_and_enforces_idle_absolute_and_csrf_limits() {
    let redis_url = std::env::var("ALPHAPULSE_TEST_REDIS_URL").unwrap();
    let client = redis::Client::open(redis_url).unwrap();
    let prefix = format!("ap:test:session:{}", uuid::Uuid::new_v4());
    let store = SessionStore::new(
        client.clone(),
        prefix.clone(),
        SessionPolicy {
            idle_timeout_ms: 1_000,
            absolute_timeout_ms: 5_000,
        },
    );
    let user_id = UserId::from_str(USER_ID).unwrap();
    let workspace_id = WorkspaceId::from_str(WORKSPACE_ID).unwrap();

    let credentials = store.create(user_id, workspace_id, 10_000).await.unwrap();
    assert_eq!(
        store.csrf_token(&credentials.session_token),
        credentials.csrf_token
    );
    assert!(!credentials.session_token.contains(USER_ID));
    assert!(!credentials.csrf_token.contains(WORKSPACE_ID));
    let mut connection = client.get_multiplexed_async_connection().await.unwrap();
    let raw_key_exists: bool = connection
        .exists(format!("{prefix}:session:{}", credentials.session_token))
        .await
        .unwrap();
    assert!(!raw_key_exists);
    assert_eq!(
        store
            .authenticate(
                &credentials.session_token,
                Some(&credentials.csrf_token),
                true,
                10_500,
            )
            .await
            .unwrap()
            .user_id,
        user_id
    );
    assert!(matches!(
        store
            .authenticate(&credentials.session_token, Some("wrong"), true, 10_600)
            .await,
        Err(SessionError::CsrfMismatch)
    ));
    assert!(matches!(
        store
            .authenticate(&credentials.session_token, None, false, 11_501)
            .await,
        Err(SessionError::Expired)
    ));

    let absolute = store.create(user_id, workspace_id, 20_000).await.unwrap();
    for now_ms in [20_900, 21_800, 22_700, 23_600, 24_500] {
        store
            .authenticate(&absolute.session_token, None, false, now_ms)
            .await
            .unwrap();
    }
    assert!(matches!(
        store
            .authenticate(&absolute.session_token, None, false, 25_001)
            .await,
        Err(SessionError::Expired)
    ));
    store.clear_namespace().await.unwrap();
}

#[tokio::test]
#[ignore = "requires docker compose Redis"]
async fn rotates_logs_out_and_revokes_every_user_session() {
    let redis_url = std::env::var("ALPHAPULSE_TEST_REDIS_URL").unwrap();
    let client = redis::Client::open(redis_url).unwrap();
    let prefix = format!("ap:test:session:{}", uuid::Uuid::new_v4());
    let store = SessionStore::new(client, prefix, SessionPolicy::default());
    let user_id = UserId::from_str(USER_ID).unwrap();
    let workspace_id = WorkspaceId::from_str(WORKSPACE_ID).unwrap();

    let first = store.create(user_id, workspace_id, 1_000).await.unwrap();
    let rotated = store.rotate(&first.session_token, 2_000).await.unwrap();
    assert_ne!(rotated.session_token, first.session_token);
    assert!(matches!(
        store
            .authenticate(&first.session_token, None, false, 2_001)
            .await,
        Err(SessionError::NotFound)
    ));

    let second = store.create(user_id, workspace_id, 2_000).await.unwrap();
    store.revoke(&rotated.session_token).await.unwrap();
    assert!(matches!(
        store
            .authenticate(&rotated.session_token, None, false, 2_001)
            .await,
        Err(SessionError::NotFound)
    ));
    assert_eq!(store.revoke_all(user_id).await.unwrap(), 1);
    assert!(matches!(
        store
            .authenticate(&second.session_token, None, false, 2_001)
            .await,
        Err(SessionError::NotFound)
    ));
    store.clear_namespace().await.unwrap();
}

#[tokio::test]
#[ignore = "requires deliberately unavailable Redis"]
async fn fails_closed_when_redis_is_unavailable() {
    let client = redis::Client::open("redis://127.0.0.1:6398/0").unwrap();
    let store = SessionStore::new(client, "ap:test:unavailable", SessionPolicy::default());
    let result = store
        .create(
            UserId::from_str(USER_ID).unwrap(),
            WorkspaceId::from_str(WORKSPACE_ID).unwrap(),
            1_000,
        )
        .await;
    assert!(matches!(result, Err(SessionError::Backend(_))));
}
