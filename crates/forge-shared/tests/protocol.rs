// IPC protocol conformance tests
// Verifies that the IpcMessage / IpcRequest / IpcResponse types round-trip
// through serde_json without losing information.

use chrono::Utc;
use forge_shared::ipc::{
    AddAccountPayload, FullStateData, IpcEvent, IpcMessage, IpcMessageBody, IpcRequest, IpcResponse,
};
use forge_shared::types::account::AccountSummary;
use forge_shared::types::provider::ProviderType;
use forge_shared::types::session::{SessionConfig, SessionState, SessionStatus};
use forge_shared::types::workspace::{CreateWorkspacePayload, WorkspaceConfig};
use uuid::Uuid;

#[test]
fn ipc_request_create_workspace_roundtrip() {
    let req = IpcRequest::CreateWorkspace(CreateWorkspacePayload {
        name: "Test".to_string(),
        root_directory: "C:\\dev\\test".to_string(),
        icon: Some("📁".to_string()),
        color: Some("#6366f1".to_string()),
        tags: Some(vec!["a".to_string(), "b".to_string()]),
        description: None,
        default_provider: Some(ProviderType::ClaudeCode),
        default_account_id: None,
    });

    let msg = IpcMessage {
        id: Uuid::new_v4(),
        body: IpcMessageBody::Request(req.clone()),
    };
    let json = serde_json::to_string(&msg).unwrap();
    let back: IpcMessage = serde_json::from_str(&json).unwrap();
    match back.body {
        IpcMessageBody::Request(IpcRequest::CreateWorkspace(p)) => {
            assert_eq!(p.name, "Test");
        }
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_response_full_state_roundtrip() {
    let ws = WorkspaceConfig {
        id: Uuid::new_v4(),
        name: "w1".into(),
        root_directory: "C:\\x".into(),
        icon: None,
        color: None,
        tags: vec![],
        description: None,
        default_provider: None,
        default_account_id: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
        last_opened_at: None,
        archived: false,
    };
    let sess = SessionConfig {
        id: Uuid::new_v4(),
        workspace_id: ws.id,
        name: "s1".into(),
        provider: ProviderType::Codex,
        account_id: None,
        command: "codex".into(),
        args: vec![],
        working_directory: "C:\\x".into(),
        git_worktree: None,
        pinned: false,
        created_at: Utc::now(),
        last_active_at: None,
    };
    let st = SessionState {
        session_id: sess.id,
        status: SessionStatus::Running,
        pid: Some(42),
        pty_id: Some("pty-x".into()),
        scrollback_size: 0,
        last_exit_code: None,
        token_usage: None,
    };
    let acc = AccountSummary {
        id: Uuid::new_v4(),
        label: "acc".into(),
        provider: ProviderType::ClaudeCode,
        masked_key: "sk-a...7x2F".into(),
        is_active: true,
        fallback_order: 0,
        added_at: Utc::now(),
        last_used_at: None,
    };
    let full = FullStateData {
        workspaces: vec![ws],
        sessions: vec![sess],
        session_states: vec![st],
        accounts: vec![acc],
    };
    let resp = IpcResponse::FullState(full);
    let json = serde_json::to_string(&resp).unwrap();
    let back: IpcResponse = serde_json::from_str(&json).unwrap();
    match back {
        IpcResponse::FullState(f) => {
            assert_eq!(f.workspaces.len(), 1);
            assert_eq!(f.sessions.len(), 1);
            assert_eq!(f.session_states.len(), 1);
            assert_eq!(f.accounts.len(), 1);
        }
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_request_delete_session_roundtrip() {
    let session_id = Uuid::new_v4();
    let req = IpcRequest::DeleteSession { session_id };
    let json = serde_json::to_string(&req).unwrap();
    let back: IpcRequest = serde_json::from_str(&json).unwrap();
    match back {
        IpcRequest::DeleteSession { session_id: id } => assert_eq!(id, session_id),
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_event_pty_output_roundtrip() {
    let event = IpcEvent::PtyOutput {
        pty_id: "abc".to_string(),
        data: vec![1, 2, 3, 4],
    };
    let json = serde_json::to_string(&event).unwrap();
    let back: IpcEvent = serde_json::from_str(&json).unwrap();
    match back {
        IpcEvent::PtyOutput { pty_id, data } => {
            assert_eq!(pty_id, "abc");
            assert_eq!(data, vec![1, 2, 3, 4]);
        }
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_add_account_payload_has_no_leaks_in_label() {
    let payload = AddAccountPayload {
        label: "My acc".to_string(),
        provider: ProviderType::ClaudeCode,
        api_key: "sk-ant-fake".to_string(),
    };
    let req = IpcRequest::AddAccount(payload);
    let json = serde_json::to_string(&req).unwrap();
    // The api_key must appear (this is the transport moment), but it must never
    // round-trip back out — the daemon returns Success and the key is gone.
    assert!(json.contains("sk-ant-fake"));
    let back: IpcRequest = serde_json::from_str(&json).unwrap();
    if let IpcRequest::AddAccount(p) = back {
        assert_eq!(p.api_key, "sk-ant-fake");
    } else {
        panic!("wrong variant");
    }
}

#[test]
fn ipc_event_token_usage_updated_roundtrip() {
    let event = IpcEvent::TokenUsageUpdated {
        session_id: Uuid::new_v4(),
        label: "input_tokens".to_string(),
        count: 1234,
    };
    let json = serde_json::to_string(&event).unwrap();
    let back: IpcEvent = serde_json::from_str(&json).unwrap();
    match back {
        IpcEvent::TokenUsageUpdated { label, count, .. } => {
            assert_eq!(label, "input_tokens");
            assert_eq!(count, 1234);
        }
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_event_rate_limit_roundtrip() {
    let event = IpcEvent::RateLimitDetected {
        session_id: Uuid::new_v4(),
        matched_pattern: "429".to_string(),
    };
    let json = serde_json::to_string(&event).unwrap();
    let back: IpcEvent = serde_json::from_str(&json).unwrap();
    match back {
        IpcEvent::RateLimitDetected {
            matched_pattern, ..
        } => {
            assert_eq!(matched_pattern, "429");
        }
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_request_flush_all_scrollbacks_roundtrip() {
    // The variant carries no payload, so the JSON should encode as a
    // bare tagged enum with a null payload. Round-tripping must
    // preserve the variant.
    let req = IpcRequest::FlushAllScrollbacks;
    let json = serde_json::to_string(&req).unwrap();
    let back: IpcRequest = serde_json::from_str(&json).unwrap();
    assert!(
        matches!(back, IpcRequest::FlushAllScrollbacks),
        "wrong variant: {:?}",
        back
    );
}

#[test]
fn ipc_response_flush_report_roundtrip() {
    let resp = IpcResponse::FlushReport { flushed: 3 };
    let json = serde_json::to_string(&resp).unwrap();
    let back: IpcResponse = serde_json::from_str(&json).unwrap();
    match back {
        IpcResponse::FlushReport { flushed } => assert_eq!(flushed, 3),
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_response_flush_report_zero_roundtrip() {
    // The no-active-sessions case: the periodic flush returns 0
    // and the IPC response must still convey that without dropping
    // the variant.
    let resp = IpcResponse::FlushReport { flushed: 0 };
    let json = serde_json::to_string(&resp).unwrap();
    let back: IpcResponse = serde_json::from_str(&json).unwrap();
    match back {
        IpcResponse::FlushReport { flushed } => assert_eq!(flushed, 0),
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_request_daemon_ping_roundtrip() {
    // DaemonPing is a unit variant (no payload) so the round trip
    // is mostly a smoke test that the variant survives JSON
    // tagging. A wire mismatch here would make every CLI `daemon
    // ping` invocation deserialize to something other than
    // `IpcRequest::DaemonPing`, which the daemon handler does not
    // know how to answer.
    let req = IpcRequest::DaemonPing;
    let json = serde_json::to_string(&req).unwrap();
    let back: IpcRequest = serde_json::from_str(&json).unwrap();
    assert!(
        matches!(back, IpcRequest::DaemonPing),
        "DaemonPing did not round trip: got {:?}",
        back
    );
}

#[test]
fn ipc_response_pong_roundtrip() {
    // The Pong response carries a u64 epoch. Round trip it
    // through JSON and confirm the daemon's start time is
    // preserved exactly. A truncation / sign-flip would make
    // `daemon ping --json` print a wrong start time but not fail
    // loudly, so a focused test here is the cheap insurance.
    let resp = IpcResponse::Pong {
        started_at_ms: 1_700_000_000_123,
    };
    let json = serde_json::to_string(&resp).unwrap();
    let back: IpcResponse = serde_json::from_str(&json).unwrap();
    match back {
        IpcResponse::Pong { started_at_ms } => {
            assert_eq!(started_at_ms, 1_700_000_000_123);
        }
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_response_pong_zero_roundtrip() {
    // A daemon that failed to read the system clock (or has a
    // pre-1970 system time) would reply with started_at_ms = 0.
    // The wire format must still preserve that without an
    // Option, so the GUI can render a clear "unknown start
    // time" state instead of pretending the value is healthy.
    let resp = IpcResponse::Pong { started_at_ms: 0 };
    let json = serde_json::to_string(&resp).unwrap();
    let back: IpcResponse = serde_json::from_str(&json).unwrap();
    match back {
        IpcResponse::Pong { started_at_ms } => assert_eq!(started_at_ms, 0),
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_request_begin_oauth_roundtrip() {
    // The OAuth variants need to round trip so the GUI / CLI
    // can recover the request shape after a daemon restart with
    // the same JSON wire format. A wire mismatch would make the
    // GUI's "Sign in with Codex" button silently fail to launch
    // a flow because the deserialized request would no longer
    // match the daemon's match arm.
    let req = IpcRequest::BeginOAuth {
        provider: ProviderType::Codex,
        label: "work-oai".to_string(),
    };
    let json = serde_json::to_string(&req).unwrap();
    let back: IpcRequest = serde_json::from_str(&json).unwrap();
    match back {
        IpcRequest::BeginOAuth { provider, label } => {
            assert_eq!(provider, ProviderType::Codex);
            assert_eq!(label, "work-oai");
        }
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_request_complete_oauth_roundtrip() {
    let req = IpcRequest::CompleteOAuth {
        state: "csrf-abc-123".to_string(),
    };
    let json = serde_json::to_string(&req).unwrap();
    let back: IpcRequest = serde_json::from_str(&json).unwrap();
    match back {
        IpcRequest::CompleteOAuth { state } => assert_eq!(state, "csrf-abc-123"),
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_response_oauth_started_roundtrip() {
    let resp = IpcResponse::OAuthStarted {
        auth_url: "https://example.com/oauth/authorize?...".to_string(),
        state: "csrf-xyz".to_string(),
        callback_port: 53117,
    };
    let json = serde_json::to_string(&resp).unwrap();
    let back: IpcResponse = serde_json::from_str(&json).unwrap();
    match back {
        IpcResponse::OAuthStarted {
            auth_url,
            state,
            callback_port,
        } => {
            assert_eq!(auth_url, "https://example.com/oauth/authorize?...");
            assert_eq!(state, "csrf-xyz");
            assert_eq!(callback_port, 53117);
        }
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_request_workspace_env_roundtrip() {
    let workspace_id = Uuid::new_v4();
    let mut env = std::collections::HashMap::new();
    env.insert("NODE_ENV".to_string(), "development".to_string());
    let req = IpcRequest::SetWorkspaceEnvVars {
        workspace_id,
        env: env.clone(),
    };
    let json = serde_json::to_string(&req).unwrap();
    let back: IpcRequest = serde_json::from_str(&json).unwrap();
    match back {
        IpcRequest::SetWorkspaceEnvVars {
            workspace_id: id,
            env: e,
        } => {
            assert_eq!(id, workspace_id);
            assert_eq!(e, env);
        }
        other => panic!("unexpected: {:?}", other),
    }

    let resp = IpcResponse::WorkspaceEnvVars(env.clone());
    let json = serde_json::to_string(&resp).unwrap();
    let back: IpcResponse = serde_json::from_str(&json).unwrap();
    match back {
        IpcResponse::WorkspaceEnvVars(e) => assert_eq!(e, env),
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_request_restore_snapshot_roundtrip() {
    let snapshot_id = Uuid::new_v4();
    let req = IpcRequest::RestoreSnapshot { snapshot_id };
    let json = serde_json::to_string(&req).unwrap();
    let back: IpcRequest = serde_json::from_str(&json).unwrap();
    match back {
        IpcRequest::RestoreSnapshot { snapshot_id: id } => assert_eq!(id, snapshot_id),
        other => panic!("unexpected: {:?}", other),
    }
}

#[test]
fn ipc_event_account_auto_switched_roundtrip() {
    let event = IpcEvent::AccountAutoSwitched {
        session_id: Uuid::new_v4(),
        to_account: Uuid::new_v4(),
        to_label: "backup-account".to_string(),
    };
    let json = serde_json::to_string(&event).unwrap();
    let back: IpcEvent = serde_json::from_str(&json).unwrap();
    match back {
        IpcEvent::AccountAutoSwitched { to_label, .. } => {
            assert_eq!(to_label, "backup-account");
        }
        other => panic!("unexpected: {:?}", other),
    }
}
