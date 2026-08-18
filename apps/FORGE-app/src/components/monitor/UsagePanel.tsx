import React, { useEffect, useState } from 'react';
import { Modal } from '../ui/Modal';
import { useStore } from '../../store';
import { tauriApi } from '../../lib/tauri';

interface UsagePanelProps {
  onClose: () => void;
}

function formatCount(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

/** Token usage accumulated from TokenUsageUpdated events, with an
 *  optional cost estimate from the user-configured price per 1M tokens.
 *  Counts reset when the daemon restarts — they are session-lifetime. */
export const UsagePanel: React.FC<UsagePanelProps> = ({ onClose }) => {
  const { sessions, tokenUsage } = useStore();
  const [pricePerMillion, setPricePerMillion] = useState(0);

  useEffect(() => {
    tauriApi
      .getSettings()
      .then((raw) => {
        const v = raw?.token_price_per_million;
        if (typeof v === 'number' && Number.isFinite(v) && v > 0) setPricePerMillion(v);
      })
      .catch(() => {});
  }, []);

  const rows = Object.entries(tokenUsage)
    .map(([sessionId, labels]) => {
      const total = Object.values(labels).reduce((sum, n) => sum + n, 0);
      return {
        sessionId,
        name: sessions.find((s) => s.id === sessionId)?.name ?? sessionId.slice(0, 8),
        labels,
        total,
      };
    })
    .sort((a, b) => b.total - a.total);

  const grandTotal = rows.reduce((sum, r) => sum + r.total, 0);

  return (
    <Modal isOpen onClose={onClose} title="Token usage" width="w-[560px]">
      {rows.length === 0 ? (
        <div className="text-[12.5px] text-dim text-center py-8">
          No token usage reported yet. Counts appear as agent CLIs emit usage lines in their
          output.
        </div>
      ) : (
        <div className="space-y-4">
          <div className="flex items-baseline justify-between">
            <span className="text-[12.5px] text-mid">Total this daemon session</span>
            <span className="text-fg text-sm tabular-nums">
              {formatCount(grandTotal)} tokens
              {pricePerMillion > 0 && (
                <span className="text-dim">
                  {' '}
                  · ~${((grandTotal / 1_000_000) * pricePerMillion).toFixed(2)}
                </span>
              )}
            </span>
          </div>

          <table className="w-full text-[12.5px]">
            <thead>
              <tr className="text-left text-dim border-b border-edge-soft">
                <th className="py-1.5 pr-3 font-medium">Session</th>
                <th className="py-1.5 pr-3 font-medium">Breakdown</th>
                <th className="py-1.5 font-medium text-right">Tokens</th>
                {pricePerMillion > 0 && (
                  <th className="py-1.5 pl-3 font-medium text-right">Est. cost</th>
                )}
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={row.sessionId} className="border-b border-edge-soft/50 align-top">
                  <td className="py-2 pr-3 text-fg truncate max-w-[160px]">{row.name}</td>
                  <td className="py-2 pr-3 text-mid">
                    {Object.entries(row.labels).map(([label, count]) => (
                      <div key={label} className="tabular-nums">
                        {label}: {formatCount(count)}
                      </div>
                    ))}
                  </td>
                  <td className="py-2 text-right text-fg tabular-nums">
                    {formatCount(row.total)}
                  </td>
                  {pricePerMillion > 0 && (
                    <td className="py-2 pl-3 text-right text-fg tabular-nums">
                      ${((row.total / 1_000_000) * pricePerMillion).toFixed(2)}
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>

          <p className="text-[11px] text-dim">
            Set a price per 1M tokens in Settings to see cost estimates. Counts are parsed from
            CLI output and reset when the daemon restarts.
          </p>
        </div>
      )}
    </Modal>
  );
};
