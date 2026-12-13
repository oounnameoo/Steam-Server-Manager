import {
  ChevronRight,
  Download,
  FileCode2,
  Folder,
  FolderPlus,
  Loader2,
  Save,
  Trash2,
  Upload,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { api, ApiError } from '../api/client';
import type { FileEntry, GameServer, TaskProgress } from '../api/types';
import { formatBytes, formatDate, triggerBlobDownload } from '../lib/format';
import { ProgressBanner } from './ProgressBanner';

export function FilesTab({ server }: { server: GameServer }) {
  const [cwd, setCwd] = useState('');
  const [entries, setEntries] = useState<FileEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<{ path: string; content: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const [downloadingPath, setDownloadingPath] = useState<string | null>(null);
  const [downloadBanner, setDownloadBanner] = useState<TaskProgress | null>(null);
  const uploadRef = useRef<HTMLInputElement>(null);

  const loadDir = useCallback(
    async (path: string) => {
      setLoading(true);
      setError(null);
      try {
        const res = await api.listFiles(server.id, path);
        setCwd(res.path);
        setEntries(res.entries);
      } catch (err) {
        setError(err instanceof ApiError ? err.detail : 'Failed to list files');
      } finally {
        setLoading(false);
      }
    },
    [server.id],
  );

  useEffect(() => {
    void loadDir('');
  }, [loadDir]);

  async function openFile(entry: FileEntry) {
    if (entry.is_directory) {
      await loadDir(entry.path);
      return;
    }
    setError(null);
    try {
      const res = await api.readFile(server.id, entry.path);
      setEditing(res);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Could not open file');
    }
  }

  async function saveFile() {
    if (!editing) return;
    setSaving(true);
    setError(null);
    try {
      await api.writeFile(server.id, editing.path, editing.content);
      setEditing(null);
      await loadDir(cwd);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to save file');
    } finally {
      setSaving(false);
    }
  }

  async function downloadFile(entry: FileEntry) {
    setError(null);
    setDownloadingPath(entry.path);
    setDownloadBanner({
      operation: 'download',
      stage: 'preparing',
      message: `Preparing download for ${entry.name}...`,
      percent: 0,
      current: 0,
      total: entry.size_bytes,
      active: true,
      updated_at: new Date().toISOString(),
    });
    try {
      if (entry.size_bytes > 512 * 1024 * 1024) {
        const a = document.createElement('a');
        a.href = `/api/servers/${encodeURIComponent(server.id)}/files/download?path=${encodeURIComponent(entry.path)}`;
        a.download = entry.name;
        document.body.appendChild(a);
        a.click();
        a.remove();
      } else {
        const blob = await api.downloadFile(server.id, entry.path, (loaded, total) => {
          const effTotal = total || entry.size_bytes;
          const pct = effTotal > 0 ? Math.min(99, (loaded / effTotal) * 100) : 50;
          setDownloadBanner({
            operation: 'download',
            stage: 'downloading',
            message: `Downloading ${entry.name}...`,
            percent: pct,
            current: loaded,
            total: effTotal,
            active: true,
            updated_at: new Date().toISOString(),
          });
        });
        triggerBlobDownload(blob, entry.name);
      }
      setDownloadBanner({
        operation: 'download',
        stage: 'completed',
        message: `Download started for ${entry.name}`,
        percent: 100,
        current: entry.size_bytes,
        total: entry.size_bytes,
        active: false,
        updated_at: new Date().toISOString(),
      });
      window.setTimeout(() => setDownloadBanner(null), 2000);
    } catch (err) {
      setDownloadBanner(null);
      setError(err instanceof ApiError ? err.detail : 'Download failed');
    } finally {
      setDownloadingPath(null);
    }
  }

  async function createFolder() {
    const folder = window.prompt('New folder name');
    if (!folder || !folder.trim()) return;
    const rel = cwd ? `${cwd}/${folder.trim()}` : folder.trim();
    try {
      await api.mkdir(server.id, rel);
      await loadDir(cwd);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to create folder');
    }
  }

  async function deleteEntry(entry: FileEntry) {
    if (!window.confirm(`Delete ${entry.name}?`)) return;
    try {
      await api.deleteFile(server.id, entry.path);
      await loadDir(cwd);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to delete item');
    }
  }

  async function onUpload(files: FileList | null) {
    if (!files || files.length === 0) return;
    setError(null);
    try {
      await api.uploadFiles(server.id, cwd, files);
      await loadDir(cwd);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Upload failed');
    }
  }

  const crumbs = cwd ? cwd.split('/') : [];

  if (editing) {
    return (
      <div className="ssm-card p-5 space-y-4">
        <div className="flex items-center justify-between gap-3">
          <div>
            <h3 className="font-semibold text-sm font-mono">{editing.path}</h3>
            <p className="text-xs" style={{ color: 'var(--ink-muted)' }}>
              Edit game configuration and save directly to disk.
            </p>
          </div>
          <div className="flex gap-2">
            <button type="button" className="ssm-btn-secondary" onClick={() => setEditing(null)}>
              Cancel
            </button>
            <button type="button" className="ssm-btn-primary" onClick={() => void saveFile()} disabled={saving}>
              <Save className="h-4 w-4" />
              {saving ? 'Saving...' : 'Save file'}
            </button>
          </div>
        </div>
        <textarea
          className="ssm-input font-mono text-xs leading-relaxed"
          rows={22}
          value={editing.content}
          onChange={(e) => setEditing({ ...editing, content: e.target.value })}
        />
      </div>
    );
  }

  return (
    <div className="space-y-4">
      {downloadBanner && (
        <div
          className="sticky top-0 z-30 -mx-1 px-1 pt-2 pb-1"
          style={{ backgroundColor: 'var(--bg)' }}
        >
          <ProgressBanner progress={downloadBanner} />
        </div>
      )}

      <div className="ssm-card overflow-hidden">
        <div
          className="flex flex-wrap items-center justify-between gap-3 px-4 py-3 border-b"
          style={{ borderColor: 'var(--border)' }}
        >
          <div className="flex items-center gap-1 text-sm flex-wrap">
            <button
              type="button"
              onClick={() => void loadDir('')}
              className="font-semibold hover:underline cursor-pointer"
              style={{ color: 'var(--accent)' }}
            >
              {server.data_mount}
            </button>
            {crumbs.map((c, idx) => {
              const target = crumbs.slice(0, idx + 1).join('/');
              return (
                <span key={target} className="inline-flex items-center gap-1">
                  <ChevronRight className="h-3.5 w-3.5" style={{ color: 'var(--ink-muted)' }} />
                  <button
                    type="button"
                    onClick={() => void loadDir(target)}
                    className="hover:underline cursor-pointer"
                  >
                    {c}
                  </button>
                </span>
              );
            })}
          </div>

          <div className="flex items-center gap-2">
            <input
              ref={uploadRef}
              type="file"
              multiple
              className="hidden"
              onChange={(e) => {
                void onUpload(e.target.files);
                e.target.value = '';
              }}
            />
            <button type="button" className="ssm-btn-secondary text-xs" onClick={() => void createFolder()}>
              <FolderPlus className="h-3.5 w-3.5" /> New folder
            </button>
            <button
              type="button"
              className="ssm-btn-secondary text-xs"
              onClick={() => uploadRef.current?.click()}
            >
              <Upload className="h-3.5 w-3.5" /> Upload
            </button>
          </div>
        </div>

        {error && (
          <div className="px-4 py-2 text-xs border-b" style={{ color: 'var(--danger)', borderColor: 'var(--border)' }}>
            {error}
          </div>
        )}

        {loading ? (
          <div className="p-8 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
            Loading directory...
          </div>
        ) : entries.length === 0 ? (
          <div className="p-8 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
            Empty folder. Install game files or upload configs to get started.
          </div>
        ) : (
          <div className="divide-y" style={{ borderColor: 'var(--border)' }}>
            {entries.map((entry) => (
              <div
                key={entry.path}
                className="flex items-center justify-between gap-3 px-4 py-2.5 text-sm hover:opacity-95"
                style={{ borderColor: 'var(--border)' }}
              >
                <button
                  type="button"
                  onClick={() => void openFile(entry)}
                  className="flex items-center gap-2.5 min-w-0 text-left cursor-pointer"
                >
                  {entry.is_directory ? (
                    <Folder className="h-4 w-4 shrink-0" style={{ color: 'var(--accent)' }} />
                  ) : (
                    <FileCode2 className="h-4 w-4 shrink-0" style={{ color: 'var(--ink-muted)' }} />
                  )}
                  <span className="truncate font-medium">{entry.name}</span>
                </button>

                <div className="flex items-center gap-4 shrink-0">
                  <span className="text-xs font-mono hidden sm:inline" style={{ color: 'var(--ink-muted)' }}>
                    {entry.is_directory ? 'Folder' : formatBytes(entry.size_bytes)}
                  </span>
                  <span className="text-xs hidden md:inline" style={{ color: 'var(--ink-muted)' }}>
                    {formatDate(entry.modified_at)}
                  </span>
                  <div className="flex items-center gap-1">
                    {!entry.is_directory && (
                      <button
                        type="button"
                        className="ssm-btn-secondary p-1.5"
                        title="Download"
                        disabled={downloadingPath !== null}
                        onClick={() => void downloadFile(entry)}
                      >
                        {downloadingPath === entry.path ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Download className="h-3.5 w-3.5" />
                        )}
                      </button>
                    )}
                    <button
                      type="button"
                      className="ssm-btn-secondary p-1.5"
                      title="Delete"
                      onClick={() => void deleteEntry(entry)}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
