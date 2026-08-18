import React, { useEffect, useState } from 'react';
import { Plus, Trash2 } from 'lucide-react';
import { Modal } from '../ui/Modal';
import { tauriApi } from '../../lib/tauri';
import { pushToast } from '../toastStore';
import type { WorkspaceConfig } from '../../types';

interface WorkspaceEnvModalProps {
  workspace: WorkspaceConfig;
  onClose: () => void;
}

interface EnvRow {
  key: string;
  value: string;
}

/** Per-workspace environment variables, injected into every session's
 *  PTY at start. Stored encrypted in the OS keychain (PRD §15.7) —
 *  never in SQLite — so values are write-mostly and shown in plain
 *  text only inside this editor. */
export const WorkspaceEnvModal: React.FC<WorkspaceEnvModalProps> = ({ workspace, onClose }) => {
  const [rows, setRows] = useState<EnvRow[]>([]);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    tauriApi
      .getWorkspaceEnv(workspace.id)
      .then((env) => {
        setRows(
          Object.entries(env)
            .sort(([a], [b]) => a.localeCompare(b))
            .map(([key, value]) => ({ key, value })),
        );
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoading(false));
  }, [workspace.id]);

  const setRow = (idx: number, patch: Partial<EnvRow>) => {
    setRows((prev) => prev.map((r, i) => (i === idx ? { ...r, ...patch } : r)));
  };

  const handleSave = async () => {
    const env: Record<string, string> = {};
    for (const { key, value } of rows) {
      const k = key.trim();
      if (!k) continue;
      if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(k)) {
        setError(`"${k}" is not a valid environment variable name.`);
        return;
      }
      if (k in env) {
        setError(`Duplicate variable "${k}".`);
        return;
      }
      env[k] = value;
    }
    setSaving(true);
    setError(null);
    try {
      await tauriApi.setWorkspaceEnv(workspace.id, env);
      pushToast('success', 'Environment variables saved');
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      isOpen
      onClose={onClose}
      title={`Environment — ${workspace.name}`}
      width="w-[560px]"
      footer={
        <>
          <button onClick={onClose} disabled={saving} className="btn btn-ghost">
            Cancel
          </button>
          <button onClick={handleSave} disabled={loading || saving} className="btn btn-primary">
            {saving ? 'Saving…' : 'Save'}
          </button>
        </>
      }
    >
      {loading ? (
        <div className="text-[12.5px] text-dim text-center py-6">Loading…</div>
      ) : (
        <div className="space-y-3">
          {error && <div className="error-note">{error}</div>}

          <p className="text-[11px] text-dim">
            Applied to new sessions in this workspace. Values are stored encrypted in the OS
            keychain, never in the database. Provider credentials always win over a variable of
            the same name.
          </p>

          {rows.length === 0 && (
            <div className="text-[12.5px] text-dim text-center py-4">No variables set.</div>
          )}

          {rows.map((row, idx) => (
            <div key={idx} className="flex gap-2">
              <input
                value={row.key}
                onChange={(e) => setRow(idx, { key: e.target.value })}
                placeholder="NAME"
                spellCheck={false}
                className="field w-[180px] font-mono"
              />
              <input
                value={row.value}
                onChange={(e) => setRow(idx, { value: e.target.value })}
                placeholder="value"
                spellCheck={false}
                className="field flex-1 font-mono"
              />
              <button
                onClick={() => setRows((prev) => prev.filter((_, i) => i !== idx))}
                className="p-1.5 text-dim hover:text-err shrink-0"
                title="Remove variable"
              >
                <Trash2 size={14} />
              </button>
            </div>
          ))}

          <button
            onClick={() => setRows((prev) => [...prev, { key: '', value: '' }])}
            className="btn btn-ghost"
          >
            <Plus size={14} className="mr-1.5" />
            Add variable
          </button>
        </div>
      )}
    </Modal>
  );
};
