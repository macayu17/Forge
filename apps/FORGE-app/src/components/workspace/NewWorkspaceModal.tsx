import React, { useState } from 'react';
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
  const [color, setColor] = useState('#6366f1');
  const [description, setDescription] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (!isOpen) return null;

  const handleBrowse = async () => {
    try {
      const picked = await tauriApi.pickDirectory(rootDirectory || undefined);
      if (picked) setRootDirectory(picked);
    } catch (e) {
      setError(`Could not open directory picker: ${e instanceof Error ? e.message : String(e)}`);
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
        color: color.trim() || '#6366f1',
        description: description.trim() || undefined,
      };
      const ws = await tauriApi.createWorkspace(payload);
      onCreated(ws.id);
      handleClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  };

  const handleClose = () => {
    setName('');
    setRootDirectory('');
    setIcon('📁');
    setColor('#6366f1');
    setDescription('');
    setError(null);
    onClose();
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
      onClick={handleClose}
    >
      <div
        className="bg-[#1a1a1a] border border-gray-800 rounded-lg shadow-2xl w-[480px] max-w-[90vw] p-6 space-y-4"
        onClick={(e) => e.stopPropagation()}
      >
        <h2 className="text-lg font-semibold text-gray-100">New Workspace</h2>
        <form onSubmit={handleSubmit} className="space-y-3">
          <div>
            <label className="block text-xs uppercase text-gray-500 font-semibold mb-1">
              Name
            </label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              className="w-full bg-[#0f0f0f] border border-gray-800 rounded px-3 py-2 text-gray-200 focus:outline-none focus:ring-2 focus:ring-indigo-500"
              placeholder="my-project"
              autoFocus
            />
          </div>

          <div>
            <label className="block text-xs uppercase text-gray-500 font-semibold mb-1">
              Root directory
            </label>
            <div className="flex space-x-2">
              <input
                type="text"
                value={rootDirectory}
                onChange={(e) => setRootDirectory(e.target.value)}
                className="flex-1 bg-[#0f0f0f] border border-gray-800 rounded px-3 py-2 text-gray-200 focus:outline-none focus:ring-2 focus:ring-indigo-500"
                placeholder="C:\Users\me\projects\my-project"
              />
              <button
                type="button"
                onClick={handleBrowse}
                className="px-3 py-2 bg-gray-800 hover:bg-gray-700 rounded text-sm text-gray-200"
              >
                Browse
              </button>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-xs uppercase text-gray-500 font-semibold mb-1">
                Icon
              </label>
              <input
                type="text"
                value={icon}
                onChange={(e) => setIcon(e.target.value)}
                className="w-full bg-[#0f0f0f] border border-gray-800 rounded px-3 py-2 text-gray-200 focus:outline-none focus:ring-2 focus:ring-indigo-500"
                maxLength={2}
              />
            </div>
            <div>
              <label className="block text-xs uppercase text-gray-500 font-semibold mb-1">
                Color
              </label>
              <input
                type="color"
                value={color}
                onChange={(e) => setColor(e.target.value)}
                className="w-full h-[38px] bg-[#0f0f0f] border border-gray-800 rounded px-1"
              />
            </div>
          </div>

          <div>
            <label className="block text-xs uppercase text-gray-500 font-semibold mb-1">
              Description (optional)
            </label>
            <textarea
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              className="w-full bg-[#0f0f0f] border border-gray-800 rounded px-3 py-2 text-gray-200 focus:outline-none focus:ring-2 focus:ring-indigo-500 resize-none"
              rows={2}
            />
          </div>

          {error && (
            <div className="text-sm text-red-400 bg-red-500/10 border border-red-500/30 rounded px-3 py-2">
              {error}
            </div>
          )}

          <div className="flex justify-end space-x-2 pt-2">
            <button
              type="button"
              onClick={handleClose}
              className="px-4 py-2 text-gray-300 hover:text-gray-100"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="px-4 py-2 bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 rounded text-white font-medium"
            >
              {submitting ? 'Creating...' : 'Create Workspace'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
