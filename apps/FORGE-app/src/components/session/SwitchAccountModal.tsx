import React, { useState } from 'react';
import { Modal } from '../ui/Modal';
import { tauriApi } from '../../lib/tauri';
import { pushToast } from '../toastStore';
import { useStore } from '../../store';

/** Lists the accounts matching the target session's provider and
 *  restarts the session with the chosen one. Opened from the session
 *  header or the rate-limit toast (store.accountSwitchTarget). */
export const SwitchAccountModal: React.FC = () => {
  const { accountSwitchTarget, setAccountSwitchTarget, sessions, accounts, refresh } =
    useStore();
  const [switching, setSwitching] = useState<string | null>(null);

  const session = sessions.find((s) => s.id === accountSwitchTarget);
  const close = () => setAccountSwitchTarget(null);

  if (!session) return null;

  const candidates = accounts.filter((a) => a.provider === session.provider);

  const handleSwitch = async (accountId: string, label: string) => {
    setSwitching(accountId);
    try {
      await tauriApi.switchAccount(session.id, accountId);
      pushToast('success', `"${session.name}" restarted on ${label}`);
      await refresh();
      close();
    } catch (e) {
      pushToast('error', e instanceof Error ? e.message : String(e));
    } finally {
      setSwitching(null);
    }
  };

  return (
    <Modal isOpen onClose={close} title={`Switch account · ${session.name}`} width="w-[420px]">
      {candidates.length === 0 ? (
        <div className="text-[12.5px] text-dim py-4 text-center">
          No {session.provider} accounts available. Add one from the Accounts panel first.
        </div>
      ) : (
        <div className="space-y-1.5">
          <p className="text-[12px] text-dim mb-2">
            The session restarts with the selected account. Scrollback is preserved.
          </p>
          {candidates.map((a) => {
            const isCurrent = a.id === session.account_id;
            return (
              <button
                key={a.id}
                disabled={isCurrent || switching !== null}
                onClick={() => handleSwitch(a.id, a.label)}
                className="choice w-full flex items-center justify-between disabled:opacity-60"
                data-active={isCurrent}
              >
                <span className="flex flex-col items-start">
                  <span className="text-fg">{a.label}</span>
                  <span className="font-mono text-[11px] text-dim">{a.masked_key}</span>
                </span>
                <span className="text-[11px] text-dim">
                  {isCurrent ? 'current' : switching === a.id ? 'switching…' : ''}
                </span>
              </button>
            );
          })}
        </div>
      )}
    </Modal>
  );
};
