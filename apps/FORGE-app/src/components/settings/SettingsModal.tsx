import React, { useEffect, useState } from 'react';
import { Modal } from '../ui/Modal';
import { tauriApi } from '../../lib/tauri';
import { pushToast } from '../toastStore';
import { useStore } from '../../store';

interface SettingsModalProps {
  onClose: () => void;
}

type Theme = 'dark' | 'light' | 'system';
type LogLevel = 'error' | 'warn' | 'info' | 'debug' | 'trace';
type DefaultProvider = 'ClaudeCode' | 'Codex' | 'Custom';

interface KnownSettings {
  theme: Theme;
  default_provider: DefaultProvider;
  default_account_id: string | null;
  log_level: LogLevel;
  scrollback_lines: number;
  confirm_session_stop: boolean;
  auto_update: 'off' | 'on';
  auto_switch_accounts: 'off' | 'on';
  token_price_per_million: number;
}

const DEFAULTS: KnownSettings = {
  theme: 'dark',
  default_provider: 'ClaudeCode',
  default_account_id: null,
  log_level: 'info',
  scrollback_lines: 5000,
  confirm_session_stop: true,
  auto_update: 'off',
  auto_switch_accounts: 'off',
  token_price_per_million: 0,
};

function parseSettings(raw: Record<string, unknown>): {
  known: KnownSettings;
  extra: Record<string, unknown>;
} {
  const known: KnownSettings = { ...DEFAULTS };
  const extra: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(raw ?? {})) {
    switch (k) {
      case 'theme':
        if (v === 'dark' || v === 'light' || v === 'system') known.theme = v;
        break;
      case 'default_provider':
        if (v === 'ClaudeCode' || v === 'Codex' || v === 'Custom') known.default_provider = v;
        break;
      case 'default_account_id':
        known.default_account_id = typeof v === 'string' && v ? v : null;
        break;
      case 'log_level':
        if (v === 'error' || v === 'warn' || v === 'info' || v === 'debug' || v === 'trace')
          known.log_level = v;
        break;
      case 'scrollback_lines':
        if (typeof v === 'number' && Number.isFinite(v) && v > 0)
          known.scrollback_lines = Math.floor(v);
        break;
      case 'confirm_session_stop':
        if (typeof v === 'boolean') known.confirm_session_stop = v;
        break;
      case 'auto_update':
        if (v === 'off' || v === 'on') known.auto_update = v;
        break;
      case 'auto_switch_accounts':
        if (v === 'off' || v === 'on') known.auto_switch_accounts = v;
        break;
      case 'token_price_per_million':
        if (typeof v === 'number' && Number.isFinite(v) && v >= 0)
          known.token_price_per_million = v;
        break;
      case 'telemetry':
        // Always forced back to 'off' on save; never editable.
        break;
      default:
        extra[k] = v;
    }
  }
  return { known, extra };
}

const Row: React.FC<{ label: string; children: React.ReactNode }> = ({ label, children }) => (
  <label className="flex items-center justify-between gap-4 text-[12.5px] text-fg">
    <span>{label}</span>
    {children}
  </label>
);

/** Mounted fresh each time the settings dialog opens, so state
 *  initializers double as the reset path. */
export const SettingsModal: React.FC<SettingsModalProps> = ({ onClose }) => {
  const { accounts } = useStore();
  const [known, setKnown] = useState<KnownSettings>(DEFAULTS);
  const [extra, setExtra] = useState<Record<string, unknown>>({});
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [updateStatus, setUpdateStatus] = useState<string | null>(null);
  const [updateVersion, setUpdateVersion] = useState<string | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);

  const handleCheckUpdates = async () => {
    setCheckingUpdate(true);
    setUpdateStatus(null);
    setUpdateVersion(null);
    try {
      const version = await tauriApi.checkForUpdates();
      if (version) {
        setUpdateVersion(version);
        setUpdateStatus(`Version ${version} is available.`);
      } else {
        setUpdateStatus('You are on the latest version.');
      }
    } catch (e) {
      setUpdateStatus(`Update check failed: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleInstallUpdate = async () => {
    setCheckingUpdate(true);
    setUpdateStatus('Downloading and installing…');
    try {
      await tauriApi.installUpdate();
      setUpdateStatus('Update installed — restart FORGE to apply.');
      setUpdateVersion(null);
    } catch (e) {
      setUpdateStatus(`Install failed: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setCheckingUpdate(false);
    }
  };

  useEffect(() => {
    tauriApi
      .getSettings()
      .then((raw) => {
        const parsed = parseSettings(raw);
        setKnown(parsed.known);
        setExtra(parsed.extra);
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoading(false));
  }, []);

  const handleSave = async () => {
    setSaving(true);
    setError(null);
    try {
      await tauriApi.updateSettings({
        ...extra,
        ...known,
        // FORGE never phones home (agents.md §9.6); force off so an
        // out-of-band edit cannot enable it.
        telemetry: 'off',
      });
      pushToast('success', 'Settings saved');
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      isOpen
      onClose={onClose}
      title="Settings"
      width="w-[520px]"
      footer={
        <>
          <button onClick={onClose} disabled={saving} className="btn btn-ghost">
            Cancel
          </button>
          <button onClick={handleSave} disabled={loading || saving} className="btn btn-primary">
            {saving ? 'Saving…' : 'Save'}
          </button>
        </>
      }
    >
      {loading ? (
        <div className="text-[12.5px] text-dim text-center py-6">Loading…</div>
      ) : (
        <div className="space-y-5">
          {error && <div className="error-note">{error}</div>}

          <section className="space-y-2.5">
            <h3 className="label">Appearance</h3>
            <Row label="Theme">
              <select
                value={known.theme}
                onChange={(e) => setKnown({ ...known, theme: e.target.value as Theme })}
                className="field w-40"
              >
                <option value="dark">Dark</option>
                <option value="light">Light</option>
                <option value="system">Follow system</option>
              </select>
            </Row>
          </section>

          <section className="space-y-2.5">
            <h3 className="label">Defaults</h3>
            <Row label="Provider for new sessions">
              <select
                value={known.default_provider}
                onChange={(e) =>
                  setKnown({ ...known, default_provider: e.target.value as DefaultProvider })
                }
                className="field w-40"
              >
                <option value="ClaudeCode">Claude Code</option>
                <option value="Codex">Codex</option>
                <option value="Custom">Custom</option>
              </select>
            </Row>
            <Row label="Default account">
              <select
                value={known.default_account_id ?? ''}
                onChange={(e) =>
                  setKnown({ ...known, default_account_id: e.target.value || null })
                }
                className="field w-40"
              >
                <option value="">None</option>
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.label}
                  </option>
                ))}
              </select>
            </Row>
          </section>

          <section className="space-y-2.5">
            <h3 className="label">Accounts</h3>
            <Row label="Auto-switch account on rate limit">
              <input
                type="checkbox"
                checked={known.auto_switch_accounts === 'on'}
                onChange={(e) =>
                  setKnown({ ...known, auto_switch_accounts: e.target.checked ? 'on' : 'off' })
                }
              />
            </Row>
            <p className="text-[11px] text-dim">
              When a session hits a rate limit, FORGE restarts it on the next fallback account
              for the same provider automatically.
            </p>
          </section>

          <section className="space-y-2.5">
            <h3 className="label">Usage</h3>
            <Row label="Price per 1M tokens (USD, 0 = hide cost)">
              <input
                type="number"
                min={0}
                step={0.5}
                value={known.token_price_per_million}
                onChange={(e) =>
                  setKnown({
                    ...known,
                    token_price_per_million: Math.max(0, parseFloat(e.target.value) || 0),
                  })
                }
                className="field w-28 text-right"
              />
            </Row>
            <p className="text-[11px] text-dim">
              Used by the usage panel (Ctrl+Shift+U) to estimate spend from token counts.
            </p>
          </section>

          <section className="space-y-2.5">
            <h3 className="label">Sessions</h3>
            <Row label="Confirm before stopping a session">
              <input
                type="checkbox"
                checked={known.confirm_session_stop}
                onChange={(e) => setKnown({ ...known, confirm_session_stop: e.target.checked })}
              />
            </Row>
            <Row label="Scrollback line cap">
              <input
                type="number"
                min={100}
                max={100000}
                step={100}
                value={known.scrollback_lines}
                onChange={(e) =>
                  setKnown({
                    ...known,
                    scrollback_lines: Math.max(100, parseInt(e.target.value, 10) || 5000),
                  })
                }
                className="field w-28 text-right"
              />
            </Row>
          </section>

          <section className="space-y-2.5">
            <h3 className="label">Diagnostics</h3>
            <Row label="Log level">
              <select
                value={known.log_level}
                onChange={(e) => setKnown({ ...known, log_level: e.target.value as LogLevel })}
                className="field w-40"
              >
                <option value="error">Error</option>
                <option value="warn">Warn</option>
                <option value="info">Info</option>
                <option value="debug">Debug</option>
                <option value="trace">Trace</option>
              </select>
            </Row>
            <p className="text-[11px] text-dim">Telemetry is permanently off — FORGE never phones home.</p>
          </section>

          <section className="space-y-2.5">
            <h3 className="label">Updates</h3>
            <div className="flex items-center gap-2">
              <button
                onClick={handleCheckUpdates}
                disabled={checkingUpdate}
                className="btn btn-ghost"
              >
                {checkingUpdate ? 'Checking…' : 'Check for updates'}
              </button>
              {updateVersion && (
                <button
                  onClick={handleInstallUpdate}
                  disabled={checkingUpdate}
                  className="btn btn-primary"
                >
                  Install {updateVersion}
                </button>
              )}
            </div>
            {updateStatus && <p className="text-[11px] text-dim">{updateStatus}</p>}
          </section>
        </div>
      )}
    </Modal>
  );
};
