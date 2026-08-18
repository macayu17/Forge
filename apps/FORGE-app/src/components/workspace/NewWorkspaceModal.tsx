import React, { useState } from 'react';
import { Modal } from '../ui/Modal';
import { tauriApi } from '../../lib/tauri';
import type { CreateWorkspacePayload } from '../../types';

interface NewWorkspaceModalProps {
  isOpen: boolean;
  onClose: () => void;
  onCreated: (workspaceId: string) => void;
}

export const NewWorkspaceModal: React.FC<NewWorkspaceModalProps> = ({
  isOpen,
  onClose,
  onCreated,
}) => {
  const [name, setName] = useState('');
  const [rootDirectory, setRootDirectory] = useState('');
  const [icon, setIcon] = useState('📁');
  const [description, setDescription] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleClose = () => {
    setName('');
    setRootDirectory('');
    setIcon('📁');
    setDescription('');
    setError(null);
    onClose();
  };

  const handleBrowse = async () => {
    try {
      const picked = await tauriApi.pickDirectory(rootDirectory || undefined);
      if (picked) setRootDirectory(picked);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim()) {
      setError('Name is required');
      return;
    }
    if (!rootDirectory.trim()) {
      setError('Root directory is required');
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      const payload: CreateWorkspacePayload = {
        name: name.trim(),
        root_directory: rootDirectory.trim(),
        icon: icon.trim() || '📁',
        description: description.trim() || undefined,
      };
      const ws = await tauriApi.createWorkspace(payload);
      onCreated(ws.id);
      handleClose();
    } catch (e2) {
      setError(e2 instanceof Error ? e2.message : String(e2));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={handleClose}
      title="New workspace"
      footer={
        <>
          <button type="button" onClick={handleClose} className="btn btn-ghost">
            Cancel
          </button>
          <button
            type="submit"
            form="new-workspace-form"
            disabled={submitting}
            className="btn btn-primary"
          >
            {submitting ? 'Creating…' : 'Create workspace'}
          </button>
        </>
      }
    >
      <form id="new-workspace-form" onSubmit={handleSubmit} className="space-y-3.5">
        <div className="flex gap-2">
          <div className="w-16">
            <label className="label">Icon</label>
            <input
              type="text"
              value={icon}
              onChange={(e) => setIcon(e.target.value)}
              className="field text-center"
              maxLength={2}
            />
          </div>
          <div className="flex-1">
            <label className="label">Name</label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              className="field"
              placeholder="my-project"
              autoFocus
            />
          </div>
        </div>

        <div>
          <label className="label">Root directory</label>
          <div className="flex gap-2">
            <input
              type="text"
              value={rootDirectory}
              onChange={(e) => setRootDirectory(e.target.value)}
              className="field font-mono flex-1"
              placeholder="C:\dev\my-project"
            />
            <button type="button" onClick={handleBrowse} className="btn btn-outline">
              Browse
            </button>
          </div>
        </div>

        <div>
          <label className="label">Description (optional)</label>
          <textarea
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            className="field resize-none"
            rows={2}
          />
        </div>

        {error && <div className="error-note">{error}</div>}
      </form>
    </Modal>
  );
};
