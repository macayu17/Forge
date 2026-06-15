import React, { useEffect, useRef } from 'react';
import { Terminal } from 'xterm';
import { FitAddon } from 'xterm-addon-fit';
import 'xterm/css/xterm.css';
import { tauriApi } from '../../lib/tauri';

interface TerminalPaneProps {
  ptyId: string | undefined;
  sessionId: string;
}

export const TerminalPane: React.FC<TerminalPaneProps> = React.memo(({ ptyId, sessionId }) => {
  const terminalRef = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const fitAddon = useRef<FitAddon | null>(null);

  useEffect(() => {
    if (!terminalRef.current) return;

    term.current = new Terminal({
      theme: {
        background: '#1e1e1e',
        foreground: '#d4d4d4',
      },
      fontFamily: 'Consolas, "Courier New", monospace',
      fontSize: 14,
    });
    fitAddon.current = new FitAddon();
    term.current.loadAddon(fitAddon.current);
    term.current.open(terminalRef.current);
    fitAddon.current.fit();

    const handleResize = () => {
      fitAddon.current?.fit();
    };
    window.addEventListener('resize', handleResize);

    const dataListener = term.current.onData((data: string) => {
      if (ptyId) {
        const encoder = new TextEncoder();
        tauriApi.ptyWrite(ptyId, encoder.encode(data));
      }
    });

    return () => {
      window.removeEventListener('resize', handleResize);
      dataListener.dispose();
      term.current?.dispose();
    };
  }, []);

  // Handle incoming data
  useEffect(() => {
    if (!ptyId) return;

    const onPtyOutput = (e: CustomEvent) => {
      if (e.detail.ptyId === ptyId && term.current) {
        term.current.write(e.detail.data);
      }
    };

    window.addEventListener('pty-output', onPtyOutput as EventListener);

    // Load scrollback
    tauriApi.ptyGetScrollback(ptyId).then(data => {
      if (term.current && data.length > 0) {
        term.current.write(data);
      }
    }).catch(console.error);

    return () => {
      window.removeEventListener('pty-output', onPtyOutput as EventListener);
    };
  }, [ptyId]);

  return (
    <div className="w-full h-full bg-[#1e1e1e] p-2 overflow-hidden flex flex-col">
      <div className="h-6 flex items-center justify-between border-b border-gray-700 pb-1 mb-1 text-xs text-gray-400 font-mono">
        <span>Session ID: {sessionId.slice(0, 8)}</span>
        <span>PTY: {ptyId ? ptyId.slice(0, 8) : 'Not attached'}</span>
      </div>
      <div ref={terminalRef} className="flex-1 w-full h-full" />
    </div>
  );
});

TerminalPane.displayName = 'TerminalPane';
