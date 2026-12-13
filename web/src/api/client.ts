import type {
  BackupRecord,
  ContainerStats,
  FileEntry,
  GameConfigResponse,
  GameServer,
  GameTemplate,
  HostCapacity,
  MetricsRange,
  ModConfigHint,
  PanelLinkStatus,
  PlayersResponse,
  PortMapping,
  ResetWorldRequest,
  ResetWorldResponse,
  SavedPlayer,
  ServerMetricsResponse,
  ServerMod,
  SsoTicketResponse,
  SteamLookupResult,
  TaskProgress,
  User,
  WorkshopLookupItem,
} from './types';

export class ApiError extends Error {
  status: number;
  code?: string;
  detail: string;

  constructor(status: number, message: string, code?: string) {
    super(message);
    this.status = status;
    this.code = code;
    this.detail = message;
  }
}

let cachedCsrf: string | null = null;

async function ensureCsrf(force = false): Promise<string | null> {
  if (!force && cachedCsrf) return cachedCsrf;
  const res = await fetch('/api/auth/csrf', { credentials: 'include' });
  if (!res.ok) return null;
  const data = (await res.json()) as { csrf_token?: string };
  cachedCsrf = data.csrf_token ?? null;
  return cachedCsrf;
}

async function parseError(res: Response): Promise<ApiError> {
  let msg = `Request failed (${res.status})`;
  let code: string | undefined;
  try {
    const body = (await res.json()) as { error?: { code?: string; message?: string }; message?: string };
    msg = body.error?.message ?? body.message ?? msg;
    code = body.error?.code;
  } catch {
    /* non-JSON body */
  }
  return new ApiError(res.status, msg, code);
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const method = (init.method ?? 'GET').toUpperCase();
  const headers: Record<string, string> = {
    ...(init.headers as Record<string, string> | undefined),
  };
  const isFormData = init.body instanceof FormData;
  if (!isFormData && init.body !== undefined) {
    headers['Content-Type'] = 'application/json';
  }
  if (!['GET', 'HEAD', 'OPTIONS'].includes(method)) {
    const token = await ensureCsrf();
    if (token) headers['X-CSRF-Token'] = token;
  }

  let res = await fetch(path, { credentials: 'include', ...init, headers });
  if (res.status === 403 && !['GET', 'HEAD', 'OPTIONS'].includes(method)) {
    const err = await parseError(res);
    if (err.code === 'csrf_invalid') {
      const fresh = await ensureCsrf(true);
      if (fresh) {
        headers['X-CSRF-Token'] = fresh;
        res = await fetch(path, { credentials: 'include', ...init, headers });
      }
    } else {
      throw err;
    }
  }

  if (!res.ok) throw await parseError(res);
  if (res.status === 204) return undefined as T;
  return (await res.json()) as T;
}

export const api = {
  onboardingStatus: () => request<{ onboarding_required: boolean }>('/api/onboarding/status'),
  onboarding: (email: string, password: string) =>
    request<User>('/api/onboarding', { method: 'POST', body: JSON.stringify({ email, password }) }),
  loginMethods: (email: string) =>
    request<{ password: boolean; passwordless_totp: boolean }>('/api/auth/login/methods', {
      method: 'POST',
      body: JSON.stringify({ email }),
    }),
  login: (email: string, password: string, totp_code?: string) =>
    request<User>('/api/auth/login', {
      method: 'POST',
      body: JSON.stringify(totp_code ? { email, password, totp_code } : { email, password }),
    }),
  logout: () => request<{ ok: boolean }>('/api/auth/logout', { method: 'POST' }),
  me: () => request<User>('/api/auth/me'),
  linkStatus: () => request<PanelLinkStatus>('/api/auth/link'),
  createSsoTicket: () => request<SsoTicketResponse>('/api/auth/sso/ticket', { method: 'POST' }),
  exchangeSsoToken: (token: string) =>
    request<User>('/api/auth/sso/exchange', {
      method: 'POST',
      body: JSON.stringify({ token }),
    }),
  updateAccount: (input: { email?: string; current_password?: string; new_password?: string }) =>
    request<User>('/api/auth/me', { method: 'PATCH', body: JSON.stringify(input) }),

  totpStatus: () =>
    request<{ totp_enabled: boolean; passwordless_totp?: boolean }>('/api/auth/totp'),
  totpEnroll: () =>
    request<{ secret: string; qr_uri: string; qr_svg?: string }>('/api/auth/totp/enroll', { method: 'POST' }),
  totpConfirm: (code: string) =>
    request<{ totp_enabled: boolean; passwordless_totp?: boolean }>('/api/auth/totp/enroll/confirm', {
      method: 'POST',
      body: JSON.stringify({ code }),
    }),
  totpDisable: (code: string) =>
    request<{ totp_enabled: boolean; passwordless_totp?: boolean }>('/api/auth/totp/disable', {
      method: 'POST',
      body: JSON.stringify({ code }),
    }),
  totpSetPasswordless: (enabled: boolean) =>
    request<{ totp_enabled: boolean; passwordless_totp: boolean }>('/api/auth/totp/passwordless', {
      method: 'POST',
      body: JSON.stringify({ enabled }),
    }),

  listTemplates: () => request<{ templates: GameTemplate[] }>('/api/templates').then((r) => r.templates),
  lookupSteamApp: (input: string) =>
    request<SteamLookupResult>(`/api/steam/lookup?input=${encodeURIComponent(input)}`),
  hostCapacity: () => request<HostCapacity>('/api/system/capacity'),

  listServers: () => request<{ servers: GameServer[] }>('/api/servers').then((r) => r.servers),
  getServer: (id: string) => request<GameServer>(`/api/servers/${encodeURIComponent(id)}`),
  createServer: (input: {
    name: string;
    template_id: string;
    game_name?: string;
    steam_app_id?: string;
    steam_branch?: string;
    workshop_app_id?: string;
    workshop_ids?: string[];
    docker_image?: string;
    data_mount?: string;
    start_command?: string;
    stop_signal?: string;
    stop_command?: string;
    ports?: PortMapping[];
    env?: Record<string, string>;
    memory_mb?: number;
    cpu_limit?: number;
    rcon_port?: number;
    rcon_password?: string;
    steam_username?: string;
    auto_update?: boolean;
    auto_start?: boolean;
    install_now?: boolean;
  }) => request<GameServer>('/api/servers', { method: 'POST', body: JSON.stringify(input) }),
  updateServer: (id: string, input: Partial<GameServer>) =>
    request<GameServer>(`/api/servers/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(input),
    }),
  deleteServer: (id: string) =>
    request<{ ok: boolean }>(`/api/servers/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  uploadServerLogo: (id: string, file: File) => {
    const fd = new FormData();
    fd.append('file', file);
    return request<GameServer>(`/api/servers/${encodeURIComponent(id)}/logo`, {
      method: 'POST',
      body: fd,
    });
  },
  deleteServerLogo: (id: string) =>
    request<GameServer>(`/api/servers/${encodeURIComponent(id)}/logo`, { method: 'DELETE' }),

  installServer: (id: string, validate = true) =>
    request<{ started: boolean }>(`/api/servers/${encodeURIComponent(id)}/install`, {
      method: 'POST',
      body: JSON.stringify({ validate }),
    }),
  startServer: (id: string) =>
    request<GameServer>(`/api/servers/${encodeURIComponent(id)}/start`, { method: 'POST' }),
  stopServer: (id: string) =>
    request<GameServer>(`/api/servers/${encodeURIComponent(id)}/stop`, { method: 'POST' }),
  killServer: (id: string) =>
    request<GameServer>(`/api/servers/${encodeURIComponent(id)}/kill`, { method: 'POST' }),
  restartServer: (id: string) =>
    request<GameServer>(`/api/servers/${encodeURIComponent(id)}/restart`, { method: 'POST' }),
  resetWorld: (id: string, input: ResetWorldRequest) =>
    request<ResetWorldResponse>(`/api/servers/${encodeURIComponent(id)}/world/reset`, {
      method: 'POST',
      body: JSON.stringify(input),
    }),

  serverStats: (id: string) => request<ContainerStats>(`/api/servers/${encodeURIComponent(id)}/stats`),
  serverMetrics: (id: string, range: MetricsRange = '1h') =>
    request<ServerMetricsResponse>(
      `/api/servers/${encodeURIComponent(id)}/metrics?range=${encodeURIComponent(range)}`,
    ),
  sampleMetricsNow: (id: string) =>
    request<{ ok: boolean }>(`/api/servers/${encodeURIComponent(id)}/metrics/sample`, {
      method: 'POST',
    }),
  consoleTail: (id: string) =>
    request<{ lines: string[] }>(`/api/servers/${encodeURIComponent(id)}/console`).then((r) => r.lines),
  sendRcon: (id: string, command: string) =>
    request<{ ok: boolean; output: string }>(`/api/servers/${encodeURIComponent(id)}/rcon`, {
      method: 'POST',
      body: JSON.stringify({ command }),
    }),

  listPlayers: (id: string) =>
    request<PlayersResponse>(`/api/servers/${encodeURIComponent(id)}/players`),
  syncPlayers: (id: string) =>
    request<PlayersResponse>(`/api/servers/${encodeURIComponent(id)}/players/sync`, {
      method: 'POST',
    }),
  updatePlayerNotes: (serverId: string, playerId: string, notes: string) =>
    request<SavedPlayer>(
      `/api/servers/${encodeURIComponent(serverId)}/players/${encodeURIComponent(playerId)}`,
      { method: 'PATCH', body: JSON.stringify({ notes }) },
    ),
  deletePlayerRecord: (serverId: string, playerId: string) =>
    request<{ ok: boolean }>(
      `/api/servers/${encodeURIComponent(serverId)}/players/${encodeURIComponent(playerId)}`,
      { method: 'DELETE' },
    ),
  playerAction: (
    id: string,
    action: 'kick' | 'ban' | 'unban' | 'save' | 'broadcast' | 'grant_admin' | 'remove_admin',
    target = '',
    reason = '',
  ) =>
    request<{ ok: boolean; command: string; output: string }>(
      `/api/servers/${encodeURIComponent(id)}/players/action`,
      { method: 'POST', body: JSON.stringify({ action, target, reason }) },
    ),

  getGameConfig: (id: string) =>
    request<GameConfigResponse>(`/api/servers/${encodeURIComponent(id)}/config`),
  saveGameConfig: (
    id: string,
    values: Record<string, string>,
    sandbox_values?: Record<string, string>,
  ) =>
    request<GameConfigResponse>(`/api/servers/${encodeURIComponent(id)}/config`, {
      method: 'PUT',
      body: JSON.stringify(sandbox_values ? { values, sandbox_values } : { values }),
    }),

  taskProgress: (id: string) =>
    request<{ active: boolean; progress: TaskProgress | null }>(`/api/servers/${encodeURIComponent(id)}/task`),
  subscribeTaskEvents: (id: string, onProgress: (p: TaskProgress) => void): (() => void) => {
    const src = new EventSource(`/api/servers/${encodeURIComponent(id)}/task/events`, { withCredentials: true });
    src.onmessage = (ev) => {
      try {
        onProgress(JSON.parse(ev.data) as TaskProgress);
      } catch {
        /* ignore */
      }
    };
    return () => src.close();
  },
  subscribeConsoleStream: (id: string, onLine: (line: string) => void): (() => void) => {
    const src = new EventSource(`/api/servers/${encodeURIComponent(id)}/console/stream`, { withCredentials: true });
    src.onmessage = (ev) => {
      try {
        const parsed = JSON.parse(ev.data) as { line?: string };
        if (typeof parsed.line === 'string') onLine(parsed.line);
      } catch {
        /* ignore */
      }
    };
    return () => src.close();
  },

  listFiles: (id: string, path = '') =>
    request<{ path: string; entries: FileEntry[] }>(
      `/api/servers/${encodeURIComponent(id)}/files?path=${encodeURIComponent(path)}`,
    ),
  readFile: (id: string, path: string) =>
    request<{ path: string; content: string }>(
      `/api/servers/${encodeURIComponent(id)}/files/content?path=${encodeURIComponent(path)}`,
    ),
  writeFile: (id: string, path: string, content: string) =>
    request<{ ok: boolean }>(`/api/servers/${encodeURIComponent(id)}/files/content`, {
      method: 'PUT',
      body: JSON.stringify({ path, content }),
    }),
  mkdir: (id: string, path: string) =>
    request<{ ok: boolean }>(`/api/servers/${encodeURIComponent(id)}/files/mkdir`, {
      method: 'POST',
      body: JSON.stringify({ path }),
    }),
  deleteFile: (id: string, path: string) =>
    request<{ ok: boolean }>(
      `/api/servers/${encodeURIComponent(id)}/files?path=${encodeURIComponent(path)}`,
      { method: 'DELETE' },
    ),
  uploadFiles: (id: string, dirPath: string, files: FileList | File[]) => {
    const fd = new FormData();
    Array.from(files).forEach((f) => fd.append('files', f));
    return request<{ uploaded: string[] }>(
      `/api/servers/${encodeURIComponent(id)}/files/upload?path=${encodeURIComponent(dirPath)}`,
      { method: 'POST', body: fd },
    );
  },
  downloadFile: async (
    id: string,
    path: string,
    onProgress?: (loaded: number, total: number) => void,
  ): Promise<Blob> => {
    const res = await fetch(
      `/api/servers/${encodeURIComponent(id)}/files/download?path=${encodeURIComponent(path)}`,
      { credentials: 'include' },
    );
    if (!res.ok) throw await parseError(res);
    const total = Number(res.headers.get('content-length') ?? 0) || 0;
    if (!onProgress || !res.body) return res.blob();
    const reader = res.body.getReader();
    const chunks: Uint8Array<ArrayBuffer>[] = [];
    let loaded = 0;
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      if (value) {
        chunks.push(new Uint8Array(value));
        loaded += value.byteLength;
        onProgress(loaded, total);
      }
    }
    return new Blob(chunks, { type: res.headers.get('content-type') ?? 'application/octet-stream' });
  },

  listBackups: (id: string) =>
    request<{ backups: BackupRecord[] }>(`/api/servers/${encodeURIComponent(id)}/backups`).then((r) => r.backups),
  createBackup: (id: string, name?: string) =>
    request<{ id: string; name: string }>(`/api/servers/${encodeURIComponent(id)}/backups`, {
      method: 'POST',
      body: JSON.stringify(name ? { name } : {}),
    }),
  restoreBackup: (backupId: string) =>
    request<{ started: boolean }>(`/api/backups/${encodeURIComponent(backupId)}/restore`, { method: 'POST' }),
  deleteBackup: (backupId: string) =>
    request<{ ok: boolean }>(`/api/backups/${encodeURIComponent(backupId)}`, { method: 'DELETE' }),

  listMods: (id: string) =>
    request<{ mods: ServerMod[]; hint: ModConfigHint }>(`/api/servers/${encodeURIComponent(id)}/mods`),
  lookupWorkshop: (id: string, input: string) =>
    request<{ collection_id: string | null; items: WorkshopLookupItem[] }>(
      `/api/servers/${encodeURIComponent(id)}/mods/lookup`,
      { method: 'POST', body: JSON.stringify({ input }) },
    ),
  addWorkshopMods: (id: string, input: string) =>
    request<{ added: number; total: number; synced_config: string | null; mods: ServerMod[] }>(
      `/api/servers/${encodeURIComponent(id)}/mods/workshop`,
      { method: 'POST', body: JSON.stringify({ input }) },
    ),
  updateMod: (id: string, modId: string, patch: { enabled?: boolean; mod_ids?: string[]; title?: string }) =>
    request<ServerMod>(`/api/servers/${encodeURIComponent(id)}/mods/${encodeURIComponent(modId)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    }),
  deleteMod: (id: string, modId: string) =>
    request<{ ok: boolean }>(`/api/servers/${encodeURIComponent(id)}/mods/${encodeURIComponent(modId)}`, {
      method: 'DELETE',
    }),
  syncMods: (id: string) =>
    request<{ started: boolean; message?: string }>(`/api/servers/${encodeURIComponent(id)}/mods/sync`, {
      method: 'POST',
    }),
  uploadMods: (id: string, files: FileList | File[]) => {
    const fd = new FormData();
    Array.from(files).forEach((f) => fd.append('files', f));
    return request<{ uploaded: string[]; mods: ServerMod[] }>(
      `/api/servers/${encodeURIComponent(id)}/mods/upload`,
      { method: 'POST', body: fd },
    );
  },
};
