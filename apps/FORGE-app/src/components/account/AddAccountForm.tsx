import React, { useState } from 'react';
import { tauriApi } from '../../lib/tauri';
import { OAuthFlowModal } from './OAuthFlowModal';
import { pushToast } from '../toastStore';
import type { ProviderType } from '../../types';

interface AddAccountFormProps {
  onAdded: () => void;
}

/** Auth methods each provider supports. Adding a provider here is the
 *  only place that needs to know its auth surface. */
const providerOptions: ReadonlyArray<{
  id: ProviderType;
  label: string;
  methods: ReadonlyArray<{ id: 'api_key' | 'oauth'; label: string; hint: string }>;
}> = [
  {
    id: 'ClaudeCode',
    label: 'Claude Code',
    methods: [
      {
        id: 'api_key',
        label: 'Anthropic API key',
        hint: 'sk-ant-… — stored in the OS keychain, never logged.',
      },
    ],
  },
  {
    id: 'Codex',
    label: 'Codex',
    methods: [
      {
        id: 'oauth',
        label: 'Sign in with OpenAI',
        hint: 'Opens your browser. Easiest with a ChatGPT account.',
      },
      {
        id: 'api_key',
        label: 'OpenAI API key',
        hint: 'sk-… — stored in the OS keychain, never logged.',
      },
    ],
  },
  {
    id: 'Custom',
    label: 'Custom',
    methods: [
      {
        id: 'api_key',
        label: 'API key',
        hint: 'Stored in the OS keychain, never logged.',
      },
    ],
  },
];

type AuthMethod = 'api_key' | 'oauth';

export const AddAccountForm: React.FC<AddAccountFormProps> = ({ onAdded }) => {
  const [provider, setProvider] = useState<ProviderType | null>(null);
  const [method, setMethod] = useState<AuthMethod | null>(null);
  const [label, setLabel] = useState('');
  const [apiKey, setApiKey] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [revealed, setRevealed] = useState(false);
  const [oauthOpen, setOauthOpen] = useState(false);

  const currentProvider = provider ? providerOptions.find((p) => p.id === provider) : null;
  const currentMethod =
    method && currentProvider ? currentProvider.methods.find((m) => m.id === method) : null;

  const reset = () => {
    setLabel('');
    setApiKey('');
    setError(null);
    setRevealed(false);
  };

  const handlePickProvider = (p: ProviderType) => {
    setProvider(p);
    const opts = providerOptions.find((x) => x.id === p);
    setMethod(opts?.methods[0]?.id ?? null);
    reset();
  };

  const handleApiKeySubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!provider) return setError('Pick a provider first');
    if (!label.trim()) return setError('Label is required');
    if (!apiKey.trim()) return setError('API key is required');
    setSubmitting(true);
    setError(null);
    try {
      await tauriApi.addAccount({ label: label.trim(), provider, api_key: apiKey.trim() });
      pushToast('success', `Account "${label.trim()}" added`);
      reset();
      onAdded();
    } catch (e2) {
      setError(e2 instanceof Error ? e2.message : String(e2));
    } finally {
      setSubmitting(false);
    }
  };

  const handleStartOauth = () => {
    if (!provider) return setError('Pick a provider first');
    if (!label.trim()) return setError('Label is required');
    setError(null);
    setOauthOpen(true);
  };

  return (
    <div className="space-y-3">
      <div className="label">Add account</div>

      <div className="grid grid-cols-3 gap-1.5">
        {providerOptions.map((p) => (
          <button
            key={p.id}
            type="button"
            onClick={() => handlePickProvider(p.id)}
            className="choice text-center text-[12px]"
            data-active={provider === p.id}
          >
            {p.label}
          </button>
        ))}
      </div>

      {currentProvider && currentProvider.methods.length > 1 && (
        <div className="grid grid-cols-1 gap-1.5">
          {currentProvider.methods.map((m) => (
            <button
              key={m.id}
              type="button"
              onClick={() => {
                setMethod(m.id);
                reset();
              }}
              className="choice text-[12px]"
              data-active={method === m.id}
              title={m.hint}
            >
              {m.label}
            </button>
          ))}
        </div>
      )}

      {currentProvider && currentMethod && (
        <form onSubmit={handleApiKeySubmit} className="space-y-2">
          <input
            type="text"
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            placeholder="Label (e.g. work-anthropic)"
            className="field"
          />
          {method === 'api_key' && (
            <div className="flex gap-2">
              <input
                type={revealed ? 'text' : 'password'}
                value={apiKey}
                onChange={(e) => setApiKey(e.target.value)}
                placeholder="Paste your key"
                autoComplete="off"
                spellCheck={false}
                className="field font-mono flex-1"
              />
              <button
                type="button"
                onClick={() => setRevealed((r) => !r)}
                className="btn btn-ghost text-[12px]"
              >
                {revealed ? 'Hide' : 'Show'}
              </button>
            </div>
          )}
          <div className="text-[11px] text-dim">{currentMethod.hint}</div>
          {error && <div className="error-note">{error}</div>}
          {method === 'api_key' ? (
            <button type="submit" disabled={submitting} className="btn btn-primary w-full">
              {submitting ? 'Adding…' : 'Add account'}
            </button>
          ) : (
            <button
              type="button"
              onClick={handleStartOauth}
              disabled={!label.trim()}
              className="btn btn-primary w-full"
            >
              Sign in with browser
            </button>
          )}
        </form>
      )}

      {provider && oauthOpen && (
        <OAuthFlowModal
          isOpen={oauthOpen}
          onClose={() => setOauthOpen(false)}
          onSuccess={() => {
            setOauthOpen(false);
            reset();
            onAdded();
          }}
          provider={provider}
          defaultLabel={label.trim() || 'oauth-account'}
        />
      )}
    </div>
  );
};
