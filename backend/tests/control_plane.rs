use std::str::FromStr;

use alphapulse_okx_backend::{
    control_plane::{
        InvitationCode, InvitationCodeError, InvitationTokenDigest, MembershipRole, UserStatus,
        WorkspaceStatus,
    },
    entitlements::{EntitlementStatus, EntitlementValue},
    tenancy::{UserId, WorkspaceContext, WorkspaceId},
};
use serde_json::json;

#[test]
fn identifiers_parse_round_trip_and_reject_non_uuid_values() {
    let user_id = UserId::from_str("11111111-1111-4111-8111-111111111111").unwrap();
    let workspace_id = WorkspaceId::from_str("22222222-2222-4222-8222-222222222222").unwrap();

    assert_eq!(user_id.to_string(), "11111111-1111-4111-8111-111111111111");
    assert_eq!(
        workspace_id.to_string(),
        "22222222-2222-4222-8222-222222222222"
    );
    assert!(UserId::from_str("legacy-user").is_err());
    assert!(WorkspaceId::from_str("").is_err());
}

#[test]
fn workspace_context_carries_explicit_actor_workspace_and_role() {
    let context = WorkspaceContext::new(
        UserId::from_str("11111111-1111-4111-8111-111111111111").unwrap(),
        WorkspaceId::from_str("22222222-2222-4222-8222-222222222222").unwrap(),
        MembershipRole::Owner,
    );

    assert_eq!(context.role(), MembershipRole::Owner);
    assert_eq!(
        context.user_id().to_string(),
        "11111111-1111-4111-8111-111111111111"
    );
    assert_eq!(
        context.workspace_id().to_string(),
        "22222222-2222-4222-8222-222222222222"
    );
}

#[test]
fn persisted_status_and_entitlement_values_have_stable_contracts() {
    assert_eq!(UserStatus::Active.as_str(), "active");
    assert_eq!(UserStatus::Suspended.as_str(), "suspended");
    assert_eq!(WorkspaceStatus::Active.as_str(), "active");
    assert_eq!(WorkspaceStatus::Suspended.as_str(), "suspended");
    assert_eq!(MembershipRole::Owner.as_str(), "owner");
    assert_eq!(EntitlementStatus::Grace.as_str(), "grace");

    assert_eq!(
        EntitlementValue::from_json(json!(true)).unwrap().as_bool(),
        Some(true)
    );
    assert_eq!(
        EntitlementValue::from_json(json!(30)).unwrap().as_i64(),
        Some(30)
    );
    assert!(EntitlementValue::from_json(json!({"unexpected": true})).is_err());
}

#[test]
fn invitation_codes_have_a_stable_human_format_and_never_debug_the_secret() {
    let code = InvitationCode::parse("abcd-ef23-ghjk-lmnp").unwrap();
    assert_eq!(code.as_str(), "ABCD-EF23-GHJK-LMNP");
    assert_eq!(InvitationCode::parse("ABCD-EF23-GHJK-LMNP").unwrap(), code);
    assert_eq!(
        InvitationCode::parse("ABCD-EF23-GHJK-LMNO"),
        Err(InvitationCodeError::InvalidFormat)
    );
    assert_eq!(
        InvitationCode::parse("ABCD-EF23-GHJK"),
        Err(InvitationCodeError::InvalidFormat)
    );
    assert!(!format!("{code:?}").contains(code.as_str()));
    assert!(
        !format!("{:?}", InvitationTokenDigest::from_invitation_code(&code))
            .contains(code.as_str())
    );

    let generated = InvitationCode::generate();
    assert_eq!(generated.as_str().len(), 19);
    assert_eq!(
        InvitationCode::parse(generated.as_str()).unwrap(),
        generated
    );
}
