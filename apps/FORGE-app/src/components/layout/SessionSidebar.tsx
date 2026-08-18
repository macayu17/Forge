import React, { useState } from 'react';
import {
  Camera,
  Copy,
  KeyRound,
  Pencil,
  Pin,
  Play,
  Plus,
  RefreshCw,
  Square,
  Trash2,
} from 'lucide-react';
import { useStore } from '../../store';
import { tauriApi } from '../../lib/tauri';
import { pushToast } from '../toastStore';
import type { SessionConfig, SessionStatus, WorkspaceConfig } from '../../types';

const statusDot: Record<SessionStatus, string> = {
  Running: 'bg-ok',
  Idle: 'bg-warn',
  Waiting: 'bg-warn',
  RateLimited: 'bg-limit',
  Error: 'bg-err',
  Stopped: 'bg-dim',
  Suspended: 'bg-dim',
};

interface SessionRowProps {
  session: SessionConfig;
}

const SessionRow: React.FC<SessionRowProps> = ({ session }) => {
  const { sessionStates, refresh } = useStore();
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(session.name);
  const [confirmingDelete, setConfirmingDelete] = useState(false);

  const state = sessionStates[session.id];
  const status: SessionStatus = state?.status ?? 'Stopped';
  const running = status === 'Running' || status === 'Idle' || status === 'Waiting';

  const act = async (fn: () => Promise<void>, errPrefix: string) => {
    try {
      await fn();
      await refresh();
    } catch (e) {
      pushToast('error', `${errPrefix}: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const commitRename = async () => {
    const name = draft.trim();
    setEditing(false);
    if (!name || name === session.name) {
      setDraft(session.name);
      return;
    }
    await act(() => tauriApi.renameSession(session.id, name), 'Rename failed');
  };

  const duplicate = () =>
    act(async () => {
      await tauriApi.createSession({
        workspace_id: session.workspace_id,
        name: `${session.name} (copy)`,
        provider: session.provider,
        account_id: session.account_id,
        command: session.command,
        args: session.args,
        working_directory: session.working_directory,
        pinned: false,
      });
    }, 'Duplicate failed');

  return (
    <div className="group flex items-center gap-2 px-2 py-1.5 rounded-[7px] hover:bg-[#202124]">
      <span className={`w-1.5 h-1.5 rounded-full shrink-0 ${statusDot[status]}`} />
      {editing ? (
        <input
          autoFocus
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commitRename}
          onKeyDown={(e) => {
            if (e.key === 'Enter') commitRename();
            if (e.key === 'Escape') {
              setDraft(session.name);
              setEditing(false);
            }
          }}
          className="flex-1 min-w-0 bg-bg border border-accent rounded-md px-1.5 py-0.5 text-[12.5px] text-fg focus:outline-none"
        />
      ) : (
        <span
          className="flex-1 min-w-0 truncate text-[12.5px] text-fg flex items-center gap-1.5"
          onDoubleClick={() => setEditing(true)}
          title={`${session.working_directory}\nDouble-click to rename`}
        >
          {session.pinned && <Pin size={10} className="text-dim shrink-0" />}
          {session.name}
        </span>
      )}
      <div className="hidden group-hover:flex items-center gap-1 shrink-0">
        {confirmingDelete ? (
          <>
            <button
              onClick={() =>
                act(() => tauriApi.deleteSession(session.id), 'Delete failed').then(() =>
                  setConfirmingDelete(false),
                )
              }
              className="text-[11px] font-semibold text-err hover:text-fg"
            >
              delete?
            </button>
            <button
              onClick={() => setConfirmingDelete(false)}
              className="text-[11px] text-dim hover:text-fg"
            >
              no
            </button>
          </>
        ) : (
          <>
            {running ? (
              <button
                onClick={() => act(() => tauriApi.stopSession(session.id), 'Stop failed')}
                className="p-0.5 text-dim hover:text-err"
                title="Stop"
              >
                <Square size={12} />
              </button>
            ) : (
              <button
                onClick={() => act(() => tauriApi.startSession(session.id), 'Start failed')}
                className="p-0.5 text-dim hover:text-ok"
                title="Start"
              >
                <Play size={12} />
              </button>
            )}
            <button
              onClick={() => act(() => tauriApi.restartSession(session.id), 'Restart failed')}
              className="p-0.5 text-dim hover:text-fg"
              title="Restart"
            >
              <RefreshCw size={12} />
            </button>
            <button
              onClick={() => setEditing(true)}
              className="p-0.5 text-dim hover:text-fg"
              title="Rename"
            >
              <Pencil size={12} />
            </button>
            <button
              onClick={() => void duplicate()}
              className="p-0.5 text-dim hover:text-fg"
              title="Duplicate session"
            >
              <Copy size={12} />
            </button>
            <button
              onClick={() => setConfirmingDelete(true)}
              className="p-0.5 text-dim hover:text-err"
              title="Delete session"
            >
              <Trash2 size={12} />
            </button>
          </>
        )}
      </div>
    </div>
  );
};

interface SessionSidebarProps {
  workspace: WorkspaceConfig;
  onNewSession: () => void;
  onOpenSnapshots: () => void;
  onOpenEnv: () => void;
}

export const SessionSidebar: React.FC<SessionSidebarProps> = ({
  workspace,
  onNewSession,
  onOpenSnapshots,
  onOpenEnv,
}) => {
  const { sessions, refresh, setActiveWorkspace } = useStore();
  const [confirmingWsDelete, setConfirmingWsDelete] = useState(false);
  const workspaceSessions = sessions
    .filter((s) => s.workspace_id === workspace.id)
    .sort(
      (a, b) =>
        Number(b.pinned) - Number(a.pinned) || a.created_at.localeCompare(b.created_at),
    );

  const deleteWorkspace = async () => {
    try {
      await tauriApi.deleteWorkspace(workspace.id, true);
      pushToast('success', `Workspace "${workspace.name}" deleted`);
      setActiveWorkspace(null);
      await refresh();
    } catch (e) {
      pushToast('error', e instanceof Error ? e.message : String(e));
    } finally {
      setConfirmingWsDelete(false);
    }
  };

  return (
    <div className="w-[242px] shrink-0 bg-[#171717] border-r border-edge-soft flex flex-col">
      <div className="h-11 shrink-0 flex items-center justify-between pl-3.5 pr-2 border-b border-edge-soft">
        <div className="min-w-0">
          <div className="text-[13px] font-semibold truncate text-fg">{workspace.name}</div>
          <div className="text-[10.5px] text-dim truncate" title={workspace.root_directory}>
            {workspace.root_directory}
          </div>
        </div>
        <button
          onClick={onNewSession}
          className="p-1.5 text-dim hover:text-accent hover:bg-accent-dim rounded-md shrink-0"
          title="New session"
        >
          <Plus size={15} />
        </button>
      </div>

      <div className="flex-1 overflow-y-auto p-1.5 space-y-0.5">
        {workspaceSessions.length === 0 ? (
          <div className="text-[12px] text-dim px-2.5 py-3 leading-relaxed">
            No sessions yet.
            <br />
            Press <kbd className="border border-edge rounded px-1 text-[10px]">+</kbd> above to
            launch an agent.
          </div>
        ) : (
          workspaceSessions.map((s) => <SessionRow key={s.id} session={s} />)
        )}
      </div>

      <div className="shrink-0 border-t border-edge-soft px-2.5 py-2 space-y-1.5 bg-[#141414]">
        <div className="flex items-center gap-3">
          <button
            onClick={onOpenSnapshots}
            className="flex items-center gap-1.5 text-[11.5px] text-dim hover:text-fg"
            title="Workspace snapshots"
          >
            <Camera size={11} /> Snapshots
          </button>
          <button
            onClick={onOpenEnv}
            className="flex items-center gap-1.5 text-[11.5px] text-dim hover:text-fg"
            title="Workspace environment variables"
          >
            <KeyRound size={11} /> Env
          </button>
        </div>
        {confirmingWsDelete ? (
          <div className="flex items-center justify-between text-[11.5px]">
            <span className="text-err">Delete workspace &amp; sessions?</span>
            <span className="flex gap-2">
              <button onClick={deleteWorkspace} className="font-semibold text-err hover:text-fg">
                yes
              </button>
              <button
                onClick={() => setConfirmingWsDelete(false)}
                className="text-dim hover:text-fg"
              >
                no
              </button>
            </span>
          </div>
        ) : (
          <button
            onClick={() => setConfirmingWsDelete(true)}
            className="flex items-center gap-1.5 text-[11.5px] text-dim hover:text-err"
          >
            <Trash2 size={11} /> Delete workspace
          </button>
        )}
      </div>
    </div>
  );
};
