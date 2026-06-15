import { create } from 'zustand';
import type { WorkspaceConfig, SessionConfig, SessionState, AccountSummary } from '../types';
import type { IpcEvent } from '../types/ipc';
import { tauriApi } from '../lib/tauri';
import { pushToast } from '../components/toastStore';

interface AppState {
  workspaces: WorkspaceConfig[];
  sessions: SessionConfig[];
  sessionStates: Record<string, SessionState>;
  accounts: AccountSummary[];
  activeWorkspaceId: string | null;
  daemonConnected: boolean;

  initialize: () => Promise<void>;
  refresh: () => Promise<void>;
  setActiveWorkspace: (id: string | null) => void;
  updateSessionState: (sessionId: string, updater: (state: SessionState) => SessionState) => void;
  addWorkspace: (ws: WorkspaceConfig) => void;
  addSession: (s: SessionConfig) => void;
  setDaemonConnected: (connected: boolean) => void;
}

export const useStore = create<AppState>((set, get) => ({
  workspaces: [],
  sessions: [],
  sessionStates: {},
  accounts: [],
  activeWorkspaceId: null,
  daemonConnected: false,

  initialize: async () => {
    console.log('[FORGE] initialize() starting');
    try {
      // Probe daemon presence
      try {
        const running = await tauriApi.isDaemonRunning();
        set({ daemonConnected: running });
      } catch (e) {
        set({ daemonConnected: false });
        console.warn('[FORGE] daemon probe failed:', e);
      }

      console.log('[FORGE] calling getFullState...');
      const state = await tauriApi.getFullState();

      const sessionStatesRecord: Record<string, SessionState> = {};
      state.session_states.forEach((s) => {
        sessionStatesRecord[s.session_id] = s;
      });

      set({
        workspaces: state.workspaces,
        sessions: state.sessions,
        sessionStates: sessionStatesRecord,
        accounts: state.accounts,
        activeWorkspaceId:
          state.workspaces.length > 0 ? state.workspaces[0].id : null,
        daemonConnected: true,
      });

      // Setup event listener
      tauriApi.onDaemonEvent((event: IpcEvent) => {
        if (event.type === 'PtyOutput') {
          const { pty_id, data } = event.payload;
          window.dispatchEvent(
            new CustomEvent('pty-output', {
              detail: { ptyId: pty_id, data: new Uint8Array(data) },
            }),
          );
        } else if (event.type === 'SessionStatusChanged') {
          const { session_id, status } = event.payload;
          set((state) => ({
            sessionStates: {
              ...state.sessionStates,
              [session_id]: {
                ...state.sessionStates[session_id],
                status,
              },
            },
          }));
        } else if (event.type === 'RateLimitDetected') {
          const { session_id, matched_pattern } = event.payload;
          const sessions = get().sessions;
          const target = sessions.find((s) => s.id === session_id);
          const name = target?.name ?? session_id.slice(0, 8);
          pushToast(
            'warning',
            `Rate limit detected on "${name}" (matched: ${matched_pattern})`,
            8000,
          );
        }
      });
    } catch (error) {
      console.error(
        '[FORGE] initialize FAILED:',
        error instanceof Error ? `${error.message} ${error.stack}` : String(error),
      );
      set({ daemonConnected: false });
    }
  },

  refresh: async () => {
    try {
      const state = await tauriApi.getFullState();
      const sessionStatesRecord: Record<string, SessionState> = {};
      state.session_states.forEach((s) => {
        sessionStatesRecord[s.session_id] = s;
      });
      set({
        workspaces: state.workspaces,
        sessions: state.sessions,
        sessionStates: sessionStatesRecord,
        accounts: state.accounts,
      });
    } catch (e) {
      console.error('[FORGE] refresh failed:', e);
    }
  },

  setActiveWorkspace: (id) => set({ activeWorkspaceId: id }),

  updateSessionState: (sessionId, updater) =>
    set((state) => {
      const currentState = state.sessionStates[sessionId];
      if (!currentState) return state;
      return {
        sessionStates: {
          ...state.sessionStates,
          [sessionId]: updater(currentState),
        },
      };
    }),

  addWorkspace: (ws) =>
    set((state) => ({
      workspaces: [...state.workspaces, ws],
      activeWorkspaceId: state.activeWorkspaceId ?? ws.id,
    })),

  addSession: (s) =>
    set((state) => ({
      sessions: [...state.sessions, s],
      sessionStates: {
        ...state.sessionStates,
        [s.id]: {
          session_id: s.id,
          status: 'Stopped',
          scrollback_size: 0,
        },
      },
    })),

  setDaemonConnected: (connected) => set({ daemonConnected: connected }),
}));
