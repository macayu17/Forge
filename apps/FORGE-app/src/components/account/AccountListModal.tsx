import React, { useMemo, useState } from 'react';
import { Trash2 } from 'lucide-react';
import { Modal } from '../ui/Modal';
import { useStore } from '../../store';
import { tauriApi } from '../../lib/tauri';
import { AddAccountForm } from './AddAccountForm';
import { pushToast } from '../toastStore';
import type { AccountSummary, ProviderType } from '../../types';

interface AccountListModalProps {
  isOpen: boolean;
  onClose: () => void;
}

const providerOrder: ProviderType[] = ['ClaudeCode', 'Codex', 'Custom'];
const providerLabels: Record<ProviderType, string> = {
  ClaudeCode: 'Claude Code',
  Codex: 'Codex',
  Custom: 'Custom',
};

export const AccountListModal: React.FC<AccountListModalProps> = ({ isOpen, onClose }) => {
  const { accounts, refresh } = useStore();
  const [deleting, setDeleting] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<AccountSummary | null>(null);

  const grouped = useMemo(() => {
    const out: Record<ProviderType, AccountSummary[]> = {
      ClaudeCode: [],
      Codex: [],
      Custom: [],
    };
    for (const a of accounts) (out[a.provider] ?? out.Custom).push(a);
    return out;
  }, [accounts]);

  const handleDelete = async (acc: AccountSummary) => {
    setDeleting(acc.id);
    try {
      await tauriApi.deleteAccount(acc.id);
      pushToast('success', `Deleted account "${acc.label}"`);
      await refresh();
    } catch (e) {
      pushToast('error', e instanceof Error ? e.message : String(e));
    } finally {
      setDeleting(null);
      setConfirmDelete(null);
    }
  };

  return (
    <Modal isOpen={isOpen} onClose={onClose} title="Accounts" width="w-[520px]">
      <div className="space-y-4">
        {accounts.length === 0 ? (
          <div className="text-[12.5px] text-dim text-center py-4">
            No accounts yet. Add one below — keys go straight to the OS keychain.
          </div>
        ) : (
          providerOrder.map((provider) => {
            const list = grouped[provider];
            if (list.length === 0) return null;
            return (
              <div key={provider}>
                <h3 className="label">{providerLabels[provider]}</h3>
                <div className="space-y-1.5">
                  {list.map((acc) => (
                    <div
                      key={acc.id}
                      className="flex items-center justify-between bg-bg border border-edge rounded-md px-3 py-2"
                    >
                      <div className="min-w-0">
                        <div className="text-[12.5px] text-fg truncate">{acc.label}</div>
                        <div className="text-[11px] text-dim font-mono">{acc.masked_key}</div>
                      </div>
                      <div className="flex items-center gap-2 shrink-0">
                        {confirmDelete?.id === acc.id ? (
                          <>
                            <button
                              onClick={() => handleDelete(acc)}
                              disabled={deleting === acc.id}
                              className="text-[11.5px] font-semibold text-err hover:text-fg disabled:opacity-50"
                            >
                              {deleting === acc.id ? 'Deleting…' : 'Confirm'}
                            </button>
                            <button
                              onClick={() => setConfirmDelete(null)}
                              className="text-[11.5px] text-dim hover:text-fg"
                            >
                              Cancel
                            </button>
                          </>
                        ) : (
                          <button
                            onClick={() => setConfirmDelete(acc)}
                            className="p-1 text-dim hover:text-err"
                            title="Delete account"
                          >
                            <Trash2 size={13} />
                          </button>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            );
          })
        )}

        <div className="border-t border-edge-soft pt-4">
          <AddAccountForm onAdded={refresh} />
        </div>
      </div>
    </Modal>
  );
};
