import React, { useMemo, useState } from 'react';
import { Modal } from '../ui/Modal';
import { tauriApi } from '../../lib/tauri';
import type {
  CreateSessionPayload,
  ProviderType,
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

const providerLabels: Record<ProviderType, string> = {
  ClaudeCode: 'Claude Code',
  Codex: 'Codex',
  Custom: 'Custom',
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
  const [accountId, setAccountId] = useState('');
  const [command, setCommand] = useState(providerDefaults.ClaudeCode);
  const [workingDirectory, setWorkingDirectory] = useState(workspace.root_directory);
  const [worktreeBranch, setWorktreeBranch] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const filteredAccounts = useMemo(
    () => accounts.filter((a) => a.provider === provider),
    [accounts, provider],
  );

  const handleClose = () => {
    setName('');
    setProvider('ClaudeCode');
    setAccountId('');
    setCommand(providerDefaults.ClaudeCode);
    setWorkingDirectory(workspace.root_directory);
    setWorktreeBranch('');
    setError(null);
    onClose();
  };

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
      setError(e instanceof Error ? e.message : String(e));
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
        git_worktree: worktreeBranch.trim() || undefined,
      };
      const created = await tauriApi.createSession(payload);
      onCreated(created.id);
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
      title={`New session · ${workspace.name}`}
      footer={
        <>
          <button type="button" onClick={handleClose} className="btn btn-ghost">
            Cancel
          </button>
          <button
            type="submit"
            form="new-session-form"
            disabled={submitting}
            className="btn btn-primary"
          >
            {submitting ? 'Creating…' : 'Create session'}
          </button>
        </>
      }
    >
      <form id="new-session-form" onSubmit={handleSubmit} className="space-y-3.5">
        <div>
          <label className="label">Name</label>
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            className="field"
            placeholder="api-refactor"
            autoFocus
          />
        </div>

        <div>
          <label className="label">Provider</label>
          <div className="grid grid-cols-3 gap-2">
            {(Object.keys(providerLabels) as ProviderType[]).map((p) => (
              <button
                type="button"
                key={p}
                onClick={() => handleProviderChange(p)}
                className="choice text-center"
                data-active={provider === p}
              >
                {providerLabels[p]}
              </button>
            ))}
          </div>
        </div>

        <div>
          <label className="label">Account</label>
          <select
            value={accountId}
            onChange={(e) => setAccountId(e.target.value)}
            className="field"
          >
            <option value="">None (use ambient credentials)</option>
            {filteredAccounts.map((a) => (
              <option key={a.id} value={a.id}>
                {a.label}
              </option>
            ))}
          </select>
          {filteredAccounts.length === 0 && (
            <div className="text-[11.5px] text-dim mt-1">
              No {providerLabels[provider]} accounts yet — add one in the Accounts panel.
            </div>
          )}
        </div>

        <div>
          <label className="label">Command</label>
          <input
            type="text"
            value={command}
            onChange={(e) => setCommand(e.target.value)}
            className="field font-mono"
            placeholder={providerDefaults[provider] || 'my-agent'}
          />
        </div>

        <div>
          <label className="label">Working directory</label>
          <div className="flex gap-2">
            <input
              type="text"
              value={workingDirectory}
              onChange={(e) => setWorkingDirectory(e.target.value)}
              className="field font-mono flex-1"
            />
            <button type="button" onClick={handleBrowse} className="btn btn-outline">
              Browse
            </button>
          </div>
        </div>

        <div>
          <label className="label">Git worktree branch (optional)</label>
          <input
            type="text"
            value={worktreeBranch}
            onChange={(e) => setWorktreeBranch(e.target.value)}
            className="field font-mono"
            placeholder="feature/api-refactor"
          />
          <div className="text-[11.5px] text-dim mt-1">
            Runs the session in an isolated git worktree on this branch. Leave empty to use
            the working directory as-is.
          </div>
        </div>

        {error && <div className="error-note">{error}</div>}
      </form>
    </Modal>
  );
};
