import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Group, Panel, Separator } from 'react-resizable-panels';
import { ChevronLeft, ChevronRight, FolderPlus, Search, TerminalSquare } from 'lucide-react';
import { useStore } from './store';
import { tauriApi } from './lib/tauri';
import { TerminalPane } from './components/terminal/TerminalPane';
import { NewSessionModal } from './components/session/NewSessionModal';
import { SwitchAccountModal } from './components/session/SwitchAccountModal';
import { NewWorkspaceModal } from './components/workspace/NewWorkspaceModal';
import { SnapshotsModal } from './components/workspace/SnapshotsModal';
import { WorkspaceEnvModal } from './components/workspace/WorkspaceEnvModal';
import { ProcessMonitorPanel } from './components/monitor/ProcessMonitorPanel';
import { UsagePanel } from './components/monitor/UsagePanel';
import { AccountListModal } from './components/account/AccountListModal';
import { SettingsModal } from './components/settings/SettingsModal';
import { CommandPalette, type PaletteCommand } from './components/CommandPalette';
import { WorkspaceRail } from './components/layout/WorkspaceRail';
import { SessionSidebar } from './components/layout/SessionSidebar';
import { StatusBar } from './components/layout/StatusBar';
import { ToastContainer } from './components/Toast';
import { OnboardingWizard } from './components/onboarding/OnboardingWizard';

function App() {
  const {
    initialize,
    refresh,
    workspaces,
    sessions,
    sessionStates,
    accounts,
    activeWorkspaceId,
    daemonConnected,
    setAccountSwitchTarget,
  } = useStore();

  const [isNewSessionOpen, setIsNewSessionOpen] = useState(false);
  const [isNewWorkspaceOpen, setIsNewWorkspaceOpen] = useState(false);
  const [isAccountsOpen, setIsAccountsOpen] = useState(false);
  const [isSettingsOpen, setIsSettingsOpen] = useState(false);
  const [isPaletteOpen, setIsPaletteOpen] = useState(false);
  const [isSnapshotsOpen, setIsSnapshotsOpen] = useState(false);
  const [isWorkspaceEnvOpen, setIsWorkspaceEnvOpen] = useState(false);
  const [isMonitorOpen, setIsMonitorOpen] = useState(false);
  const [isUsageOpen, setIsUsageOpen] = useState(false);
  const [isOnboardingDismissed, setIsOnboardingDismissed] = useState(false);

  useEffect(() => {
    initialize();
  }, [initialize]);

  // Global shortcuts. Ctrl+P palette (FR-SEARCH-02); Ctrl+Shift+M monitor;
  // Ctrl+Shift+U usage.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return;
      const key = e.key.toLowerCase();
      if (!e.shiftKey && key === 'p') {
        e.preventDefault();
        setIsPaletteOpen((v) => !v);
      } else if (e.shiftKey && key === 'm') {
        e.preventDefault();
        setIsMonitorOpen((v) => !v);
      } else if (e.shiftKey && key === 'u') {
        e.preventDefault();
        setIsUsageOpen((v) => !v);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // --- Split-pane layout persistence, keyed by workspace -----------------
  const [layoutByWorkspace, setLayoutByWorkspace] = useState<Record<string, number[]>>({});
  const lastSavedLayoutRef = useRef<Record<string, number[]>>({});
  const layoutFetchedRef = useRef<Set<string>>(new Set());

  useEffect(() => {
    if (!activeWorkspaceId || !daemonConnected) return;
    if (layoutFetchedRef.current.has(activeWorkspaceId)) return;
    layoutFetchedRef.current.add(activeWorkspaceId);
    tauriApi
      .getLayout(activeWorkspaceId)
      .then((saved) => {
        const layout = saved as { sizes?: number[] } | null;
        if (layout?.sizes && layout.sizes.length > 0) {
          setLayoutByWorkspace((prev) => ({
            ...prev,
            [activeWorkspaceId]: layout.sizes!,
          }));
        }
      })
      .catch(() => {});
  }, [activeWorkspaceId, daemonConnected]);

  const activeWorkspace = workspaces.find((w) => w.id === activeWorkspaceId);
  const showOnboarding =
    daemonConnected &&
    workspaces.length === 0 &&
    accounts.length === 0 &&
    !isOnboardingDismissed;
  // Same ordering as the sidebar so panes and rows line up.
  const workspaceSessions = sessions
    .filter((s) => s.workspace_id === activeWorkspaceId)
    .sort(
      (a, b) =>
        Number(b.pinned) - Number(a.pinned) || a.created_at.localeCompare(b.created_at),
    );

  const paletteCommands = useMemo<PaletteCommand[]>(
    () => [
      { id: 'new-session', title: 'New session', run: () => setIsNewSessionOpen(true) },
      { id: 'new-workspace', title: 'New workspace', run: () => setIsNewWorkspaceOpen(true) },
      { id: 'accounts', title: 'Manage accounts', run: () => setIsAccountsOpen(true) },
      { id: 'settings', title: 'Open settings', run: () => setIsSettingsOpen(true) },
      { id: 'monitor', title: 'Process monitor', run: () => setIsMonitorOpen(true) },
      { id: 'usage', title: 'Token usage', run: () => setIsUsageOpen(true) },
      { id: 'refresh', title: 'Refresh state from daemon', run: () => void refresh() },
    ],
    [refresh],
  );

  const savedSizes = (activeWorkspaceId && layoutByWorkspace[activeWorkspaceId]) || undefined;
  const defaultLayout: Record<string, number> = {};
  if (savedSizes) {
    workspaceSessions.forEach((s, idx) => {
      defaultLayout[s.id] = savedSizes[idx] ?? 100 / workspaceSessions.length;
    });
  }

  const onLayoutChange = (layout: Record<string, number>) => {
    if (!activeWorkspaceId) return;
    const sizes = workspaceSessions.map((s) => layout[s.id] ?? 100 / workspaceSessions.length);
    setLayoutByWorkspace((prev) => ({ ...prev, [activeWorkspaceId]: sizes }));
    const last = lastSavedLayoutRef.current[activeWorkspaceId];
    const changed =
      !last || last.length !== sizes.length || last.some((v, i) => Math.abs(v - sizes[i]) > 0.01);
    if (changed) {
      lastSavedLayoutRef.current[activeWorkspaceId] = sizes;
      tauriApi.saveLayout(activeWorkspaceId, { sizes }).catch(() => {});
    }
  };

  return (
    <div className="flex flex-col h-screen bg-bg text-fg overflow-hidden">
      <div className="flex flex-1 min-h-0">
        <WorkspaceRail
          onNewWorkspace={() => setIsNewWorkspaceOpen(true)}
          onOpenAccounts={() => setIsAccountsOpen(true)}
          onOpenSettings={() => setIsSettingsOpen(true)}
        />

        {activeWorkspace && (
          <SessionSidebar
            workspace={activeWorkspace}
            onNewSession={() => setIsNewSessionOpen(true)}
            onOpenSnapshots={() => setIsSnapshotsOpen(true)}
            onOpenEnv={() => setIsWorkspaceEnvOpen(true)}
          />
        )}

        <div className="flex-1 flex flex-col min-w-0 bg-bg">
          <div className="h-9 shrink-0 flex items-center gap-2 px-3 border-b border-edge-soft bg-[#101114]">
            <button
              className="p-1 text-dim rounded-md cursor-default"
              title="Back"
              disabled
            >
              <ChevronLeft size={14} />
            </button>
            <button
              className="p-1 text-dim rounded-md cursor-default"
              title="Forward"
              disabled
            >
              <ChevronRight size={14} />
            </button>
            <div className="h-4 w-px bg-edge-soft mx-1" />
            <div className="min-w-0 flex items-center gap-2 text-[12px]">
              <span className="text-fg font-medium truncate">
                {activeWorkspace?.name ?? 'FORGE'}
              </span>
              {activeWorkspace && (
                <span className="text-dim truncate max-w-[48vw]" title={activeWorkspace.root_directory}>
                  {activeWorkspace.root_directory}
                </span>
              )}
            </div>
            <span className="flex-1" />
            <button
              onClick={() => setIsPaletteOpen(true)}
              className="h-6 min-w-0 max-w-[220px] flex items-center gap-2 rounded-md border border-edge bg-[#17191d] px-2.5 text-[11.5px] text-dim hover:text-fg hover:border-dim"
              title="Command palette"
            >
              <Search size={13} className="shrink-0" />
              <span className="truncate">Command</span>
            </button>
          </div>

          {!daemonConnected && (
            <div className="shrink-0 bg-err/10 border-b border-err/25 text-err text-[12px] px-4 py-1.5">
              Daemon unreachable — sessions cannot be controlled. Check that forge-daemon is
              running (`forge doctor`).
            </div>
          )}

          {workspaceSessions.length > 0 ? (
            <Group
              orientation="horizontal"
              className="flex-1 min-h-0"
              defaultLayout={defaultLayout}
              onLayoutChange={onLayoutChange}
            >
              {workspaceSessions.map((session, idx) => (
                <React.Fragment key={session.id}>
                  <Panel id={session.id} minSize={12}>
                    <TerminalPane
                      session={session}
                      state={sessionStates[session.id]}
                      accountLabel={
                        accounts.find((a) => a.id === session.account_id)?.label
                      }
                      onSwitchAccount={() => setAccountSwitchTarget(session.id)}
                    />
                  </Panel>
                  {idx < workspaceSessions.length - 1 && (
                    <Separator className="w-[3px] bg-edge-soft hover:bg-accent data-[separator=active]:bg-accent" />
                  )}
                </React.Fragment>
              ))}
            </Group>
          ) : (
            <div className="flex-1 flex items-center justify-center">
              <div className="text-center max-w-xs">
                {activeWorkspace ? (
                  <>
                    <TerminalSquare size={28} className="mx-auto text-dim mb-3" />
                    <div className="text-[13px] text-mid mb-1.5">No sessions yet</div>
                    <p className="text-[12px] text-dim mb-4 leading-relaxed">
                      Launch Claude Code, Codex, or a custom agent inside{' '}
                      <span className="text-mid">{activeWorkspace.name}</span>.
                    </p>
                    <button onClick={() => setIsNewSessionOpen(true)} className="btn btn-primary">
                      New session
                    </button>
                  </>
                ) : (
                  <>
                    <FolderPlus size={28} className="mx-auto text-dim mb-3" />
                    <div className="text-[13px] text-mid mb-1.5">Welcome to FORGE</div>
                    <p className="text-[12px] text-dim mb-4 leading-relaxed">
                      A workspace is one project — its own directory, sessions, and accounts.
                      Create one to get started.
                    </p>
                    <button
                      onClick={() => setIsNewWorkspaceOpen(true)}
                      className="btn btn-primary"
                    >
                      Create workspace
                    </button>
                  </>
                )}
              </div>
            </div>
          )}
        </div>
      </div>

      <StatusBar />

      {activeWorkspace && (
        <NewSessionModal
          isOpen={isNewSessionOpen}
          onClose={() => setIsNewSessionOpen(false)}
          onCreated={() => void refresh()}
          workspace={activeWorkspace}
          accounts={accounts}
        />
      )}
      <NewWorkspaceModal
        isOpen={isNewWorkspaceOpen}
        onClose={() => setIsNewWorkspaceOpen(false)}
        onCreated={() => void refresh()}
      />
      <AccountListModal isOpen={isAccountsOpen} onClose={() => setIsAccountsOpen(false)} />
      {isSettingsOpen && <SettingsModal onClose={() => setIsSettingsOpen(false)} />}
      {activeWorkspace && isSnapshotsOpen && (
        <SnapshotsModal workspace={activeWorkspace} onClose={() => setIsSnapshotsOpen(false)} />
      )}
      {activeWorkspace && isWorkspaceEnvOpen && (
        <WorkspaceEnvModal workspace={activeWorkspace} onClose={() => setIsWorkspaceEnvOpen(false)} />
      )}
      {isMonitorOpen && <ProcessMonitorPanel onClose={() => setIsMonitorOpen(false)} />}
      {isUsageOpen && <UsagePanel onClose={() => setIsUsageOpen(false)} />}
      <SwitchAccountModal />
      {isPaletteOpen && (
        <CommandPalette onClose={() => setIsPaletteOpen(false)} commands={paletteCommands} />
      )}
      {showOnboarding && (
        <OnboardingWizard onClose={() => setIsOnboardingDismissed(true)} />
      )}
      <ToastContainer />
    </div>
  );
}

export default App;
