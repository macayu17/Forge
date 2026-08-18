import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import type { IpcEvent } from '../types/ipc';
import type {
  AddAccountPayload,
  AccountSummary,
  CreateSnapshotPayload,
  DetectedCli,
  FullStateData,
  WorkspaceConfig,
  WorkspaceSnapshot,
  SessionConfig,
  CreateWorkspacePayload,
  CreateSessionPayload,
  Uuid,
} from '../types';

export const tauriApi = {
  async getFullState(): Promise<FullStateData> {
    return await invoke('get_full_state');
  },

  async listWorkspaces(): Promise<WorkspaceConfig[]> {
    return await invoke('list_workspaces');
  },

  async createWorkspace(payload: CreateWorkspacePayload): Promise<WorkspaceConfig> {
    return await invoke('create_workspace', { payload });
  },

  async listSessions(workspaceId: Uuid): Promise<SessionConfig[]> {
    return await invoke('list_sessions', { workspaceId });
  },

  async createSession(payload: CreateSessionPayload): Promise<SessionConfig> {
    return await invoke('create_session', { payload });
  },

  async startSession(sessionId: Uuid): Promise<void> {
    return await invoke('start_session', { sessionId });
  },

  async stopSession(sessionId: Uuid): Promise<void> {
    return await invoke('stop_session', { sessionId });
  },

  async ptyWrite(ptyId: string, data: Uint8Array): Promise<void> {
    return await invoke('pty_write', { ptyId, data: Array.from(data) });
  },

  async ptyGetScrollback(ptyId: string): Promise<Uint8Array> {
    const data: number[] = await invoke('pty_get_scrollback', { ptyId });
    return new Uint8Array(data);
  },

  /** Cheap liveness probe against the daemon's named pipe. */
  async isDaemonRunning(): Promise<boolean> {
    return await invoke('is_daemon_running');
  },

  async switchAccount(sessionId: Uuid, accountId: Uuid): Promise<void> {
    return await invoke('switch_account', { sessionId, accountId });
  },

  async renameSession(sessionId: Uuid, newName: string): Promise<void> {
    return await invoke('rename_session', { sessionId, newName });
  },

  async deleteSession(sessionId: Uuid): Promise<void> {
    return await invoke('delete_session', { sessionId });
  },

  async deleteWorkspace(workspaceId: Uuid, force: boolean): Promise<void> {
    return await invoke('delete_workspace', { workspaceId, force });
  },

  async restartSession(sessionId: Uuid): Promise<void> {
    return await invoke('restart_session', { sessionId });
  },

  async ptyResize(ptyId: string, cols: number, rows: number): Promise<void> {
    return await invoke('pty_resize', { ptyId, cols, rows });
  },

  async listAccounts(): Promise<AccountSummary[]> {
    return await invoke('list_accounts');
  },

  /**
   * Add a new account. Returns the updated list of accounts.
   * The api_key is sent over IPC exactly once and then stored in the
   * OS keychain by the daemon. It is never persisted or logged on the
   * frontend.
   */
  async addAccount(payload: AddAccountPayload): Promise<AccountSummary[]> {
    return await invoke('add_account', { payload });
  },

  async deleteAccount(accountId: Uuid): Promise<AccountSummary[]> {
    return await invoke('delete_account', { accountId });
  },

  /**
   * Read the current application settings. The daemon returns the
   * raw `serde_json::Value` payload from the `app_settings`
   * table; the frontend is responsible for knowing which keys it
   * cares about (forward-compatible: unknown keys are ignored).
   */
  async getSettings(): Promise<Record<string, unknown>> {
    return await invoke('get_settings');
  },

  /**
   * Persist a partial settings object. The daemon merges the keys
   * into the existing `app_settings` table, so unknown keys are
   * left alone.
   */
  async updateSettings(settings: Record<string, unknown>): Promise<void> {
    return await invoke('update_settings', { settings });
  },
  /**
   * Begin an OAuth flow. Opens the system browser to the
   * returned auth_url and resolves once the daemon has
   * registered the in-flight flow. The GUI should then
   * poll `completeOauth` (or wait for the user to click
   * "I have signed in") to actually finish the flow.
   */
  async beginOauth(
    provider: 'ClaudeCode' | 'Codex' | 'Custom',
    label: string,
  ): Promise<{ auth_url: string; state: string; callback_port: number }> {
    return await invoke('begin_oauth', { provider, label });
  },

  /**
   * Wait for an in-flight OAuth flow to complete. Returns
   * the newly-created AccountSummary. Times out per the
   * daemon own timeout (5 minutes by default).
   */
  async completeOauth(state: string): Promise<AccountSummary> {
    return await invoke('complete_oauth', { oauthState: state });
  },

  async cancelOauth(state: string): Promise<void> {
    return await invoke('cancel_oauth', { oauthState: state });
  },



  /**
   * Persist the UI split-pane layout for a workspace. The shape of
   * `layout` is opaque to the daemon; the frontend owns it.
   */
  async saveLayout(workspaceId: Uuid, layout: unknown): Promise<void> {
    return await invoke('save_layout', { workspaceId, layout });
  },

  /**
   * Load the saved layout for a workspace. Returns `null` if no
   * layout has been saved yet.
   */
  async getLayout(workspaceId: Uuid): Promise<unknown | null> {
    return await invoke('get_layout', { workspaceId });
  },

  /**
   * Read the per-workspace environment variables. Values live in the
   * OS keychain (never SQLite); an empty object means none are set.
   */
  async getWorkspaceEnv(workspaceId: Uuid): Promise<Record<string, string>> {
    return await invoke('get_workspace_env', { workspaceId });
  },

  /** Replace the whole env-var set for a workspace. Empty object clears it. */
  async setWorkspaceEnv(workspaceId: Uuid, env: Record<string, string>): Promise<void> {
    return await invoke('set_workspace_env', { workspaceId, env });
  },

  async createSnapshot(payload: CreateSnapshotPayload): Promise<WorkspaceSnapshot> {
    return await invoke('create_snapshot', { payload });
  },

  async listSnapshots(workspaceId: Uuid): Promise<WorkspaceSnapshot[]> {
    return await invoke('list_snapshots', { workspaceId });
  },

  async deleteSnapshot(snapshotId: Uuid): Promise<void> {
    return await invoke('delete_snapshot', { snapshotId });
  },

  async restoreSnapshot(snapshotId: Uuid): Promise<void> {
    return await invoke('restore_snapshot', { snapshotId });
  },

  /** Probe PATH for the agent CLIs (claude / codex / git). */
  async detectClis(): Promise<DetectedCli[]> {
    return await invoke('detect_clis');
  },

  /** Current git branch of a directory, or null when not a repo. */
  async gitBranch(path: string): Promise<string | null> {
    return await invoke('git_branch', { path });
  },

  /** Returns the new version string, or null when up to date. */
  async checkForUpdates(): Promise<string | null> {
    return await invoke('check_for_updates');
  },

  async installUpdate(): Promise<void> {
    return await invoke('install_update');
  },

  /**
   * Open the native folder picker. Returns null if the user cancels.
   */
  async pickDirectory(defaultPath?: string): Promise<string | null> {
    const result = await openDialog({
      directory: true,
      multiple: false,
      defaultPath,
    });
    if (Array.isArray(result)) {
      return result[0] ?? null;
    }
    return (result as string | null) ?? null;
  },

  onDaemonEvent(handler: (event: IpcEvent) => void) {
    return listen('daemon-event', (e) => {
      handler(e.payload as IpcEvent);
    });
  }
};
