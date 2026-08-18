import React from 'react';
import { useStore } from '../../store';

const healthColor: Record<string, string> = {
  Healthy: 'bg-ok',
  Degraded: 'bg-warn',
  Unhealthy: 'bg-err',
};

export const StatusBar: React.FC = () => {
  const { daemonConnected, health, sessions, sessionStates } = useStore();

  const active = sessions.filter((s) => {
    const st = sessionStates[s.id]?.status;
    return st === 'Running' || st === 'Idle' || st === 'Waiting';
  }).length;

  const dot = daemonConnected ? healthColor[health?.status ?? 'Healthy'] : 'bg-err';
  const label = daemonConnected ? (health?.status ?? 'Connected') : 'Disconnected';

  return (
    <div className="h-6 shrink-0 flex items-center gap-4 px-3 bg-[#111111] border-t border-edge-soft text-[11px] text-dim select-none">
      <span className="flex items-center gap-1.5">
        <span className={`w-1.5 h-1.5 rounded-full ${dot}`} />
        Daemon {label.toLowerCase()}
      </span>
      <span>
        {active} active / {sessions.length} session{sessions.length === 1 ? '' : 's'}
      </span>
      <span className="flex-1" />
      <span>FORGE</span>
    </div>
  );
};
