-- Migration: 0001_initial
-- Date: 2026-06-11
-- Description: Initial schema with core tables for workspaces, sessions, accounts, events, and layout

-- Enable WAL mode for crash-safe writes
PRAGMA journal_mode=WAL;

CREATE TABLE IF NOT EXISTS workspaces (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    root_directory TEXT NOT NULL,
    icon TEXT NOT NULL DEFAULT '📁',
    color TEXT NOT NULL DEFAULT '#6366f1',
    tags_json TEXT NOT NULL DEFAULT '[]',
    description TEXT NOT NULL DEFAULT '',
    default_provider TEXT,
    default_account_id TEXT,
    git_config_json TEXT,
    snapshot_policy_json TEXT,
    resource_limits_json TEXT,
    config_prev TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    last_opened_at INTEGER NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL,
    name TEXT NOT NULL,
    provider TEXT NOT NULL,
    account_id TEXT,
    command TEXT NOT NULL,
    args_json TEXT NOT NULL DEFAULT '[]',
    working_directory TEXT NOT NULL,
    env_overrides_ref TEXT,
    git_worktree TEXT,
    pinned INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    last_active_at INTEGER NOT NULL,
    FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS session_states (
    session_id TEXT PRIMARY KEY NOT NULL,
    status TEXT NOT NULL DEFAULT 'Stopped',
    pid INTEGER,
    pty_id TEXT,
    scrollback_path TEXT,
    last_exit_code INTEGER,
    account_last_used TEXT,
    cpu_percent REAL,
    memory_mb INTEGER,
    token_usage_json TEXT,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY NOT NULL,
    label TEXT NOT NULL,
    provider TEXT NOT NULL,
    credential_ref TEXT NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 1,
    fallback_order INTEGER NOT NULL DEFAULT 0,
    added_at INTEGER NOT NULL,
    last_used_at INTEGER
);

CREATE TABLE IF NOT EXISTS activity_events (
    id TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT,
    session_id TEXT,
    event_type TEXT NOT NULL,
    payload_json TEXT,
    timestamp INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS layout_configs (
    workspace_id TEXT PRIMARY KEY NOT NULL,
    layout_json TEXT NOT NULL DEFAULT '{}',
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

-- Indexes for common queries
CREATE INDEX IF NOT EXISTS idx_sessions_workspace ON sessions(workspace_id);
CREATE INDEX IF NOT EXISTS idx_session_states_status ON session_states(status);
CREATE INDEX IF NOT EXISTS idx_accounts_provider ON accounts(provider);
CREATE INDEX IF NOT EXISTS idx_activity_events_workspace ON activity_events(workspace_id);
CREATE INDEX IF NOT EXISTS idx_activity_events_session ON activity_events(session_id);
CREATE INDEX IF NOT EXISTS idx_activity_events_timestamp ON activity_events(timestamp);
CREATE INDEX IF NOT EXISTS idx_workspaces_archived ON workspaces(archived);
