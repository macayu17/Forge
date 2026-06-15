import React, { useState } from 'react';
import { tauriApi } from '../../lib/tauri';
import type { AddAccountPayload, ProviderType } from '../../types';
import { pushToast } from '../toastStore';

interface AddAccountFormProps {
  onAdded: () => void;
}

const providerHints: Record<ProviderType, { label: string; placeholder: string }> = {
  ClaudeCode: {
    label: 'Anthropic API key (sk-ant-...)',
    placeholder: 'sk-ant-api03-...',
  },
  Codex: {
    label: 'OpenAI API key (sk-...)',
    placeholder: 'sk-...',
  },
  Custom: {
    label: 'API key',
    placeholder: 'paste your key here',
  },
};

export const AddAccountForm: React.FC<AddAccountFormProps> = ({ onAdded }) => {
  const [label, setLabel] = useState('');
  const [provider, setProvider] = useState<ProviderType>('ClaudeCode');
  const [apiKey, setApiKey] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [revealed, setRevealed] = useState(false);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!label.trim()) {
      setError('Label is required');
      return;
    }
    if (!apiKey.trim()) {
      setError('API key is required');
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      const payload: AddAccountPayload = {
        label: label.trim(),
        provider,
        api_key: apiKey.trim(),
      };
      await tauriApi.addAccount(payload);
      setLabel('');
      setApiKey('');
      pushToast('success', `Account "${payload.label}" added`);
      onAdded();
    } catch (e2) {
      const msg = e2 instanceof Error ? e2.message : String(e2);
      setError(msg);
      pushToast('error', `Failed to add account: ${msg}`);
    } finally {
      setSubmitting(false);
    }
  };

  const hint = providerHints[provider];

  return (
    <form
      onSubmit={handleSubmit}
      className="bg-[#0f0f0f] border border-gray-800 rounded p-3 space-y-2"
    >
      <div className="text-xs uppercase text-gray-500 font-semibold">Add account</div>
      <div className="grid grid-cols-2 gap-2">
        <input
          type="text"
          value={label}
          onChange={(e) => setLabel(e.target.value)}
          placeholder="Account label (e.g. work-anthropic)"
          className="bg-[#141414] border border-gray-800 rounded px-2 py-1.5 text-sm text-gray-200 focus:outline-none focus:ring-1 focus:ring-indigo-500"
        />
        <div className="grid grid-cols-3 gap-1">
          {(['ClaudeCode', 'Codex', 'Custom'] as ProviderType[]).map((p) => (
            <button
              key={p}
              type="button"
              onClick={() => setProvider(p)}
              className={`text-xs px-2 py-1.5 rounded border ${
                provider === p
                  ? 'bg-indigo-500/20 border-indigo-500 text-indigo-200'
                  : 'bg-[#141414] border-gray-800 text-gray-300 hover:border-gray-700'
              }`}
            >
              {p}
            </button>
          ))}
        </div>
      </div>
      <div className="flex space-x-2">
        <input
          type={revealed ? 'text' : 'password'}
          value={apiKey}
          onChange={(e) => setApiKey(e.target.value)}
          placeholder={hint.placeholder}
          autoComplete="off"
          spellCheck={false}
          className="flex-1 bg-[#141414] border border-gray-800 rounded px-2 py-1.5 text-sm text-gray-200 focus:outline-none focus:ring-1 focus:ring-indigo-500 font-mono"
        />
        <button
          type="button"
          onClick={() => setRevealed((r) => !r)}
          className="px-2 py-1.5 text-xs text-gray-400 hover:text-gray-200"
          title={revealed ? 'Hide key' : 'Show key'}
        >
          {revealed ? 'Hide' : 'Show'}
        </button>
      </div>
      <div className="text-[10px] text-gray-500">
        {hint.label} — stored in OS keychain; never logged.
      </div>
      {error && (
        <div className="text-xs text-red-400 bg-red-500/10 border border-red-500/30 rounded px-2 py-1">
          {error}
        </div>
      )}
      <button
        type="submit"
        disabled={submitting}
        className="w-full bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 rounded py-1.5 text-sm text-white font-medium"
      >
        {submitting ? 'Adding...' : 'Add Account'}
      </button>
    </form>
  );
};
