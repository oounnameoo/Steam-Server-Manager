import { Image as ImageIcon, Plus, RotateCcw, Save, Trash2, Upload } from 'lucide-react';
import { useRef, useState, type FormEvent } from 'react';
import { api, ApiError } from '../api/client';
import type { GameServer, PortMapping } from '../api/types';
import { ServerLogo } from './ServerLogo';
import { supportsWorldReset } from './ResetWorldModal';

export function SettingsTab({
  server,
  onSaved,
  onDeleted,
  onRequestResetWorld,
}: {
  server: GameServer;
  onSaved: (updated: GameServer) => void;
  onDeleted: () => void;
  onRequestResetWorld?: () => void;
}) {
  const [name, setName] = useState(server.name);
  const [steamAppId, setSteamAppId] = useState(server.steam_app_id);
  const [steamBranch, setSteamBranch] = useState(server.steam_branch);
  const [workshopAppId, setWorkshopAppId] = useState(server.workshop_app_id);
  const [dockerImage, setDockerImage] = useState(server.docker_image);
  const [dataMount, setDataMount] = useState(server.data_mount);
  const [startCommand, setStartCommand] = useState(server.start_command);
  const [stopCommand, setStopCommand] = useState(server.stop_command);
  const [memoryMb, setMemoryMb] = useState(server.memory_mb);
  const [cpuLimit, setCpuLimit] = useState(server.cpu_limit);
  const [rconPort, setRconPort] = useState(server.rcon_port);
  const [rconPassword, setRconPassword] = useState(server.rcon_password);
  const [autoStart, setAutoStart] = useState(server.auto_start);
  const [ports, setPorts] = useState<PortMapping[]>(server.ports);
  const [envPairs, setEnvPairs] = useState<[string, string][]>(Object.entries(server.env));
  const [busy, setBusy] = useState(false);
  const [logoBusy, setLogoBusy] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const logoInputRef = useRef<HTMLInputElement>(null);

  async function onUploadLogo(file: File | undefined) {
    if (!file) return;
    setLogoBusy(true);
    setError(null);
    setSaved(null);
    try {
      const updated = await api.uploadServerLogo(server.id, file);
      onSaved(updated);
      setSaved('Custom server logo updated.');
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to upload server logo');
    } finally {
      setLogoBusy(false);
    }
  }

  async function onResetLogo() {
    setLogoBusy(true);
    setError(null);
    setSaved(null);
    try {
      const updated = await api.deleteServerLogo(server.id);
      onSaved(updated);
      setSaved('Reverted to default game artwork.');
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to reset server logo');
    } finally {
      setLogoBusy(false);
    }
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    setSaved(null);
    try {
      const env: Record<string, string> = {};
      for (const [k, v] of envPairs) {
        if (k.trim()) env[k.trim()] = v;
      }
      const updated = await api.updateServer(server.id, {
        name: name.trim(),
        steam_app_id: steamAppId.trim(),
        steam_branch: steamBranch.trim(),
        workshop_app_id: workshopAppId.trim(),
        docker_image: dockerImage.trim(),
        data_mount: dataMount.trim() || '/data',
        start_command: startCommand,
        stop_command: stopCommand,
        memory_mb: Number(memoryMb) || 4096,
        cpu_limit: Number(cpuLimit) || 0,
        rcon_port: Number(rconPort) || 0,
        rcon_password: rconPassword,
        auto_start: autoStart,
        ports,
        env,
      });
      onSaved(updated);
      setSaved('Changes saved. RCON settings were synced with the game config; restart the server to apply container updates.');
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to save settings');
    } finally {
      setBusy(false);
    }
  }

  async function deleteServer() {
    if (!window.confirm(`Permanently delete "${server.name}" and all its server files?`)) return;
    setBusy(true);
    try {
      await api.deleteServer(server.id);
      onDeleted();
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to delete server');
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} className="space-y-6">
      <div className="ssm-card p-5 flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-center gap-4 min-w-0">
          <ServerLogo
            name={server.name}
            gameName={server.game_name}
            templateId={server.template_id}
            logoUrl={server.logo_url}
            hasCustomLogo={server.has_custom_logo}
            size="lg"
          />
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <ImageIcon className="h-4 w-4" style={{ color: 'var(--accent)' }} />
              <h3 className="font-semibold text-base">Server Logo</h3>
            </div>
            <p className="text-xs mt-1" style={{ color: 'var(--ink-muted)' }}>
              {server.has_custom_logo
                ? 'Using your custom uploaded logo across the dashboard and server header.'
                : server.logo_url
                  ? 'Using automatic Steam game artwork. Upload any PNG, JPG, WebP, or GIF (up to 2 MB) to customize.'
                  : 'Upload a custom PNG, JPG, WebP, or GIF logo (up to 2 MB) for this server.'}
            </p>
          </div>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          <input
            ref={logoInputRef}
            type="file"
            accept="image/png,image/jpeg,image/webp,image/gif"
            className="hidden"
            onChange={(e) => {
              void onUploadLogo(e.target.files?.[0]);
              e.target.value = '';
            }}
          />
          <button
            type="button"
            className="ssm-btn-secondary text-xs"
            disabled={logoBusy}
            onClick={() => logoInputRef.current?.click()}
          >
            <Upload className="h-3.5 w-3.5" />
            {logoBusy ? 'Uploading...' : server.has_custom_logo ? 'Change Logo' : 'Upload Logo'}
          </button>
          {server.has_custom_logo && (
            <button
              type="button"
              className="ssm-btn-secondary text-xs"
              disabled={logoBusy}
              onClick={() => void onResetLogo()}
            >
              <RotateCcw className="h-3.5 w-3.5" /> Reset
            </button>
          )}
        </div>
      </div>

      <div className="ssm-card p-5 space-y-4">
        <div>
          <h3 className="font-semibold text-base">Container &amp; Runtime</h3>
          <p className="text-xs mt-1" style={{ color: 'var(--ink-muted)' }}>
            Docker container image, SteamCMD branch, RAM/CPU limits, and host ports. For in-game rules (server password,
            max players, PVP, Lua checksum), use <strong>Server Config</strong>; for Steam Workshop mods, use{' '}
            <strong>Mods</strong>.
          </p>
        </div>
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">Panel Label (SSM Dashboard)</label>
            <input className="ssm-input" required value={name} onChange={(e) => setName(e.target.value)} />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">Docker Image</label>
            <input
              className="ssm-input font-mono"
              required
              value={dockerImage}
              onChange={(e) => setDockerImage(e.target.value)}
            />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">Steam AppID</label>
            <input className="ssm-input font-mono" value={steamAppId} onChange={(e) => setSteamAppId(e.target.value)} />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">Steam Branch</label>
            <input className="ssm-input font-mono" value={steamBranch} onChange={(e) => setSteamBranch(e.target.value)} />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">Workshop Game AppID</label>
            <input
              className="ssm-input font-mono"
              value={workshopAppId}
              onChange={(e) => setWorkshopAppId(e.target.value)}
            />
            <p className="text-[11px]" style={{ color: 'var(--ink-muted)' }}>
              Used by the Mods tab when downloading Steam Workshop items.
            </p>
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">RAM Limit (MB)</label>
            <input
              className="ssm-input font-mono"
              type="number"
              min={256}
              step={256}
              value={memoryMb}
              onChange={(e) => setMemoryMb(Number(e.target.value))}
            />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">CPU Limit (cores, 0 = unlimited)</label>
            <input
              className="ssm-input font-mono"
              type="number"
              min={0}
              step={0.5}
              value={cpuLimit}
              onChange={(e) => setCpuLimit(Number(e.target.value))}
            />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">Container Data Mount</label>
            <input className="ssm-input font-mono" value={dataMount} onChange={(e) => setDataMount(e.target.value)} />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">Graceful RCON Stop Command</label>
            <input className="ssm-input font-mono" value={stopCommand} onChange={(e) => setStopCommand(e.target.value)} />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">RCON Port (0 = off)</label>
            <input
              className="ssm-input font-mono"
              type="number"
              min={0}
              max={65535}
              value={rconPort}
              onChange={(e) => setRconPort(Number(e.target.value))}
            />
          </div>
          <div className="space-y-1.5">
            <label className="text-xs font-medium block">RCON Password</label>
            <input
              className="ssm-input font-mono"
              value={rconPassword}
              onChange={(e) => setRconPassword(e.target.value)}
            />
            <p className="text-[11px]" style={{ color: 'var(--ink-muted)' }}>
              Synced automatically with Server Config when a game .ini exists.
            </p>
          </div>
        </div>

        <div className="space-y-1.5">
          <label className="text-xs font-medium block">Start Command</label>
          <textarea
            className="ssm-input font-mono text-xs"
            rows={3}
            value={startCommand}
            onChange={(e) => setStartCommand(e.target.value)}
          />
        </div>

        <label className="flex items-center gap-2 text-sm cursor-pointer">
          <input type="checkbox" checked={autoStart} onChange={(e) => setAutoStart(e.target.checked)} />
          <span>Restart container automatically on host reboot (`unless-stopped`)</span>
        </label>
      </div>

      <div className="ssm-card p-5 space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="font-semibold text-base">Ports & Environment</h3>
          <div className="flex gap-2">
            <button
              type="button"
              className="ssm-btn-secondary text-xs py-1 px-2"
              onClick={() =>
                setPorts([...ports, { host_port: 27015, container_port: 27015, protocol: 'udp', label: 'Port' }])
              }
            >
              <Plus className="h-3.5 w-3.5" /> Port
            </button>
            <button
              type="button"
              className="ssm-btn-secondary text-xs py-1 px-2"
              onClick={() => setEnvPairs([...envPairs, ['', '']])}
            >
              <Plus className="h-3.5 w-3.5" /> Env Var
            </button>
          </div>
        </div>

        {ports.map((p, idx) => (
          <div key={idx} className="grid grid-cols-12 gap-2 items-center">
            <input
              className="ssm-input font-mono col-span-3"
              type="number"
              value={p.host_port}
              onChange={(e) => {
                const next = [...ports];
                next[idx] = { ...p, host_port: Number(e.target.value) };
                setPorts(next);
              }}
            />
            <input
              className="ssm-input font-mono col-span-3"
              type="number"
              value={p.container_port}
              onChange={(e) => {
                const next = [...ports];
                next[idx] = { ...p, container_port: Number(e.target.value) };
                setPorts(next);
              }}
            />
            <select
              className="ssm-input col-span-2"
              value={p.protocol}
              onChange={(e) => {
                const next = [...ports];
                next[idx] = { ...p, protocol: e.target.value };
                setPorts(next);
              }}
            >
              <option value="udp">UDP</option>
              <option value="tcp">TCP</option>
            </select>
            <input
              className="ssm-input col-span-3"
              value={p.label}
              onChange={(e) => {
                const next = [...ports];
                next[idx] = { ...p, label: e.target.value };
                setPorts(next);
              }}
            />
            <button
              type="button"
              className="ssm-btn-secondary p-2 col-span-1"
              onClick={() => setPorts(ports.filter((_, i) => i !== idx))}
            >
              <Trash2 className="h-3.5 w-3.5" />
            </button>
          </div>
        ))}

        {envPairs.map(([k, v], idx) => (
          <div key={idx} className="grid grid-cols-12 gap-2 items-center">
            <input
              className="ssm-input font-mono col-span-5"
              value={k}
              placeholder="KEY"
              onChange={(e) => {
                const next = [...envPairs];
                next[idx] = [e.target.value, v];
                setEnvPairs(next);
              }}
            />
            <input
              className="ssm-input font-mono col-span-6"
              value={v}
              placeholder="Value"
              onChange={(e) => {
                const next = [...envPairs];
                next[idx] = [k, e.target.value];
                setEnvPairs(next);
              }}
            />
            <button
              type="button"
              className="ssm-btn-secondary p-2 col-span-1"
              onClick={() => setEnvPairs(envPairs.filter((_, i) => i !== idx))}
            >
              <Trash2 className="h-3.5 w-3.5" />
            </button>
          </div>
        ))}
      </div>

      {server.installed && supportsWorldReset(server.template_id) && onRequestResetWorld && (
        <div className="ssm-card p-5 flex flex-wrap items-center justify-between gap-4">
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <RotateCcw className="h-4 w-4" style={{ color: 'var(--danger)' }} />
              <h3 className="font-semibold text-base">World Reset</h3>
            </div>
            <p className="text-xs mt-1" style={{ color: 'var(--ink-muted)' }}>
              Start a fresh map without recreating this server. Keeps your installed mods, config files, and optional
              player accounts/characters, with an automatic pre-reset backup.
            </p>
          </div>
          <button
            type="button"
            className="ssm-btn-danger text-xs shrink-0"
            disabled={busy}
            onClick={onRequestResetWorld}
          >
            <RotateCcw className="h-3.5 w-3.5" /> Reset World
          </button>
        </div>
      )}

      {saved && (
        <p className="text-sm font-medium" style={{ color: 'var(--ok)' }}>
          {saved}
        </p>
      )}
      {error && (
        <p role="alert" className="ssm-alert">
          {error}
        </p>
      )}

      <div className="flex flex-wrap items-center justify-between gap-3">
        <button type="button" className="ssm-btn-danger" onClick={() => void deleteServer()} disabled={busy}>
          <Trash2 className="h-4 w-4" /> Delete Server
        </button>
        <button type="submit" className="ssm-btn-primary" disabled={busy}>
          <Save className="h-4 w-4" /> {busy ? 'Saving...' : 'Save changes'}
        </button>
      </div>
    </form>
  );
}
