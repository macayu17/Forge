import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import type { IpcEvent } from '../types/ipc';
import type {
  AddAccountPayload,
  AccountSummary,
  FullStateData,
  WorkspaceConfig,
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

  async switchAccount(sessionId: Uuid, accountId: Uuid): Promise<void> {
    return await invoke('switch_account', { sessionId, accountId });
  },

  async restartSession(sessionId: Uuid): Promise<void> {
    return await invoke('restart_session', { sessionId });
  },

  async ptyResize(ptyId: string, cols: number, rows: number): Promise<void> {
    return await invoke('pty_resize', { ptyId, cols, rows });
  },

  async isDaemonRunning(): Promise<boolean> {
    return await invoke('is_daemon_running');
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
