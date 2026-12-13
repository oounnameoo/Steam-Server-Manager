import {
  Activity,
  AlertTriangle,
  Archive,
  ArrowLeft,
  CircleStop,
  DownloadCloud,
  FolderOpen,
  Play,
  Puzzle,
  RotateCcw,
  RotateCw,
  Settings,
  Skull,
  SlidersHorizontal,
  Terminal,
  Users,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { api, ApiError } from '../api/client';
import type { ContainerStats, GameServer, PlayersResponse, TaskProgress } from '../api/types';
import { BackupsTab } from '../components/BackupsTab';
import { ConsoleTab } from '../components/ConsoleTab';
import { FilesTab } from '../components/FilesTab';
import { GameConfigTab } from '../components/GameConfigTab';
import { MetricsTab } from '../components/MetricsTab';
import { ModsTab } from '../components/ModsTab';
import { PlayersTab } from '../components/PlayersTab';
import { ProgressBanner } from '../components/ProgressBanner';
import { ResetWorldModal, supportsWorldReset } from '../components/ResetWorldModal';
import { ServerLogo } from '../components/ServerLogo';
import { SettingsTab } from '../components/SettingsTab';
import { StatusPill } from '../components/StatusPill';
import { formatBytes, formatDuration } from '../lib/format';

type Tab = 'console' | 'players' | 'metrics' | 'config' | 'mods' | 'files' | 'backups' | 'settings';

export function ServerDetailPage({
  serverId,
  onBack,
}: {
  serverId: string;
  onBack: () => void;
}) {
  const [server, setServer] = useState<GameServer | null>(null);
  const [stats, setStats] = useState<ContainerStats | null>(null);
  const [players, setPlayers] = useState<PlayersResponse | null>(null);
  const [progress, setProgress] = useState<TaskProgress | null>(null);
  const [tab, setTab] = useState<Tab>('console');
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [uploadingLogo, setUploadingLogo] = useState(false);
  const [resetOpen, setResetOpen] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const loadServer = useCallback(async () => {
    try {
      const [srv, task] = await Promise.all([
        api.getServer(serverId),
        api.taskProgress(serverId),
      ]);
      setServer(srv);
      if (task.progress) setProgress(task.progress);
      if (srv.running) {
        const [st, pl] = await Promise.all([
          api.serverStats(serverId),
          api.listPlayers(serverId).catch(() => null),
        ]);
        setStats(st);
        setPlayers(pl);
      } else {
        setStats(null);
        setPlayers(null);
      }
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to load server');
    }
  }, [serverId]);

  useEffect(() => {
    void loadServer();
    const unsub = api.subscribeTaskEvents(serverId, (p) => {
      setProgress(p);
      if (!p.active) {
        void loadServer();
      }
    });
    const timer = window.setInterval(() => void loadServer(), 5000);
    return () => {
      unsub();
      window.clearInterval(timer);
    };
  }, [serverId, loadServer]);

  async function runAction(kind: 'start' | 'stop' | 'restart' | 'kill' | 'install') {
    if (!server) return;
    setBusyAction(kind);
    setError(null);
    try {
      if (kind === 'start') setServer(await api.startServer(server.id));
      else if (kind === 'stop') setServer(await api.stopServer(server.id));
      else if (kind === 'restart') setServer(await api.restartServer(server.id));
      else if (kind === 'kill') setServer(await api.killServer(server.id));
      else if (kind === 'install') await api.installServer(server.id, true);
      await loadServer();
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : `Action ${kind} failed`);
    } finally {
      setBusyAction(null);
    }
  }

  async function handleQuickLogoUpload(file: File) {
    if (!server) return;
    setUploadingLogo(true);
    setError(null);
    try {
      const updated = await api.uploadServerLogo(server.id, file);
      setServer(updated);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to upload server logo');
    } finally {
      setUploadingLogo(false);
    }
  }

  if (!server) {
    return (
      <div className="space-y-4">
        <button type="button" className="ssm-btn-secondary text-xs" onClick={onBack}>
          <ArrowLeft className="h-3.5 w-3.5" /> Back to servers
        </button>
        <div className="ssm-card p-8 text-sm" style={{ color: error ? 'var(--danger)' : 'var(--ink-muted)' }}>
          {error ?? 'Loading server...'}
        </div>
      </div>
    );
  }

  const taskActive = Boolean(progress?.active);

  const tabs: { id: Tab; label: string; icon: typeof Terminal }[] = [
    { id: 'console', label: 'Console & RCON', icon: Terminal },
    { id: 'players', label: players && players.online ? `Players (${players.count})` : 'Players', icon: Users },
    { id: 'metrics', label: 'Metrics', icon: Activity },
    { id: 'config', label: 'Server Config', icon: SlidersHorizontal },
    { id: 'mods', label: 'Mods', icon: Puzzle },
    { id: 'files', label: 'Files', icon: FolderOpen },
    { id: 'backups', label: 'Backups', icon: Archive },
    { id: 'settings', label: 'Container & Runtime', icon: Settings },
  ];

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="space-y-1">
          <button type="button" className="ssm-btn-secondary text-xs py-1 px-2.5 mb-2" onClick={onBack}>
            <ArrowLeft className="h-3.5 w-3.5" /> All servers
          </button>
          <div className="flex items-center gap-3.5">
            <ServerLogo
              name={server.name}
              gameName={server.game_name}
              templateId={server.template_id}
              logoUrl={server.logo_url}
              hasCustomLogo={server.has_custom_logo}
              size="lg"
              uploading={uploadingLogo}
              onQuickUpload={(f) => void handleQuickLogoUpload(f)}
            />
            <div className="min-w-0 space-y-1">
              <div className="flex items-center gap-3 flex-wrap">
                <h1 className="text-2xl font-bold tracking-tight">{server.name}</h1>
                <StatusPill
                  state={server.running ? 'running' : taskActive ? 'busy' : server.oom_killed ? 'failed' : 'stopped'}
                  label={server.running ? 'Running' : taskActive ? 'Updating' : server.oom_killed ? 'Out of memory' : 'Stopped'}
                />
              </div>
              <p className="text-xs flex flex-wrap gap-x-3 gap-y-0.5" style={{ color: 'var(--ink-muted)' }}>
                <span>{server.game_name}</span>
                {server.steam_app_id ? <span className="font-mono">AppID {server.steam_app_id}</span> : null}
                <span className="font-mono truncate max-w-full">{server.docker_image}</span>
              </p>
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {!server.running ? (
            <button
              type="button"
              className="ssm-btn-primary"
              disabled={busyAction !== null || taskActive}
              onClick={() => void runAction('start')}
            >
              <Play className="h-4 w-4" /> {busyAction === 'start' ? 'Starting...' : 'Start'}
            </button>
          ) : (
            <>
              <button
                type="button"
                className="ssm-btn-secondary"
                disabled={busyAction !== null}
                onClick={() => void runAction('stop')}
              >
                <CircleStop className="h-4 w-4" /> {busyAction === 'stop' ? 'Stopping...' : 'Stop'}
              </button>
              <button
                type="button"
                className="ssm-btn-secondary"
                disabled={busyAction !== null}
                onClick={() => void runAction('restart')}
              >
                <RotateCw className="h-4 w-4" /> Restart
              </button>
              <button
                type="button"
                className="ssm-btn-danger"
                disabled={busyAction !== null}
                onClick={() => void runAction('kill')}
              >
                <Skull className="h-4 w-4" /> Kill
              </button>
            </>
          )}

          <button
            type="button"
            className="ssm-btn-secondary"
            disabled={busyAction !== null || taskActive || server.running}
            title={server.running ? 'Stop server before pulling Steam updates' : 'Install or update via SteamCMD / Docker'}
            onClick={() => void runAction('install')}
          >
            <DownloadCloud className="h-4 w-4" />
            {server.installed ? 'Pull Steam Update' : 'Install Game Files'}
          </button>

          {server.installed && supportsWorldReset(server.template_id) && (
            <button
              type="button"
              className="ssm-btn-secondary"
              disabled={busyAction !== null || taskActive}
              title="Reset world save without recreating server or losing mods/config"
              onClick={() => {
                setNotice(null);
                setError(null);
                setResetOpen(true);
              }}
            >
              <RotateCcw className="h-4 w-4" />
              Reset World
            </button>
          )}
        </div>
      </div>

      {notice && (
        <div
          className="ssm-card px-4 py-3 text-sm font-medium flex items-center justify-between gap-3"
          style={{ color: 'var(--ok)', borderColor: 'var(--ok)' }}
        >
          <span>{notice}</span>
          <button
            type="button"
            className="text-xs underline cursor-pointer"
            style={{ color: 'var(--ink-muted)' }}
            onClick={() => setNotice(null)}
          >
            Dismiss
          </button>
        </div>
      )}

      {progress && (progress.active || progress.stage === 'failed' || progress.stage === 'completed') && (
        <ProgressBanner progress={progress} />
      )}

      {server.oom_killed && !server.running && (
        <div
          className="ssm-card p-4 flex items-start gap-3 text-sm"
          style={{ borderColor: 'var(--danger)' }}
        >
          <AlertTriangle className="h-5 w-5 shrink-0 mt-0.5" style={{ color: 'var(--danger)' }} />
          <div>
            <div className="font-semibold">Server ran out of memory (OOM killed)</div>
            <p className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
              Docker stopped the container because it exceeded its {(server.memory_mb / 1024).toFixed(1)} GB RAM limit.
              Increase the RAM limit in Container &amp; Runtime and start the server again.
            </p>
          </div>
        </div>
      )}

      {error && (
        <p role="alert" className="ssm-alert">
          {error}
        </p>
      )}

      {stats && stats.online && (
        <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-3">
          <div className="ssm-card px-4 py-3">
            <div className="text-xs" style={{ color: 'var(--ink-muted)' }}>Players Online</div>
            <div className="font-mono font-semibold text-base mt-0.5 ssm-metric">
              {players && players.online
                ? `${players.count}${players.max_players ? ` / ${players.max_players}` : ''}`
                : '—'}
            </div>
          </div>
          <div className="ssm-card px-4 py-3">
            <div className="text-xs" style={{ color: 'var(--ink-muted)' }}>CPU Usage</div>
            <div className="font-mono font-semibold text-base mt-0.5 ssm-metric">{stats.cpu_percent.toFixed(1)}%</div>
          </div>
          <div className="ssm-card px-4 py-3">
            <div className="text-xs" style={{ color: 'var(--ink-muted)' }}>Memory</div>
            <div className="font-mono font-semibold text-base mt-0.5 ssm-metric">
              {formatBytes(stats.memory_bytes)}
              {stats.memory_limit_bytes > 0 ? ` (${stats.memory_percent.toFixed(0)}%)` : ''}
            </div>
          </div>
          <div className="ssm-card px-4 py-3">
            <div className="text-xs" style={{ color: 'var(--ink-muted)' }}>Network In</div>
            <div className="font-mono font-semibold text-base mt-0.5 ssm-metric">{formatBytes(stats.net_rx_bytes)}</div>
          </div>
          <div className="ssm-card px-4 py-3">
            <div className="text-xs" style={{ color: 'var(--ink-muted)' }}>Network Out</div>
            <div className="font-mono font-semibold text-base mt-0.5 ssm-metric">{formatBytes(stats.net_tx_bytes)}</div>
          </div>
          <div className="ssm-card px-4 py-3">
            <div className="text-xs" style={{ color: 'var(--ink-muted)' }}>Session Uptime</div>
            <div className="font-mono font-semibold text-base mt-0.5 ssm-metric">
              {server.started_at
                ? formatDuration(Math.max(0, (Date.now() - new Date(server.started_at).getTime()) / 1000))
                : '—'}
            </div>
          </div>
        </div>
      )}

      <div
        className="inline-flex flex-wrap gap-1 p-1 rounded-xl border"
        style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
        role="tablist"
        aria-label="Server sections"
        onKeyDown={(e) => {
          // Arrow keys move between tabs, as the ARIA tabs pattern expects.
          const idx = tabs.findIndex((t) => t.id === tab);
          let next = -1;
          if (e.key === 'ArrowRight') next = (idx + 1) % tabs.length;
          else if (e.key === 'ArrowLeft') next = (idx - 1 + tabs.length) % tabs.length;
          else if (e.key === 'Home') next = 0;
          else if (e.key === 'End') next = tabs.length - 1;
          if (next < 0) return;
          e.preventDefault();
          setTab(tabs[next].id);
          document.getElementById(`server-tab-${tabs[next].id}`)?.focus();
        }}
      >
        {tabs.map((t) => {
          const Icon = t.icon;
          const active = tab === t.id;
          return (
            <button
              key={t.id}
              id={`server-tab-${t.id}`}
              type="button"
              role="tab"
              aria-selected={active}
              aria-controls="server-tabpanel"
              tabIndex={active ? 0 : -1}
              onClick={() => setTab(t.id)}
              className="inline-flex items-center gap-2 px-3.5 py-2 rounded-lg text-sm font-medium transition-colors cursor-pointer"
              style={{
                backgroundColor: active ? 'var(--surface)' : 'transparent',
                color: active ? 'var(--accent)' : 'var(--ink-muted)',
                boxShadow: active ? '0 0 0 1px var(--border)' : undefined,
              }}
            >
              <Icon className="h-4 w-4" />
              {t.label}
            </button>
          );
        })}
      </div>

      <div id="server-tabpanel" role="tabpanel" aria-labelledby={`server-tab-${tab}`}>
      {tab === 'console' && <ConsoleTab server={server} />}
      {tab === 'players' && <PlayersTab server={server} />}
      {tab === 'metrics' && <MetricsTab server={server} />}
      {tab === 'config' && <GameConfigTab server={server} onSaved={() => void loadServer()} />}
      {tab === 'mods' && <ModsTab server={server} taskActive={taskActive} />}
      {tab === 'files' && <FilesTab server={server} />}
      {tab === 'backups' && <BackupsTab server={server} taskActive={taskActive} />}
      {tab === 'settings' && (
        <SettingsTab
          server={server}
          onSaved={(u) => setServer(u)}
          onDeleted={onBack}
          onRequestResetWorld={() => {
            setNotice(null);
            setError(null);
            setResetOpen(true);
          }}
        />
      )}
      </div>

      {resetOpen && (
        <ResetWorldModal
          server={server}
          onClose={() => setResetOpen(false)}
          onResetComplete={(res) => {
            setResetOpen(false);
            setNotice(res.message);
            void loadServer();
          }}
        />
      )}
    </div>
  );
}
