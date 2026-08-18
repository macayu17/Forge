import React from 'react';
import { Square } from 'lucide-react';
import { Modal } from '../ui/Modal';
import { useStore } from '../../store';
import { tauriApi } from '../../lib/tauri';
import { pushToast } from '../toastStore';

interface ProcessMonitorPanelProps {
  onClose: () => void;
}

function formatMemory(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  return `${Math.round(bytes / (1024 * 1024))} MB`;
}

/** Tiny inline CPU sparkline built from the rolling resource history. */
const Sparkline: React.FC<{ values: number[] }> = ({ values }) => {
  if (values.length < 2) return <span className="text-dim">—</span>;
  const w = 96;
  const h = 20;
  const max = Math.max(...values, 1);
  const points = values
    .map((v, i) => `${(i / (values.length - 1)) * w},${h - (v / max) * (h - 2) - 1}`)
    .join(' ');
  return (
    <svg width={w} height={h} className="text-accent">
      <polyline points={points} fill="none" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
};

/** Per-session CPU / memory monitor fed by the daemon's 5-second
 *  ResourceSnapshotTaken ticks. Only running sessions have data. */
export const ProcessMonitorPanel: React.FC<ProcessMonitorPanelProps> = ({ onClose }) => {
  const { sessions, sessionStates, resources } = useStore();

  const rows = sessions
    .map((session) => {
      const state = sessionStates[session.id];
      const history = resources[session.id] ?? [];
      const latest = history[history.length - 1];
      return { session, state, history, latest };
    })
    .filter((r) => r.state?.status === 'Running' || r.latest)
    .sort((a, b) => (b.latest?.cpu_percent ?? 0) - (a.latest?.cpu_percent ?? 0));

  const handleKill = async (sessionId: string, name: string) => {
    try {
      await tauriApi.stopSession(sessionId);
      pushToast('success', `Stopped "${name}"`);
    } catch (e) {
      pushToast('error', e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <Modal isOpen onClose={onClose} title="Process monitor" width="w-[640px]">
      {rows.length === 0 ? (
        <div className="text-[12.5px] text-dim text-center py-8">
          No running sessions. Resource samples appear here within ~5 seconds of a session
          starting.
        </div>
      ) : (
        <table className="w-full text-[12.5px]">
          <thead>
            <tr className="text-left text-dim border-b border-edge-soft">
              <th className="py-1.5 pr-3 font-medium">Session</th>
              <th className="py-1.5 pr-3 font-medium">PID</th>
              <th className="py-1.5 pr-3 font-medium text-right">CPU</th>
              <th className="py-1.5 pr-3 font-medium text-right">Memory</th>
              <th className="py-1.5 pr-3 font-medium">History</th>
              <th className="py-1.5 font-medium" />
            </tr>
          </thead>
          <tbody>
            {rows.map(({ session, state, history, latest }) => (
              <tr key={session.id} className="border-b border-edge-soft/50">
                <td className="py-2 pr-3 text-fg truncate max-w-[180px]">{session.name}</td>
                <td className="py-2 pr-3 text-mid">{state?.pid ?? '—'}</td>
                <td className="py-2 pr-3 text-right text-fg tabular-nums">
                  {latest ? `${latest.cpu_percent.toFixed(1)}%` : '—'}
                </td>
                <td className="py-2 pr-3 text-right text-fg tabular-nums">
                  {latest ? formatMemory(latest.memory_bytes) : '—'}
                </td>
                <td className="py-2 pr-3">
                  <Sparkline values={history.map((p) => p.cpu_percent)} />
                </td>
                <td className="py-2 text-right">
                  {state?.status === 'Running' && (
                    <button
                      onClick={() => void handleKill(session.id, session.name)}
                      className="p-1 text-dim hover:text-err"
                      title="Stop session"
                    >
                      <Square size={14} />
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Modal>
  );
};
