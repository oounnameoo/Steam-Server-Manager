import {
  DownloadCloud,
  ExternalLink,
  Package,
  Plus,
  Puzzle,
  Search,
  Trash2,
  Upload,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { api, ApiError } from '../api/client';
import type { GameServer, ModConfigHint, ServerMod, WorkshopLookupItem } from '../api/types';
import { formatBytes } from '../lib/format';

export function ModsTab({ server, taskActive }: { server: GameServer; taskActive: boolean }) {
  const [mods, setMods] = useState<ServerMod[]>([]);
  const [hint, setHint] = useState<ModConfigHint | null>(null);
  const [loading, setLoading] = useState(true);
  const [workshopInput, setWorkshopInput] = useState('');
  const [preview, setPreview] = useState<{ collectionId: string | null; items: WorkshopLookupItem[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [editingModIds, setEditingModIds] = useState<{ id: string; value: string } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const uploadRef = useRef<HTMLInputElement>(null);

  const load = useCallback(async () => {
    try {
      const res = await api.listMods(server.id);
      setMods(res.mods);
      setHint(res.hint);
      setError(null);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to load mods');
    } finally {
      setLoading(false);
    }
  }, [server.id]);

  useEffect(() => {
    void load();
  }, [load, taskActive]);

  async function lookupWorkshop() {
    if (!workshopInput.trim()) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await api.lookupWorkshop(server.id, workshopInput.trim());
      setPreview({ collectionId: res.collection_id, items: res.items });
    } catch (err) {
      setPreview(null);
      setError(err instanceof ApiError ? err.detail : 'Workshop lookup failed');
    } finally {
      setBusy(false);
    }
  }

  async function addWorkshop(raw?: string) {
    const input = (raw ?? workshopInput).trim();
    if (!input) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await api.addWorkshopMods(server.id, input);
      setMods(res.mods);
      setWorkshopInput('');
      setPreview(null);
      const syncSuffix = res.synced_config ? ` and synced ${res.synced_config}` : '';
      setNotice(`Added ${res.added} Workshop item${res.added === 1 ? '' : 's'}${syncSuffix}.`);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to add Workshop mods');
    } finally {
      setBusy(false);
    }
  }

  async function toggleEnabled(m: ServerMod) {
    setError(null);
    setNotice(null);
    try {
      const updated = await api.updateMod(server.id, m.id, { enabled: !m.enabled });
      setMods((prev) => prev.map((x) => (x.id === m.id ? updated : x)));
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to update mod');
    }
  }

  async function saveModIds(m: ServerMod, raw: string) {
    const parsed = raw
      .split(/[\s,;]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    setError(null);
    try {
      const updated = await api.updateMod(server.id, m.id, { mod_ids: parsed });
      setMods((prev) => prev.map((x) => (x.id === m.id ? updated : x)));
      setEditingModIds(null);
      setNotice(`Updated Mod IDs for ${m.title}.`);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to update Mod IDs');
    }
  }

  async function removeMod(m: ServerMod) {
    if (!window.confirm(`Remove "${m.title}" from ${server.name}?`)) return;
    setError(null);
    setNotice(null);
    try {
      await api.deleteMod(server.id, m.id);
      setMods((prev) => prev.filter((x) => x.id !== m.id));
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to remove mod');
    }
  }

  async function syncWorkshopMods() {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await api.syncMods(server.id);
      if (res.started) {
        setNotice('Started SteamCMD Workshop download & config sync. Watch the progress bar above.');
      } else if (res.message) {
        setNotice(res.message);
      }
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to start Workshop sync');
    } finally {
      setBusy(false);
    }
  }

  async function onUploadMod(files: FileList | null) {
    if (!files || files.length === 0) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await api.uploadMods(server.id, files);
      setMods(res.mods);
      setNotice(`Uploaded ${res.uploaded.join(', ')}.`);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Mod upload failed');
    } finally {
      setBusy(false);
    }
  }

  const enabledWorkshopCount = mods.filter((m) => m.enabled && m.source === 'workshop').length;

  return (
    <div className="space-y-5">
      <div className="ssm-card p-5 space-y-4">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <div className="flex items-center gap-2">
              <Puzzle className="h-4 w-4" style={{ color: 'var(--accent)' }} />
              <h3 className="font-semibold text-base">Mods & Steam Workshop</h3>
            </div>
            <p className="text-xs mt-1" style={{ color: 'var(--ink-muted)' }}>
              {hint?.config_sync_target
                ? `Auto-syncs active mods into ${hint.config_sync_target}.`
                : `Upload .zip, .pak, or .dll mods into ${hint?.upload_target_dir ?? 'mods'} or attach Steam Workshop items.`}
              {server.running
                ? ' You can add or toggle mods while online; stop the server to run Download & Sync, or restart to apply.'
                : ''}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <input
              ref={uploadRef}
              type="file"
              multiple
              accept=".zip,.pak,.dll,.jar,.so"
              className="hidden"
              onChange={(e) => {
                void onUploadMod(e.target.files);
                e.target.value = '';
              }}
            />
            <button
              type="button"
              className="ssm-btn-secondary text-xs"
              disabled={busy}
              onClick={() => uploadRef.current?.click()}
            >
              <Upload className="h-3.5 w-3.5" /> Upload Mod (.zip / .pak / .dll)
            </button>
            {hint?.supports_workshop && (
              <button
                type="button"
                className="ssm-btn-primary text-xs"
                disabled={busy || taskActive || server.running}
                title={
                  server.running
                    ? 'Stop the server before downloading Workshop mods'
                    : 'Download enabled Workshop items via SteamCMD and update game config'
                }
                onClick={() => void syncWorkshopMods()}
              >
                <DownloadCloud className="h-3.5 w-3.5" />
                Download & Sync ({enabledWorkshopCount})
              </button>
            )}
          </div>
        </div>

        <div className="space-y-2.5 pt-2 border-t" style={{ borderColor: 'var(--border)' }}>
          <label htmlFor="workshop-input" className="text-xs font-medium block">
            Import from Steam Workshop (item URL, Collection URL, or numeric IDs)
          </label>
          <div className="flex flex-col sm:flex-row gap-2">
            <input
              id="workshop-input"
              className="ssm-input font-mono text-xs flex-1"
              placeholder="https://steamcommunity.com/sharedfiles/filedetails/?id=2169435993 or Collection URL"
              value={workshopInput}
              disabled={busy}
              onChange={(e) => setWorkshopInput(e.target.value)}
            />
            <div className="flex gap-2 shrink-0">
              <button
                type="button"
                className="ssm-btn-secondary text-xs"
                disabled={busy || !workshopInput.trim()}
                onClick={() => void lookupWorkshop()}
              >
                <Search className="h-3.5 w-3.5" /> Preview
              </button>
              <button
                type="button"
                className="ssm-btn-primary text-xs"
                disabled={busy || !workshopInput.trim()}
                onClick={() => void addWorkshop()}
              >
                <Plus className="h-3.5 w-3.5" /> Add
              </button>
            </div>
          </div>
        </div>

        {preview && (
          <div
            className="rounded-lg border p-4 space-y-3"
            style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
          >
            <div className="flex items-center justify-between gap-2">
              <div className="text-xs font-semibold">
                {preview.collectionId
                  ? `Collection #${preview.collectionId} — ${preview.items.length} mods found`
                  : `${preview.items.length} Workshop item${preview.items.length === 1 ? '' : 's'} found`}
              </div>
              <div className="flex gap-2">
                <button
                  type="button"
                  className="ssm-btn-secondary text-xs py-1 px-2"
                  onClick={() => setPreview(null)}
                >
                  Dismiss
                </button>
                <button
                  type="button"
                  className="ssm-btn-primary text-xs py-1 px-2.5"
                  disabled={busy}
                  onClick={() => void addWorkshop()}
                >
                  <Plus className="h-3.5 w-3.5" /> Add all ({preview.items.length})
                </button>
              </div>
            </div>

            <div className="max-h-64 overflow-y-auto space-y-2">
              {preview.items.map((item) => (
                <div
                  key={item.workshop_id}
                  className="flex items-center gap-3 p-2.5 rounded-lg border"
                  style={{ backgroundColor: 'var(--surface)', borderColor: 'var(--border)' }}
                >
                  {item.preview_url ? (
                    <img
                      src={item.preview_url}
                      alt=""
                      className="h-11 w-11 rounded object-cover shrink-0"
                    />
                  ) : (
                    <div
                      className="h-11 w-11 rounded flex items-center justify-center shrink-0"
                      style={{ backgroundColor: 'var(--surface-subtle)' }}
                    >
                      <Package className="h-5 w-5" style={{ color: 'var(--ink-muted)' }} />
                    </div>
                  )}
                  <div className="min-w-0 flex-1">
                    <div className="text-sm font-semibold truncate">{item.title}</div>
                    <div className="text-xs font-mono" style={{ color: 'var(--ink-muted)' }}>
                      ID {item.workshop_id}
                      {item.file_size > 0 ? ` — ${formatBytes(item.file_size)}` : ''}
                      {item.mod_ids.length > 0 ? ` — Mod IDs: ${item.mod_ids.join(', ')}` : ''}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          </div>
        )}

        {notice && (
          <p className="text-sm font-medium" style={{ color: 'var(--ok)' }}>
            {notice}
          </p>
        )}
        {error && (
          <p role="alert" className="ssm-alert">
            {error}
          </p>
        )}
      </div>

      <div className="ssm-card overflow-hidden">
        <div
          className="flex items-center justify-between px-5 py-3 border-b"
          style={{ borderColor: 'var(--border)' }}
        >
          <span className="text-sm font-semibold">Installed & Queued Mods ({mods.length})</span>
          <span className="text-xs font-mono" style={{ color: 'var(--ink-muted)' }}>
            Upload path: {hint?.upload_target_dir ?? 'mods'}
          </span>
        </div>

        {loading ? (
          <div className="p-8 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
            Loading mods...
          </div>
        ) : mods.length === 0 ? (
          <div className="p-8 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
            No mods added yet. Paste a Steam Workshop URL or collection above, or upload a `.zip` / `.pak` / `.dll` mod archive.
          </div>
        ) : (
          <div className="divide-y" style={{ borderColor: 'var(--border)' }}>
            {mods.map((m) => {
              const isEditingThis = editingModIds?.id === m.id;
              return (
                <div
                  key={m.id}
                  className="p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
                  style={{ opacity: m.enabled ? 1 : 0.6 }}
                >
                  <div className="flex items-start gap-3 min-w-0 flex-1">
                    {m.preview_url ? (
                      <img
                        src={m.preview_url}
                        alt=""
                        className="h-12 w-12 rounded-lg object-cover shrink-0 border"
                        style={{ borderColor: 'var(--border)' }}
                      />
                    ) : (
                      <div
                        className="h-12 w-12 rounded-lg flex items-center justify-center shrink-0"
                        style={{ backgroundColor: 'var(--surface-subtle)' }}
                      >
                        <Package className="h-5 w-5" style={{ color: 'var(--ink-muted)' }} />
                      </div>
                    )}
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="text-sm font-semibold truncate">{m.title}</span>
                        <span
                          className="text-[11px] font-medium px-2 py-0.5 rounded-full"
                          style={{
                            backgroundColor: m.source === 'workshop' ? 'var(--accent-soft)' : 'var(--surface-subtle)',
                            color: m.source === 'workshop' ? 'var(--accent)' : 'var(--ink-muted)',
                          }}
                        >
                          {m.source === 'workshop' ? 'Steam Workshop' : 'Uploaded'}
                        </span>
                        {m.workshop_id && (
                          <a
                            href={`https://steamcommunity.com/sharedfiles/filedetails/?id=${m.workshop_id}`}
                            target="_blank"
                            rel="noreferrer"
                            className="inline-flex items-center gap-1 text-xs font-mono hover:underline"
                            style={{ color: 'var(--accent)' }}
                          >
                            #{m.workshop_id}
                            <ExternalLink className="h-3 w-3" />
                          </a>
                        )}
                        {m.file_size > 0 && (
                          <span className="text-xs font-mono" style={{ color: 'var(--ink-muted)' }}>
                            {formatBytes(m.file_size)}
                          </span>
                        )}
                      </div>

                      {m.description && (
                        <p className="text-xs line-clamp-1" style={{ color: 'var(--ink-muted)' }}>
                          {m.description}
                        </p>
                      )}

                      {server.template_id === 'project_zomboid' && m.source === 'workshop' && (
                        <div className="pt-1">
                          {isEditingThis ? (
                            <div className="flex items-center gap-2 max-w-md">
                              <input
                                className="ssm-input font-mono text-xs py-1"
                                value={editingModIds.value}
                                placeholder="ModID1; ModID2"
                                onChange={(e) => setEditingModIds({ id: m.id, value: e.target.value })}
                              />
                              <button
                                type="button"
                                className="ssm-btn-primary text-xs py-1 px-2"
                                onClick={() => void saveModIds(m, editingModIds.value)}
                              >
                                Save
                              </button>
                              <button
                                type="button"
                                className="ssm-btn-secondary text-xs py-1 px-2"
                                onClick={() => setEditingModIds(null)}
                              >
                                Cancel
                              </button>
                            </div>
                          ) : (
                            <button
                              type="button"
                              onClick={() => setEditingModIds({ id: m.id, value: m.mod_ids.join('; ') })}
                              className="text-xs font-mono hover:underline cursor-pointer"
                              style={{ color: 'var(--ink-muted)' }}
                            >
                              PZ Mod IDs: {m.mod_ids.length > 0 ? m.mod_ids.join('; ') : '(auto-detected on sync — click to edit)'}
                            </button>
                          )}
                        </div>
                      )}
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    <label className="inline-flex items-center gap-1.5 text-xs font-medium cursor-pointer">
                      <input
                        type="checkbox"
                        checked={m.enabled}
                        onChange={() => void toggleEnabled(m)}
                      />
                      <span>{m.enabled ? 'Enabled' : 'Disabled'}</span>
                    </label>
                    <button
                      type="button"
                      className="ssm-btn-secondary p-1.5"
                      title="Remove mod"
                      onClick={() => void removeMod(m)}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
