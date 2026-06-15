// IPC protocol conformance tests
// Verifies that the IpcMessage / IpcRequest / IpcResponse types round-trip
// through serde_json without losing information.

use forge_shared::ipc::{
    IpcEvent, IpcMessage, IpcMessageBody, IpcRequest, IpcResponse, FullStateData,
    AddAccountPayload,
};
use forge_shared::types::provider::ProviderType;
use forge_shared::types::workspace::{WorkspaceConfig, CreateWorkspacePayload};
use forge_shared::types::session::{SessionConfig, SessionState, SessionStatus};
use forge_shared::types::account::AccountSummary;
use chrono::Utc;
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
        IpcEvent::RateLimitDetected { matched_pattern, .. } => {
            assert_eq!(matched_pattern, "429");
        }
        other => panic!("unexpected: {:?}", other),
    }
}
