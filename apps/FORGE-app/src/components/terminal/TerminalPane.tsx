import React, { useEffect, useRef, useState } from 'react';
import { Terminal } from 'xterm';
import { FitAddon } from 'xterm-addon-fit';
import 'xterm/css/xterm.css';
import { GitBranch, Play, Square, RefreshCw, UserRoundCog } from 'lucide-react';
import { tauriApi } from '../../lib/tauri';
import type { SessionConfig, SessionState, SessionStatus } from '../../types';

interface TerminalPaneProps {
  session: SessionConfig;
  state: SessionState | undefined;
  accountLabel?: string;
  onSwitchAccount: () => void;
}

const statusDot: Record<SessionStatus, string> = {
  Running: 'bg-ok',
  Idle: 'bg-warn',
  Waiting: 'bg-warn',
  RateLimited: 'bg-limit',
  Error: 'bg-err',
  Stopped: 'bg-dim',
  Suspended: 'bg-dim',
};

export const TerminalPane: React.FC<TerminalPaneProps> = React.memo(
  ({ session, state, accountLabel, onSwitchAccount }) => {
    const containerRef = useRef<HTMLDivElement>(null);
    const term = useRef<Terminal | null>(null);
    const fitAddon = useRef<FitAddon | null>(null);
    const ptyId = state?.pty_id;
    // The xterm instance outlives pty restarts; route input to the
    // *current* pty, not the one captured when the terminal mounted.
    const ptyIdRef = useRef<string | undefined>(ptyId);
    ptyIdRef.current = ptyId;

    useEffect(() => {
      if (!containerRef.current) return;

      const terminal = new Terminal({
        theme: {
          background: '#070a0f',
          foreground: '#f1f1ef',
          cursor: '#d8ff64',
          selectionBackground: 'rgba(216,255,100,0.22)',
          black: '#070a0f',
          brightBlack: '#686b72',
          green: '#34d399',
          yellow: '#fbbf24',
          red: '#f87171',
        },
        fontFamily: '"JetBrains Mono", "Cascadia Mono", Consolas, monospace',
        fontSize: 13,
        cursorBlink: true,
        scrollback: 10000,
      });
      const fit = new FitAddon();
      terminal.loadAddon(fit);
      terminal.open(containerRef.current);
      fit.fit();
      term.current = terminal;
      fitAddon.current = fit;

      const dataListener = terminal.onData((data: string) => {
        const current = ptyIdRef.current;
        if (current) {
          tauriApi.ptyWrite(current, new TextEncoder().encode(data));
        }
      });

      // Refit on any container size change (pane drag, window resize)
      // and propagate the new grid size to the pty.
      const observer = new ResizeObserver(() => {
        fit.fit();
        const current = ptyIdRef.current;
        if (current) {
          tauriApi.ptyResize(current, terminal.cols, terminal.rows).catch(() => {});
        }
      });
      observer.observe(containerRef.current);

      return () => {
        observer.disconnect();
        dataListener.dispose();
        terminal.dispose();
        term.current = null;
      };
    }, []);

    // (Re)attach output when the pty changes: reset the screen, replay
    // scrollback, size the pty to the current grid.
    useEffect(() => {
      const terminal = term.current;
      if (!ptyId || !terminal) return;

      terminal.reset();
      tauriApi
        .ptyGetScrollback(ptyId)
        .then((data) => {
          if (data.length > 0) terminal.write(data);
        })
        .catch(() => {});
      tauriApi.ptyResize(ptyId, terminal.cols, terminal.rows).catch(() => {});

      const onPtyOutput = (e: Event) => {
        const detail = (e as CustomEvent).detail as { ptyId: string; data: Uint8Array };
        if (detail.ptyId === ptyId) terminal.write(detail.data);
      };
      window.addEventListener('pty-output', onPtyOutput);
      return () => window.removeEventListener('pty-output', onPtyOutput);
    }, [ptyId]);

    const status: SessionStatus = state?.status ?? 'Stopped';
    const running = status === 'Running' || status === 'Idle' || status === 'Waiting';

    const [branch, setBranch] = useState<string | null>(null);
    useEffect(() => {
      let cancelled = false;
      tauriApi
        .gitBranch(session.working_directory)
        .then((b) => {
          if (!cancelled) setBranch(b);
        })
        .catch(() => {});
      return () => {
        cancelled = true;
      };
    }, [session.working_directory, ptyId]);

    return (
      <div className="w-full h-full bg-bg flex flex-col min-w-0">
        <div className="h-8 shrink-0 flex items-center gap-2 px-3 border-b border-edge-soft bg-[#0d1015] text-[12px]">
          <span className={`w-2 h-2 rounded-full shrink-0 ${statusDot[status]}`} />
          <span className="font-medium text-fg truncate">{session.name}</span>
          <span className="text-dim truncate text-[11.5px]">
            {session.provider}
            {accountLabel ? ` · ${accountLabel}` : ''}
          </span>
          {branch && (
            <span
              className="flex items-center gap-1 text-dim text-[11px] shrink-0"
              title={`Git branch: ${branch}`}
            >
              <GitBranch size={11} />
              {branch}
            </span>
          )}
          {status === 'RateLimited' && (
            <span className="text-limit text-[11px] font-medium">rate-limited</span>
          )}
          <span className="flex-1" />
          <button
            onClick={onSwitchAccount}
            className="p-1 text-dim hover:text-fg"
            title="Switch account"
          >
            <UserRoundCog size={13} />
          </button>
          {running ? (
            <button
              onClick={() => tauriApi.stopSession(session.id)}
              className="p-1 text-dim hover:text-err"
              title="Stop"
            >
              <Square size={13} />
            </button>
          ) : (
            <button
              onClick={() => tauriApi.startSession(session.id)}
              className="p-1 text-dim hover:text-ok"
              title="Start"
            >
              <Play size={13} />
            </button>
          )}
          <button
            onClick={() => tauriApi.restartSession(session.id)}
            className="p-1 text-dim hover:text-fg"
            title="Restart"
          >
            <RefreshCw size={13} />
          </button>
        </div>
        <div className="relative flex-1 min-h-0 bg-bg">
          <div ref={containerRef} className="absolute inset-0 pl-2 pt-1" />
          {!ptyId && (
            <div className="absolute inset-0 flex items-center justify-center pointer-events-none">
              <div className="text-center pointer-events-auto rounded-lg border border-edge-soft bg-panel/70 px-5 py-4 shadow-2xl">
                <div className="text-mid text-[12.5px] mb-2">Session is stopped</div>
                <button
                  onClick={() => tauriApi.startSession(session.id)}
                  className="btn btn-outline text-[12.5px]"
                >
                  <Play size={13} /> Start session
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    );
  },
);

TerminalPane.displayName = 'TerminalPane';
