use crate::config::Config;
use crate::docker::{DockerClient, DockerEngineInfo, parse_steamcmd_progress_line};
use crate::error::ApiError;
use crate::metrics::MetricsCache;
use crate::progress::{ProgressRegistry, TaskProgress};
use crate::rcon;
use crate::templates::{PortMapping, builtin_templates, default_logo_url_for, find_template};
use axum::{
    Json,
    extract::{Multipart, Path, State},
    http::{StatusCode, header},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::path::{Path as StdPath, PathBuf};
use std::sync::{Arc, Mutex};
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameServer {
    pub id: String,
    pub name: String,
    pub template_id: String,
    pub game_name: String,
    pub steam_app_id: String,
    pub steam_branch: String,
    pub workshop_app_id: String,
    pub workshop_ids: Vec<String>,
    pub docker_image: String,
    pub data_mount: String,
    pub start_command: String,
    pub stop_signal: String,
    pub stop_command: String,
    pub ports: Vec<PortMapping>,
    pub env: BTreeMap<String, String>,
    pub memory_mb: i64,
    pub cpu_limit: f64,
    pub rcon_port: u16,
    pub rcon_password: String,
    pub steam_username: String,
    pub auto_update: bool,
    pub auto_start: bool,
    pub container_id: String,
    pub installed: bool,
    pub created_at: String,
    pub updated_at: String,
    // Runtime status enriched on read
    pub state: String,
    pub running: bool,
    pub oom_killed: bool,
    pub started_at: String,
    pub task_active: bool,
    #[serde(default)]
    pub logo_url: String,
    #[serde(default)]
    pub has_custom_logo: bool,
}

#[derive(Clone)]
pub struct ServerStore {
    pub db: Arc<Mutex<Connection>>,
    pub cfg: Arc<Config>,
    pub docker: DockerClient,
    pub progress: ProgressRegistry,
    pub metrics_cache: MetricsCache,
}

impl ServerStore {
    pub fn new(db: Arc<Mutex<Connection>>, cfg: Arc<Config>) -> Self {
        let docker = DockerClient::from_uri(&cfg.docker_socket);
        Self {
            db,
            cfg,
            docker,
            progress: ProgressRegistry::new(),
            metrics_cache: MetricsCache::default(),
        }
    }

    pub fn server_dir(&self, id: &str) -> PathBuf {
        self.cfg.servers_dir().join(id)
    }

    pub fn find_custom_logo(&self, id: &str) -> Option<(PathBuf, &'static str, u64)> {
        let safe = safe_logo_stem(id);
        let dir = self.cfg.logos_dir();
        for (ext, ct) in [
            ("png", "image/png"),
            ("jpg", "image/jpeg"),
            ("webp", "image/webp"),
            ("gif", "image/gif"),
        ] {
            let candidate = dir.join(format!("{safe}.{ext}"));
            if let Ok(meta) = std::fs::metadata(&candidate)
                && meta.is_file()
            {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(1);
                return Some((candidate, ct, mtime));
            }
        }
        None
    }

    pub fn remove_custom_logo(&self, id: &str) {
        let safe = safe_logo_stem(id);
        let dir = self.cfg.logos_dir();
        for ext in ["png", "jpg", "webp", "gif"] {
            let candidate = dir.join(format!("{safe}.{ext}"));
            if candidate.is_file() {
                let _ = std::fs::remove_file(candidate);
            }
        }
    }

    pub fn ensure_server_dir(&self, id: &str) -> Result<PathBuf, ApiError> {
        let dir = self.server_dir(id);
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777));
        }
        Ok(dir)
    }

    pub fn get_server_raw(&self, id: &str) -> Result<Option<GameServer>, ApiError> {
        let conn = self.db.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, template_id, game_name, steam_app_id, steam_branch, workshop_app_id,
                    workshop_ids, docker_image, data_mount, start_command, stop_signal, stop_command,
                    ports_json, env_json, memory_mb, cpu_limit, rcon_port, rcon_password,
                    steam_username, auto_update, auto_start, container_id, installed, created_at, updated_at
             FROM servers WHERE id = ?1",
        )?;
        stmt.query_row(params![id], row_to_server)
            .optional()
            .map_err(Into::into)
    }

    pub fn list_servers_raw(&self) -> Result<Vec<GameServer>, ApiError> {
        let conn = self.db.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, template_id, game_name, steam_app_id, steam_branch, workshop_app_id,
                    workshop_ids, docker_image, data_mount, start_command, stop_signal, stop_command,
                    ports_json, env_json, memory_mb, cpu_limit, rcon_port, rcon_password,
                    steam_username, auto_update, auto_start, container_id, installed, created_at, updated_at
             FROM servers ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_server)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub async fn enrich_server(&self, mut srv: GameServer) -> GameServer {
        if let Some(p) = self.progress.get(&srv.id) {
            srv.task_active = p.active;
        }
        let target_id = if !srv.container_id.is_empty() {
            srv.container_id.clone()
        } else {
            container_name(&srv.id)
        };
        if let Ok(Some(info)) = self.docker.inspect_container(&target_id).await {
            srv.container_id = info.id;
            srv.state = if info.running {
                "running".to_string()
            } else {
                info.state
            };
            srv.running = info.running;
            srv.oom_killed = info.oom_killed;
            srv.started_at = info.started_at;
        } else {
            srv.state = if srv.task_active {
                "installing".to_string()
            } else {
                "stopped".to_string()
            };
            srv.running = false;
            srv.oom_killed = false;
        }
        if let Some((_, _, ver)) = self.find_custom_logo(&srv.id) {
            srv.has_custom_logo = true;
            srv.logo_url = format!("/api/servers/{}/logo?v={ver}", srv.id);
        } else {
            srv.has_custom_logo = false;
            srv.logo_url =
                default_logo_url_for(&srv.template_id, &srv.workshop_app_id, &srv.steam_app_id);
        }
        srv
    }

    pub fn set_container_id(&self, id: &str, cid: &str) -> Result<(), ApiError> {
        let conn = self.db.lock().unwrap();
        conn.execute(
            "UPDATE servers SET container_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![cid, Utc::now().to_rfc3339(), id],
        )?;
        Ok(())
    }

    pub fn set_installed(&self, id: &str, installed: bool) -> Result<(), ApiError> {
        let conn = self.db.lock().unwrap();
        conn.execute(
            "UPDATE servers SET installed = ?1, updated_at = ?2 WHERE id = ?3",
            params![if installed { 1 } else { 0 }, Utc::now().to_rfc3339(), id],
        )?;
        Ok(())
    }

    /// Runs a Source RCON command against a running game container, automatically
    /// peering the container onto `ssm`'s Docker network live if needed (zero downtime).
    pub async fn exec_rcon_on_server(
        &self,
        srv: &GameServer,
        cmd: &str,
    ) -> Result<String, ApiError> {
        if srv.rcon_port == 0 {
            return Err(ApiError::bad_request(
                "RCON port is not configured for this server (set it in Container & Runtime)",
            ));
        }
        let target = if !srv.container_id.is_empty() {
            srv.container_id.clone()
        } else {
            container_name(&srv.id)
        };
        let Some(mut info) = self
            .docker
            .inspect_container(&target)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
        else {
            return Err(ApiError::bad_request("server container is not running"));
        };
        if !info.running {
            return Err(ApiError::bad_request("server is offline"));
        }

        let host = if let Some(self_net) = self.docker.detect_self_network().await {
            if let Some(ip) = info.networks.get(&self_net) {
                ip.clone()
            } else {
                // Attach running container to ssm's network live so RCON works without restarting the game!
                let _ = self
                    .docker
                    .connect_container_to_network(&self_net, &info.id)
                    .await;
                if let Ok(Some(refreshed)) = self.docker.inspect_container(&info.id).await {
                    info = refreshed;
                }
                info.networks
                    .get(&self_net)
                    .cloned()
                    .or_else(|| (!info.ip_address.is_empty()).then_some(info.ip_address.clone()))
                    .unwrap_or_else(|| "127.0.0.1".to_string())
            }
        } else if !info.ip_address.is_empty() {
            info.ip_address
        } else {
            "127.0.0.1".to_string()
        };

        rcon::send_rcon_command(&host, srv.rcon_port, &srv.rcon_password, cmd)
            .await
            .map_err(|e| ApiError::bad_request(e.to_string()))
    }

    pub async fn run_install_or_update(&self, server: GameServer, validate: bool) {
        let sid = server.id.clone();
        self.progress.update(
            &sid,
            "install",
            "preparing",
            "Preparing container image...",
            2.0,
            0,
            0,
            true,
        );

        if let Err(e) = self.ensure_server_dir(&sid) {
            self.progress
                .fail(&sid, "install", format!("Failed to create server directory: {}", e.message));
            return;
        }

        let mount_strategy = self
            .docker
            .detect_data_mount_strategy(&self.cfg.host_data_dir, &self.cfg.data_dir)
            .await;

        // 1. Pull runtime image
        let runtime_image = server.docker_image.clone();
        let prog_clone = self.progress.clone();
        let sid_clone = sid.clone();
        if let Err(e) = self
            .docker
            .pull_image(&runtime_image, move |pct, msg, cur, tot| {
                let scaled = 2.0 + pct * 0.25;
                prog_clone.update(&sid_clone, "install", "pulling_image", msg, scaled, cur, tot, true);
            })
            .await
        {
            self.progress
                .fail(&sid, "install", format!("Docker image pull failed: {e}"));
            return;
        }

        // If no Steam AppID (Custom Docker Image), image pull is the entire installation!
        if server.steam_app_id.trim().is_empty() {
            let _ = self.set_installed(&sid, true);
            self.progress.finish(
                &sid,
                "install",
                format!("Image {runtime_image} pulled and ready to start."),
            );
            return;
        }

        // 2. Pull SteamCMD image if different from runtime image
        let steamcmd_image = self.cfg.steamcmd_image.clone();
        if steamcmd_image != runtime_image {
            let prog_clone = self.progress.clone();
            let sid_clone = sid.clone();
            if let Err(e) = self
                .docker
                .pull_image(&steamcmd_image, move |pct, msg, cur, tot| {
                    let scaled = 27.0 + pct * 0.08;
                    prog_clone.update(
                        &sid_clone,
                        "install",
                        "pulling_steamcmd",
                        format!("SteamCMD: {msg}"),
                        scaled,
                        cur,
                        tot,
                        true,
                    );
                })
                .await
            {
                self.progress
                    .fail(&sid, "install", format!("SteamCMD image pull failed: {e}"));
                return;
            }
        }

        // 3. Build SteamCMD shell invocation (works with cm2network/steamcmd and steamcmd/steamcmd)
        let mut steam_args: Vec<String> = vec![
            "+force_install_dir".into(),
            "/data".into(),
            "+login".into(),
            if server.steam_username.trim().is_empty() {
                "anonymous".into()
            } else {
                server.steam_username.trim().to_string()
            },
            "+app_update".into(),
            server.steam_app_id.trim().to_string(),
        ];
        if !server.steam_branch.trim().is_empty() {
            steam_args.push("-beta".into());
            steam_args.push(server.steam_branch.trim().to_string());
        }
        if validate {
            steam_args.push("validate".into());
        }
        if !server.workshop_app_id.trim().is_empty() {
            for item in &server.workshop_ids {
                let clean = item.trim();
                if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_digit()) {
                    steam_args.push("+workshop_download_item".into());
                    steam_args.push(server.workshop_app_id.trim().to_string());
                    steam_args.push(clean.to_string());
                }
            }
        }
        steam_args.push("+quit".into());

        let escaped_args = steam_args
            .iter()
            .map(|a| format!("'{}'", a.replace('\'', "'\\''")))
            .collect::<Vec<_>>()
            .join(" ");
        let script = format!(
            "if [ -x /home/steam/steamcmd/steamcmd.sh ]; then BIN=/home/steam/steamcmd/steamcmd.sh; else BIN=steamcmd; fi\n\
             \"$BIN\" {escaped_args}\n\
             STATUS=$?\n\
             if [ -d /home/steam/Steam/steamapps/workshop/content ]; then\n\
               mkdir -p /data/steamapps/workshop/content\n\
               cp -rf /home/steam/Steam/steamapps/workshop/content/* /data/steamapps/workshop/content/ 2>/dev/null || true\n\
             fi\n\
             exit $STATUS"
        );

        let installer_name = format!("ssm-install-{}", &sid[..8.min(sid.len())]);
        let _ = self.docker.remove_container(&installer_name, true).await;

        let mount = DockerClient::build_mount_spec(
            &mount_strategy,
            &format!("servers/{sid}"),
            "/data",
        );

        let container_cfg = serde_json::json!({
            "Image": steamcmd_image,
            "Entrypoint": ["/bin/sh", "-c"],
            "Cmd": [script],
            "Tty": true,
            "HostConfig": {
                "Mounts": [mount],
                "AutoRemove": false,
            }
        });

        self.progress.update(
            &sid,
            "install",
            "steamcmd",
            format!("Starting SteamCMD for AppID {}...", server.steam_app_id),
            35.0,
            0,
            0,
            true,
        );

        let installer_cid = match self.docker.create_container(&installer_name, container_cfg).await {
            Ok(cid) => cid,
            Err(e) => {
                self.progress
                    .fail(&sid, "install", format!("Failed to create SteamCMD container: {e}"));
                return;
            }
        };

        if let Err(e) = self.docker.start_container(&installer_cid).await {
            let _ = self.docker.remove_container(&installer_cid, true).await;
            self.progress
                .fail(&sid, "install", format!("Failed to start SteamCMD: {e}"));
            return;
        }

        let prog_clone = self.progress.clone();
        let sid_clone = sid.clone();
        let last_error = Arc::new(Mutex::new(String::new()));
        let last_error_clone = last_error.clone();

        let _ = self
            .docker
            .stream_logs_lines(&installer_cid, 200, move |line| {
                let trimmed = line.trim();
                if let Some((stage, pct, cur, tot)) = parse_steamcmd_progress_line(trimmed) {
                    let scaled = 35.0 + pct * 0.63;
                    prog_clone.update(&sid_clone, "install", "steamcmd", stage, scaled, cur, tot, true);
                } else if trimmed.contains("Installing update")
                    || trimmed.contains("Checking for available updates")
                    || trimmed.contains("Verifying installation")
                {
                    prog_clone.update(&sid_clone, "install", "steamcmd", "Updating SteamCMD client...", 36.0, 0, 0, true);
                } else if trimmed.contains("Connecting anonymously") || trimmed.contains("Logging in user") {
                    prog_clone.update(&sid_clone, "install", "steamcmd", "Connecting to Steam...", 38.0, 0, 0, true);
                } else if trimmed.contains("ERROR!") || trimmed.contains("FAILED") {
                    *last_error_clone.lock().unwrap() = trimmed.to_string();
                    prog_clone.update(&sid_clone, "install", "steamcmd", trimmed, 40.0, 0, 0, true);
                } else if trimmed.starts_with("Success!") || trimmed.starts_with("Downloading item") {
                    prog_clone.update(&sid_clone, "install", "steamcmd", trimmed, 96.0, 0, 0, true);
                }
                true
            })
            .await;

        let exit_code = self.docker.wait_container(&installer_cid).await.unwrap_or(-1);
        let _ = self.docker.remove_container(&installer_cid, true).await;

        if exit_code == 0 {
            let _ = self.set_installed(&sid, true);
            self.progress.finish(
                &sid,
                "install",
                format!("Steam AppID {} installed and verified.", server.steam_app_id),
            );
        } else {
            let detail = last_error.lock().unwrap().clone();
            let msg = if detail.is_empty() {
                format!("SteamCMD exited with code {exit_code}")
            } else {
                format!("SteamCMD failed (code {exit_code}): {detail}")
            };
            self.progress.fail(&sid, "install", msg);
        }
    }
}

pub fn container_name(server_id: &str) -> String {
    format!("ssm-server-{}", &server_id[..12.min(server_id.len())])
}

fn row_to_server(r: &rusqlite::Row) -> rusqlite::Result<GameServer> {
    let workshop_str: String = r.get(7)?;
    let ports_str: String = r.get(13)?;
    let env_str: String = r.get(14)?;
    Ok(GameServer {
        id: r.get(0)?,
        name: r.get(1)?,
        template_id: r.get(2)?,
        game_name: r.get(3)?,
        steam_app_id: r.get(4)?,
        steam_branch: r.get(5)?,
        workshop_app_id: r.get(6)?,
        workshop_ids: serde_json::from_str(&workshop_str).unwrap_or_default(),
        docker_image: r.get(8)?,
        data_mount: r.get(9)?,
        start_command: r.get(10)?,
        stop_signal: r.get(11)?,
        stop_command: r.get(12)?,
        ports: serde_json::from_str(&ports_str).unwrap_or_default(),
        env: serde_json::from_str(&env_str).unwrap_or_default(),
        memory_mb: r.get(15)?,
        cpu_limit: r.get(16)?,
        rcon_port: r.get::<_, i64>(17)? as u16,
        rcon_password: r.get(18)?,
        steam_username: r.get(19)?,
        auto_update: r.get::<_, i64>(20)? != 0,
        auto_start: r.get::<_, i64>(21)? != 0,
        container_id: r.get(22)?,
        installed: r.get::<_, i64>(23)? != 0,
        created_at: r.get(24)?,
        updated_at: r.get(25)?,
        state: "stopped".to_string(),
        running: false,
        oom_killed: false,
        started_at: String::new(),
        task_active: false,
        logo_url: String::new(),
        has_custom_logo: false,
    })
}

// --- Host Capacity ---

#[derive(Serialize)]
pub struct HostCapacity {
    pub docker: DockerEngineInfo,
    pub cpu_cores: u64,
    pub memory_total_bytes: u64,
    pub memory_available_bytes: u64,
    pub disk_total_bytes: u64,
    pub disk_used_bytes: u64,
    pub disk_available_bytes: u64,
}

fn read_host_meminfo() -> (u64, u64) {
    let path = if StdPath::new("/host/proc/meminfo").exists() {
        "/host/proc/meminfo"
    } else {
        "/proc/meminfo"
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return (0, 0);
    };
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
        }
    }
    let total = total_kb * 1024;
    let avail = avail_kb * 1024;
    // On LXC hosts lxcfs answers /proc/meminfo for the *reader's* cgroup: the
    // total is the LXC limit but usage is only this container's, so nearly all
    // RAM looks free. The LXC's own cgroup (mounted at /host/sys/fs/cgroup by
    // compose.lxc.yml) has the real usage.
    let cgroup = StdPath::new("/host/sys/fs/cgroup");
    let current = std::fs::read_to_string(cgroup.join("memory.current")).ok();
    let stat = std::fs::read_to_string(cgroup.join("memory.stat")).ok();
    let max = std::fs::read_to_string(cgroup.join("memory.max")).ok();
    match (current, stat) {
        (Some(current), Some(stat)) => {
            cgroup_memory(total, &current, &stat, max.as_deref()).unwrap_or((total, avail))
        }
        _ => (total, avail),
    }
}

/// Total and available bytes from a cgroup v2 memory controller. Available is
/// the limit minus usage, counting reclaimable file cache as available, which
/// is how `free` and lxcfs compute MemAvailable.
fn cgroup_memory(meminfo_total: u64, current: &str, stat: &str, max: Option<&str>) -> Option<(u64, u64)> {
    let current: u64 = current.trim().parse().ok()?;
    let file: u64 = stat
        .lines()
        .find_map(|l| l.strip_prefix("file "))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    let limit = max
        .and_then(|m| m.trim().parse::<u64>().ok())
        .filter(|&m| m > 0 && (meminfo_total == 0 || m < meminfo_total))
        .unwrap_or(meminfo_total);
    if limit == 0 {
        return None;
    }
    let used = current.saturating_sub(file);
    Some((limit, limit.saturating_sub(used)))
}

fn read_disk_usage(path: &StdPath) -> (u64, u64, u64) {
    let _ = std::fs::create_dir_all(path);
    let out = std::process::Command::new("df")
        .args(["-k", "-P"])
        .arg(path)
        .output();
    let Ok(output) = out else {
        return (0, 0, 0);
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let Some(line) = text.lines().nth(1) else {
        return (0, 0, 0);
    };
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 4 {
        return (0, 0, 0);
    }
    let total = cols[1].parse::<u64>().unwrap_or(0) * 1024;
    let used = cols[2].parse::<u64>().unwrap_or(0) * 1024;
    let avail = cols[3].parse::<u64>().unwrap_or(0) * 1024;
    (total, used, avail)
}

// --- HTTP Handlers ---

pub async fn handle_list_templates() -> impl IntoResponse {
    Json(serde_json::json!({ "templates": builtin_templates() }))
}

pub async fn handle_host_capacity(State(store): State<ServerStore>) -> impl IntoResponse {
    let docker = store.docker.engine_info().await;
    let (mem_total, mem_avail) = read_host_meminfo();
    let total_mem = if mem_total > 0 {
        mem_total
    } else {
        docker.mem_total_bytes
    };
    let (disk_total, disk_used, disk_avail) = read_disk_usage(&store.cfg.data_dir);
    let cpu_cores = if docker.ncpu > 0 {
        docker.ncpu
    } else {
        std::thread::available_parallelism()
            .map(|n| n.get() as u64)
            .unwrap_or(1)
    };
    Json(HostCapacity {
        docker,
        cpu_cores,
        memory_total_bytes: total_mem,
        memory_available_bytes: mem_avail,
        disk_total_bytes: disk_total,
        disk_used_bytes: disk_used,
        disk_available_bytes: disk_avail,
    })
}

pub async fn handle_list_servers(
    State(store): State<ServerStore>,
) -> Result<impl IntoResponse, ApiError> {
    let raw = store.list_servers_raw()?;
    let mut out = Vec::with_capacity(raw.len());
    for srv in raw {
        out.push(store.enrich_server(srv).await);
    }
    Ok(Json(serde_json::json!({ "servers": out })))
}

pub async fn handle_get_server(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    Ok(Json(store.enrich_server(srv).await))
}

#[derive(Deserialize)]
pub struct CreateServerReq {
    pub name: String,
    pub template_id: String,
    #[serde(default)]
    pub game_name: String,
    #[serde(default)]
    pub steam_app_id: Option<String>,
    #[serde(default)]
    pub steam_branch: String,
    #[serde(default)]
    pub workshop_app_id: Option<String>,
    #[serde(default)]
    pub workshop_ids: Vec<String>,
    #[serde(default)]
    pub docker_image: Option<String>,
    #[serde(default)]
    pub data_mount: Option<String>,
    #[serde(default)]
    pub start_command: Option<String>,
    #[serde(default)]
    pub stop_signal: Option<String>,
    #[serde(default)]
    pub stop_command: Option<String>,
    #[serde(default)]
    pub ports: Option<Vec<PortMapping>>,
    #[serde(default)]
    pub env: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub memory_mb: Option<i64>,
    #[serde(default)]
    pub cpu_limit: Option<f64>,
    #[serde(default)]
    pub rcon_port: Option<u16>,
    #[serde(default)]
    pub rcon_password: Option<String>,
    #[serde(default)]
    pub steam_username: Option<String>,
    #[serde(default)]
    pub auto_update: bool,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub install_now: bool,
}

pub async fn handle_create_server(
    State(store): State<ServerStore>,
    Json(req): Json<CreateServerReq>,
) -> Result<impl IntoResponse, ApiError> {
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("server name is required"));
    }

    let tpl = find_template(&req.template_id);
    let game_name = if !req.game_name.trim().is_empty() {
        req.game_name.trim().to_string()
    } else if let Some(ref t) = tpl {
        t.name.clone()
    } else {
        "Custom Game".to_string()
    };

    let steam_app_id = req
        .steam_app_id
        .unwrap_or_else(|| tpl.as_ref().map(|t| t.steam_app_id.clone()).unwrap_or_default())
        .trim()
        .to_string();
    let workshop_app_id = req
        .workshop_app_id
        .unwrap_or_else(|| {
            tpl.as_ref()
                .map(|t| t.workshop_app_id.clone())
                .unwrap_or_default()
        })
        .trim()
        .to_string();
    let docker_image = req
        .docker_image
        .filter(|s| !s.trim().is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.docker_image.clone()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| store.cfg.steamcmd_image.clone());
    if docker_image.trim().is_empty() {
        return Err(ApiError::bad_request("docker_image is required"));
    }
    let data_mount = req
        .data_mount
        .filter(|s| !s.trim().is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.data_mount.clone()))
        .unwrap_or_else(|| "/data".to_string());
    let start_command = req
        .start_command
        .unwrap_or_else(|| tpl.as_ref().map(|t| t.start_command.clone()).unwrap_or_default());
    let stop_signal = req
        .stop_signal
        .filter(|s| !s.trim().is_empty())
        .or_else(|| tpl.as_ref().map(|t| t.stop_signal.clone()))
        .unwrap_or_else(|| "SIGTERM".to_string());
    let stop_command = req
        .stop_command
        .unwrap_or_else(|| tpl.as_ref().map(|t| t.stop_command.clone()).unwrap_or_default());
    let ports = req
        .ports
        .unwrap_or_else(|| tpl.as_ref().map(|t| t.ports.clone()).unwrap_or_default());
    let env = req
        .env
        .unwrap_or_else(|| tpl.as_ref().map(|t| t.default_env.clone()).unwrap_or_default());
    let memory_mb = req
        .memory_mb
        .unwrap_or_else(|| tpl.as_ref().map(|t| t.default_memory_mb).unwrap_or(4096))
        .max(256);
    let cpu_limit = req.cpu_limit.unwrap_or(0.0).max(0.0);
    let rcon_port = req
        .rcon_port
        .unwrap_or_else(|| tpl.as_ref().map(|t| t.default_rcon_port).unwrap_or(0));
    let rcon_password = req.rcon_password.unwrap_or_else(|| {
        env.get("ADMIN_PASSWORD")
            .cloned()
            .unwrap_or_default()
    });
    let steam_username = req
        .steam_username
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "anonymous".to_string());

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    store.ensure_server_dir(&id)?;

    {
        let conn = store.db.lock().unwrap();
        conn.execute(
            "INSERT INTO servers (
                id, name, template_id, game_name, steam_app_id, steam_branch, workshop_app_id,
                workshop_ids, docker_image, data_mount, start_command, stop_signal, stop_command,
                ports_json, env_json, memory_mb, cpu_limit, rcon_port, rcon_password,
                steam_username, auto_update, auto_start, container_id, installed, created_at, updated_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12, ?13,
                ?14, ?15, ?16, ?17, ?18, ?19,
                ?20, ?21, ?22, '', 0, ?23, ?24
             )",
            params![
                id,
                name,
                req.template_id,
                game_name,
                steam_app_id,
                req.steam_branch.trim(),
                workshop_app_id,
                serde_json::to_string(&req.workshop_ids).unwrap_or_else(|_| "[]".into()),
                docker_image.trim(),
                data_mount.trim(),
                start_command,
                stop_signal,
                stop_command,
                serde_json::to_string(&ports).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&env).unwrap_or_else(|_| "{}".into()),
                memory_mb,
                cpu_limit,
                i64::from(rcon_port),
                rcon_password,
                steam_username,
                if req.auto_update { 1 } else { 0 },
                if req.auto_start { 1 } else { 0 },
                now,
                now,
            ],
        )?;
    }

    let srv = store
        .get_server_raw(&id)?
        .ok_or_else(|| ApiError::internal("created server missing"))?;

    if req.install_now {
        let store_clone = store.clone();
        let srv_clone = srv.clone();
        tokio::spawn(async move {
            store_clone.run_install_or_update(srv_clone, true).await;
        });
    }

    Ok((StatusCode::CREATED, Json(store.enrich_server(srv).await)))
}

#[derive(Deserialize)]
pub struct UpdateServerReq {
    pub name: Option<String>,
    pub steam_app_id: Option<String>,
    pub steam_branch: Option<String>,
    pub workshop_app_id: Option<String>,
    pub workshop_ids: Option<Vec<String>>,
    pub docker_image: Option<String>,
    pub data_mount: Option<String>,
    pub start_command: Option<String>,
    pub stop_signal: Option<String>,
    pub stop_command: Option<String>,
    pub ports: Option<Vec<PortMapping>>,
    pub env: Option<BTreeMap<String, String>>,
    pub memory_mb: Option<i64>,
    pub cpu_limit: Option<f64>,
    pub rcon_port: Option<u16>,
    pub rcon_password: Option<String>,
    pub steam_username: Option<String>,
    pub auto_update: Option<bool>,
    pub auto_start: Option<bool>,
}

pub async fn handle_update_server(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Json(req): Json<UpdateServerReq>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(mut srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    if let Some(v) = req.name && !v.trim().is_empty() {
        srv.name = v.trim().to_string();
    }
    if let Some(v) = req.steam_app_id {
        srv.steam_app_id = v.trim().to_string();
    }
    if let Some(v) = req.steam_branch {
        srv.steam_branch = v.trim().to_string();
    }
    if let Some(v) = req.workshop_app_id {
        srv.workshop_app_id = v.trim().to_string();
    }
    if let Some(v) = req.workshop_ids {
        srv.workshop_ids = v;
    }
    if let Some(v) = req.docker_image && !v.trim().is_empty() {
        srv.docker_image = v.trim().to_string();
    }
    if let Some(v) = req.data_mount && !v.trim().is_empty() {
        srv.data_mount = v.trim().to_string();
    }
    if let Some(v) = req.start_command {
        srv.start_command = v;
    }
    if let Some(v) = req.stop_signal && !v.trim().is_empty() {
        srv.stop_signal = v.trim().to_string();
    }
    if let Some(v) = req.stop_command {
        srv.stop_command = v;
    }
    if let Some(v) = req.ports {
        srv.ports = v;
    }
    if let Some(v) = req.env {
        srv.env = v;
    }
    if let Some(v) = req.memory_mb {
        srv.memory_mb = v.max(256);
    }
    if let Some(v) = req.cpu_limit {
        srv.cpu_limit = v.max(0.0);
    }
    let rcon_port_changed = req.rcon_port.is_some_and(|v| v != srv.rcon_port);
    let rcon_password_changed = req
        .rcon_password
        .as_deref()
        .is_some_and(|v| v != srv.rcon_password);
    if let Some(v) = req.rcon_port {
        srv.rcon_port = v;
    }
    if let Some(v) = req.rcon_password {
        srv.rcon_password = v;
    }
    if let Some(v) = req.steam_username && !v.trim().is_empty() {
        srv.steam_username = v.trim().to_string();
    }
    if let Some(v) = req.auto_update {
        srv.auto_update = v;
    }
    if let Some(v) = req.auto_start {
        srv.auto_start = v;
    }

    let now = Utc::now().to_rfc3339();
    {
        let conn = store.db.lock().unwrap();
        conn.execute(
            "UPDATE servers SET
                name=?1, steam_app_id=?2, steam_branch=?3, workshop_app_id=?4, workshop_ids=?5,
                docker_image=?6, data_mount=?7, start_command=?8, stop_signal=?9, stop_command=?10,
                ports_json=?11, env_json=?12, memory_mb=?13, cpu_limit=?14, rcon_port=?15,
                rcon_password=?16, steam_username=?17, auto_update=?18, auto_start=?19, updated_at=?20
             WHERE id=?21",
            params![
                srv.name,
                srv.steam_app_id,
                srv.steam_branch,
                srv.workshop_app_id,
                serde_json::to_string(&srv.workshop_ids).unwrap_or_else(|_| "[]".into()),
                srv.docker_image,
                srv.data_mount,
                srv.start_command,
                srv.stop_signal,
                srv.stop_command,
                serde_json::to_string(&srv.ports).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&srv.env).unwrap_or_else(|_| "{}".into()),
                srv.memory_mb,
                srv.cpu_limit,
                i64::from(srv.rcon_port),
                srv.rcon_password,
                srv.steam_username,
                if srv.auto_update { 1 } else { 0 },
                if srv.auto_start { 1 } else { 0 },
                now,
                id,
            ],
        )?;
    }

    if rcon_port_changed || rcon_password_changed {
        crate::game_config::sync_rcon_to_game_config(
            &srv,
            &store.server_dir(&id),
            rcon_port_changed,
            rcon_password_changed,
        );
    }

    Ok(Json(store.enrich_server(srv).await))
}

pub async fn handle_delete_server(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let cname = if !srv.container_id.is_empty() {
        srv.container_id.clone()
    } else {
        container_name(&id)
    };
    let _ = store.docker.remove_container(&cname, true).await;

    {
        let conn = store.db.lock().unwrap();
        conn.execute("DELETE FROM servers WHERE id = ?1", params![id])?;
    }
    let dir = store.server_dir(&id);
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    store.remove_custom_logo(&id);
    Ok(Json(serde_json::json!({ "ok": true })))
}

const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;

fn safe_logo_stem(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' })
        .collect()
}

pub fn detect_image_format(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 8 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "image/png"))
    } else if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some(("jpg", "image/jpeg"))
    } else if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        Some(("gif", "image/gif"))
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

pub async fn handle_get_server_logo(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let Some((path, content_type, _)) = store.find_custom_logo(&id) else {
        return Err(ApiError::not_found("custom server logo not set"));
    };
    let bytes = tokio::fs::read(&path).await?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "private, max-age=3600"),
        ],
        bytes,
    ))
}

pub async fn handle_upload_server_logo(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let mut uploaded: Option<Vec<u8>> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("invalid multipart upload: {e}")))?
    {
        if field.file_name().is_some() || field.name() == Some("file") {
            let bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError::bad_request(format!("failed to read logo: {e}")))?;
            if bytes.len() > MAX_LOGO_BYTES {
                return Err(ApiError::bad_request(
                    "logo image must be 2 MB or smaller",
                ));
            }
            uploaded = Some(bytes.to_vec());
            break;
        }
    }
    let Some(bytes) = uploaded else {
        return Err(ApiError::bad_request("no logo file uploaded"));
    };
    let Some((ext, _)) = detect_image_format(&bytes) else {
        return Err(ApiError::bad_request(
            "unsupported image format (use PNG, JPG, WebP, or GIF)",
        ));
    };

    let logos_dir = store.cfg.logos_dir();
    std::fs::create_dir_all(&logos_dir)?;
    store.remove_custom_logo(&id);
    let dest = logos_dir.join(format!("{}.{ext}", safe_logo_stem(&id)));
    tokio::fs::write(&dest, &bytes).await?;

    Ok(Json(store.enrich_server(srv).await))
}

pub async fn handle_delete_server_logo(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    store.remove_custom_logo(&id);
    Ok(Json(store.enrich_server(srv).await))
}

#[derive(Deserialize, Default)]
pub struct InstallReq {
    #[serde(default = "default_true")]
    pub validate: bool,
}
fn default_true() -> bool {
    true
}

pub async fn handle_install_server(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    if store.progress.get(&id).is_some_and(|p| p.active) {
        return Err(ApiError::conflict(
            "task_active",
            "an install or backup task is already running for this server",
        ));
    }
    let req: InstallReq = if body.is_empty() {
        InstallReq::default()
    } else {
        serde_json::from_slice(&body).unwrap_or_default()
    };

    let store_clone = store.clone();
    tokio::spawn(async move {
        store_clone.run_install_or_update(srv, req.validate).await;
    });

    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "started": true }))))
}

pub async fn handle_start_server(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let server_dir = store.ensure_server_dir(&id)?;
    if srv.template_id == "project_zomboid" {
        sync_project_zomboid_runtime_config(&server_dir, &srv);
    }

    let cname = container_name(&id);
    // Recreate container cleanly so edited ports, env vars, RAM, and start commands always apply
    let _ = store.docker.remove_container(&cname, true).await;

    let mount_strategy = store
        .docker
        .detect_data_mount_strategy(&store.cfg.host_data_dir, &store.cfg.data_dir)
        .await;
    let mount = DockerClient::build_mount_spec(
        &mount_strategy,
        &format!("servers/{id}"),
        &srv.data_mount,
    );

    let mut exposed_ports = serde_json::Map::new();
    let mut port_bindings = serde_json::Map::new();
    for p in &srv.ports {
        let proto = if p.protocol.eq_ignore_ascii_case("tcp") {
            "tcp"
        } else {
            "udp"
        };
        let key = format!("{}/{proto}", p.container_port);
        exposed_ports.insert(key.clone(), serde_json::json!({}));
        port_bindings.insert(
            key,
            serde_json::json!([{ "HostPort": p.host_port.to_string() }]),
        );
    }

    let mut env_vec: Vec<String> = srv.env.iter().map(|(k, v)| format!("{k}={v}")).collect();
    env_vec.push(format!("SSM_MEMORY_MB={}", srv.memory_mb));

    let mut host_config = serde_json::json!({
        "Mounts": [mount],
        "PortBindings": port_bindings,
        "RestartPolicy": {
            "Name": if srv.auto_start { "unless-stopped" } else { "no" }
        },
    });
    if srv.memory_mb > 0 {
        host_config["Memory"] = serde_json::json!(srv.memory_mb * 1024 * 1024);
    }
    if srv.cpu_limit > 0.0 {
        host_config["NanoCpus"] = serde_json::json!((srv.cpu_limit * 1_000_000_000.0) as i64);
    }
    if let Some(self_net) = store.docker.detect_self_network().await {
        host_config["NetworkMode"] = serde_json::json!(self_net);
    }

    let mut container_cfg = serde_json::json!({
        "Image": srv.docker_image,
        "Env": env_vec,
        "WorkingDir": srv.data_mount,
        "ExposedPorts": exposed_ports,
        "StopSignal": srv.stop_signal,
        "OpenStdin": true,
        "Tty": false,
        "Labels": {
            "ssm.managed": "true",
            "ssm.server_id": srv.id,
            "ssm.game": srv.game_name,
        },
        "HostConfig": host_config,
    });
    if !srv.start_command.trim().is_empty() {
        container_cfg["Entrypoint"] = serde_json::json!(["/bin/sh", "-c"]);
        container_cfg["Cmd"] = serde_json::json!([srv.start_command]);
    }

    let cid = store
        .docker
        .create_container(&cname, container_cfg)
        .await
        .map_err(|e| ApiError::bad_request(format!("Failed to create game container: {e}")))?;
    store.set_container_id(&id, &cid)?;
    store
        .docker
        .start_container(&cid)
        .await
        .map_err(|e| ApiError::bad_request(format!("Failed to start game container: {e}")))?;

    let updated = store
        .get_server_raw(&id)?
        .ok_or_else(|| ApiError::not_found("server not found"))?;
    Ok(Json(store.enrich_server(updated).await))
}

pub async fn handle_stop_server(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let target = if !srv.container_id.is_empty() {
        srv.container_id.clone()
    } else {
        container_name(&id)
    };

    // Attempt graceful RCON stop command first if configured
    if srv.rcon_port > 0 && !srv.stop_command.trim().is_empty() {
        let _ = store.exec_rcon_on_server(&srv, srv.stop_command.trim()).await;
    }

    store
        .docker
        .stop_container(&target, 30)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to stop server: {e}")))?;

    Ok(Json(store.enrich_server(srv).await))
}

pub async fn handle_kill_server(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let target = if !srv.container_id.is_empty() {
        srv.container_id.clone()
    } else {
        container_name(&id)
    };
    store
        .docker
        .kill_container(&target)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to kill server: {e}")))?;
    Ok(Json(store.enrich_server(srv).await))
}

pub async fn handle_restart_server(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let _ = handle_stop_server(State(store.clone()), Path(id.clone())).await?;
    handle_start_server(State(store), Path(id)).await
}

pub async fn handle_server_stats(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let target = if !srv.container_id.is_empty() {
        srv.container_id
    } else {
        container_name(&id)
    };
    let stats = store
        .docker
        .container_stats(&target)
        .await
        .unwrap_or_default();
    Ok(Json(stats))
}

pub async fn handle_console_tail(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let target = if !srv.container_id.is_empty() {
        srv.container_id
    } else {
        container_name(&id)
    };
    let lines = store
        .docker
        .fetch_logs_tail(&target, 250)
        .await
        .unwrap_or_default();
    Ok(Json(serde_json::json!({ "lines": lines })))
}

pub async fn handle_console_stream(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let target = if !srv.container_id.is_empty() {
        srv.container_id
    } else {
        container_name(&id)
    };
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Event, Infallible>>(128);
    let docker = store.docker.clone();

    tokio::spawn(async move {
        let _ = docker
            .stream_logs_lines(&target, 200, move |line| {
                let payload = serde_json::json!({ "line": line }).to_string();
                tx.try_send(Ok(Event::default().data(payload))).is_ok()
            })
            .await;
    });

    let stream = ReceiverStream::new(rx);
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

#[derive(Deserialize)]
pub struct RconReq {
    pub command: String,
}

pub async fn handle_rcon_command(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Json(req): Json<RconReq>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let cmd = req.command.trim();
    if cmd.is_empty() {
        return Err(ApiError::bad_request("command is required"));
    }
    let output = store.exec_rcon_on_server(&srv, cmd).await?;
    Ok(Json(serde_json::json!({ "ok": true, "output": output })))
}

pub async fn handle_task_progress(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let progress = store.progress.get(&id);
    let active = progress.as_ref().is_some_and(|p| p.active);
    Ok(Json(serde_json::json!({
        "active": active,
        "progress": progress,
    })))
}

pub async fn handle_task_events(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let mut rx = store.progress.subscribe(&id);
    let initial: Option<TaskProgress> = store.progress.get(&id);
    let (tx, out_rx) = tokio::sync::mpsc::channel::<Result<Event, Infallible>>(32);

    tokio::spawn(async move {
        if let Some(p) = initial
            && let Ok(json) = serde_json::to_string(&p)
        {
            let _ = tx.send(Ok(Event::default().data(json))).await;
        }
        while let Ok(p) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&p)
                && tx.send(Ok(Event::default().data(json))).await.is_err()
            {
                break;
            }
        }
    });

    let stream = ReceiverStream::new(out_rx);
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// Keeps Project Zomboid's JVM heap (`ProjectZomboid64.json`) safely below the container
/// memory limit (reserving ~25% headroom for ZGC/native memory) and populates blank RCON
/// settings in `Zomboid/Server/<SERVER_NAME>.ini`.
fn sync_project_zomboid_runtime_config(server_dir: &StdPath, srv: &GameServer) {
    // 1. Sync -Xmx inside ProjectZomboid64.json
    let pz_json_path = server_dir.join("ProjectZomboid64.json");
    if srv.memory_mb > 0
        && let Ok(raw) = std::fs::read_to_string(&pz_json_path)
        && let Ok(mut parsed) = serde_json::from_str::<serde_json::Value>(&raw)
        && let Some(vm_args) = parsed["vmArgs"].as_array_mut()
    {
        let heap_mb = ((srv.memory_mb * 3) / 4).max(1024);
        let xmx_arg = format!("-Xmx{heap_mb}m");
        let mut replaced = false;
        for arg in vm_args.iter_mut() {
            if arg.as_str().is_some_and(|s| s.starts_with("-Xmx")) {
                *arg = serde_json::Value::String(xmx_arg.clone());
                replaced = true;
            }
        }
        if !replaced {
            vm_args.push(serde_json::Value::String(xmx_arg));
        }
        if let Ok(pretty) = serde_json::to_string_pretty(&parsed) {
            let _ = std::fs::write(&pz_json_path, pretty);
        }
    }

    // 2. Sync blank RCONPassword / RCONPort inside Zomboid/Server/<SERVER_NAME>.ini
    let server_name = srv
        .env
        .get("SERVER_NAME")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("pzserver");
    let ini_path = server_dir
        .join("Zomboid")
        .join("Server")
        .join(format!("{server_name}.ini"));
    if let Ok(content) = std::fs::read_to_string(&ini_path) {
        let mut updated = content;
        let mut changed = false;
        if srv.rcon_port > 0 {
            let next = crate::mods::update_ini_key(&updated, "RCONPort", &srv.rcon_port.to_string());
            if next != updated {
                updated = next;
                changed = true;
            }
        }
        if !srv.rcon_password.trim().is_empty()
            && updated
                .lines()
                .any(|l| l.trim() == "RCONPassword=")
        {
            updated = crate::mods::update_ini_key(&updated, "RCONPassword", srv.rcon_password.trim());
            changed = true;
        }
        if changed {
            let _ = std::fs::write(&ini_path, updated);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cgroup_memory_counts_file_cache_as_available() {
        let gb = 1024u64.pow(3);
        let stat = format!("anon {}\nfile {}\n", 7 * gb, 23 * gb);
        // 32 GB LXC, 33 GB charged of which 23 GB is page cache -> 22 GB free.
        let (total, avail) =
            super::cgroup_memory(32 * gb, &(33 * gb).to_string(), &stat, Some("max")).unwrap();
        assert_eq!(total, 32 * gb);
        assert_eq!(avail, 22 * gb);
        // A numeric memory.max below MemTotal becomes the total.
        let (total, avail) =
            super::cgroup_memory(32 * gb, &(5 * gb).to_string(), "file 1073741824\n", Some("8589934592")).unwrap();
        assert_eq!((total, avail), (8 * gb, 4 * gb));
        assert!(super::cgroup_memory(32 * gb, "garbage", "", None).is_none());
    }

    use super::*;
    use tempfile::TempDir;

    #[test]
    fn syncs_project_zomboid_heap_and_blank_rcon_password() {
        let tmp = TempDir::new().unwrap();
        let pz_json = tmp.path().join("ProjectZomboid64.json");
        std::fs::write(
            &pz_json,
            r#"{"mainClass":"zombie/network/GameServer","vmArgs":["-Xmx8g","-XX:+UseZGC"]}"#,
        )
        .unwrap();
        let ini_dir = tmp.path().join("Zomboid").join("Server");
        std::fs::create_dir_all(&ini_dir).unwrap();
        std::fs::write(
            ini_dir.join("pzserver.ini"),
            "DefaultPort=16261\nRCONPort=27015\nRCONPassword=\n",
        )
        .unwrap();

        let srv = GameServer {
            id: "s1".into(),
            name: "PZ".into(),
            template_id: "project_zomboid".into(),
            game_name: "Project Zomboid".into(),
            steam_app_id: "380870".into(),
            steam_branch: String::new(),
            workshop_app_id: "108600".into(),
            workshop_ids: Vec::new(),
            docker_image: "cm2network/steamcmd:latest".into(),
            data_mount: "/data".into(),
            start_command: String::new(),
            stop_signal: "SIGTERM".into(),
            stop_command: "quit".into(),
            ports: Vec::new(),
            env: BTreeMap::from([("SERVER_NAME".into(), "pzserver".into())]),
            memory_mb: 8192,
            cpu_limit: 0.0,
            rcon_port: 27015,
            rcon_password: "my-rcon-secret".into(),
            steam_username: "anonymous".into(),
            auto_update: false,
            auto_start: false,
            container_id: String::new(),
            installed: true,
            created_at: String::new(),
            updated_at: String::new(),
            state: "stopped".into(),
            running: false,
            oom_killed: false,
            started_at: String::new(),
            task_active: false,
            logo_url: String::new(),
            has_custom_logo: false,
        };

        sync_project_zomboid_runtime_config(tmp.path(), &srv);

        let updated_json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&pz_json).unwrap()).unwrap();
        assert_eq!(updated_json["vmArgs"][0], "-Xmx6144m");
        let updated_ini = std::fs::read_to_string(ini_dir.join("pzserver.ini")).unwrap();
        assert!(updated_ini.contains("RCONPassword=my-rcon-secret\n"));
    }

    #[test]
    fn validates_logo_magic_bytes_and_resolves_default_steam_art() {
        assert_eq!(
            detect_image_format(b"\x89PNG\r\n\x1a\n0000"),
            Some(("png", "image/png"))
        );
        assert_eq!(
            detect_image_format(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(("jpg", "image/jpeg"))
        );
        assert_eq!(
            detect_image_format(b"RIFF\x00\x00\x00\x00WEBP"),
            Some(("webp", "image/webp"))
        );
        assert_eq!(detect_image_format(b"GIF89a"), Some(("gif", "image/gif")));
        assert_eq!(detect_image_format(b"<svg></svg>"), None);

        assert!(default_logo_url_for("project_zomboid", "108600", "380870").contains("/108600/header.jpg"));
        assert!(default_logo_url_for("palworld", "", "2394010").contains("/1623730/header.jpg"));
        assert!(default_logo_url_for("custom_steam", "", "730").contains("/730/header.jpg"));
        assert!(default_logo_url_for("custom_docker", "", "").is_empty());
    }
}
