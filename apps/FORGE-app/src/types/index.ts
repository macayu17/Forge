export type Uuid = string;

export type ProviderType = 'ClaudeCode' | 'Codex' | 'Custom';

export type SessionStatus = 'Running' | 'Idle' | 'Waiting' | 'RateLimited' | 'Stopped' | 'Error' | 'Suspended';

export interface WorkspaceConfig {
  id: Uuid;
  name: string;
  root_directory: string;
  icon?: string;
  color?: string;
  tags: string[];
  description?: string;
  default_provider?: ProviderType;
  default_account_id?: Uuid;
  created_at: string;
  updated_at: string;
  last_opened_at?: string;
  archived: boolean;
}

export interface SessionConfig {
  id: Uuid;
  workspace_id: Uuid;
  name: string;
  provider: ProviderType;
  account_id?: Uuid;
  command: string;
  args: string[];
  working_directory: string;
  git_worktree?: string;
  pinned: boolean;
  created_at: string;
  last_active_at?: string;
}

export interface SessionState {
  session_id: Uuid;
  status: SessionStatus;
  pid?: number;
  pty_id?: string;
  scrollback_size: number;
  last_exit_code?: number;
}

export interface AccountSummary {
  id: Uuid;
  label: string;
  provider: ProviderType;
  masked_key: string;
  is_active: boolean;
  fallback_order: number;
  added_at: string;
  last_used_at?: string;
}

export interface FullStateData {
  workspaces: WorkspaceConfig[];
  sessions: SessionConfig[];
  session_states: SessionState[];
  accounts: AccountSummary[];
}

export interface CreateWorkspacePayload {
  name: string;
  root_directory: string;
  icon?: string;
  color?: string;
  tags?: string[];
  description?: string;
  default_provider?: ProviderType;
  default_account_id?: Uuid;
}

export interface CreateSessionPayload {
  workspace_id: Uuid;
  name: string;
  provider: ProviderType;
  account_id?: Uuid;
  command?: string;
  args?: string[];
  working_directory?: string;
  git_worktree?: string;
  pinned?: boolean;
}

export interface AddAccountPayload {
  label: string;
  provider: ProviderType;
  api_key: string;
}
