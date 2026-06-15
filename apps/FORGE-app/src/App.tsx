import React, { useEffect, useRef, useState } from 'react';
import { useStore } from './store';
import { TerminalPane } from './components/terminal/TerminalPane';
import { NewSessionModal } from './components/session/NewSessionModal';
import { AccountListModal } from './components/account/AccountListModal';
import { NewWorkspaceModal } from './components/workspace/NewWorkspaceModal';
import { ToastContainer } from './components/Toast';
import {
  Play,
  Square,
  RefreshCw,
  Plus,
  LayoutGrid,
  Settings,
  Key,
  FolderPlus,
} from 'lucide-react';
import { tauriApi } from './lib/tauri';
import { Group, Panel, Separator } from 'react-resizable-panels';

function App() {
  const {
    initialize,
    refresh,
    workspaces,
    sessions,
    sessionStates,
    accounts,
    activeWorkspaceId,
    setActiveWorkspace,
    addSession,
    daemonConnected,
  } = useStore();
  const [isNewSessionOpen, setIsNewSessionOpen] = useState(false);
  const [isNewWorkspaceOpen, setIsNewWorkspaceOpen] = useState(false);
  const [isAccountsOpen, setIsAccountsOpen] = useState(false);

  useEffect(() => {
    initialize();
  }, [initialize]);

  // Split-pane layout, keyed by workspace. The shape is the array
  // of panel sizes (in the same order as `workspaceSessions`).
  const [layoutByWorkspace, setLayoutByWorkspace] = useState<
    Record<string, number[]>
  >({});
  // The last-saved layout, used to avoid re-saving identical state.
  const lastSavedLayoutRef = useRef<Record<string, number[]>>({});
  // Set of workspaces whose saved layout we've already fetched.
  const layoutFetchedRef = useRef<Set<string>>(new Set());

  // Fetch the saved layout when a workspace becomes active and we
  // haven't fetched it yet.
  useEffect(() => {
    if (!activeWorkspaceId) return;
    if (layoutFetchedRef.current.has(activeWorkspaceId)) return;
    if (!daemonConnected) return;
    layoutFetchedRef.current.add(activeWorkspaceId);
    (async () => {
      try {
        const saved = (await tauriApi.getLayout(activeWorkspaceId)) as
          | { sizes?: number[]; activeSessionId?: string }
          | null;
        if (saved && Array.isArray(saved.sizes) && saved.sizes.length > 0) {
          setLayoutByWorkspace((prev) => ({
            ...prev,
            [activeWorkspaceId]: saved.sizes!,
          }));
        }
      } catch (err) {
        console.warn('Failed to load layout for workspace', err);
      }
    })();
  }, [activeWorkspaceId, daemonConnected]);

  const activeWorkspace = workspaces.find((w) => w.id === activeWorkspaceId);
  const workspaceSessions = sessions.filter(
    (s) => s.workspace_id === activeWorkspaceId,
  );

  return (
    <div className="flex h-screen bg-[#0f0f0f] text-gray-200 font-sans overflow-hidden">
      {/* Sidebar - Workspaces & Settings */}
      <div className="w-16 bg-[#141414] border-r border-gray-800 flex flex-col items-center py-4 space-y-2">
        <div
          className={`w-10 h-10 rounded-xl flex items-center justify-center font-bold text-white mb-4 shadow-lg ${
            daemonConnected
              ? 'bg-indigo-600 shadow-indigo-500/20'
              : 'bg-red-600 shadow-red-500/20'
          }`}
          title={daemonConnected ? 'Daemon connected' : 'Daemon disconnected'}
        >
          F
        </div>

        {workspaces.map((ws) => (
          <button
            key={ws.id}
            onClick={() => setActiveWorkspace(ws.id)}
            className={`w-10 h-10 rounded-xl flex items-center justify-center transition-all ${
              activeWorkspaceId === ws.id
                ? 'bg-gray-800 text-indigo-400 ring-2 ring-indigo-500/50'
                : 'hover:bg-gray-800 text-gray-400'
            }`}
            title={ws.name}
          >
            {ws.icon || '📁'}
          </button>
        ))}

        <button
          onClick={() => setIsNewWorkspaceOpen(true)}
          className="w-10 h-10 rounded-xl flex items-center justify-center hover:bg-gray-800 text-gray-400 transition-all"
          title="New workspace"
        >
          <FolderPlus size={20} />
        </button>

        <div className="flex-1" />

        <button
          onClick={() => setIsAccountsOpen(true)}
          className="w-10 h-10 rounded-xl flex items-center justify-center hover:bg-gray-800 text-gray-400 transition-all"
          title={`Accounts (${accounts.length})`}
        >
          <Key size={20} />
        </button>
        <button
          className="w-10 h-10 rounded-xl flex items-center justify-center hover:bg-gray-800 text-gray-400 transition-all"
          title="Settings"
        >
          <Settings size={20} />
        </button>
      </div>

      {/* Workspace Sidebar - Sessions */}
      {activeWorkspace && (
        <div className="w-64 bg-[#1a1a1a] border-r border-gray-800 flex flex-col">
          <div className="h-14 flex items-center justify-between px-4 border-b border-gray-800">
            <h2 className="font-semibold truncate">{activeWorkspace.name}</h2>
            <button
              onClick={() => setIsNewSessionOpen(true)}
              className="p-1.5 bg-indigo-500/10 text-indigo-400 hover:bg-indigo-500/20 rounded transition-colors"
              title="New session"
            >
              <Plus size={16} />
            </button>
          </div>

          <div className="flex-1 overflow-y-auto p-2 space-y-1">
            <div className="text-xs uppercase text-gray-500 font-semibold px-2 py-2 flex items-center space-x-2">
              <LayoutGrid size={12} />
              <span>Sessions ({workspaceSessions.length})</span>
            </div>
            {workspaceSessions.length === 0 && (
              <div className="text-xs text-gray-500 px-3 py-2">
                No sessions yet. Click + to create one.
              </div>
            )}
            {workspaceSessions.map((session) => {
              const state = sessionStates[session.id];
              const isRunning = state?.status === 'Running';
              const statusColor =
                isRunning
                  ? 'bg-green-500 shadow-[0_0_8px_rgba(34,197,94,0.4)]'
                  : state?.status === 'RateLimited'
                    ? 'bg-yellow-500 shadow-[0_0_8px_rgba(234,179,8,0.4)]'
                    : state?.status === 'Error'
                      ? 'bg-red-500 shadow-[0_0_8px_rgba(239,68,68,0.4)]'
                      : 'bg-gray-500';

              return (
                <div
                  key={session.id}
                  className="flex items-center justify-between px-3 py-2 rounded-md hover:bg-gray-800 transition-colors group cursor-pointer"
                >
                  <div className="flex items-center space-x-3 overflow-hidden">
                    <span
                      className={`min-w-[8px] min-h-[8px] rounded-full ${statusColor}`}
                    />
                    <span className="truncate text-sm">{session.name}</span>
                  </div>
                  <div className="opacity-0 group-hover:opacity-100 flex space-x-1 transition-opacity">
                    {!isRunning ? (
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          tauriApi.startSession(session.id);
                        }}
                        className="text-green-400 hover:text-green-300"
                        title="Start"
                      >
                        <Play size={14} />
                      </button>
                    ) : (
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          tauriApi.stopSession(session.id);
                        }}
                        className="text-red-400 hover:text-red-300"
                        title="Stop"
                      >
                        <Square size={14} />
                      </button>
                    )}
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        tauriApi.restartSession(session.id);
                      }}
                      className="text-gray-400 hover:text-gray-200"
                      title="Restart"
                    >
                      <RefreshCw size={14} />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* Main pane area */}
      <div className="flex-1 flex flex-col bg-[#0f0f0f]">
        {daemonConnected ? null : (
          <div className="bg-red-500/10 border-b border-red-500/30 text-red-200 text-sm px-4 py-2">
            Daemon is not connected. The sidecar may have failed to start, or
            the named pipe is unreachable. Check the app log for details.
          </div>
        )}

        {workspaceSessions.length > 0 ? (
          (() => {
            // Convert the saved-by-index array into a Layout map
            // keyed by panel id, which is what
            // `react-resizable-panels` consumes.
            const savedSizes =
              (activeWorkspaceId &&
                layoutByWorkspace[activeWorkspaceId]) ||
              undefined;
            const defaultLayout: { [id: string]: number } = {};
            if (savedSizes) {
              workspaceSessions.forEach((s, idx) => {
                if (idx < savedSizes.length) {
                  defaultLayout[s.id] = savedSizes[idx];
                } else {
                  defaultLayout[s.id] = 100 / workspaceSessions.length;
                }
              });
            }
            const onLayoutChange = (
              layout: { [id: string]: number },
            ) => {
              if (!activeWorkspaceId) return;
              const sizes = workspaceSessions.map(
                (s) => layout[s.id] ?? 100 / workspaceSessions.length,
              );
              setLayoutByWorkspace((prev) => ({
                ...prev,
                [activeWorkspaceId]: sizes,
              }));
              // Compare against the last saved and only write if
              // it actually changed.
              const last =
                lastSavedLayoutRef.current[activeWorkspaceId];
              if (
                !last ||
                last.length !== sizes.length ||
                last.some((v, i) => Math.abs(v - sizes[i]) > 0.01)
              ) {
                lastSavedLayoutRef.current = {
                  ...lastSavedLayoutRef.current,
                  [activeWorkspaceId]: sizes,
                };
                tauriApi
                  .saveLayout(activeWorkspaceId, { sizes })
                  .catch((err) =>
                    console.warn('Failed to save layout', err),
                  );
              }
            };
            return (
              <Group
                orientation="horizontal"
                className="flex-1"
                defaultLayout={defaultLayout}
                onLayoutChange={onLayoutChange}
              >
                {workspaceSessions.map((session, idx) => (
                  <React.Fragment key={session.id}>
                    <Panel id={session.id} minSize={10}>
                      <TerminalPane
                        ptyId={sessionStates[session.id]?.pty_id}
                        sessionId={session.id}
                      />
                    </Panel>
                    {idx < workspaceSessions.length - 1 && (
                      <Separator className="w-1 bg-gray-800 hover:bg-indigo-500 transition-colors" />
                    )}
                  </React.Fragment>
                ))}
              </Group>
            );
          })()
        ) : (
          <div className="flex-1 flex items-center justify-center text-gray-500">
            {activeWorkspace
              ? 'No sessions in this workspace. Click + to add one.'
              : 'No workspace selected. Create one with the folder icon on the left.'}
          </div>
        )}
      </div>

      {/* Modals */}
      {activeWorkspace && (
        <NewSessionModal
          isOpen={isNewSessionOpen}
          onClose={() => setIsNewSessionOpen(false)}
          onCreated={(id) => {
            const created = sessions.find((s) => s.id === id);
            if (created) addSession(created);
            refresh();
          }}
          workspace={activeWorkspace}
          accounts={accounts}
        />
      )}
      <NewWorkspaceModal
        isOpen={isNewWorkspaceOpen}
        onClose={() => setIsNewWorkspaceOpen(false)}
        onCreated={() => {
          refresh();
        }}
      />
      <AccountListModal
        isOpen={isAccountsOpen}
        onClose={() => setIsAccountsOpen(false)}
      />

      <ToastContainer />
    </div>
  );
}

export default App;
