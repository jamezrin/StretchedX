use std::collections::BTreeSet;

use serde_json::json;
use stretchedx_lib::{
    app::{
        AppStatus, AutomationEventPayload, BackendDescriptor, RecoveryState, TestCountdownPayload,
    },
    automation::AutomationEvent,
    domain::BackendCapabilities,
    error::AppError,
};
use uuid::Uuid;

#[test]
fn automation_event_contract_uses_a_snake_case_tag_and_camel_case_fields() {
    let profile_id = Uuid::nil();
    let payload = AutomationEventPayload {
        event: AutomationEvent::Applied {
            profile_id,
            process_ids: BTreeSet::from([7]),
        },
    };

    assert_eq!(
        serde_json::to_value(payload).unwrap(),
        json!({
            "type": "applied",
            "profileId": profile_id,
            "processIds": [7]
        })
    );
}

#[test]
fn command_status_and_countdown_contracts_are_camel_case() {
    let profile_id = Uuid::nil();
    let status = AppStatus {
        backend: BackendDescriptor::test("Fake"),
        capabilities: BackendCapabilities::none(),
        automation_paused: true,
        can_resume_automation: false,
        active_profile_ids: BTreeSet::from([profile_id]),
        recovery: RecoveryState::None,
        startup_errors: Vec::new(),
        test_seconds_remaining: Some(15),
        shutting_down: false,
    };

    let json = serde_json::to_value(status).unwrap();
    assert_eq!(json["automationPaused"], true);
    assert_eq!(json["activeProfileIds"], json!([profile_id]));
    assert_eq!(json["testSecondsRemaining"], 15);
    assert_eq!(json["shuttingDown"], false);
    assert!(json.get("automation_paused").is_none());
    assert_eq!(
        serde_json::to_value(TestCountdownPayload {
            profile_id,
            seconds_remaining: 9,
        })
        .unwrap(),
        json!({ "profileId": profile_id, "secondsRemaining": 9 })
    );
}

#[test]
fn command_error_contract_is_stable_and_camel_case() {
    let error = AppError::backend("display_failed", "Display failed", Some(87));

    assert_eq!(
        serde_json::to_value(error).unwrap(),
        json!({
            "category": "backend",
            "code": "display_failed",
            "message": "Display failed",
            "platformCode": 87
        })
    );
}
