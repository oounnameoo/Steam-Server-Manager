import { AlertTriangle, RotateCcw, ShieldCheck, X } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { api, ApiError } from '../api/client';
import type { GameServer, ResetWorldResponse } from '../api/types';

export function supportsWorldReset(templateId: string): boolean {
  return ['project_zomboid', 'ark_se', 'palworld', 'valheim'].includes(templateId);
}

export function ResetWorldModal({
  server,
  onClose,
  onResetComplete,
}: {
  server: GameServer;
  onClose: () => void;
  onResetComplete: (res: ResetWorldResponse) => void;
}) {
  const isPz = server.template_id === 'project_zomboid';
  const supportsKeepPlayers = ['project_zomboid', 'ark_se', 'palworld'].includes(server.template_id);

  const [backupBeforeReset, setBackupBeforeReset] = useState(true);
  const [keepAccounts, setKeepAccounts] = useState(true);
  const [keepPlayers, setKeepPlayers] = useState(false);
  const [bumpResetId, setBumpResetId] = useState(true);
  const [restartAfter, setRestartAfter] = useState(true);
  const [confirmText, setConfirmText] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  function toggleKeepPlayers(checked: boolean) {
    setKeepPlayers(checked);
    if (isPz) {
      setBumpResetId(!checked);
    }
  }

  async function onSubmit(e: FormEvent) {
    e.preventDefault();
    if (confirmText.trim().toUpperCase() !== 'RESET') return;
    setBusy(true);
    setError(null);
    try {
      const res = await api.resetWorld(server.id, {
        keep_players: supportsKeepPlayers ? keepPlayers : false,
        keep_accounts: isPz ? keepAccounts : true,
        backup_before_reset: backupBeforeReset,
        bump_reset_id: isPz ? bumpResetId : false,
        restart_after: restartAfter,
      });
      onResetComplete(res);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to reset world');
      setBusy(false);
    }
  }

  const confirmed = confirmText.trim().toUpperCase() === 'RESET';

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 overflow-y-auto"
      role="dialog"
      aria-modal="true"
      aria-labelledby="reset-world-title"
    >
      <div
        className="ssm-card w-full max-w-lg overflow-hidden shadow-2xl"
        style={{ backgroundColor: 'var(--surface)' }}
      >
        <div
          className="flex items-center justify-between gap-3 px-5 py-4 border-b"
          style={{ borderColor: 'var(--border)', backgroundColor: 'var(--surface)' }}
        >
          <div className="flex items-center gap-2.5">
            <div
              className="h-8 w-8 rounded-lg flex items-center justify-center shrink-0"
              style={{ backgroundColor: 'rgba(239,68,68,0.14)', color: 'var(--danger)' }}
            >
              <RotateCcw className="h-4 w-4" />
            </div>
            <div>
              <h3 id="reset-world-title" className="font-semibold text-base leading-tight">
                Reset World — {server.name}
              </h3>
              <p className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
                Generate a fresh map without recreating the server
              </p>
            </div>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={onClose}
            className="ssm-btn-secondary p-1.5"
            aria-label="Close modal"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={onSubmit} className="p-5 space-y-4">
          <div
            className="rounded-xl border p-3.5 text-xs space-y-1"
            style={{
              backgroundColor: 'var(--surface-subtle)',
              borderColor: 'var(--border)',
              color: 'var(--ink)',
            }}
          >
            <div className="flex items-center gap-1.5 font-semibold" style={{ color: 'var(--ok)' }}>
              <ShieldCheck className="h-3.5 w-3.5" />
              Kept automatically
            </div>
            <p style={{ color: 'var(--ink-muted)' }}>
              All installed Workshop mods, server configuration (<code>.ini</code> / <code>SandboxVars.lua</code>),
              ports, RAM settings, and SSM player history remain untouched.
            </p>
          </div>

          <div className="space-y-2.5">
            <label className="flex items-start gap-2.5 cursor-pointer text-sm">
              <input
                type="checkbox"
                className="mt-0.5"
                checked={backupBeforeReset}
                disabled={busy}
                onChange={(e) => setBackupBeforeReset(e.target.checked)}
              />
              <span>
                <span className="font-medium block">Create pre-reset backup first (recommended)</span>
                <span className="text-xs block" style={{ color: 'var(--ink-muted)' }}>
                  Saves world files, player DB, and server configs to the <strong>Backups</strong> tab before wiping.
                </span>
              </span>
            </label>

            {isPz && (
              <label className="flex items-start gap-2.5 cursor-pointer text-sm">
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={keepAccounts}
                  disabled={busy}
                  onChange={(e) => setKeepAccounts(e.target.checked)}
                />
                <span>
                  <span className="font-medium block">Keep player accounts, passwords &amp; admin roles</span>
                  <span className="text-xs block" style={{ color: 'var(--ink-muted)' }}>
                    Preserves <code>Zomboid/db/pzserver.db</code> (whitelist, roles, and bans).
                  </span>
                </span>
              </label>
            )}

            {supportsKeepPlayers && (
              <label className="flex items-start gap-2.5 cursor-pointer text-sm">
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={keepPlayers}
                  disabled={busy}
                  onChange={(e) => toggleKeepPlayers(e.target.checked)}
                />
                <span>
                  <span className="font-medium block">Keep player characters &amp; inventories</span>
                  <span className="text-xs block" style={{ color: 'var(--ink-muted)' }}>
                    {isPz
                      ? 'Resets only the map/vehicles while keeping players.db and WorldDictionary.bin. Keep your mod list unchanged.'
                      : 'Resets the world map while keeping saved player profiles.'}
                  </span>
                </span>
              </label>
            )}

            {isPz && (
              <label className="flex items-start gap-2.5 cursor-pointer text-sm">
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={bumpResetId}
                  disabled={busy}
                  onChange={(e) => setBumpResetId(e.target.checked)}
                />
                <span>
                  <span className="font-medium block">Bump ResetID in server config</span>
                  <span className="text-xs block" style={{ color: 'var(--ink-muted)' }}>
                    Increments <code>ResetID</code> so players&apos; clients automatically clear old cached world data.
                    {keepPlayers ? ' Usually disabled when keeping player characters.' : ''}
                  </span>
                </span>
              </label>
            )}

            {server.running && (
              <label className="flex items-start gap-2.5 cursor-pointer text-sm">
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={restartAfter}
                  disabled={busy}
                  onChange={(e) => setRestartAfter(e.target.checked)}
                />
                <span>
                  <span className="font-medium block">Stop gracefully and restart automatically</span>
                  <span className="text-xs block" style={{ color: 'var(--ink-muted)' }}>
                    Sends a graceful shutdown command, resets the world, then starts the server to generate the new map.
                  </span>
                </span>
              </label>
            )}
          </div>

          <div
            className="rounded-xl border p-3.5 space-y-2"
            style={{ borderColor: 'var(--danger)', backgroundColor: 'rgba(239,68,68,0.06)' }}
          >
            <div className="flex items-center gap-1.5 text-xs font-semibold" style={{ color: 'var(--danger)' }}>
              <AlertTriangle className="h-3.5 w-3.5" />
              Type <code>RESET</code> to confirm wiping the current map
            </div>
            <input
              className="ssm-input text-xs font-mono"
              placeholder="RESET"
              value={confirmText}
              disabled={busy}
              onChange={(e) => setConfirmText(e.target.value)}
            />
          </div>

          {error && (
            <p role="alert" className="ssm-alert">
              {error}
            </p>
          )}

          <div className="flex items-center justify-end gap-2 pt-1">
            <button type="button" className="ssm-btn-secondary text-xs" disabled={busy} onClick={onClose}>
              Cancel
            </button>
            <button
              type="submit"
              className="ssm-btn-danger text-xs"
              disabled={busy || !confirmed}
            >
              <RotateCcw className={`h-3.5 w-3.5 ${busy ? 'animate-spin' : ''}`} />
              {busy ? 'Resetting World...' : 'Reset World'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
