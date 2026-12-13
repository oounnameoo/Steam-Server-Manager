import { Archive, Download, RotateCcw, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { api, ApiError } from '../api/client';
import type { BackupRecord, GameServer } from '../api/types';
import { formatBytes, formatDate } from '../lib/format';

export function BackupsTab({ server, taskActive }: { server: GameServer; taskActive: boolean }) {
  const [backups, setBackups] = useState<BackupRecord[]>([]);
  const [name, setName] = useState('');
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const list = await api.listBackups(server.id);
      setBackups(list);
      setError(null);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to load backups');
    } finally {
      setLoading(false);
    }
  }, [server.id]);

  useEffect(() => {
    void load();
  }, [load, taskActive]);

  async function createBackup() {
    setError(null);
    try {
      await api.createBackup(server.id, name.trim() || undefined);
      setName('');
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to start backup');
    }
  }

  async function restore(b: BackupRecord) {
    if (!window.confirm(`Restore backup "${b.name}" into ${server.name}? Stop the server first for clean saves.`)) {
      return;
    }
    try {
      await api.restoreBackup(b.id);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to restore backup');
    }
  }

  async function remove(b: BackupRecord) {
    if (!window.confirm(`Delete backup "${b.name}"?`)) return;
    try {
      await api.deleteBackup(b.id);
      await load();
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to delete backup');
    }
  }

  return (
    <div className="ssm-card p-5 space-y-5">
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div>
          <h3 className="font-semibold text-base">Server Backups</h3>
          <p className="text-xs" style={{ color: 'var(--ink-muted)' }}>
            Compressed snapshots of the server directory stored on disk.
          </p>
        </div>
        <div className="flex gap-2">
          <input
            className="ssm-input text-sm sm:w-56"
            placeholder="Optional label"
            value={name}
            onChange={(e) => setName(e.target.value)}
            disabled={taskActive}
          />
          <button
            type="button"
            className="ssm-btn-primary shrink-0"
            disabled={taskActive}
            onClick={() => void createBackup()}
          >
            <Archive className="h-4 w-4" /> Create backup
          </button>
        </div>
      </div>

      {error && (
        <p role="alert" className="ssm-alert">
          {error}
        </p>
      )}

      {loading ? (
        <p className="text-sm" style={{ color: 'var(--ink-muted)' }}>
          Loading backups...
        </p>
      ) : backups.length === 0 ? (
        <p className="text-sm" style={{ color: 'var(--ink-muted)' }}>
          No backups yet. Create one before major updates or wipes.
        </p>
      ) : (
        <div className="divide-y" style={{ borderColor: 'var(--border)' }}>
          {backups.map((b) => (
            <div key={b.id} className="py-3 flex items-center justify-between gap-3">
              <div className="min-w-0">
                <div className="text-sm font-medium truncate">{b.name}</div>
                <div className="text-xs font-mono" style={{ color: 'var(--ink-muted)' }}>
                  {formatBytes(b.size_bytes)} — {formatDate(b.created_at)}
                </div>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <a
                  href={`/api/backups/${encodeURIComponent(b.id)}/download`}
                  className="ssm-btn-secondary p-2"
                  title="Download archive"
                >
                  <Download className="h-4 w-4" />
                </a>
                <button
                  type="button"
                  className="ssm-btn-secondary p-2"
                  title="Restore backup"
                  disabled={taskActive}
                  onClick={() => void restore(b)}
                >
                  <RotateCcw className="h-4 w-4" />
                </button>
                <button
                  type="button"
                  className="ssm-btn-secondary p-2"
                  title="Delete backup"
                  onClick={() => void remove(b)}
                >
                  <Trash2 className="h-4 w-4" />
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
