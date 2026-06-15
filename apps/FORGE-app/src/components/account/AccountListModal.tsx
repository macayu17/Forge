import React, { useMemo, useState } from 'react';
import { useStore } from '../../store';
import { tauriApi } from '../../lib/tauri';
import { AddAccountForm } from './AddAccountForm';
import { pushToast } from '../toastStore';
import { X, Trash2 } from 'lucide-react';
import type { AccountSummary, ProviderType } from '../../types';

interface AccountListModalProps {
  isOpen: boolean;
  onClose: () => void;
}

const providerOrder: ProviderType[] = ['ClaudeCode', 'Codex', 'Custom'];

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
    for (const a of accounts) {
      if (out[a.provider]) out[a.provider].push(a);
      else out.Custom.push(a);
    }
    return out;
  }, [accounts]);

  if (!isOpen) return null;

  const handleDelete = async (acc: AccountSummary) => {
    setDeleting(acc.id);
    try {
      await tauriApi.deleteAccount(acc.id);
      pushToast('success', `Deleted account "${acc.label}"`);
      await refresh();
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      pushToast('error', `Failed to delete: ${msg}`);
    } finally {
      setDeleting(null);
      setConfirmDelete(null);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
      onClick={onClose}
    >
      <div
        className="bg-[#1a1a1a] border border-gray-800 rounded-lg shadow-2xl w-[560px] max-w-[90vw] max-h-[80vh] flex flex-col"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between px-6 py-4 border-b border-gray-800">
          <h2 className="text-lg font-semibold text-gray-100">Accounts</h2>
          <button
            onClick={onClose}
            className="p-1 text-gray-400 hover:text-gray-200"
            title="Close"
          >
            <X size={18} />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto px-6 py-4 space-y-4">
          {accounts.length === 0 ? (
            <div className="text-sm text-gray-500 text-center py-6">
              No accounts yet. Add one below.
            </div>
          ) : (
            providerOrder.map((provider) => {
              const list = grouped[provider];
              if (list.length === 0) return null;
              return (
                <div key={provider}>
                  <div className="text-xs uppercase text-gray-500 font-semibold mb-2">
                    {provider}{' '}
                    <span className="text-gray-600">({list.length})</span>
                  </div>
                  <div className="space-y-1">
                    {list.map((acc) => (
                      <div
                        key={acc.id}
                        className="flex items-center justify-between bg-[#0f0f0f] border border-gray-800 rounded px-3 py-2"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="text-sm text-gray-200 truncate">
                            {acc.label}
                          </div>
                          <div className="text-xs text-gray-500 font-mono truncate">
                            {acc.masked_key}
                          </div>
                        </div>
                        {confirmDelete?.id === acc.id ? (
                          <div className="flex items-center space-x-1">
                            <button
                              onClick={() => handleDelete(acc)}
                              disabled={deleting === acc.id}
                              className="px-2 py-1 text-xs bg-red-600 hover:bg-red-500 disabled:opacity-50 rounded text-white"
                            >
                              {deleting === acc.id ? '...' : 'Confirm'}
                            </button>
                            <button
                              onClick={() => setConfirmDelete(null)}
                              className="px-2 py-1 text-xs text-gray-400 hover:text-gray-200"
                            >
                              Cancel
                            </button>
                          </div>
                        ) : (
                          <button
                            onClick={() => setConfirmDelete(acc)}
                            disabled={deleting !== null}
                            className="p-1.5 text-gray-500 hover:text-red-400 disabled:opacity-30"
                            title="Delete account"
                          >
                            <Trash2 size={14} />
                          </button>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              );
            })
          )}
        </div>

        <div className="px-6 py-4 border-t border-gray-800">
          <AddAccountForm onAdded={refresh} />
        </div>
      </div>
    </div>
  );
};
