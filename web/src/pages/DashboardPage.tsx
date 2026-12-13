import {
  AlertTriangle,
  Box,
  CircleStop,
  Cpu,
  HardDrive,
  MemoryStick,
  Play,
  Plus,
  RefreshCw,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { api, ApiError } from '../api/client';
import type { GameServer, GameTemplate, HostCapacity } from '../api/types';
import { CreateServerModal } from '../components/CreateServerModal';
import { ServerLogo } from '../components/ServerLogo';
import { StatusPill, UsageMeter } from '../components/StatusPill';
import { formatBytes } from '../lib/format';

export function DashboardPage({ onSelectServer }: { onSelectServer: (id: string) => void }) {
  const [servers, setServers] = useState<GameServer[]>([]);
  const [templates, setTemplates] = useState<GameTemplate[]>([]);
  const [capacity, setCapacity] = useState<HostCapacity | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [showCreate, setShowCreate] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [list, tpls, cap] = await Promise.all([
        api.listServers(),
        api.listTemplates(),
        api.hostCapacity(),
      ]);
      setServers(list);
      setTemplates(tpls);
      setCapacity(cap);
      setError(null);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to load fleet status');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 10_000);
    return () => window.clearInterval(timer);
  }, [load]);

  async function togglePower(srv: GameServer) {
    setBusyId(srv.id);
    setError(null);
    try {
      if (srv.running) {
        await api.stopServer(srv.id);
      } else {
        await api.startServer(srv.id);
      }
      await load();
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Power action failed');
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight">Game Servers</h1>
          <p className="text-sm mt-0.5" style={{ color: 'var(--ink-muted)' }}>
            Deploy and manage isolated SteamCMD and Docker dedicated game servers.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button type="button" className="ssm-btn-secondary" onClick={() => void load()}>
            <RefreshCw className="h-4 w-4" /> Refresh
          </button>
          <button type="button" className="ssm-btn-primary" onClick={() => setShowCreate(true)}>
            <Plus className="h-4 w-4" /> New Game Server
          </button>
        </div>
      </div>

      {capacity && (
        <div className="grid grid-cols-2 lg:grid-cols-4 gap-3">
          <div className="ssm-card p-4">
            <div className="flex items-center gap-2 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <Box className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
              Docker Engine
            </div>
            <div className="mt-1.5 text-base font-semibold ssm-metric">
              {capacity.docker.connected ? `v${capacity.docker.version}` : 'Disconnected'}
            </div>
            <div className="text-xs mt-0.5 font-mono" style={{ color: 'var(--ink-muted)' }}>
              {capacity.docker.connected
                ? `${capacity.docker.architecture}, ${capacity.docker.containers_running} running`
                : capacity.docker.error ?? 'Mount /var/run/docker.sock'}
            </div>
          </div>

          <div className="ssm-card p-4">
            <div className="flex items-center gap-2 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <Cpu className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
              Host CPU
            </div>
            <div className="mt-1.5 text-base font-semibold ssm-metric">{capacity.cpu_cores} cores</div>
            <div className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
              {servers.filter((s) => s.running).length} of {servers.length} active
            </div>
          </div>

          <div className="ssm-card p-4">
            <div className="flex items-center gap-2 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <MemoryStick className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
              Host Memory
            </div>
            <div className="mt-1.5 text-base font-semibold ssm-metric">
              {formatBytes(capacity.memory_available_bytes)} free
            </div>
            <div className="text-xs mt-0.5 font-mono" style={{ color: 'var(--ink-muted)' }}>
              of {formatBytes(capacity.memory_total_bytes)}
            </div>
            <UsageMeter
              label="Host memory in use"
              used={capacity.memory_total_bytes - capacity.memory_available_bytes}
              total={capacity.memory_total_bytes}
            />
          </div>

          <div className="ssm-card p-4">
            <div className="flex items-center gap-2 text-xs font-medium" style={{ color: 'var(--ink-muted)' }}>
              <HardDrive className="h-3.5 w-3.5" style={{ color: 'var(--accent)' }} />
              Storage Free
            </div>
            <div className="mt-1.5 text-base font-semibold ssm-metric">
              {formatBytes(capacity.disk_available_bytes)}
            </div>
            <div className="text-xs mt-0.5 font-mono" style={{ color: 'var(--ink-muted)' }}>
              of {formatBytes(capacity.disk_total_bytes)}
            </div>
            <UsageMeter
              label="Host storage in use"
              used={capacity.disk_total_bytes - capacity.disk_available_bytes}
              total={capacity.disk_total_bytes}
            />
          </div>
        </div>
      )}

      {capacity && !capacity.docker.connected && (
        <div
          className="ssm-card p-4 flex items-start gap-3 text-sm"
          style={{ borderColor: 'var(--warn)' }}
        >
          <AlertTriangle className="h-5 w-5 shrink-0 mt-0.5" style={{ color: 'var(--warn)' }} />
          <div>
            <div className="font-semibold">Docker socket unavailable</div>
            <p className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
              {capacity.docker.error ? `${capacity.docker.error.replace(/\.$/, '')}. ` : ''}
              Mount <code>/var/run/docker.sock</code> into the <code>ssm</code> container, then refresh.
            </p>
          </div>
        </div>
      )}

      {error && (
        <p role="alert" className="ssm-alert">
          {error}
        </p>
      )}

      {loading ? (
        <div className="ssm-card p-10 text-center text-sm" style={{ color: 'var(--ink-muted)' }}>
          Loading game servers...
        </div>
      ) : servers.length === 0 ? (
        <div className="ssm-card p-10 text-center space-y-3">
          <h2 className="text-lg font-semibold">No game servers yet</h2>
          <p className="text-sm max-w-md mx-auto" style={{ color: 'var(--ink-muted)' }}>
            Create a Project Zomboid, ARK: Survival Evolved, Palworld, Valheim, or custom Steam/Docker server to get started.
          </p>
          <button type="button" className="ssm-btn-primary" onClick={() => setShowCreate(true)}>
            <Plus className="h-4 w-4" /> New Game Server
          </button>
        </div>
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {servers.map((srv) => {
            return (
              <div key={srv.id} className="ssm-card ssm-card-interactive p-5 flex flex-col justify-between gap-4">
                <div className="space-y-2">
                  <div className="flex items-start justify-between gap-3">
                    <button
                      type="button"
                      onClick={() => onSelectServer(srv.id)}
                      className="flex items-center gap-3.5 text-left cursor-pointer group min-w-0"
                    >
                      <ServerLogo
                        name={srv.name}
                        gameName={srv.game_name}
                        templateId={srv.template_id}
                        logoUrl={srv.logo_url}
                        hasCustomLogo={srv.has_custom_logo}
                        size="md"
                      />
                      <div className="min-w-0">
                        <h2 className="text-base font-semibold group-hover:underline truncate">{srv.name}</h2>
                        <div className="text-xs mt-0.5 truncate" style={{ color: 'var(--ink-muted)' }}>
                          {srv.game_name}
                          {srv.steam_app_id ? ` (AppID ${srv.steam_app_id})` : ''}
                        </div>
                      </div>
                    </button>
                    <StatusPill
                      state={srv.running ? 'running' : srv.task_active ? 'busy' : 'stopped'}
                      label={srv.running ? 'Running' : srv.task_active ? 'Installing' : 'Stopped'}
                    />
                  </div>

                  <div className="flex flex-wrap gap-1.5 pt-1">
                    {srv.ports.slice(0, 4).map((p, idx) => (
                      <span
                        key={idx}
                        className="text-xs font-mono px-2 py-0.5 rounded"
                        style={{ backgroundColor: 'var(--surface-subtle)', color: 'var(--ink-muted)' }}
                      >
                        {p.host_port}/{p.protocol}
                      </span>
                    ))}
                    <span
                      className="text-xs font-mono px-2 py-0.5 rounded"
                      style={{ backgroundColor: 'var(--surface-subtle)', color: 'var(--ink-muted)' }}
                    >
                      {(srv.memory_mb / 1024).toFixed(1)} GB RAM
                    </span>
                  </div>
                </div>

                <div className="flex items-center justify-between gap-2 pt-3 border-t" style={{ borderColor: 'var(--border)' }}>
                  <button
                    type="button"
                    className="ssm-btn-secondary text-xs"
                    disabled={busyId === srv.id || srv.task_active}
                    onClick={() => void togglePower(srv)}
                  >
                    {srv.running ? (
                      <>
                        <CircleStop className="h-3.5 w-3.5" /> Stop
                      </>
                    ) : (
                      <>
                        <Play className="h-3.5 w-3.5" /> Start
                      </>
                    )}
                  </button>
                  <button
                    type="button"
                    className="ssm-btn-primary text-xs"
                    onClick={() => onSelectServer(srv.id)}
                  >
                    Manage
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {showCreate && (
        <CreateServerModal
          templates={templates}
          onClose={() => setShowCreate(false)}
          onCreated={(created) => {
            setShowCreate(false);
            onSelectServer(created.id);
          }}
        />
      )}
    </div>
  );
}
