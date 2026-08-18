import React from 'react';
import { FolderPlus, KeyRound, Settings } from 'lucide-react';
import { useStore } from '../../store';

interface WorkspaceRailProps {
  onNewWorkspace: () => void;
  onOpenAccounts: () => void;
  onOpenSettings: () => void;
}

/** Slim left icon rail: brand mark, one button per workspace, and the
 *  global actions (new workspace, accounts, settings) at the bottom. */
export const WorkspaceRail: React.FC<WorkspaceRailProps> = ({
  onNewWorkspace,
  onOpenAccounts,
  onOpenSettings,
}) => {
  const { workspaces, activeWorkspaceId, setActiveWorkspace, accounts, daemonConnected } =
    useStore();

  return (
    <div className="w-[46px] shrink-0 bg-[#151515] border-r border-edge-soft flex flex-col items-center py-2.5 gap-1">
      <div
        className={`w-7 h-7 rounded-md flex items-center justify-center text-[12px] font-semibold mb-2 select-none shadow-inner ${
          daemonConnected ? 'bg-fg text-bg' : 'bg-err/20 text-err'
        }`}
        title={daemonConnected ? 'FORGE · daemon connected' : 'FORGE · daemon disconnected'}
      >
        F
      </div>

      {workspaces.map((ws) => (
        <button
          key={ws.id}
          onClick={() => setActiveWorkspace(ws.id)}
          className={`w-8 h-8 rounded-md flex items-center justify-center text-[14px] relative ${
            activeWorkspaceId === ws.id
              ? 'bg-[#242426] text-fg before:absolute before:left-[-7px] before:h-5 before:w-0.5 before:rounded-full before:bg-accent'
              : 'text-mid hover:text-fg hover:bg-raised'
          }`}
          title={ws.name}
        >
          {ws.icon || ws.name.slice(0, 1).toUpperCase()}
        </button>
      ))}

      <button
        onClick={onNewWorkspace}
        className="w-8 h-8 rounded-md flex items-center justify-center text-dim hover:text-fg hover:bg-raised"
        title="New workspace"
      >
        <FolderPlus size={15} />
      </button>

      <div className="flex-1" />

      <button
        onClick={onOpenAccounts}
        className="w-8 h-8 rounded-md flex items-center justify-center text-dim hover:text-fg hover:bg-raised"
        title={`Accounts (${accounts.length})`}
      >
        <KeyRound size={15} />
      </button>
      <button
        onClick={onOpenSettings}
        className="w-8 h-8 rounded-md flex items-center justify-center text-dim hover:text-fg hover:bg-raised"
        title="Settings"
      >
        <Settings size={15} />
      </button>
    </div>
  );
};
