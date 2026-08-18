import { create } from 'zustand';
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from '@tauri-apps/plugin-notification';
import type {
  WorkspaceConfig,
  SessionConfig,
  SessionState,
  AccountSummary,
  Uuid,
} from '../types';
import type { HealthReport, IpcEvent } from '../types/ipc';
import { tauriApi } from '../lib/tauri';
import { pushToast } from '../components/toastStore';

export interface ResourcePoint {
  timestamp: string;
  cpu_percent: number;
  memory_bytes: number;
}

/** Keep at most this many resource points per session (~5 min at 5s ticks). */
const RESOURCE_HISTORY_CAP = 60;

interface AppState {
  workspaces: WorkspaceConfig[];
  sessions: SessionConfig[];
  sessionStates: Record<string, SessionState>;
  accounts: AccountSummary[];
  activeWorkspaceId: string | null;
  daemonConnected: boolean;
  health: HealthReport | null;
  /** Session id the user is being prompted to switch accounts for
   *  (set from the rate-limit toast action). */
  accountSwitchTarget: Uuid | null;
  /** Rolling per-session resource history (CPU %, memory bytes). */
  resources: Record<string, ResourcePoint[]>;
  /** Per-session token counters keyed by the daemon-provided label. */
  tokenUsage: Record<string, Record<string, number>>;

  initialize: () => Promise<void>;
  refresh: () => Promise<void>;
  setActiveWorkspace: (id: string | null) => void;
  setAccountSwitchTarget: (id: Uuid | null) => void;
}

function toStateRecord(states: SessionState[]): Record<string, SessionState> {
  const rec: Record<string, SessionState> = {};
  for (const s of states) rec[s.session_id] = s;
  return rec;
}

// Fire an OS notification when the window is hidden (tray) or unfocused.
// Permission is resolved lazily on first use and never blocks the caller.
async function notifyIfBackground(title: string, body: string) {
  if (document.visibilityState === 'visible' && document.hasFocus()) return;
  try {
    let granted = await isPermissionGranted();
    if (!granted) granted = (await requestPermission()) === 'granted';
    if (granted) sendNotification({ title, body });
  } catch {
    // Notification plugin unavailable (e.g. dev in browser) — ignore.
  }
}

// Registered once per app life. Guarded because initialize() can run
// more than once (StrictMode double-invoke, reconnect retries) and a
// duplicate listener would write every PTY chunk twice.
let daemonListenerRegistered = false;

export const useStore = create<AppState>((set, get) => ({
  workspaces: [],
  sessions: [],
  sessionStates: {},
  accounts: [],
  activeWorkspaceId: null,
  daemonConnected: false,
  health: null,
  accountSwitchTarget: null,
  resources: {},
  tokenUsage: {},

  initialize: async () => {
    try {
      const state = await tauriApi.getFullState();
      set({
        workspaces: state.workspaces,
        sessions: state.sessions,
        sessionStates: toStateRecord(state.session_states),
        accounts: state.accounts,
        activeWorkspaceId: state.workspaces[0]?.id ?? null,
        daemonConnected: true,
      });

      if (daemonListenerRegistered) return;
      daemonListenerRegistered = true;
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
          set((s) => ({
            sessionStates: {
              ...s.sessionStates,
              [session_id]: { ...s.sessionStates[session_id], status },
            },
          }));
          // Status changes carry new pid/pty_id; refetch quietly.
          if (status === 'Running') void get().refresh();
        } else if (event.type === 'SessionStopped') {
          const { session_id } = event.payload;
          set((s) => ({
            sessionStates: {
              ...s.sessionStates,
              [session_id]: {
                ...s.sessionStates[session_id],
                status: 'Stopped',
                pty_id: undefined,
                pid: undefined,
              },
            },
          }));
          const stopped = get().sessions.find((s) => s.id === session_id);
          void notifyIfBackground(
            'FORGE — session stopped',
            `"${stopped?.name ?? session_id.slice(0, 8)}" has exited.`,
          );
        } else if (event.type === 'RateLimitDetected') {
          const { session_id } = event.payload;
          const target = get().sessions.find((s) => s.id === session_id);
          const name = target?.name ?? session_id.slice(0, 8);
          pushToast(
            'warning',
            `Rate limit hit on "${name}"`,
            12000,
            {
              label: 'Switch account',
              onClick: () => get().setAccountSwitchTarget(session_id),
            },
          );
          void notifyIfBackground(
            'FORGE — rate limit',
            `"${name}" hit a rate limit.`,
          );
        } else if (event.type === 'AccountAutoSwitched') {
          const { session_id, to_label } = event.payload;
          const target = get().sessions.find((s) => s.id === session_id);
          const name = target?.name ?? session_id.slice(0, 8);
          pushToast('success', `"${name}" auto-switched to ${to_label}`, 8000);
          void get().refresh();
        } else if (event.type === 'TokenUsageUpdated') {
          const { session_id, label, count } = event.payload;
          set((s) => ({
            tokenUsage: {
              ...s.tokenUsage,
              [session_id]: {
                ...s.tokenUsage[session_id],
                [label]: count,
              },
            },
          }));
        } else if (event.type === 'ResourceSnapshotTaken') {
          const { session_id, timestamp, cpu_percent, memory_bytes } = event.payload;
          set((s) => {
            const prev = s.resources[session_id] ?? [];
            const next = [...prev, { timestamp, cpu_percent, memory_bytes }];
            if (next.length > RESOURCE_HISTORY_CAP) next.shift();
            return { resources: { ...s.resources, [session_id]: next } };
          });
        } else if (event.type === 'DaemonHealth') {
          set({ health: event.payload });
        }
      });
    } catch {
      set({ daemonConnected: false });
      // The sidecar daemon can take a few seconds on first boot
      // (migrations, DB warmup). Retry until it comes up.
      const retry = setInterval(async () => {
        if (await tauriApi.isDaemonRunning().catch(() => false)) {
          clearInterval(retry);
          void get().initialize();
        }
      }, 3000);
    }
  },

  refresh: async () => {
    try {
      const state = await tauriApi.getFullState();
      set((prev) => ({
        workspaces: state.workspaces,
        sessions: state.sessions,
        sessionStates: toStateRecord(state.session_states),
        accounts: state.accounts,
        daemonConnected: true,
        activeWorkspaceId:
          prev.activeWorkspaceId &&
          state.workspaces.some((w) => w.id === prev.activeWorkspaceId)
            ? prev.activeWorkspaceId
            : (state.workspaces[0]?.id ?? null),
      }));
    } catch {
      set({ daemonConnected: false });
    }
  },

  setActiveWorkspace: (id) => set({ activeWorkspaceId: id }),
  setAccountSwitchTarget: (id) => set({ accountSwitchTarget: id }),
}));
