use crate::error::ApiError;
use crate::mods::update_ini_key;
use crate::servers::{GameServer, ServerStore, container_name, handle_start_server, handle_stop_server};
use axum::{
    Json,
    extract::{Path, State},
    response::IntoResponse,
};
use chrono::Utc;
use flate2::{Compression, write::GzEncoder};
use rand::Rng;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::{Path as StdPath, PathBuf};
use uuid::Uuid;

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct ResetWorldReq {
    /// Keep player character saves (e.g. PZ `players.db` + `WorldDictionary.bin`, ARK `.arkprofile`, Palworld `Players/`).
    #[serde(default)]
    pub keep_players: bool,
    /// Keep player accounts, roles, whitelist & bans (Project Zomboid `Zomboid/db/<server>.db`).
    #[serde(default = "default_true")]
    pub keep_accounts: bool,
    /// Create a lightweight save/config backup archive in SSM Backups before resetting.
    #[serde(default = "default_true")]
    pub backup_before_reset: bool,
    /// Bump `ResetID` in Project Zomboid `.ini` so clients automatically clear cached world files.
    #[serde(default = "default_true")]
    pub bump_reset_id: bool,
    /// Restart the server automatically after reset if it was running beforehand.
    #[serde(default = "default_true")]
    pub restart_after: bool,
}

#[derive(Debug, Serialize)]
pub struct ResetWorldResponse {
    pub ok: bool,
    pub backup_id: Option<String>,
    pub backup_name: Option<String>,
    pub removed_entries: usize,
    pub new_reset_id: Option<String>,
    pub kept_players: bool,
    pub kept_accounts: bool,
    pub restarted: bool,
    pub message: String,
}

pub fn supports_world_reset(template_id: &str) -> bool {
    matches!(template_id, "project_zomboid" | "ark_se" | "palworld" | "valheim")
}

fn pz_server_name(srv: &GameServer) -> String {
    srv.env
        .get("SERVER_NAME")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("pzserver")
        .to_string()
}

fn resolve_pz_save_dir(server_dir: &StdPath, server_name: &str) -> Option<PathBuf> {
    let mp_dir = server_dir.join("Zomboid").join("Saves").join("Multiplayer");
    if !mp_dir.is_dir() {
        return None;
    }
    let exact = mp_dir.join(server_name);
    if exact.is_dir() {
        return Some(exact);
    }
    // Case-insensitive match fallback
    if let Ok(entries) = std::fs::read_dir(&mp_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(server_name))
            {
                return Some(p);
            }
        }
    }
    None
}

fn collect_relative_files(dir: &StdPath, base: &StdPath, out: &mut Vec<(PathBuf, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_relative_files(&p, base, out);
        } else if meta.is_file()
            && let Ok(rel) = p.strip_prefix(base).map(PathBuf::from)
        {
            out.push((p, rel));
        }
    }
}

/// Archives only the game's world saves, player DB, and server config (skipping multi-GB binaries)
/// so pre-reset safety backups complete in seconds and appear in the Backups tab.
pub fn create_world_save_backup(
    srv: &GameServer,
    server_dir: &StdPath,
    backup_path: &StdPath,
) -> std::io::Result<u64> {
    let candidate_dirs: Vec<PathBuf> = match srv.template_id.as_str() {
        "project_zomboid" => vec![
            server_dir.join("Zomboid").join("Saves"),
            server_dir.join("Zomboid").join("db"),
            server_dir.join("Zomboid").join("Server"),
        ],
        "ark_se" => vec![server_dir.join("ShooterGame").join("Saved")],
        "palworld" => vec![server_dir.join("Pal").join("Saved")],
        "valheim" => vec![
            server_dir.join("worlds_local"),
            server_dir.join("worlds"),
        ],
        _ => Vec::new(),
    };

    let mut files = Vec::new();
    for dir in candidate_dirs {
        if dir.is_dir() {
            collect_relative_files(&dir, server_dir, &mut files);
        }
    }

    if let Some(parent) = backup_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let out_file = File::create(backup_path)?;
    let enc = GzEncoder::new(out_file, Compression::fast());
    let mut tar = tar::Builder::new(enc);
    for (abs, rel) in files {
        let _ = tar.append_path_with_name(&abs, &rel);
    }
    let enc = tar.into_inner()?;
    let _ = enc.finish()?;
    Ok(std::fs::metadata(backup_path).map(|m| m.len()).unwrap_or(0))
}

fn is_pz_preserved_player_entry(name: &str) -> bool {
    matches!(
        name,
        "players.db"
            | "players.db-journal"
            | "players.db-wal"
            | "players.db-shm"
            | "WorldDictionary.bin"
            | "WorldDictionaryLog.lua"
            | "WorldDictionaryReadable.lua"
    )
}

fn bump_pz_reset_id(ini_path: &StdPath) -> std::io::Result<Option<String>> {
    if !ini_path.is_file() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(ini_path)?;
    let mut current_id: Option<u64> = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("ResetID=")
            && let Ok(n) = rest.trim().parse::<u64>()
        {
            current_id = Some(n);
            break;
        }
    }
    let next_id = match current_id {
        Some(n) => n.saturating_add(1),
        None => rand::thread_rng().gen_range(1_000_000..99_999_999),
    };
    let next_str = next_id.to_string();
    let updated = update_ini_key(&content, "ResetID", &next_str);
    std::fs::write(ini_path, updated)?;
    Ok(Some(next_str))
}

fn remove_path_any(path: &StdPath) -> std::io::Result<bool> {
    if !path.exists() {
        return Ok(false);
    }
    if path.is_dir() {
        std::fs::remove_dir_all(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(true)
}

#[derive(Debug, Default)]
pub struct ResetFilesOutcome {
    pub removed_entries: usize,
    pub new_reset_id: Option<String>,
}

pub fn reset_world_files(
    srv: &GameServer,
    server_dir: &StdPath,
    keep_players: bool,
    keep_accounts: bool,
    bump_reset_id: bool,
) -> std::io::Result<ResetFilesOutcome> {
    let mut out = ResetFilesOutcome::default();

    match srv.template_id.as_str() {
        "project_zomboid" => {
            let sname = pz_server_name(srv);
            if let Some(save_dir) = resolve_pz_save_dir(server_dir, &sname) {
                if keep_players {
                    for entry in std::fs::read_dir(&save_dir)?.flatten() {
                        let fname = entry.file_name();
                        let fname_str = fname.to_string_lossy();
                        if is_pz_preserved_player_entry(&fname_str) {
                            continue;
                        }
                        if remove_path_any(&entry.path())? {
                            out.removed_entries += 1;
                        }
                    }
                } else if remove_path_any(&save_dir)? {
                    out.removed_entries += 1;
                }
            }

            if !keep_accounts {
                let db_dir = server_dir.join("Zomboid").join("db");
                for suffix in ["", "-journal", "-wal", "-shm"] {
                    let db_file = db_dir.join(format!("{sname}.db{suffix}"));
                    if remove_path_any(&db_file)? {
                        out.removed_entries += 1;
                    }
                }
            }

            if bump_reset_id {
                let ini_path = server_dir
                    .join("Zomboid")
                    .join("Server")
                    .join(format!("{sname}.ini"));
                out.new_reset_id = bump_pz_reset_id(&ini_path)?;
            }
        }
        "ark_se" => {
            let save_dir = server_dir
                .join("ShooterGame")
                .join("Saved")
                .join("SavedArks");
            if save_dir.is_dir() {
                for entry in std::fs::read_dir(&save_dir)?.flatten() {
                    let p = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    if keep_players
                        && (name.ends_with(".arkprofile")
                            || name.ends_with(".profilebak")
                            || name.ends_with(".arktribe")
                            || name.ends_with(".tribebak"))
                    {
                        continue;
                    }
                    if remove_path_any(&p)? {
                        out.removed_entries += 1;
                    }
                }
            }
        }
        "palworld" => {
            let save_root = server_dir.join("Pal").join("Saved").join("SaveGames");
            if save_root.is_dir() {
                if keep_players {
                    // Palworld stores worlds at SaveGames/0/<world_hash>/ with a Players/ subfolder
                    let slot0 = save_root.join("0");
                    if slot0.is_dir() {
                        for world_entry in std::fs::read_dir(&slot0)?.flatten() {
                            let wp = world_entry.path();
                            if !wp.is_dir() {
                                continue;
                            }
                            for item in std::fs::read_dir(&wp)?.flatten() {
                                let name = item.file_name().to_string_lossy().to_string();
                                if name.eq_ignore_ascii_case("Players") {
                                    continue;
                                }
                                if remove_path_any(&item.path())? {
                                    out.removed_entries += 1;
                                }
                            }
                        }
                    }
                } else if remove_path_any(&save_root)? {
                    out.removed_entries += 1;
                }
            }
        }
        "valheim" => {
            for rel in ["worlds_local", "worlds"] {
                let wdir = server_dir.join(rel);
                if wdir.is_dir() {
                    for entry in std::fs::read_dir(&wdir)?.flatten() {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if name.ends_with(".db")
                            || name.ends_with(".fwl")
                            || name.ends_with(".old")
                        {
                            if remove_path_any(&entry.path())? {
                                out.removed_entries += 1;
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    Ok(out)
}

pub async fn handle_reset_world(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Json(req): Json<ResetWorldReq>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    if !supports_world_reset(&srv.template_id) {
        return Err(ApiError::bad_request(
            "One-click world reset is available for Project Zomboid, ARK, Palworld, and Valheim templates. For custom containers, delete save files in the Files tab.",
        ));
    }
    if store.progress.get(&id).is_some_and(|p| p.active) {
        return Err(ApiError::conflict(
            "task_active",
            "another task is already running for this server",
        ));
    }

    let target = if !srv.container_id.is_empty() {
        srv.container_id.clone()
    } else {
        container_name(&id)
    };
    let was_running = store
        .docker
        .inspect_container(&target)
        .await
        .ok()
        .flatten()
        .is_some_and(|i| i.running);

    if was_running {
        let _ = handle_stop_server(State(store.clone()), Path(id.clone())).await?;
    }

    let server_dir = store.ensure_server_dir(&id)?;
    let mut backup_id: Option<String> = None;
    let mut backup_name: Option<String> = None;

    if req.backup_before_reset {
        let bid = Uuid::new_v4().to_string();
        let now = Utc::now();
        let label = format!("Pre-reset world backup {}", now.format("%Y-%m-%d %H:%M"));
        let filename = format!(
            "{}_prereset_{}.tar.gz",
            &id[..8.min(id.len())],
            now.format("%Y%m%d_%H%M%S")
        );
        let backup_path = store.cfg.backup_dir.join(&filename);
        let srv_clone = srv.clone();
        let dir_clone = server_dir.clone();
        let bp_clone = backup_path.clone();
        let size = tokio::task::spawn_blocking(move || {
            create_world_save_backup(&srv_clone, &dir_clone, &bp_clone)
        })
        .await
        .map_err(|e| ApiError::internal(format!("backup task failed: {e}")))?
        .map_err(|e| ApiError::internal(format!("failed to create pre-reset backup: {e}")))?;

        {
            let conn = store.db.lock().unwrap();
            conn.execute(
                "INSERT INTO backups (id, server_id, name, filename, size_bytes, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![bid, id, label, filename, size as i64, now.to_rfc3339()],
            )?;
        }
        backup_id = Some(bid);
        backup_name = Some(label);
    }

    let srv_clone = srv.clone();
    let dir_clone = server_dir.clone();
    let keep_players = req.keep_players;
    let keep_accounts = req.keep_accounts;
    let bump_reset_id = req.bump_reset_id;
    let outcome = tokio::task::spawn_blocking(move || {
        reset_world_files(&srv_clone, &dir_clone, keep_players, keep_accounts, bump_reset_id)
    })
    .await
    .map_err(|e| ApiError::internal(format!("world reset task failed: {e}")))?
    .map_err(|e| ApiError::internal(format!("failed to reset world files: {e}")))?;

    // Clear stale coordinates / death markers if characters were wiped, while preserving SSM's player roster
    if !req.keep_players {
        let conn = store.db.lock().unwrap();
        let _ = conn.execute(
            "UPDATE server_players SET pos_x = NULL, pos_y = NULL, pos_z = NULL, is_dead = 0, character_name = '' WHERE server_id = ?1",
            params![id],
        );
    }

    let mut restarted = false;
    if was_running && req.restart_after {
        let _ = handle_start_server(State(store.clone()), Path(id.clone())).await?;
        restarted = true;
    }

    let mut parts = Vec::new();
    if req.keep_players {
        parts.push("Map reset while keeping player characters".to_string());
    } else {
        parts.push("Fresh world reset completed".to_string());
    }
    if backup_name.is_some() {
        parts.push("saved a pre-reset backup".to_string());
    }
    if let Some(ref rid) = outcome.new_reset_id {
        parts.push(format!("bumped ResetID to {rid}"));
    }
    if restarted {
        parts.push("restarted server".to_string());
    }

    Ok(Json(ResetWorldResponse {
        ok: true,
        backup_id,
        backup_name,
        removed_entries: outcome.removed_entries,
        new_reset_id: outcome.new_reset_id,
        kept_players: req.keep_players,
        kept_accounts: req.keep_accounts,
        restarted,
        message: format!("{}.", parts.join(", ")),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    fn sample_pz_server() -> GameServer {
        GameServer {
            id: "s-pz-1".into(),
            name: "My PZ Server".into(),
            template_id: "project_zomboid".into(),
            game_name: "Project Zomboid".into(),
            steam_app_id: "380870".into(),
            steam_branch: String::new(),
            workshop_app_id: "108600".into(),
            workshop_ids: vec![],
            docker_image: "cm2network/steamcmd:latest".into(),
            data_mount: "/data".into(),
            start_command: String::new(),
            stop_signal: "SIGTERM".into(),
            stop_command: "quit".into(),
            ports: vec![],
            env: BTreeMap::from([("SERVER_NAME".into(), "pzserver".into())]),
            memory_mb: 8192,
            cpu_limit: 0.0,
            rcon_port: 27015,
            rcon_password: String::new(),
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
        }
    }

    fn seed_pz_tree(root: &StdPath) {
        let save = root
            .join("Zomboid")
            .join("Saves")
            .join("Multiplayer")
            .join("pzserver");
        std::fs::create_dir_all(save.join("map")).unwrap();
        std::fs::write(save.join("map").join("chunk_1.bin"), b"map-data").unwrap();
        std::fs::write(save.join("players.db"), b"players-sqlite").unwrap();
        std::fs::write(save.join("vehicles.db"), b"vehicles-sqlite").unwrap();
        std::fs::write(save.join("WorldDictionary.bin"), b"dict").unwrap();

        let db = root.join("Zomboid").join("db");
        std::fs::create_dir_all(&db).unwrap();
        std::fs::write(db.join("pzserver.db"), b"accounts-sqlite").unwrap();

        let srv = root.join("Zomboid").join("Server");
        std::fs::create_dir_all(&srv).unwrap();
        std::fs::write(
            srv.join("pzserver.ini"),
            "PublicName=Test\nMods=ZombieBuddy;Viewpoint\nResetID=8126218\n",
        )
        .unwrap();
    }

    #[test]
    fn pz_full_reset_removes_world_keeps_accounts_and_bumps_reset_id() {
        let tmp = TempDir::new().unwrap();
        seed_pz_tree(tmp.path());
        let srv = sample_pz_server();

        let outcome = reset_world_files(&srv, tmp.path(), false, true, true).unwrap();
        assert_eq!(outcome.removed_entries, 1);
        assert_eq!(outcome.new_reset_id.as_deref(), Some("8126219"));
        assert!(!tmp.path().join("Zomboid/Saves/Multiplayer/pzserver").exists());
        assert!(tmp.path().join("Zomboid/db/pzserver.db").is_file());
        let ini = std::fs::read_to_string(tmp.path().join("Zomboid/Server/pzserver.ini")).unwrap();
        assert!(ini.contains("ResetID=8126219\n"));
        assert!(ini.contains("Mods=ZombieBuddy;Viewpoint\n"));
    }

    #[test]
    fn pz_map_only_reset_keeps_players_db_and_world_dictionary() {
        let tmp = TempDir::new().unwrap();
        seed_pz_tree(tmp.path());
        let srv = sample_pz_server();

        let outcome = reset_world_files(&srv, tmp.path(), true, true, false).unwrap();
        assert!(outcome.removed_entries >= 2);
        assert_eq!(outcome.new_reset_id, None);
        let save = tmp.path().join("Zomboid/Saves/Multiplayer/pzserver");
        assert!(save.join("players.db").is_file());
        assert!(save.join("WorldDictionary.bin").is_file());
        assert!(!save.join("map").exists());
        assert!(!save.join("vehicles.db").exists());
        let ini = std::fs::read_to_string(tmp.path().join("Zomboid/Server/pzserver.ini")).unwrap();
        assert!(ini.contains("ResetID=8126218\n"));
    }

    #[test]
    fn pz_pre_reset_backup_archives_saves_and_wipes_accounts_when_requested() {
        let tmp = TempDir::new().unwrap();
        seed_pz_tree(tmp.path());
        let srv = sample_pz_server();

        let backup_file = tmp.path().join("pre_reset.tar.gz");
        let bytes = create_world_save_backup(&srv, tmp.path(), &backup_file).unwrap();
        assert!(bytes > 0);
        assert!(backup_file.is_file());

        let outcome = reset_world_files(&srv, tmp.path(), false, false, true).unwrap();
        assert!(outcome.removed_entries >= 2);
        assert!(!tmp.path().join("Zomboid/db/pzserver.db").exists());
    }
}
