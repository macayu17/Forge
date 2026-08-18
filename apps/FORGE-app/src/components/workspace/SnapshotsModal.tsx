import React, { useCallback, useEffect, useState } from 'react';
import { Camera, RotateCcw, Trash2 } from 'lucide-react';
import { Modal } from '../ui/Modal';
import { tauriApi } from '../../lib/tauri';
import { pushToast } from '../toastStore';
import type { WorkspaceConfig, WorkspaceSnapshot } from '../../types';

interface SnapshotsModalProps {
  workspace: WorkspaceConfig;
  onClose: () => void;
}

/** Create / restore / delete workspace snapshots (PRD FR-SNAP). Git
 *  workspaces get a real stash-backed artifact; non-git roots record
 *  metadata only and cannot be restored. */
export const SnapshotsModal: React.FC<SnapshotsModalProps> = ({ workspace, onClose }) => {
  const [snapshots, setSnapshots] = useState<WorkspaceSnapshot[]>([]);
  const [loading, setLoading] = useState(true);
  const [name, setName] = useState('');
  const [notes, setNotes] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmRestore, setConfirmRestore] = useState<WorkspaceSnapshot | null>(null);

  const load = useCallback(async () => {
    try {
      const list = await tauriApi.listSnapshots(workspace.id);
      list.sort((a, b) => b.created_at.localeCompare(a.created_at));
      setSnapshots(list);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [workspace.id]);

  useEffect(() => {
    tauriApi
      .listSnapshots(workspace.id)
      .then((list) => {
        list.sort((a, b) => b.created_at.localeCompare(a.created_at));
        setSnapshots(list);
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoading(false));
  }, [workspace.id]);

  const handleCreate = async () => {
    if (!name.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await tauriApi.createSnapshot({
        workspace_id: workspace.id,
        name: name.trim(),
        notes: notes.trim(),
        snapshot_type: 'GitStash',
      });
      setName('');
      setNotes('');
      pushToast('success', 'Snapshot created');
      await load();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleRestore = async (snapshot: WorkspaceSnapshot) => {
    setBusy(true);
    setError(null);
    try {
      await tauriApi.restoreSnapshot(snapshot.id);
      pushToast('success', `Restored "${snapshot.name}"`);
      setConfirmRestore(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setConfirmRestore(null);
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (snapshot: WorkspaceSnapshot) => {
    setBusy(true);
    setError(null);
    try {
      await tauriApi.deleteSnapshot(snapshot.id);
      await load();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal isOpen onClose={onClose} title={`Snapshots — ${workspace.name}`} width="w-[560px]">
      <div className="space-y-4">
        {error && <div className="error-note">{error}</div>}

        <div className="flex gap-2">
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && void handleCreate()}
            placeholder="Snapshot name"
            className="field flex-1"
          />
          <input
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && void handleCreate()}
            placeholder="Notes (optional)"
            className="field flex-1"
          />
          <button
            onClick={() => void handleCreate()}
            disabled={busy || !name.trim()}
            className="btn btn-primary shrink-0"
          >
            <Camera size={14} className="mr-1.5" />
            Capture
          </button>
        </div>

        {loading ? (
          <div className="text-[12.5px] text-dim text-center py-6">Loading…</div>
        ) : snapshots.length === 0 ? (
          <div className="text-[12.5px] text-dim text-center py-6">
            No snapshots yet. Capturing stores the current working-tree state (via git stash)
            without touching your files.
          </div>
        ) : (
          <ul className="space-y-1.5">
            {snapshots.map((snap) => (
              <li
                key={snap.id}
                className="flex items-center gap-3 px-3 py-2 bg-raised border border-edge-soft rounded-md"
              >
                <div className="flex-1 min-w-0">
                  <div className="text-[12.5px] text-fg truncate">{snap.name}</div>
                  <div className="text-[11px] text-dim truncate">
                    {new Date(snap.created_at).toLocaleString()}
                    {snap.notes && ` — ${snap.notes}`}
                    {!snap.snapshot_path && ' · metadata only (not a git repo)'}
                  </div>
                </div>
                {snap.snapshot_path && (
                  <button
                    onClick={() => setConfirmRestore(snap)}
                    disabled={busy}
                    className="p-1.5 text-dim hover:text-accent"
                    title="Restore this snapshot"
                  >
                    <RotateCcw size={14} />
                  </button>
                )}
                <button
                  onClick={() => void handleDelete(snap)}
                  disabled={busy}
                  className="p-1.5 text-dim hover:text-err"
                  title="Delete snapshot"
                >
                  <Trash2 size={14} />
                </button>
              </li>
            ))}
          </ul>
        )}

        {confirmRestore && (
          <div className="px-3 py-2.5 bg-warn/10 border border-warn/25 rounded-md space-y-2">
            <p className="text-[12.5px] text-fg">
              Restore <span className="font-medium">{confirmRestore.name}</span>? Uncommitted
              changes in {workspace.root_directory} will be overwritten.
            </p>
            <div className="flex justify-end gap-2">
              <button onClick={() => setConfirmRestore(null)} className="btn btn-ghost">
                Cancel
              </button>
              <button
                onClick={() => void handleRestore(confirmRestore)}
                disabled={busy}
                className="btn btn-primary"
              >
                Restore
              </button>
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
};
