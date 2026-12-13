export interface User {
  id: string;
  email: string;
  totp_enabled: boolean;
  passwordless_totp?: boolean;
  role: string;
  created_at: string;
  updated_at: string;
}

export interface PanelLinkStatus {
  linked: boolean;
  panel: string;
  peer_panel: string;
  peer_name: string;
  peer_url: string;
}

export interface SsoTicketResponse {
  token: string;
  redirect_url: string;
  peer_name: string;
  expires_in: number;
}

export interface PortMapping {
  host_port: number;
  container_port: number;
  protocol: string;
  label: string;
}

export interface GameTemplate {
  id: string;
  name: string;
  summary: string;
  category: string;
  steam_app_id: string;
  workshop_app_id: string;
  docker_image: string;
  data_mount: string;
  start_command: string;
  stop_signal: string;
  stop_command: string;
  default_memory_mb: number;
  default_rcon_port: number;
  ports: PortMapping[];
  default_env: Record<string, string>;
  disk_hint_gb: number;
  logo_url?: string;
}

export interface SteamLookupResult {
  query_app_id: string;
  source: 'curated' | 'steam_live';
  matched_client_app_id: boolean;
  name: string;
  game_name: string;
  summary: string;
  template_id: string;
  steam_app_id: string;
  workshop_app_id: string;
  logo_url: string;
  docker_image: string;
  data_mount: string;
  start_command: string;
  stop_signal: string;
  stop_command: string;
  default_memory_mb: number;
  default_rcon_port: number;
  ports: PortMapping[];
  default_env: Record<string, string>;
  branches: string[];
  os_list: string[];
  windows_only: boolean;
  warning: string | null;
}

export interface GameServer {
  id: string;
  name: string;
  template_id: string;
  game_name: string;
  steam_app_id: string;
  steam_branch: string;
  workshop_app_id: string;
  workshop_ids: string[];
  docker_image: string;
  data_mount: string;
  start_command: string;
  stop_signal: string;
  stop_command: string;
  ports: PortMapping[];
  env: Record<string, string>;
  memory_mb: number;
  cpu_limit: number;
  rcon_port: number;
  rcon_password: string;
  steam_username: string;
  auto_update: boolean;
  auto_start: boolean;
  container_id: string;
  installed: boolean;
  created_at: string;
  updated_at: string;
  state: string;
  running: boolean;
  oom_killed?: boolean;
  started_at: string;
  task_active: boolean;
  logo_url?: string;
  has_custom_logo?: boolean;
}

export interface DockerEngineInfo {
  connected: boolean;
  version: string;
  operating_system: string;
  architecture: string;
  ncpu: number;
  mem_total_bytes: number;
  containers_running: number;
  error: string | null;
}

export interface HostCapacity {
  docker: DockerEngineInfo;
  cpu_cores: number;
  memory_total_bytes: number;
  memory_available_bytes: number;
  disk_total_bytes: number;
  disk_used_bytes: number;
  disk_available_bytes: number;
}

export interface ContainerStats {
  online: boolean;
  cpu_percent: number;
  cpu_cores?: number;
  memory_bytes: number;
  memory_limit_bytes: number;
  memory_percent: number;
  net_rx_bytes: number;
  net_tx_bytes: number;
  block_read_bytes?: number;
  block_write_bytes?: number;
  pids?: number;
}

export interface TaskProgress {
  operation: string;
  stage: string;
  message: string;
  percent: number;
  current: number;
  total: number;
  active: boolean;
  updated_at: string;
}

export interface FileEntry {
  name: string;
  path: string;
  is_directory: boolean;
  size_bytes: number;
  modified_at: string;
}

export interface BackupRecord {
  id: string;
  server_id: string;
  name: string;
  filename: string;
  size_bytes: number;
  created_at: string;
}

export interface ResetWorldRequest {
  keep_players: boolean;
  keep_accounts: boolean;
  backup_before_reset: boolean;
  bump_reset_id: boolean;
  restart_after: boolean;
}

export interface ResetWorldResponse {
  ok: boolean;
  backup_id: string | null;
  backup_name: string | null;
  removed_entries: number;
  new_reset_id: string | null;
  kept_players: boolean;
  kept_accounts: boolean;
  restarted: boolean;
  message: string;
}

export interface ServerMod {
  id: string;
  server_id: string;
  source: 'workshop' | 'upload' | string;
  workshop_id: string;
  mod_ids: string[];
  title: string;
  description: string;
  preview_url: string;
  file_size: number;
  enabled: boolean;
  installed_path: string;
  created_at: string;
  updated_at: string;
}

export interface WorkshopLookupItem {
  workshop_id: string;
  title: string;
  description: string;
  preview_url: string;
  file_size: number;
  consumer_app_id: string;
  mod_ids: string[];
}

export interface ModConfigHint {
  supports_workshop: boolean;
  workshop_app_id: string;
  upload_target_dir: string;
  config_sync_target: string;
}

export interface OnlinePlayer {
  name: string;
  steam_id: string;
}

export interface SavedPlayer {
  id: string;
  server_id: string;
  name: string;
  steam_id: string;
  character_name: string;
  role: string;
  world: string;
  pos_x: number | null;
  pos_y: number | null;
  pos_z: number | null;
  is_dead: boolean;
  is_banned: boolean;
  ban_reason: string;
  online_now: boolean;
  session_count: number;
  first_seen_at: string;
  last_seen_at: string;
  notes: string;
}

export interface PlayersResponse {
  supported: boolean;
  online: boolean;
  count: number;
  max_players: number | null;
  players: OnlinePlayer[];
  saved_players?: SavedPlayer[];
  error: string | null;
}

export interface ConfigField {
  key: string;
  label: string;
  section: string;
  category: string;
  field_type: 'text' | 'password' | 'number' | 'boolean' | string;
  value: string;
  description: string;
}

export interface AdvancedParamMeta {
  title: string;
  description: string;
}

export interface SandboxSelectOption {
  value: string;
  label: string;
}

export interface SandboxParamMeta {
  title: string;
  section: string;
  raw_key: string;
  description: string;
  field_type: 'boolean' | 'select' | 'number' | 'text' | string;
  options: SandboxSelectOption[];
}

export interface SandboxField {
  key: string;
  raw_key: string;
  label: string;
  section: string;
  field_type: 'boolean' | 'select' | 'number' | 'text' | string;
  value: string;
  description: string;
  options: SandboxSelectOption[];
}

export interface SandboxConfigData {
  file_path: string;
  exists: boolean;
  highlighted_fields: SandboxField[];
  all_values: Record<string, string>;
  all_meta: Record<string, SandboxParamMeta>;
}

export interface GameConfigResponse {
  file_path: string;
  exists: boolean;
  fields: ConfigField[];
  all_values: Record<string, string>;
  all_meta?: Record<string, AdvancedParamMeta>;
  sandbox?: SandboxConfigData;
}

export type MetricsRange = '15m' | '1h' | '6h' | '24h' | '7d';

export interface MetricSample {
  timestamp: number;
  online: boolean;
  cpu_percent: number | null;
  memory_bytes: number | null;
  memory_limit_bytes: number | null;
  net_rx_rate: number | null;
  net_tx_rate: number | null;
  players: number | null;
  pids: number | null;
}

export interface MetricsCurrent {
  online: boolean;
  cpu_percent: number;
  cpu_cores: number;
  memory_bytes: number;
  memory_limit_bytes: number;
  memory_percent: number;
  net_rx_bytes: number;
  net_tx_bytes: number;
  net_rx_rate: number;
  net_tx_rate: number;
  block_read_bytes: number;
  block_write_bytes: number;
  pids: number;
  players: number | null;
  max_players: number | null;
  uptime_seconds: number;
  disk_bytes: number;
}

export interface MetricsSummary {
  avg_cpu: number;
  peak_cpu: number;
  avg_memory_bytes: number;
  peak_memory_bytes: number;
  peak_players: number;
  avg_net_rx_rate: number;
  peak_net_rx_rate: number;
  avg_net_tx_rate: number;
  peak_net_tx_rate: number;
  uptime_percent: number;
  sample_count: number;
}

export interface ServerMetricsResponse {
  range: MetricsRange | string;
  start: number;
  end: number;
  resolution_seconds: number;
  sample_interval_seconds: number;
  current: MetricsCurrent;
  summary: MetricsSummary;
  samples: MetricSample[];
}
