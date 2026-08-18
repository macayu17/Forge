import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Search, Folder, TerminalSquare, Command } from 'lucide-react';
import { useStore } from '../store';
import { tauriApi } from '../lib/tauri';

export interface PaletteCommand {
  id: string;
  title: string;
  run: () => void;
}

interface CommandPaletteProps {
  onClose: () => void;
  commands: PaletteCommand[];
}

interface Item {
  key: string;
  kind: 'workspace' | 'session' | 'command';
  title: string;
  subtitle?: string;
  run: () => void;
}

/** Case-insensitive subsequence match; returns a score (lower is
 *  better) or null when the query doesn't match. */
function fuzzyScore(query: string, target: string): number | null {
  const q = query.toLowerCase();
  const t = target.toLowerCase();
  if (q.length === 0) return t.length;
  let qi = 0;
  let score = 0;
  let lastHit = -1;
  for (let ti = 0; ti < t.length && qi < q.length; ti++) {
    if (t[ti] === q[qi]) {
      score += lastHit >= 0 ? ti - lastHit - 1 : ti;
      lastHit = ti;
      qi++;
    }
  }
  return qi === q.length ? score : null;
}

const kindIcon = {
  workspace: <Folder size={14} className="text-accent" />,
  session: <TerminalSquare size={14} className="text-ok" />,
  command: <Command size={14} className="text-mid" />,
};

/** Mounted fresh each time the palette opens; initial state is the
 *  reset state. */
export const CommandPalette: React.FC<CommandPaletteProps> = ({ onClose, commands }) => {
  const { workspaces, sessions, setActiveWorkspace } = useStore();
  const [query, setQuery] = useState('');
  const [rawSelected, setSelected] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const items = useMemo<Item[]>(() => {
    const all: Item[] = [
      ...workspaces.map((w) => ({
        key: `ws-${w.id}`,
        kind: 'workspace' as const,
        title: w.name,
        subtitle: w.root_directory,
        run: () => setActiveWorkspace(w.id),
      })),
      ...sessions.map((s) => ({
        key: `ss-${s.id}`,
        kind: 'session' as const,
        title: s.name,
        subtitle: workspaces.find((w) => w.id === s.workspace_id)?.name,
        run: () => {
          setActiveWorkspace(s.workspace_id);
          tauriApi.startSession(s.id).catch(() => {});
        },
      })),
      ...commands.map((c) => ({
        key: `cmd-${c.id}`,
        kind: 'command' as const,
        title: c.title,
        run: c.run,
      })),
    ];
    const scored = all
      .map((item) => ({ item, score: fuzzyScore(query, item.title) }))
      .filter((x): x is { item: Item; score: number } => x.score !== null)
      .sort((a, b) => a.score - b.score);
    return scored.slice(0, 12).map((x) => x.item);
  }, [query, workspaces, sessions, commands, setActiveWorkspace]);

  // Clamp instead of resetting in an effect: the list shrinks as the
  // user types and the highlight must stay in range.
  const selected = Math.min(rawSelected, Math.max(items.length - 1, 0));

  const runItem = (item: Item | undefined) => {
    if (!item) return;
    onClose();
    item.run();
  };

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center pt-[14vh] bg-black/55" onMouseDown={onClose}>
      <div
        className="w-[560px] max-w-[90vw] bg-[#121315] border border-edge rounded-lg shadow-2xl overflow-hidden"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2.5 px-3 py-2.5 border-b border-edge-soft">
          <Search size={15} className="text-dim shrink-0" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') onClose();
              else if (e.key === 'ArrowDown') {
                e.preventDefault();
                setSelected((s) => Math.min(s + 1, items.length - 1));
              } else if (e.key === 'ArrowUp') {
                e.preventDefault();
                setSelected((s) => Math.max(s - 1, 0));
              } else if (e.key === 'Enter') {
                runItem(items[selected]);
              }
            }}
            placeholder="Find workspace, session, or command"
            className="flex-1 bg-transparent text-[13px] text-fg placeholder:text-dim focus:outline-none"
          />
          <kbd className="text-[10px] text-dim border border-edge rounded px-1.5 py-0.5">esc</kbd>
        </div>
        <div className="max-h-[320px] overflow-y-auto py-1.5">
          {items.length === 0 ? (
            <div className="px-4 py-6 text-center text-[12.5px] text-dim">No matches</div>
          ) : (
            items.map((item, idx) => (
              <button
                key={item.key}
                onClick={() => runItem(item)}
                onMouseEnter={() => setSelected(idx)}
                className={`w-full flex items-center gap-3 px-3 py-2 text-left ${
                  idx === selected ? 'bg-[#202124]' : ''
                }`}
              >
                {kindIcon[item.kind]}
                <span className="text-[13px] text-fg truncate">{item.title}</span>
                {item.subtitle && (
                  <span className="text-[11.5px] text-dim truncate ml-auto">{item.subtitle}</span>
                )}
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
