import {
  Ban,
  Check,
  Clock,
  Globe,
  MapPin,
  Megaphone,
  NotebookPen,
  RefreshCw,
  Save,
  Search,
  Shield,
  ShieldOff,
  Skull,
  Trash2,
  Unlock,
  UserMinus,
  Users,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useState, type FormEvent } from 'react';
import { api, ApiError } from '../api/client';
import type { GameServer, PlayersResponse, SavedPlayer } from '../api/types';
import { formatDate } from '../lib/format';

type PlayerFilter = 'all' | 'online' | 'offline' | 'banned';

export function PlayersTab({ server }: { server: GameServer }) {
  const [data, setData] = useState<PlayersResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [broadcast, setBroadcast] = useState('');
  const [search, setSearch] = useState('');
  const [filter, setFilter] = useState<PlayerFilter>('all');
  const [editingNoteId, setEditingNoteId] = useState<string | null>(null);
  const [noteDraft, setNoteDraft] = useState('');
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const res = await api.listPlayers(server.id);
      setData(res);
      setError(null);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to load players');
    } finally {
      setLoading(false);
    }
  }, [server.id]);

  useEffect(() => {
    void load();
    if (!server.running) return;
    const timer = window.setInterval(() => void load(), 8000);
    return () => window.clearInterval(timer);
  }, [load, server.running]);

  async function syncNow() {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await api.syncPlayers(server.id);
      setData(res);
      setNotice('Synced player records from server saves and RCON.');
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to sync player records');
    } finally {
      setBusy(false);
    }
  }

  async function runAction(
    action: 'kick' | 'ban' | 'unban' | 'save' | 'broadcast' | 'grant_admin' | 'remove_admin',
    target = '',
    reason = '',
  ) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await api.playerAction(server.id, action, target, reason);
      setNotice(res.output || `Sent "${res.command}" to server.`);
      if (action === 'broadcast') setBroadcast('');
      await load();
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Player action failed');
    } finally {
      setBusy(false);
    }
  }

  async function onBroadcast(e: FormEvent) {
    e.preventDefault();
    if (!broadcast.trim()) return;
    await runAction('broadcast', '', broadcast.trim());
  }

  function actionTarget(p: SavedPlayer): string {
    return server.template_id === 'project_zomboid' ? p.name : p.steam_id || p.name;
  }

  async function kickPlayer(p: SavedPlayer) {
    const reason = window.prompt(`Kick ${p.name}? Optional reason:`) ?? undefined;
    if (reason === undefined) return;
    await runAction('kick', actionTarget(p), reason);
  }

  async function banPlayer(p: SavedPlayer) {
    const reason = window.prompt(`Ban ${p.name} permanently? Optional reason:`) ?? undefined;
    if (reason === undefined) return;
    await runAction('ban', actionTarget(p), reason);
  }

  async function savePlayerNote(playerId: string) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const updated = await api.updatePlayerNotes(server.id, playerId, noteDraft);
      setData((prev) =>
        prev
          ? {
              ...prev,
              saved_players: (prev.saved_players ?? []).map((p) =>
                p.id === updated.id ? updated : p,
              ),
            }
          : prev,
      );
      setEditingNoteId(null);
      setNotice(`Saved note for ${updated.name}.`);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to save player note');
    } finally {
      setBusy(false);
    }
  }

  async function removePlayerRecord(p: SavedPlayer) {
    if (
      !window.confirm(
        `Remove "${p.name}" from SSM's saved player history? (In-game save files are kept untouched.)`,
      )
    ) {
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await api.deletePlayerRecord(server.id, p.id);
      setData((prev) =>
        prev
          ? {
              ...prev,
              saved_players: (prev.saved_players ?? []).filter((item) => item.id !== p.id),
            }
          : prev,
      );
      setNotice(`Removed ${p.name} from SSM player history.`);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to remove player record');
    } finally {
      setBusy(false);
    }
  }

  const savedPlayers = useMemo(() => data?.saved_players ?? [], [data?.saved_players]);

  const counts = useMemo(() => {
    let online = 0;
    let offline = 0;
    let banned = 0;
    for (const p of savedPlayers) {
      if (p.online_now) online += 1;
      else offline += 1;
      if (p.is_banned) banned += 1;
    }
    return { total: savedPlayers.length, online, offline, banned };
  }, [savedPlayers]);

  const visiblePlayers = useMemo(() => {
    const q = search.trim().toLowerCase();
    return savedPlayers.filter((p) => {
      if (filter === 'online' && !p.online_now) return false;
      if (filter === 'offline' && p.online_now) return false;
      if (filter === 'banned' && !p.is_banned) return false;
      if (!q) return true;
      return `${p.name} ${p.character_name} ${p.steam_id} ${p.role} ${p.world} ${p.notes}`
        .toLowerCase()
        .includes(q);
    });
  }, [savedPlayers, filter, search]);

  return (
    <div className="space-y-5">
      <div className="ssm-card p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <div className="flex items-center flex-wrap gap-2">
              <Users className="h-4 w-4" style={{ color: 'var(--accent)' }} />
              <h3 className="font-semibold text-base">
                Players &amp; Saved Roster{' '}
                {data && (
                  <span className="font-mono text-sm" style={{ color: 'var(--accent)' }}>
                    ({data.count}
                    {data.max_players ? ` / ${data.max_players}` : ''} online · {counts.total} saved)
                  </span>
                )}
              </h3>
            </div>
            <p className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
              SSM keeps player profiles, SteamIDs, coordinates, and last-seen history from live RCON
              {server.rcon_port > 0 ? ` (port ${server.rcon_port})` : ''} and server save databases even while players are offline.
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              className="ssm-btn-secondary text-xs"
              disabled={busy || !server.running || server.rcon_port === 0}
              onClick={() => void runAction('save')}
            >
              <Save className="h-3.5 w-3.5" /> Save World
            </button>
            <button
              type="button"
              className="ssm-btn-secondary text-xs"
              disabled={busy || loading}
              onClick={() => void syncNow()}
            >
              <RefreshCw className={`h-3.5 w-3.5 ${busy ? 'animate-spin' : ''}`} /> Sync &amp; Refresh
            </button>
          </div>
        </div>

        <form onSubmit={onBroadcast} className="flex gap-2">
          <input
            className="ssm-input text-xs flex-1"
            placeholder="Broadcast a message to all players in-game..."
            value={broadcast}
            disabled={busy || !server.running || server.rcon_port === 0}
            onChange={(e) => setBroadcast(e.target.value)}
          />
          <button
            type="submit"
            className="ssm-btn-primary text-xs shrink-0"
            disabled={busy || !server.running || server.rcon_port === 0 || !broadcast.trim()}
          >
            <Megaphone className="h-3.5 w-3.5" /> Broadcast
          </button>
        </form>

        <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
          <div
            className="flex flex-wrap gap-1 p-1 rounded-xl border"
            style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
            role="tablist"
            aria-label="Filter players"
          >
            {(
              [
                { id: 'all', label: 'All Saved', count: counts.total },
                { id: 'online', label: 'Online', count: counts.online },
                { id: 'offline', label: 'Offline', count: counts.offline },
                { id: 'banned', label: 'Banned', count: counts.banned },
              ] as const
            ).map((tab) => {
              const selected = filter === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  onClick={() => setFilter(tab.id)}
                  className="inline-flex items-center gap-1.5 px-3 py-1 rounded-lg text-xs font-medium transition-colors cursor-pointer"
                  style={{
                    backgroundColor: selected ? 'var(--surface)' : 'transparent',
                    color: selected ? 'var(--accent)' : 'var(--ink-muted)',
                  }}
                >
                  <span>{tab.label}</span>
                  <span
                    className="font-mono text-[11px] px-1.5 py-0.5 rounded-full"
                    style={{ backgroundColor: 'var(--surface-subtle)', color: 'var(--ink-muted)' }}
                  >
                    {tab.count}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="relative flex-1 min-w-[220px] max-w-sm">
            <Search
              className="h-4 w-4 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
              style={{ color: 'var(--ink-muted)' }}
            />
            <input
              className="ssm-input pl-9 pr-8 text-xs py-2"
              placeholder="Search name, character, SteamID, note..."
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            {search && (
              <button
                type="button"
                onClick={() => setSearch('')}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 p-0.5 cursor-pointer"
                style={{ color: 'var(--ink-muted)' }}
                aria-label="Clear search"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
        </div>

        {notice && (
          <p className="text-sm font-medium" style={{ color: 'var(--ok)' }}>
            {notice}
          </p>
        )}
        {(error || (data?.error && server.running)) && (
          <p role="alert" className="ssm-alert">
            {error ?? data?.error}
          </p>
        )}
      </div>

      <div className="ssm-card overflow-hidden">
        {loading ? (
          <div className="p-8 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
            Loading saved player data...
          </div>
        ) : savedPlayers.length === 0 ? (
          <div className="p-8 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
            No player records recorded yet. Start the server or click Sync &amp; Refresh once players join.
          </div>
        ) : visiblePlayers.length === 0 ? (
          <div className="p-8 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
            No saved players match the current filter or search query.
          </div>
        ) : (
          <div className="divide-y" style={{ borderColor: 'var(--border)' }}>
            {visiblePlayers.map((p) => {
              const isAdmin = p.role.toLowerCase() === 'admin';
              const isEditingNote = editingNoteId === p.id;
              const hasCoords =
                p.pos_x !== null &&
                p.pos_y !== null &&
                p.pos_z !== null &&
                (p.pos_x !== 0 || p.pos_y !== 0 || p.pos_z !== 0);

              return (
                <div key={p.id} className="px-5 py-4 space-y-2.5">
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="flex items-start gap-3 min-w-0">
                      <div className="relative shrink-0 mt-0.5">
                        <div
                          className="h-10 w-10 rounded-full flex items-center justify-center font-semibold text-sm"
                          style={{
                            backgroundColor: p.is_banned
                              ? 'var(--danger-soft, rgba(220,38,38,0.12))'
                              : p.online_now
                                ? 'var(--accent-soft)'
                                : 'var(--surface-subtle)',
                            color: p.is_banned
                              ? 'var(--danger)'
                              : p.online_now
                                ? 'var(--accent)'
                                : 'var(--ink-muted)',
                          }}
                        >
                          {p.name.slice(0, 1).toUpperCase()}
                        </div>
                        <span
                          className="absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full border-2"
                          style={{
                            borderColor: 'var(--surface)',
                            backgroundColor: p.is_banned
                              ? 'var(--danger)'
                              : p.online_now
                                ? 'var(--ok)'
                                : 'var(--ink-muted)',
                          }}
                          title={p.is_banned ? 'Banned' : p.online_now ? 'Online now' : 'Offline'}
                        />
                      </div>

                      <div className="min-w-0 space-y-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="text-sm font-semibold truncate">{p.name}</span>
                          {p.character_name && p.character_name !== p.name && (
                            <span
                              className="text-xs px-2 py-0.5 rounded-md font-medium"
                              style={{
                                backgroundColor: 'var(--surface-subtle)',
                                color: 'var(--ink)',
                              }}
                              title="In-game character name"
                            >
                              {p.character_name}
                            </span>
                          )}
                          <span
                            className="text-[11px] font-semibold px-2 py-0.5 rounded-full"
                            style={{
                              backgroundColor: p.online_now
                                ? 'rgba(16,185,129,0.14)'
                                : 'var(--surface-subtle)',
                              color: p.online_now ? 'var(--ok)' : 'var(--ink-muted)',
                            }}
                          >
                            {p.online_now ? 'Online' : 'Offline'}
                          </span>
                          {p.role && (
                            <span
                              className="inline-flex items-center gap-1 text-[11px] font-semibold px-2 py-0.5 rounded-full"
                              style={{
                                backgroundColor: isAdmin
                                  ? 'var(--accent-soft)'
                                  : 'var(--surface-subtle)',
                                color: isAdmin ? 'var(--accent)' : 'var(--ink-muted)',
                              }}
                            >
                              {isAdmin && <Shield className="h-3 w-3" />}
                              {p.role}
                            </span>
                          )}
                          {p.is_dead && (
                            <span
                              className="inline-flex items-center gap-1 text-[11px] font-semibold px-2 py-0.5 rounded-full"
                              style={{
                                backgroundColor: 'rgba(239,68,68,0.12)',
                                color: 'var(--danger)',
                              }}
                            >
                              <Skull className="h-3 w-3" />
                              Dead
                            </span>
                          )}
                          {p.is_banned && (
                            <span
                              className="inline-flex items-center gap-1 text-[11px] font-semibold px-2 py-0.5 rounded-full"
                              style={{
                                backgroundColor: 'rgba(239,68,68,0.14)',
                                color: 'var(--danger)',
                              }}
                            >
                              <Ban className="h-3 w-3" />
                              Banned{p.ban_reason ? `: ${p.ban_reason}` : ''}
                            </span>
                          )}
                        </div>

                        <div
                          className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs"
                          style={{ color: 'var(--ink-muted)' }}
                        >
                          {p.steam_id && (
                            <span className="font-mono">SteamID {p.steam_id}</span>
                          )}
                          {p.world && (
                            <span className="inline-flex items-center gap-1">
                              <Globe className="h-3 w-3" />
                              {p.world}
                            </span>
                          )}
                          {hasCoords && (
                            <span className="inline-flex items-center gap-1 font-mono">
                              <MapPin className="h-3 w-3" />
                              {Math.round(p.pos_x!)}, {Math.round(p.pos_y!)}, {Math.round(p.pos_z!)}
                            </span>
                          )}
                          <span className="inline-flex items-center gap-1">
                            <Clock className="h-3 w-3" />
                            Last seen {formatDate(p.last_seen_at)}
                          </span>
                          <span>
                            {p.session_count} {p.session_count === 1 ? 'session' : 'sessions'}
                          </span>
                        </div>
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                      {server.running && server.rcon_port > 0 && server.template_id === 'project_zomboid' && (
                        isAdmin ? (
                          <button
                            type="button"
                            className="ssm-btn-secondary text-xs py-1.5 px-2.5"
                            disabled={busy}
                            onClick={() => {
                              if (window.confirm(`Remove admin privileges from ${p.name}?`)) {
                                void runAction('remove_admin', p.name);
                              }
                            }}
                          >
                            <ShieldOff className="h-3.5 w-3.5" /> Demote
                          </button>
                        ) : (
                          <button
                            type="button"
                            className="ssm-btn-secondary text-xs py-1.5 px-2.5"
                            disabled={busy}
                            onClick={() => {
                              if (window.confirm(`Grant admin privileges to ${p.name}?`)) {
                                void runAction('grant_admin', p.name);
                              }
                            }}
                          >
                            <Shield className="h-3.5 w-3.5" /> Admin
                          </button>
                        )
                      )}
                      {server.running && server.rcon_port > 0 && p.online_now && (
                        <button
                          type="button"
                          className="ssm-btn-secondary text-xs py-1.5 px-2.5"
                          disabled={busy}
                          onClick={() => void kickPlayer(p)}
                        >
                          <UserMinus className="h-3.5 w-3.5" /> Kick
                        </button>
                      )}
                      {server.running && server.rcon_port > 0 && (
                        p.is_banned && server.template_id !== 'palworld' ? (
                          <button
                            type="button"
                            className="ssm-btn-secondary text-xs py-1.5 px-2.5"
                            disabled={busy}
                            onClick={() => {
                              if (window.confirm(`Unban ${p.name}?`)) {
                                void runAction('unban', actionTarget(p));
                              }
                            }}
                          >
                            <Unlock className="h-3.5 w-3.5" /> Unban
                          </button>
                        ) : !p.is_banned ? (
                          <button
                            type="button"
                            className="ssm-btn-danger text-xs py-1.5 px-2.5"
                            disabled={busy}
                            onClick={() => void banPlayer(p)}
                          >
                            <Ban className="h-3.5 w-3.5" /> Ban
                          </button>
                        ) : null
                      )}
                      <button
                        type="button"
                        className="ssm-btn-secondary text-xs py-1.5 px-2.5"
                        disabled={busy}
                        onClick={() => {
                          if (isEditingNote) {
                            setEditingNoteId(null);
                          } else {
                            setEditingNoteId(p.id);
                            setNoteDraft(p.notes);
                          }
                        }}
                        title="Edit admin note"
                      >
                        <NotebookPen className="h-3.5 w-3.5" /> Note
                      </button>
                      <button
                        type="button"
                        className="ssm-btn-secondary text-xs py-1.5 px-2.5"
                        disabled={busy}
                        onClick={() => void removePlayerRecord(p)}
                        title="Remove from SSM saved player list"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>

                  {isEditingNote ? (
                    <div className="flex flex-wrap items-center gap-2 pl-13">
                      <input
                        className="ssm-input text-xs py-1.5 flex-1 min-w-[220px]"
                        placeholder="Add an admin note (e.g. Base at Rosewood, Discord handle)..."
                        value={noteDraft}
                        onChange={(e) => setNoteDraft(e.target.value)}
                      />
                      <button
                        type="button"
                        className="ssm-btn-primary text-xs py-1.5 px-3"
                        disabled={busy}
                        onClick={() => void savePlayerNote(p.id)}
                      >
                        <Check className="h-3.5 w-3.5" /> Save Note
                      </button>
                      <button
                        type="button"
                        className="ssm-btn-secondary text-xs py-1.5 px-3"
                        disabled={busy}
                        onClick={() => setEditingNoteId(null)}
                      >
                        Cancel
                      </button>
                    </div>
                  ) : (
                    p.notes && (
                      <div
                        className="ml-13 rounded-lg px-3 py-1.5 text-xs"
                        style={{ backgroundColor: 'var(--surface-subtle)', color: 'var(--ink)' }}
                      >
                        <span className="font-semibold" style={{ color: 'var(--ink-muted)' }}>
                          Note:{' '}
                        </span>
                        {p.notes}
                      </div>
                    )
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
