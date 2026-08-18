import React, { useEffect, useState } from 'react';
import { Check, ChevronRight, X } from 'lucide-react';
import { tauriApi } from '../../lib/tauri';
import { useStore } from '../../store';
import { AddAccountForm } from '../account/AddAccountForm';
import { pushToast } from '../toastStore';
import type { DetectedCli } from '../../types';

interface OnboardingWizardProps {
  onClose: () => void;
}

const STEPS = ['Detect CLIs', 'Add an account', 'Create a workspace'] as const;

/** First-run wizard: verify agent CLIs on PATH, connect one account,
 *  create the first workspace. Skippable at every step; shown only
 *  while the daemon has no workspaces and no accounts. */
export const OnboardingWizard: React.FC<OnboardingWizardProps> = ({ onClose }) => {
  const { refresh, accounts } = useStore();
  const [step, setStep] = useState(0);
  const [clis, setClis] = useState<DetectedCli[] | null>(null);

  const [wsName, setWsName] = useState('');
  const [wsDir, setWsDir] = useState('');
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    tauriApi
      .detectClis()
      .then(setClis)
      .catch(() => setClis([]));
  }, []);

  const handleCreateWorkspace = async () => {
    if (!wsName.trim() || !wsDir.trim()) {
      setError('Name and directory are both required.');
      return;
    }
    setCreating(true);
    setError(null);
    try {
      await tauriApi.createWorkspace({ name: wsName.trim(), root_directory: wsDir.trim() });
      await refresh();
      pushToast('success', `Workspace "${wsName.trim()}" created — you're all set`);
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setCreating(false);
    }
  };

  const handleBrowse = async () => {
    const picked = await tauriApi.pickDirectory().catch(() => null);
    if (picked) {
      setWsDir(picked);
      if (!wsName.trim()) {
        const base = picked.replace(/[\\/]+$/, '').split(/[\\/]/).pop();
        if (base) setWsName(base);
      }
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60">
      <div className="bg-panel border border-edge rounded-lg shadow-2xl w-[520px] max-w-[90vw] max-h-[85vh] flex flex-col">
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-edge-soft">
          <h2 className="text-sm font-semibold text-fg">Welcome to FORGE</h2>
          <button onClick={onClose} className="p-1 text-dim hover:text-fg" title="Skip setup">
            <X size={16} />
          </button>
        </div>

        <div className="px-5 pt-4 flex items-center gap-1.5">
          {STEPS.map((label, i) => (
            <React.Fragment key={label}>
              <div
                className={`flex items-center gap-1.5 text-[11px] ${
                  i === step ? 'text-accent' : i < step ? 'text-mid' : 'text-dim'
                }`}
              >
                <span
                  className={`w-4 h-4 rounded-full flex items-center justify-center border text-[9px] ${
                    i < step
                      ? 'bg-accent/20 border-accent/40'
                      : i === step
                        ? 'border-accent'
                        : 'border-edge'
                  }`}
                >
                  {i < step ? <Check size={9} /> : i + 1}
                </span>
                {label}
              </div>
              {i < STEPS.length - 1 && <ChevronRight size={12} className="text-dim" />}
            </React.Fragment>
          ))}
        </div>

        <div className="flex-1 overflow-y-auto px-5 py-4">
          {step === 0 && (
            <div className="space-y-3">
              <p className="text-[12.5px] text-mid leading-relaxed">
                FORGE launches and supervises AI coding agent CLIs. Checking what's installed on
                your PATH:
              </p>
              {clis === null ? (
                <div className="text-[12.5px] text-dim py-4 text-center">Detecting…</div>
              ) : (
                <ul className="space-y-1.5">
                  {clis.map((cli) => (
                    <li
                      key={cli.binary}
                      className="flex items-center gap-3 px-3 py-2 bg-raised border border-edge-soft rounded-md"
                    >
                      <span
                        className={`w-2 h-2 rounded-full ${cli.found ? 'bg-ok' : 'bg-dim'}`}
                      />
                      <span className="text-[12.5px] text-fg w-28">{cli.name}</span>
                      <span className="text-[11px] text-dim font-mono truncate flex-1">
                        {cli.found ? cli.path : 'not found'}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
              <p className="text-[11px] text-dim">
                Missing CLIs can be installed later — sessions for them just won't start until
                the binary is on PATH.
              </p>
            </div>
          )}

          {step === 1 && (
            <div className="space-y-3">
              <p className="text-[12.5px] text-mid leading-relaxed">
                Connect the account your agents will run under. Keys go straight to the OS
                keychain.
              </p>
              {accounts.length > 0 ? (
                <div className="px-3 py-2.5 bg-ok/10 border border-ok/25 rounded-md text-[12.5px] text-fg">
                  {accounts.length} account{accounts.length > 1 ? 's' : ''} connected — you can
                  continue.
                </div>
              ) : (
                <AddAccountForm onAdded={() => void refresh()} />
              )}
            </div>
          )}

          {step === 2 && (
            <div className="space-y-3">
              <p className="text-[12.5px] text-mid leading-relaxed">
                A workspace is one project: its own directory, sessions, and layout.
              </p>
              <div>
                <label className="label">Name</label>
                <input
                  value={wsName}
                  onChange={(e) => setWsName(e.target.value)}
                  className="field"
                  placeholder="my-project"
                />
              </div>
              <div>
                <label className="label">Root directory</label>
                <div className="flex gap-2">
                  <input
                    value={wsDir}
                    onChange={(e) => setWsDir(e.target.value)}
                    className="field font-mono flex-1"
                    placeholder="C:\dev\my-project"
                  />
                  <button type="button" onClick={() => void handleBrowse()} className="btn btn-outline">
                    Browse
                  </button>
                </div>
              </div>
              {error && <div className="error-note">{error}</div>}
            </div>
          )}
        </div>

        <div className="px-5 py-3.5 border-t border-edge-soft flex items-center justify-between">
          <button onClick={onClose} className="btn btn-ghost">
            Skip setup
          </button>
          <div className="flex gap-2">
            {step > 0 && (
              <button onClick={() => setStep(step - 1)} className="btn btn-ghost">
                Back
              </button>
            )}
            {step < STEPS.length - 1 ? (
              <button onClick={() => setStep(step + 1)} className="btn btn-primary">
                Continue
              </button>
            ) : (
              <button
                onClick={() => void handleCreateWorkspace()}
                disabled={creating}
                className="btn btn-primary"
              >
                {creating ? 'Creating…' : 'Finish'}
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
