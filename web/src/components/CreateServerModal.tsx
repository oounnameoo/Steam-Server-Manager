import { AlertTriangle, CheckCircle2, Plus, Search, Sparkles, Trash2, X } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { api, ApiError } from '../api/client';
import type { GameServer, GameTemplate, PortMapping, SteamLookupResult } from '../api/types';
import { ServerLogo } from './ServerLogo';

interface CreateServerModalProps {
  templates: GameTemplate[];
  onClose: () => void;
  onCreated: (server: GameServer) => void;
}

export function CreateServerModal({ templates, onClose, onCreated }: CreateServerModalProps) {
  const first = templates[0];
  const [selectedId, setSelectedId] = useState(first?.id ?? 'project_zomboid');
  const selected = templates.find((t) => t.id === selectedId) ?? first;

  const [name, setName] = useState(first ? `${first.name} Server` : 'My Game Server');
  const [gameName, setGameName] = useState(first?.name ?? '');
  const [steamAppId, setSteamAppId] = useState(first?.steam_app_id ?? '');
  const [steamBranch, setSteamBranch] = useState('');
  const [workshopAppId, setWorkshopAppId] = useState(first?.workshop_app_id ?? '');
  const [workshopText, setWorkshopText] = useState('');
  const [dockerImage, setDockerImage] = useState(first?.docker_image ?? 'cm2network/steamcmd:latest');
  const [dataMount, setDataMount] = useState(first?.data_mount ?? '/data');
  const [startCommand, setStartCommand] = useState(first?.start_command ?? '');
  const [stopSignal, setStopSignal] = useState(first?.stop_signal ?? 'SIGTERM');
  const [stopCommand, setStopCommand] = useState(first?.stop_command ?? '');
  const [memoryMb, setMemoryMb] = useState(first?.default_memory_mb ?? 4096);
  const [serverPassword, setServerPassword] = useState('');
  const [rconPort, setRconPort] = useState(first?.default_rcon_port ?? 0);
  const [rconPassword, setRconPassword] = useState(first?.default_env?.ADMIN_PASSWORD ?? '');
  const [ports, setPorts] = useState<PortMapping[]>(first?.ports ?? []);
  const [envPairs, setEnvPairs] = useState<[string, string][]>(
    Object.entries(first?.default_env ?? {}),
  );
  const [installNow, setInstallNow] = useState(true);
  const [lookupInput, setLookupInput] = useState('');
  const [lookupBusy, setLookupBusy] = useState(false);
  const [lookupResult, setLookupResult] = useState<SteamLookupResult | null>(null);
  const [lookupError, setLookupError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  function pickTemplate(tpl: GameTemplate) {
    setSelectedId(tpl.id);
    setName(tpl.id.startsWith('custom') ? 'Custom Game Server' : `${tpl.name} Server`);
    setGameName(tpl.name);
    setSteamAppId(tpl.steam_app_id);
    setSteamBranch('');
    setWorkshopAppId(tpl.workshop_app_id);
    setDockerImage(tpl.docker_image);
    setDataMount(tpl.data_mount);
    setStartCommand(tpl.start_command);
    setStopSignal(tpl.stop_signal);
    setStopCommand(tpl.stop_command);
    setMemoryMb(tpl.default_memory_mb);
    setRconPort(tpl.default_rcon_port);
    setRconPassword(tpl.default_env.ADMIN_PASSWORD ?? '');
    setPorts(tpl.ports.map((p) => ({ ...p })));
    setEnvPairs(Object.entries(tpl.default_env));
    setLookupResult(null);
    setLookupError(null);
    setError(null);
  }

  async function runSteamLookup(override?: string) {
    const query = (override ?? (lookupInput.trim() || steamAppId.trim())).trim();
    if (!query) return;
    setLookupBusy(true);
    setLookupError(null);
    setError(null);
    try {
      const res = await api.lookupSteamApp(query);
      setLookupResult(res);
      setLookupInput(res.steam_app_id);
      if (res.template_id && res.template_id !== 'custom_steam') {
        setSelectedId(res.template_id);
      }
      setName(res.name);
      setGameName(res.game_name);
      setSteamAppId(res.steam_app_id);
      setSteamBranch('');
      setWorkshopAppId(res.workshop_app_id);
      setDockerImage(res.docker_image);
      setDataMount(res.data_mount || '/data');
      setStartCommand(res.start_command);
      setStopSignal(res.stop_signal || 'SIGTERM');
      setStopCommand(res.stop_command);
      setMemoryMb(res.default_memory_mb);
      setRconPort(res.default_rcon_port);
      setRconPassword(res.default_env.RCON_PASSWORD ?? res.default_env.ADMIN_PASSWORD ?? '');
      setPorts(res.ports.map((p) => ({ ...p })));
      setEnvPairs(Object.entries(res.default_env));
    } catch (err) {
      setLookupResult(null);
      setLookupError(err instanceof ApiError ? err.detail : 'Steam AppID lookup failed');
    } finally {
      setLookupBusy(false);
    }
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const env: Record<string, string> = {};
      for (const [k, v] of envPairs) {
        if (k.trim()) env[k.trim()] = v;
      }
      const workshop_ids = workshopText
        .split(/[\s,;]+/)
        .map((s) => s.trim())
        .filter(Boolean);

      const created = await api.createServer({
        name: name.trim(),
        template_id: selectedId,
        game_name: gameName.trim() || selected?.name || 'Game Server',
        steam_app_id: steamAppId.trim(),
        steam_branch: steamBranch.trim(),
        workshop_app_id: workshopAppId.trim(),
        workshop_ids,
        docker_image: dockerImage.trim(),
        data_mount: dataMount.trim() || '/data',
        start_command: startCommand,
        stop_signal: stopSignal || selected?.stop_signal || 'SIGTERM',
        stop_command: stopCommand,
        ports,
        env,
        memory_mb: Number(memoryMb) || 4096,
        rcon_port: Number(rconPort) || 0,
        rcon_password: rconPassword,
        install_now: installNow,
      });
      if (serverPassword.trim()) {
        const passKey =
          selectedId === 'project_zomboid'
            ? 'Password'
            : selectedId === 'valheim'
              ? 'SERVER_PASSWORD'
              : 'ServerPassword';
        await api.saveGameConfig(created.id, { [passKey]: serverPassword.trim() }).catch(() => {});
      }
      onCreated(created);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : 'Failed to create server');
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4 overflow-y-auto">
      <div className="ssm-card w-full max-w-3xl max-h-[90vh] flex flex-col overflow-hidden shadow-xl">
        <div
          className="flex items-center justify-between px-6 py-4 border-b"
          style={{ borderColor: 'var(--border)' }}
        >
          <div>
            <h2 className="text-lg font-semibold">New Game Server</h2>
            <p className="text-xs mt-0.5" style={{ color: 'var(--ink-muted)' }}>
              Choose a Steam game template or bring any Steam AppID / Docker image.
            </p>
          </div>
          <button type="button" onClick={onClose} className="ssm-btn-secondary p-1.5" aria-label="Close">
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={submit} className="overflow-y-auto p-6 space-y-6">
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
            {templates.map((tpl) => {
              const active = tpl.id === selectedId;
              return (
                <button
                  key={tpl.id}
                  type="button"
                  onClick={() => pickTemplate(tpl)}
                  className="text-left p-3 rounded-lg border transition-colors cursor-pointer"
                  style={{
                    backgroundColor: active ? 'var(--accent-soft)' : 'var(--surface)',
                    borderColor: active ? 'var(--accent)' : 'var(--border)',
                  }}
                >
                  <div className="flex items-center gap-2.5">
                    <ServerLogo
                      name={tpl.name}
                      templateId={tpl.id}
                      logoUrl={tpl.logo_url}
                      size="sm"
                    />
                    <div className="min-w-0 flex-1">
                      <div className="font-semibold text-sm truncate">{tpl.name}</div>
                      {tpl.steam_app_id && (
                        <span
                          className="inline-block text-[11px] font-mono px-1.5 py-0.5 rounded mt-0.5"
                          style={{ backgroundColor: 'var(--surface-subtle)', color: 'var(--ink-muted)' }}
                        >
                          AppID {tpl.steam_app_id}
                        </span>
                      )}
                    </div>
                  </div>
                  <p className="text-xs mt-1 line-clamp-2" style={{ color: 'var(--ink-muted)' }}>
                    {tpl.summary}
                  </p>
                  <div className="text-[11px] mt-2" style={{ color: 'var(--ink-muted)' }}>
                    ~{tpl.disk_hint_gb} GB disk, {(tpl.default_memory_mb / 1024).toFixed(0)} GB RAM
                  </div>
                </button>
              );
            })}
          </div>

          {selectedId === 'custom_steam' && (
            <div
              className="rounded-xl border p-4 space-y-3"
              style={{ backgroundColor: 'var(--surface-subtle)', borderColor: 'var(--border)' }}
            >
              <div className="flex items-center gap-2">
                <Sparkles className="h-4 w-4" style={{ color: 'var(--accent)' }} />
                <span className="text-sm font-semibold">Auto-Fill from Steam AppID Database</span>
              </div>
              <p className="text-xs" style={{ color: 'var(--ink-muted)' }}>
                Enter a Dedicated Server AppID, a client Game AppID, or a Steam Store URL to automatically query
                ports, RAM, start command, branches, and game logo.
              </p>
              <div className="flex flex-col sm:flex-row gap-2">
                <input
                  className="ssm-input font-mono text-xs flex-1"
                  placeholder="e.g. 294420 (7 Days to Die), 1690800 (Satisfactory), 258550 (Rust), or Steam Store URL"
                  value={lookupInput}
                  disabled={lookupBusy}
                  onChange={(e) => setLookupInput(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      void runSteamLookup();
                    }
                  }}
                />
                <button
                  type="button"
                  className="ssm-btn-primary text-xs shrink-0"
                  disabled={lookupBusy || !(lookupInput.trim() || steamAppId.trim())}
                  onClick={() => void runSteamLookup()}
                >
                  <Search className="h-3.5 w-3.5" />
                  {lookupBusy ? 'Querying...' : 'Auto-Fill'}
                </button>
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="text-[11px]" style={{ color: 'var(--ink-muted)' }}>Quick lookup:</span>
                {[
                  { label: '7 Days to Die', id: '294420' },
                  { label: 'Satisfactory', id: '1690800' },
                  { label: 'Rust', id: '258550' },
                  { label: 'CS2', id: '730' },
                  { label: "Garry's Mod", id: '4020' },
                  { label: 'Core Keeper', id: '1963720' },
                  { label: 'V Rising', id: '1829350' },
                ].map((q) => (
                  <button
                    key={q.id}
                    type="button"
                    disabled={lookupBusy}
                    onClick={() => {
                      setLookupInput(q.id);
                      void runSteamLookup(q.id);
                    }}
                    className="text-[11px] px-2 py-0.5 rounded-full border cursor-pointer hover:opacity-85"
                    style={{ backgroundColor: 'var(--surface)', borderColor: 'var(--border)' }}
                  >
                    {q.label} <span className="font-mono opacity-70">{q.id}</span>
                  </button>
                ))}
              </div>
              {lookupError && (
                <p role="alert" className="text-xs font-medium" style={{ color: 'var(--danger)' }}>
                  {lookupError}
                </p>
              )}
            </div>
          )}

          {lookupResult && (
            <div
              className="rounded-xl border p-4 space-y-2.5"
              style={{
                backgroundColor: 'var(--surface)',
                borderColor: lookupResult.windows_only ? 'var(--warn)' : 'var(--ok)',
              }}
            >
              <div className="flex items-start gap-3">
                <ServerLogo
                  name={lookupResult.game_name}
                  templateId={lookupResult.template_id}
                  logoUrl={lookupResult.logo_url}
                  size="md"
                />
                <div className="min-w-0 flex-1 space-y-1">
                  <div className="flex items-center gap-2 flex-wrap">
                    <span className="font-semibold text-sm">{lookupResult.game_name}</span>
                    <span
                      className="inline-flex items-center gap-1 text-[11px] font-medium px-2 py-0.5 rounded-full"
                      style={{
                        backgroundColor:
                          lookupResult.source === 'curated' ? 'rgba(16, 185, 129, 0.14)' : 'var(--accent-soft)',
                        color: lookupResult.source === 'curated' ? 'var(--ok)' : 'var(--accent)',
                      }}
                    >
                      <CheckCircle2 className="h-3 w-3" />
                      {lookupResult.source === 'curated' ? 'Curated Server Profile' : 'Live Steam PICS Database'}
                    </span>
                    {lookupResult.matched_client_app_id && (
                      <span
                        className="text-[11px] font-mono px-2 py-0.5 rounded-full"
                        style={{ backgroundColor: 'var(--surface-subtle)', color: 'var(--ink-muted)' }}
                      >
                        Client {lookupResult.query_app_id} → Server {lookupResult.steam_app_id}
                      </span>
                    )}
                  </div>
                  <p className="text-xs" style={{ color: 'var(--ink-muted)' }}>
                    {lookupResult.summary}
                  </p>
                </div>
              </div>

              {lookupResult.branches.length > 0 && (
                <div className="flex flex-wrap items-center gap-1.5 pt-1">
                  <span className="text-[11px]" style={{ color: 'var(--ink-muted)' }}>Steam branches:</span>
                  {lookupResult.branches.map((b) => (
                    <button
                      key={b}
                      type="button"
                      onClick={() => setSteamBranch(b === 'public' ? '' : b)}
                      className="text-[11px] font-mono px-2 py-0.5 rounded border cursor-pointer"
                      style={{
                        backgroundColor:
                          (b === 'public' && !steamBranch) || steamBranch === b
                            ? 'var(--accent-soft)'
                            : 'var(--surface-subtle)',
                        borderColor:
                          (b === 'public' && !steamBranch) || steamBranch === b
                            ? 'var(--accent)'
                            : 'var(--border)',
                        color:
                          (b === 'public' && !steamBranch) || steamBranch === b
                            ? 'var(--accent)'
                            : 'var(--ink-muted)',
                      }}
                    >
                      {b}
                    </button>
                  ))}
                </div>
              )}

              {lookupResult.warning && (
                <div
                  className="flex items-start gap-2 rounded-lg p-2.5 text-xs"
                  style={{ backgroundColor: 'rgba(245, 158, 11, 0.12)', color: 'var(--warn)' }}
                >
                  <AlertTriangle className="h-4 w-4 shrink-0 mt-0.5" />
                  <span>{lookupResult.warning}</span>
                </div>
              )}
            </div>
          )}

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <div className="space-y-1.5">
              <label className="text-xs font-medium block">Server Name</label>
              <input
                className="ssm-input"
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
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

            {selectedId !== 'custom_docker' && (
              <>
                <div className="space-y-1.5">
                  <label className="text-xs font-medium block">Steam AppID</label>
                  <div className="flex gap-2">
                    <input
                      className="ssm-input font-mono flex-1"
                      placeholder="e.g. 380870"
                      value={steamAppId}
                      onChange={(e) => setSteamAppId(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' && selectedId === 'custom_steam') {
                          e.preventDefault();
                          void runSteamLookup(steamAppId);
                        }
                      }}
                    />
                    <button
                      type="button"
                      className="ssm-btn-secondary text-xs shrink-0 px-2.5"
                      disabled={lookupBusy || !steamAppId.trim()}
                      title="Query config from database for this Steam AppID"
                      onClick={() => void runSteamLookup(steamAppId)}
                    >
                      <Search className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
                <div className="space-y-1.5">
                  <label className="text-xs font-medium block">Steam Beta Branch (optional)</label>
                  <input
                    className="ssm-input font-mono"
                    placeholder="e.g. unstable"
                    value={steamBranch}
                    onChange={(e) => setSteamBranch(e.target.value)}
                  />
                </div>
              </>
            )}

            <div className="space-y-1.5">
              <label className="text-xs font-medium block">Docker Image</label>
              <input
                className="ssm-input font-mono"
                required
                placeholder="cm2network/steamcmd:latest"
                value={dockerImage}
                onChange={(e) => setDockerImage(e.target.value)}
              />
            </div>
            <div className="space-y-1.5">
              <label className="text-xs font-medium block">Container Data Mount</label>
              <input
                className="ssm-input font-mono"
                value={dataMount}
                onChange={(e) => setDataMount(e.target.value)}
              />
            </div>
          </div>

          <div className="space-y-1.5">
            <label className="text-xs font-medium block">
              Start Command {selectedId === 'custom_docker' && '(leave empty to use image default)'}
            </label>
            <textarea
              className="ssm-input font-mono text-xs"
              rows={2}
              value={startCommand}
              onChange={(e) => setStartCommand(e.target.value)}
            />
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
            <div className="space-y-1.5">
              <label className="text-xs font-medium block">Server Join Password (optional)</label>
              <input
                className="ssm-input font-mono"
                type="password"
                placeholder="Leave blank for open join"
                value={serverPassword}
                onChange={(e) => setServerPassword(e.target.value)}
              />
            </div>
            <div className="space-y-1.5">
              <label className="text-xs font-medium block">RCON Port (0 to disable)</label>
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
              <label className="text-xs font-medium block">RCON / Admin Password</label>
              <input
                className="ssm-input font-mono"
                value={rconPassword}
                onChange={(e) => setRconPassword(e.target.value)}
              />
            </div>
          </div>

          {selectedId !== 'custom_docker' && (
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
              <div className="space-y-1.5">
                <label className="text-xs font-medium block">Workshop Game AppID (optional)</label>
                <input
                  className="ssm-input font-mono"
                  placeholder="e.g. 108600 for PZ"
                  value={workshopAppId}
                  onChange={(e) => setWorkshopAppId(e.target.value)}
                />
              </div>
              <div className="space-y-1.5">
                <label className="text-xs font-medium block">Workshop Mod IDs (comma or space separated)</label>
                <input
                  className="ssm-input font-mono"
                  placeholder="e.g. 2169435993, 2392709985"
                  value={workshopText}
                  onChange={(e) => setWorkshopText(e.target.value)}
                />
              </div>
            </div>
          )}

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label className="text-xs font-medium">Port Mappings</label>
              <button
                type="button"
                className="ssm-btn-secondary text-xs py-1 px-2"
                onClick={() =>
                  setPorts([...ports, { host_port: 27015, container_port: 27015, protocol: 'udp', label: 'Port' }])
                }
              >
                <Plus className="h-3.5 w-3.5" /> Add port
              </button>
            </div>
            <div className="space-y-2">
              {ports.map((p, idx) => (
                <div key={idx} className="grid grid-cols-12 gap-2 items-center">
                  <input
                    className="ssm-input font-mono col-span-3"
                    type="number"
                    placeholder="Host"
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
                    placeholder="Container"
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
                    placeholder="Label"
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
                    aria-label="Remove port"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              ))}
            </div>
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label className="text-xs font-medium">Environment Variables</label>
              <button
                type="button"
                className="ssm-btn-secondary text-xs py-1 px-2"
                onClick={() => setEnvPairs([...envPairs, ['', '']])}
              >
                <Plus className="h-3.5 w-3.5" /> Add variable
              </button>
            </div>
            <div className="space-y-2">
              {envPairs.map(([k, v], idx) => (
                <div key={idx} className="grid grid-cols-12 gap-2 items-center">
                  <input
                    className="ssm-input font-mono col-span-5"
                    placeholder="KEY"
                    value={k}
                    onChange={(e) => {
                      const next = [...envPairs];
                      next[idx] = [e.target.value, v];
                      setEnvPairs(next);
                    }}
                  />
                  <input
                    className="ssm-input font-mono col-span-6"
                    placeholder="Value"
                    value={v}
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
                    aria-label="Remove variable"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              ))}
            </div>
          </div>

          <label className="flex items-center gap-2.5 text-sm cursor-pointer">
            <input
              type="checkbox"
              checked={installNow}
              onChange={(e) => setInstallNow(e.target.checked)}
            />
            <span>Download image and install game files via SteamCMD right away</span>
          </label>

          {error && (
            <p role="alert" className="ssm-alert">
              {error}
            </p>
          )}

          <div className="flex justify-end gap-2 pt-2 border-t" style={{ borderColor: 'var(--border)' }}>
            <button type="button" onClick={onClose} className="ssm-btn-secondary" disabled={busy}>
              Cancel
            </button>
            <button type="submit" className="ssm-btn-primary" disabled={busy}>
              {busy ? 'Creating...' : installNow ? 'Create & Install' : 'Create Server'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
