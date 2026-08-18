import React, { useEffect, useRef, useState } from 'react';
import { ExternalLink, CheckCircle2, XCircle, Loader2 } from 'lucide-react';
import { Modal } from '../ui/Modal';
import { tauriApi } from '../../lib/tauri';
import { pushToast } from '../toastStore';
import type { ProviderType } from '../../types';

interface OAuthFlowModalProps {
  isOpen: boolean;
  onClose: () => void;
  onSuccess: () => void;
  provider: ProviderType;
  defaultLabel: string;
}

type Phase =
  | { kind: 'idle' }
  | { kind: 'preparing' }
  | { kind: 'awaiting_browser'; authUrl: string; state: string }
  | { kind: 'completing'; state: string }
  | { kind: 'success' }
  | { kind: 'error'; message: string };

const providerNames: Record<ProviderType, string> = {
  ClaudeCode: 'Claude',
  Codex: 'Codex (OpenAI)',
  Custom: 'Custom',
};

export const OAuthFlowModal: React.FC<OAuthFlowModalProps> = ({
  isOpen,
  onClose,
  onSuccess,
  provider,
  defaultLabel,
}) => {
  // The parent mounts this component fresh for every flow, so the
  // initializers double as the reset path.
  const [label, setLabel] = useState(defaultLabel);
  const [phase, setPhase] = useState<Phase>({ kind: 'idle' });
  // The daemon's in-flight state token, kept in a ref so unmount
  // cleanup can cancel the flow without re-registering effects.
  const flightStateRef = useRef<string | null>(null);

  useEffect(
    () => () => {
      // Best-effort: the daemon also times the flow out on its own.
      if (flightStateRef.current) {
        tauriApi.cancelOauth(flightStateRef.current).catch(() => {});
      }
    },
    [],
  );

  if (!isOpen) return null;

  const handleStart = async () => {
    if (!label.trim()) {
      pushToast('error', 'Enter a label for the new account');
      return;
    }
    setPhase({ kind: 'preparing' });
    try {
      const started = await tauriApi.beginOauth(provider, label.trim());
      flightStateRef.current = started.state;
      setPhase({ kind: 'awaiting_browser', authUrl: started.auth_url, state: started.state });
    } catch (e) {
      setPhase({ kind: 'error', message: e instanceof Error ? e.message : String(e) });
    }
  };

  const handleIHaveSignedIn = async () => {
    if (phase.kind !== 'awaiting_browser') return;
    setPhase({ kind: 'completing', state: phase.state });
    try {
      await tauriApi.completeOauth(phase.state);
      flightStateRef.current = null;
      setPhase({ kind: 'success' });
      pushToast('success', `Signed in to ${providerNames[provider]}`);
      onSuccess();
    } catch (e) {
      setPhase({ kind: 'error', message: e instanceof Error ? e.message : String(e) });
    }
  };

  const handleCancel = async () => {
    if (flightStateRef.current) {
      tauriApi.cancelOauth(flightStateRef.current).catch(() => {});
      flightStateRef.current = null;
    }
    onClose();
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={handleCancel}
      title={`Sign in to ${providerNames[provider]}`}
      width="w-[440px]"
      footer={
        <>
          <button
            onClick={handleCancel}
            disabled={phase.kind === 'completing'}
            className="btn btn-ghost"
          >
            Cancel
          </button>
          {phase.kind === 'idle' && (
            <button onClick={handleStart} className="btn btn-primary">
              Open browser
            </button>
          )}
          {phase.kind === 'awaiting_browser' && (
            <button onClick={handleIHaveSignedIn} className="btn btn-primary">
              I have signed in
            </button>
          )}
          {(phase.kind === 'success' || phase.kind === 'error') && (
            <button onClick={onClose} className="btn btn-outline">
              Close
            </button>
          )}
        </>
      }
    >
      <div className="space-y-3">
        {phase.kind === 'idle' && (
          <>
            <p className="text-[12.5px] text-mid leading-relaxed">
              A browser window will open for sign-in. When you finish, come back and click{' '}
              <span className="font-semibold text-fg">I have signed in</span> — the account is
              stored in your OS keychain.
            </p>
            <div>
              <label className="label">Account label</label>
              <input
                type="text"
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                placeholder="e.g. work-codex"
                className="field"
                autoFocus
              />
            </div>
          </>
        )}

        {(phase.kind === 'preparing' || phase.kind === 'completing') && (
          <div className="text-[12.5px] text-mid flex items-center gap-2 py-2">
            <Loader2 className="animate-spin" size={14} />
            {phase.kind === 'preparing' ? 'Preparing flow…' : 'Finalising…'}
          </div>
        )}

        {phase.kind === 'awaiting_browser' && (
          <>
            <p className="text-[12.5px] text-mid leading-relaxed">
              Your browser should have opened. Sign in, then return here.
            </p>
            <a
              href={phase.authUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1.5 text-[12.5px] text-accent hover:text-fg"
            >
              <ExternalLink size={13} />
              Reopen the sign-in page
            </a>
          </>
        )}

        {phase.kind === 'success' && (
          <div className="text-[12.5px] text-ok flex items-center gap-2 py-2">
            <CheckCircle2 size={14} />
            Account created. You can close this dialog.
          </div>
        )}

        {phase.kind === 'error' && (
          <div className="error-note flex items-start gap-2">
            <XCircle size={14} className="mt-0.5 shrink-0" />
            <div>
              <div className="font-semibold">Sign-in failed</div>
              <div className="text-[11.5px] mt-0.5">{phase.message}</div>
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
};
