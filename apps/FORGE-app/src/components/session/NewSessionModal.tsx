import React, { useMemo, useState } from 'react';
import { tauriApi } from '../../lib/tauri';
import type {
  CreateSessionPayload,
  ProviderType,
  SessionConfig,
  WorkspaceConfig,
} from '../../types';

interface NewSessionModalProps {
  isOpen: boolean;
  onClose: () => void;
  onCreated: (sessionId: string) => void;
  workspace: WorkspaceConfig;
  accounts: { id: string; label: string; provider: ProviderType }[];
}

const providerDefaults: Record<ProviderType, string> = {
  ClaudeCode: 'claude',
  Codex: 'codex',
  Custom: '',
};

export const NewSessionModal: React.FC<NewSessionModalProps> = ({
  isOpen,
  onClose,
  onCreated,
  workspace,
  accounts,
}) => {
  const [name, setName] = useState('');
  const [provider, setProvider] = useState<ProviderType>('ClaudeCode');
  const [accountId, setAccountId] = useState<string>('');
  const [command, setCommand] = useState(providerDefaults.ClaudeCode);
  const [workingDirectory, setWorkingDirectory] = useState(workspace.root_directory);
  const [pinned, setPinned] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const filteredAccounts = useMemo(
    () => accounts.filter((a) => a.provider === provider),
    [accounts, provider],
  );

  if (!isOpen) return null;

  const handleProviderChange = (next: ProviderType) => {
    setProvider(next);
    setCommand(providerDefaults[next]);
    setAccountId('');
  };

  const handleBrowse = async () => {
    try {
      const picked = await tauriApi.pickDirectory(workingDirectory || undefined);
      if (picked) setWorkingDirectory(picked);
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
    setSubmitting(true);
    setError(null);
    try {
      const payload: CreateSessionPayload = {
        workspace_id: workspace.id,
        name: name.trim(),
        provider,
        account_id: accountId || undefined,
        command: command.trim() || undefined,
        working_directory: workingDirectory.trim() || undefined,
        pinned,
      };
      const created: SessionConfig = await tauriApi.createSession(payload);
      onCreated(created.id);
      handleClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  };

  const handleClose = () => {
    setName('');
    setProvider('ClaudeCode');
    setAccountId('');
    setCommand(providerDefaults.ClaudeCode);
    setWorkingDirectory(workspace.root_directory);
    setPinned(false);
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
        <h2 className="text-lg font-semibold text-gray-100">New Session</h2>
        <div className="text-xs text-gray-500">
          In workspace: <span className="text-gray-300">{workspace.name}</span>
        </div>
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
              placeholder="claude-explore"
              autoFocus
            />
          </div>

          <div>
            <label className="block text-xs uppercase text-gray-500 font-semibold mb-1">
              Provider
            </label>
            <div className="grid grid-cols-3 gap-2">
              {(['ClaudeCode', 'Codex', 'Custom'] as ProviderType[]).map((p) => (
                <button
                  type="button"
                  key={p}
                  onClick={() => handleProviderChange(p)}
                  className={`px-3 py-2 rounded text-sm border ${
                    provider === p
                      ? 'bg-indigo-500/20 border-indigo-500 text-indigo-200'
                      : 'bg-[#0f0f0f] border-gray-800 text-gray-300 hover:border-gray-700'
                  }`}
                >
                  {p}
                </button>
              ))}
            </div>
          </div>

          <div>
            <label className="block text-xs uppercase text-gray-500 font-semibold mb-1">
              Account (optional)
            </label>
            <select
              value={accountId}
              onChange={(e) => setAccountId(e.target.value)}
              className="w-full bg-[#0f0f0f] border border-gray-800 rounded px-3 py-2 text-gray-200 focus:outline-none focus:ring-2 focus:ring-indigo-500"
            >
              <option value="">-- None --</option>
              {filteredAccounts.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.label}
                </option>
              ))}
            </select>
            {filteredAccounts.length === 0 && (
              <div className="text-xs text-gray-500 mt-1">
                No accounts for this provider yet. Add one in the Accounts panel.
              </div>
            )}
          </div>

          <div>
            <label className="block text-xs uppercase text-gray-500 font-semibold mb-1">
              Command
            </label>
            <input
              type="text"
              value={command}
              onChange={(e) => setCommand(e.target.value)}
              className="w-full bg-[#0f0f0f] border border-gray-800 rounded px-3 py-2 text-gray-200 focus:outline-none focus:ring-2 focus:ring-indigo-500"
              placeholder={providerDefaults[provider]}
            />
          </div>

          <div>
            <label className="block text-xs uppercase text-gray-500 font-semibold mb-1">
              Working directory
            </label>
            <div className="flex space-x-2">
              <input
                type="text"
                value={workingDirectory}
                onChange={(e) => setWorkingDirectory(e.target.value)}
                className="flex-1 bg-[#0f0f0f] border border-gray-800 rounded px-3 py-2 text-gray-200 focus:outline-none focus:ring-2 focus:ring-indigo-500"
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

          <label className="flex items-center space-x-2 text-sm text-gray-300">
            <input
              type="checkbox"
              checked={pinned}
              onChange={(e) => setPinned(e.target.checked)}
              className="rounded"
            />
            <span>Pin to top of session list</span>
          </label>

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
              {submitting ? 'Creating...' : 'Create Session'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
