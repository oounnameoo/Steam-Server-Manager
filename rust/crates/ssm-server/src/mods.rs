use crate::docker::{DockerClient, parse_steamcmd_progress_line};
use crate::error::ApiError;
use crate::servers::{GameServer, ServerStore};
use axum::{
    Json,
    extract::{Multipart, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::{Component, Path as StdPath};
use std::sync::{Arc, Mutex};
use url::Url;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerMod {
    pub id: String,
    pub server_id: String,
    pub source: String,
    pub workshop_id: String,
    pub mod_ids: Vec<String>,
    pub title: String,
    pub description: String,
    pub preview_url: String,
    pub file_size: u64,
    pub enabled: bool,
    pub installed_path: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkshopLookupItem {
    pub workshop_id: String,
    pub title: String,
    pub description: String,
    pub preview_url: String,
    pub file_size: u64,
    pub consumer_app_id: String,
    pub mod_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ModConfigHint {
    pub supports_workshop: bool,
    pub workshop_app_id: String,
    pub upload_target_dir: String,
    pub config_sync_target: String,
}

pub fn mod_config_hint(srv: &GameServer) -> ModConfigHint {
    let upload_target_dir = match srv.template_id.as_str() {
        "palworld" => "Pal/Content/Paks/~mods".to_string(),
        "valheim" => "BepInEx/plugins".to_string(),
        "ark_se" => "ShooterGame/Content/Mods".to_string(),
        "project_zomboid" => "Zomboid/mods".to_string(),
        _ => "mods".to_string(),
    };
    let config_sync_target = match srv.template_id.as_str() {
        "project_zomboid" => {
            let name = srv
                .env
                .get("SERVER_NAME")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("pzserver");
            format!("Zomboid/Server/{name}.ini (WorkshopItems & Mods)")
        }
        "ark_se" => "ShooterGame/Saved/Config/LinuxServer/GameUserSettings.ini (ActiveMods)".to_string(),
        _ => String::new(),
    };
    ModConfigHint {
        supports_workshop: !srv.workshop_app_id.trim().is_empty()
            || matches!(srv.template_id.as_str(), "project_zomboid" | "ark_se" | "custom_steam"),
        workshop_app_id: srv.workshop_app_id.clone(),
        upload_target_dir,
        config_sync_target,
    }
}

/// Extracts numeric Steam Workshop IDs from URLs or raw comma/whitespace-separated ID lists.
pub fn extract_workshop_ids(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();

    for token in raw.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        let candidate = if trimmed.chars().all(|c| c.is_ascii_digit()) {
            Some(trimmed.to_string())
        } else if let Ok(url) = Url::parse(trimmed) {
            url.query_pairs()
                .find(|(k, _)| k.eq_ignore_ascii_case("id"))
                .map(|(_, v)| v.trim().to_string())
                .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()))
        } else {
            // Try finding `id=<digits>` inside partial strings
            trimmed.split("id=").nth(1).map(|rest| {
                rest.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
            })
        };

        if let Some(id) = candidate
            && !id.is_empty()
            && id.len() <= 20
            && seen.insert(id.clone())
        {
            out.push(id);
        }
    }
    out
}

/// Extracts Project Zomboid `Mod ID:` declarations from a Workshop item description.
pub fn parse_pz_mod_ids_from_description(desc: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut seen = BTreeSet::new();
    for line in desc.lines() {
        let cleaned = line
            .replace("[b]", "")
            .replace("[/b]", "")
            .replace("[h1]", "")
            .replace("[/h1]", "")
            .replace('*', "");
        let lower = cleaned.to_ascii_lowercase();
        if let Some(pos) = lower.find("mod id:") {
            let after = cleaned[pos + "mod id:".len()..].trim();
            for part in after.split([',', ';']) {
                let candidate = part
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_matches(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-' | '.'));
                if !candidate.is_empty()
                    && candidate.len() <= 80
                    && seen.insert(candidate.to_string())
                {
                    ids.push(candidate.to_string());
                }
            }
        }
    }
    ids
}

fn collect_pz_mod_info_paths(workshop_item_dir: &StdPath) -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    let mods_dir = workshop_item_dir.join("mods");
    let Ok(rd) = std::fs::read_dir(&mods_dir) else {
        return paths;
    };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for mod_dir in entries {
        if !mod_dir.is_dir() {
            continue;
        }
        // Check Build 42 subdirectories first (`42.xx/`, `42/`, `common/`), then legacy root `mod.info`
        if let Ok(sub_rd) = std::fs::read_dir(&mod_dir) {
            let mut subdirs: Vec<_> = sub_rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            subdirs.sort();
            for sub in subdirs {
                let name = sub.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name == "common" || name == "42" || name.starts_with("42.") {
                    let candidate = sub.join("mod.info");
                    if candidate.is_file() {
                        paths.push(candidate);
                    }
                }
            }
        }
        let root_info = mod_dir.join("mod.info");
        if root_info.is_file() {
            paths.push(root_info);
        }
    }
    paths
}

/// Scans downloaded Project Zomboid `mod.info` files (Build 41 & Build 42 layouts)
/// for authoritative `id=...` values.
pub fn scan_pz_mod_info_ids(workshop_item_dir: &StdPath) -> Vec<String> {
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    for info_path in collect_pz_mod_info_paths(workshop_item_dir) {
        let Ok(text) = std::fs::read_to_string(&info_path) else {
            continue;
        };
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=')
                && k.trim().eq_ignore_ascii_case("id")
            {
                let val = v.trim();
                if !val.is_empty() && seen.insert(val.to_string()) {
                    found.push(val.to_string());
                }
            }
        }
    }
    found
}

/// Scans Project Zomboid `mod.info` files for `require=...` dependency mod IDs.
pub fn scan_pz_mod_requires(workshop_item_dir: &StdPath) -> Vec<String> {
    let mut requires = Vec::new();
    let mut seen = BTreeSet::new();
    for info_path in collect_pz_mod_info_paths(workshop_item_dir) {
        let Ok(text) = std::fs::read_to_string(&info_path) else {
            continue;
        };
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=')
                && k.trim().eq_ignore_ascii_case("require")
            {
                for part in v.split([',', ';']) {
                    let dep = part.trim().trim_start_matches('\\').trim();
                    if !dep.is_empty() && seen.insert(dep.to_string()) {
                        requires.push(dep.to_string());
                    }
                }
            }
        }
    }
    requires
}

fn summarize_desc(raw: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in raw.chars() {
        if ch == '[' {
            in_tag = true;
            continue;
        }
        if ch == ']' {
            in_tag = false;
            continue;
        }
        if !in_tag {
            out.push(ch);
        }
        if out.len() >= 220 {
            break;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn fetch_steam_workshop_items(input_ids: &[String]) -> Result<(Option<String>, Vec<WorkshopLookupItem>), ApiError> {
    if input_ids.is_empty() {
        return Err(ApiError::bad_request(
            "enter at least one Steam Workshop URL or numeric item/collection ID",
        ));
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("Steam-Server-Manager/0.1")
        .build()
        .map_err(|e| ApiError::internal(format!("build http client: {e}")))?;

    // 1. Expand any Collection IDs via GetCollectionDetails
    let mut expanded_ids: Vec<String> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut collection_id_detected: Option<String> = None;

    let mut col_form = format!("collectioncount={}", input_ids.len());
    for (i, id) in input_ids.iter().enumerate() {
        col_form.push_str(&format!("&publishedfileids[{i}]={}", urlencoding::encode(id)));
    }
    if let Ok(resp) = client
        .post("https://api.steampowered.com/ISteamRemoteStorage/GetCollectionDetails/v1/")
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(col_form)
        .send()
        .await
        && resp.status().is_success()
        && let Ok(val) = resp.json::<Value>().await
        && let Some(details) = val["response"]["collectiondetails"].as_array()
    {
        for (idx, col) in details.iter().enumerate() {
            if col["result"].as_i64() == Some(1)
                && let Some(children) = col["children"].as_array()
                && !children.is_empty()
            {
                if collection_id_detected.is_none()
                    && let Some(cid) = input_ids.get(idx)
                {
                    collection_id_detected = Some(cid.clone());
                }
                for child in children {
                    if let Some(cid) = child["publishedfileid"].as_str()
                        && seen.insert(cid.to_string())
                    {
                        expanded_ids.push(cid.to_string());
                    }
                }
                continue;
            }
            if let Some(orig) = input_ids.get(idx)
                && seen.insert(orig.clone())
            {
                expanded_ids.push(orig.clone());
            }
        }
    }
    if expanded_ids.is_empty() {
        expanded_ids = input_ids.to_vec();
    }

    // Cap single import to 100 items to keep Steam API calls bounded
    expanded_ids.truncate(100);

    // 2. Fetch PublishedFileDetails for all expanded IDs
    let mut item_form = format!("itemcount={}", expanded_ids.len());
    for (i, id) in expanded_ids.iter().enumerate() {
        item_form.push_str(&format!("&publishedfileids[{i}]={}", urlencoding::encode(id)));
    }
    let resp = client
        .post("https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/")
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(item_form)
        .send()
        .await
        .map_err(|e| ApiError::bad_request(format!("Could not contact Steam Workshop API: {e}")))?;

    if !resp.status().is_success() {
        return Err(ApiError::bad_request(format!(
            "Steam Workshop API returned status {}",
            resp.status()
        )));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| ApiError::internal(format!("parse Steam API response: {e}")))?;

    let mut items = Vec::new();
    if let Some(files) = val["response"]["publishedfiledetails"].as_array() {
        for f in files {
            let wid = f["publishedfileid"].as_str().unwrap_or("").to_string();
            if wid.is_empty() {
                continue;
            }
            let ok = f["result"].as_i64() == Some(1);
            let title = if ok {
                f["title"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&wid)
                    .to_string()
            } else {
                format!("Workshop Item {wid}")
            };
            let raw_desc = f["description"].as_str().unwrap_or("");
            let mod_ids = parse_pz_mod_ids_from_description(raw_desc);
            let file_size = f["file_size"]
                .as_u64()
                .or_else(|| f["file_size"].as_str().and_then(|s| s.parse().ok()))
                .unwrap_or(0);
            let consumer_app_id = f["consumer_app_id"]
                .as_u64()
                .map(|n| n.to_string())
                .unwrap_or_default();

            items.push(WorkshopLookupItem {
                workshop_id: wid,
                title,
                description: summarize_desc(raw_desc),
                preview_url: f["preview_url"].as_str().unwrap_or("").to_string(),
                file_size,
                consumer_app_id,
                mod_ids,
            });
        }
    }

    Ok((collection_id_detected, items))
}

fn row_to_mod(r: &rusqlite::Row) -> rusqlite::Result<ServerMod> {
    let mod_ids_json: String = r.get(4)?;
    Ok(ServerMod {
        id: r.get(0)?,
        server_id: r.get(1)?,
        source: r.get(2)?,
        workshop_id: r.get(3)?,
        mod_ids: serde_json::from_str(&mod_ids_json).unwrap_or_default(),
        title: r.get(5)?,
        description: r.get(6)?,
        preview_url: r.get(7)?,
        file_size: r.get::<_, i64>(8)? as u64,
        enabled: r.get::<_, i64>(9)? != 0,
        installed_path: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}

fn list_server_mods_db(store: &ServerStore, server_id: &str) -> Result<Vec<ServerMod>, ApiError> {
    let conn = store.db.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT id, server_id, source, workshop_id, mod_ids, title, description, preview_url,
                file_size, enabled, installed_path, created_at, updated_at
         FROM server_mods WHERE server_id = ?1 ORDER BY created_at ASC",
    )?;
    let rows = stmt.query_map(params![server_id], row_to_mod)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn sync_server_workshop_ids_column(store: &ServerStore, server_id: &str) -> Result<(), ApiError> {
    let mods = list_server_mods_db(store, server_id)?;
    let enabled_ids: Vec<String> = mods
        .into_iter()
        .filter(|m| m.enabled && m.source == "workshop" && !m.workshop_id.is_empty())
        .map(|m| m.workshop_id)
        .collect();
    let json = serde_json::to_string(&enabled_ids).unwrap_or_else(|_| "[]".into());
    let conn = store.db.lock().unwrap();
    conn.execute(
        "UPDATE servers SET workshop_ids = ?1, updated_at = ?2 WHERE id = ?3",
        params![json, Utc::now().to_rfc3339(), server_id],
    )?;
    Ok(())
}

// --- Per-Game Config File Synchronization ---

pub fn update_ini_key(content: &str, key: &str, value: &str) -> String {
    let prefix = format!("{key}=");
    let mut found = false;
    let mut lines: Vec<String> = Vec::new();
    for line in content.lines() {
        if line.trim_start().starts_with(&prefix) {
            lines.push(format!("{key}={value}"));
            found = true;
        } else {
            lines.push(line.to_string());
        }
    }
    if !found {
        lines.push(format!("{key}={value}"));
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

pub fn update_ini_section_key(content: &str, section: &str, key: &str, value: &str) -> String {
    let section_header = format!("[{section}]");
    let prefix = format!("{key}=");
    let mut lines: Vec<String> = content.lines().map(ToString::to_string).collect();
    let mut in_section = false;
    let mut section_end_idx: Option<usize> = None;

    for (idx, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_section {
                section_end_idx = Some(idx);
                in_section = false;
            }
            if trimmed.eq_ignore_ascii_case(&section_header) {
                in_section = true;
            }
            continue;
        }
        if in_section && trimmed.starts_with(&prefix) {
            *line = format!("{key}={value}");
            let mut out = lines.join("\n");
            out.push('\n');
            return out;
        }
    }

    if in_section {
        lines.push(format!("{key}={value}"));
    } else if let Some(idx) = section_end_idx {
        lines.insert(idx, format!("{key}={value}"));
    } else {
        if !lines.is_empty() && !lines.last().unwrap().is_empty() {
            lines.push(String::new());
        }
        lines.push(section_header);
        lines.push(format!("{key}={value}"));
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn order_pz_mods_by_requires<'a>(
    mods: &[&'a ServerMod],
    ws_root: &StdPath,
) -> Vec<&'a ServerMod> {
    let n = mods.len();
    if n <= 1 {
        return mods.to_vec();
    }

    // Map each lowercase mod ID to the index of the workshop item providing it
    let mut provider: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (idx, m) in mods.iter().enumerate() {
        for mid in &m.mod_ids {
            provider.entry(mid.to_ascii_lowercase()).or_insert(idx);
        }
    }

    // Build dependency edges: dep_idx -> mod_idx (dep must load before mod)
    let mut deps: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (idx, m) in mods.iter().enumerate() {
        let item_dir = ws_root.join(&m.workshop_id);
        for req in scan_pz_mod_requires(&item_dir) {
            if let Some(&dep_idx) = provider.get(&req.to_ascii_lowercase())
                && dep_idx != idx
                && !deps[idx].contains(&dep_idx)
            {
                deps[idx].push(dep_idx);
            }
        }
    }

    // Stable DFS topological sort preserving input order whenever unconstrained
    let mut state = vec![0u8; n]; // 0 = unvisited, 1 = visiting, 2 = done
    let mut ordered = Vec::with_capacity(n);

    fn visit<'a>(
        idx: usize,
        mods: &[&'a ServerMod],
        deps: &[Vec<usize>],
        state: &mut [u8],
        ordered: &mut Vec<&'a ServerMod>,
    ) {
        if state[idx] != 0 {
            return;
        }
        state[idx] = 1;
        for &dep in &deps[idx] {
            visit(dep, mods, deps, state, ordered);
        }
        state[idx] = 2;
        ordered.push(mods[idx]);
    }

    for i in 0..n {
        visit(i, mods, &deps, &mut state, &mut ordered);
    }
    ordered
}

pub fn sync_mods_to_game_config(
    srv: &GameServer,
    server_dir: &StdPath,
    mods: &[ServerMod],
) -> Result<Option<String>, ApiError> {
    let enabled_workshop: Vec<&ServerMod> = mods
        .iter()
        .filter(|m| m.enabled && m.source == "workshop" && !m.workshop_id.is_empty())
        .collect();

    match srv.template_id.as_str() {
        "project_zomboid" => {
            let server_name = srv
                .env
                .get("SERVER_NAME")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("pzserver");
            let ini_dir = server_dir.join("Zomboid").join("Server");
            std::fs::create_dir_all(&ini_dir)?;
            let ini_path = ini_dir.join(format!("{server_name}.ini"));
            let existing = std::fs::read_to_string(&ini_path).unwrap_or_default();

            let ws_app = if srv.workshop_app_id.trim().is_empty() {
                "108600"
            } else {
                srv.workshop_app_id.trim()
            };
            let ws_root = server_dir
                .join("steamapps")
                .join("workshop")
                .join("content")
                .join(ws_app);
            let ordered = order_pz_mods_by_requires(&enabled_workshop, &ws_root);

            let workshop_val = ordered
                .iter()
                .map(|m| m.workshop_id.as_str())
                .collect::<Vec<_>>()
                .join(";");
            let mut mod_id_list = Vec::new();
            let mut seen = BTreeSet::new();
            for m in &ordered {
                for mid in &m.mod_ids {
                    if !mid.is_empty() && seen.insert(mid.clone()) {
                        mod_id_list.push(mid.clone());
                    }
                }
            }
            let mods_val = mod_id_list.join(";");

            let updated = update_ini_key(&existing, "WorkshopItems", &workshop_val);
            let updated = update_ini_key(&updated, "Mods", &mods_val);
            std::fs::write(&ini_path, updated)?;
            Ok(Some(format!("Zomboid/Server/{server_name}.ini")))
        }
        "ark_se" => {
            let cfg_dir = server_dir
                .join("ShooterGame")
                .join("Saved")
                .join("Config")
                .join("LinuxServer");
            std::fs::create_dir_all(&cfg_dir)?;
            let ini_path = cfg_dir.join("GameUserSettings.ini");
            let existing = std::fs::read_to_string(&ini_path).unwrap_or_default();
            let active_mods = enabled_workshop
                .iter()
                .map(|m| m.workshop_id.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let updated = update_ini_section_key(&existing, "ServerSettings", "ActiveMods", &active_mods);
            std::fs::write(&ini_path, updated)?;
            Ok(Some(
                "ShooterGame/Saved/Config/LinuxServer/GameUserSettings.ini".to_string(),
            ))
        }
        _ => Ok(None),
    }
}

fn safe_extract_zip(bytes: &[u8], dest_dir: &StdPath) -> Result<Vec<String>, ApiError> {
    let reader = Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|e| ApiError::bad_request(format!("invalid zip archive: {e}")))?;
    std::fs::create_dir_all(dest_dir)?;

    let mut extracted = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| ApiError::bad_request(format!("corrupt zip entry: {e}")))?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        if rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            continue;
        }
        let out_path = dest_dir.join(&rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out_file = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
            extracted.push(rel.to_string_lossy().to_string());
        }
    }
    Ok(extracted)
}

// --- HTTP Handlers ---

pub async fn handle_list_mods(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let mods = list_server_mods_db(&store, &id)?;
    let hint = mod_config_hint(&srv);
    Ok(Json(serde_json::json!({
        "mods": mods,
        "hint": hint,
    })))
}

#[derive(Deserialize)]
pub struct WorkshopLookupReq {
    pub input: String,
}

pub async fn handle_workshop_lookup(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Json(req): Json<WorkshopLookupReq>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let ids = extract_workshop_ids(&req.input);
    let (collection_id, items) = fetch_steam_workshop_items(&ids).await?;
    Ok(Json(serde_json::json!({
        "collection_id": collection_id,
        "items": items,
    })))
}

#[derive(Deserialize)]
pub struct AddWorkshopModsReq {
    pub input: String,
}

pub async fn handle_add_workshop_mods(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Json(req): Json<AddWorkshopModsReq>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let ids = extract_workshop_ids(&req.input);
    let (_col, items) = fetch_steam_workshop_items(&ids).await?;
    if items.is_empty() {
        return Err(ApiError::bad_request(
            "no valid Steam Workshop items found for that URL or ID",
        ));
    }

    let now = Utc::now().to_rfc3339();
    let mut added = 0usize;
    {
        let conn = store.db.lock().unwrap();
        for item in &items {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM server_mods WHERE server_id = ?1 AND workshop_id = ?2",
                    params![id, item.workshop_id],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(existing_id) = exists {
                conn.execute(
                    "UPDATE server_mods SET title = ?1, description = ?2, preview_url = ?3, file_size = ?4, updated_at = ?5 WHERE id = ?6",
                    params![
                        item.title,
                        item.description,
                        item.preview_url,
                        item.file_size as i64,
                        now,
                        existing_id
                    ],
                )?;
                continue;
            }
            let row_id = Uuid::new_v4().to_string();
            let mod_ids_json = serde_json::to_string(&item.mod_ids).unwrap_or_else(|_| "[]".into());
            conn.execute(
                "INSERT INTO server_mods (
                    id, server_id, source, workshop_id, mod_ids, title, description,
                    preview_url, file_size, enabled, installed_path, created_at, updated_at
                 ) VALUES (?1, ?2, 'workshop', ?3, ?4, ?5, ?6, ?7, ?8, 1, '', ?9, ?10)",
                params![
                    row_id,
                    id,
                    item.workshop_id,
                    mod_ids_json,
                    item.title,
                    item.description,
                    item.preview_url,
                    item.file_size as i64,
                    now,
                    now
                ],
            )?;
            added += 1;
        }
    }

    // If server didn't have workshop_app_id set yet, infer it from the first Steam item!
    if srv.workshop_app_id.trim().is_empty()
        && let Some(first_app) = items
            .iter()
            .find(|i| !i.consumer_app_id.is_empty())
            .map(|i| i.consumer_app_id.clone())
    {
        let conn = store.db.lock().unwrap();
        let _ = conn.execute(
            "UPDATE servers SET workshop_app_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![first_app, Utc::now().to_rfc3339(), id],
        );
    }

    sync_server_workshop_ids_column(&store, &id)?;
    let mods = list_server_mods_db(&store, &id)?;
    let server_dir = store.ensure_server_dir(&id)?;
    let synced_file = sync_mods_to_game_config(&srv, &server_dir, &mods)?;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "added": added,
            "total": mods.len(),
            "synced_config": synced_file,
            "mods": mods,
        })),
    ))
}

#[derive(Deserialize)]
pub struct UpdateModReq {
    pub enabled: Option<bool>,
    pub mod_ids: Option<Vec<String>>,
    pub title: Option<String>,
}

pub async fn handle_update_mod(
    State(store): State<ServerStore>,
    Path((id, mod_id)): Path<(String, String)>,
    Json(req): Json<UpdateModReq>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let existing: Option<ServerMod> = {
        let conn = store.db.lock().unwrap();
        conn.query_row(
            "SELECT id, server_id, source, workshop_id, mod_ids, title, description, preview_url,
                    file_size, enabled, installed_path, created_at, updated_at
             FROM server_mods WHERE id = ?1 AND server_id = ?2",
            params![mod_id, id],
            row_to_mod,
        )
        .optional()?
    };
    let Some(mut m) = existing else {
        return Err(ApiError::not_found("mod not found"));
    };

    if let Some(enabled) = req.enabled {
        m.enabled = enabled;
    }
    if let Some(mod_ids) = req.mod_ids {
        m.mod_ids = mod_ids
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(title) = req.title
        && !title.trim().is_empty()
    {
        m.title = title.trim().to_string();
    }
    m.updated_at = Utc::now().to_rfc3339();

    {
        let conn = store.db.lock().unwrap();
        conn.execute(
            "UPDATE server_mods SET enabled = ?1, mod_ids = ?2, title = ?3, updated_at = ?4 WHERE id = ?5",
            params![
                if m.enabled { 1 } else { 0 },
                serde_json::to_string(&m.mod_ids).unwrap_or_else(|_| "[]".into()),
                m.title,
                m.updated_at,
                mod_id
            ],
        )?;
    }

    sync_server_workshop_ids_column(&store, &id)?;
    let mods = list_server_mods_db(&store, &id)?;
    let server_dir = store.ensure_server_dir(&id)?;
    let _ = sync_mods_to_game_config(&srv, &server_dir, &mods);

    Ok(Json(m))
}

pub async fn handle_delete_mod(
    State(store): State<ServerStore>,
    Path((id, mod_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let row: Option<(String, String)> = {
        let conn = store.db.lock().unwrap();
        conn.query_row(
            "SELECT source, installed_path FROM server_mods WHERE id = ?1 AND server_id = ?2",
            params![mod_id, id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
    };
    let Some((source, installed_path)) = row else {
        return Err(ApiError::not_found("mod not found"));
    };

    {
        let conn = store.db.lock().unwrap();
        conn.execute(
            "DELETE FROM server_mods WHERE id = ?1 AND server_id = ?2",
            params![mod_id, id],
        )?;
    }

    if source == "upload" && !installed_path.is_empty() {
        let server_dir = store.ensure_server_dir(&id)?;
        let abs = server_dir.join(&installed_path);
        if abs.exists() && abs.starts_with(&server_dir) {
            if abs.is_dir() {
                let _ = std::fs::remove_dir_all(&abs);
            } else {
                let _ = std::fs::remove_file(&abs);
            }
        }
    }

    sync_server_workshop_ids_column(&store, &id)?;
    let mods = list_server_mods_db(&store, &id)?;
    let server_dir = store.ensure_server_dir(&id)?;
    let _ = sync_mods_to_game_config(&srv, &server_dir, &mods);

    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn handle_upload_mod(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let hint = mod_config_hint(&srv);
    let server_dir = store.ensure_server_dir(&id)?;
    let mods_root = server_dir.join(&hint.upload_target_dir);
    std::fs::create_dir_all(&mods_root)?;

    let mut created = Vec::new();
    let now = Utc::now().to_rfc3339();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("invalid multipart upload: {e}")))?
    {
        let Some(fname) = field.file_name().map(ToString::to_string) else {
            continue;
        };
        let clean_name = StdPath::new(&fname)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if clean_name.is_empty() {
            continue;
        }
        let bytes = field
            .bytes()
            .await
            .map_err(|e| ApiError::bad_request(format!("read uploaded mod: {e}")))?;
        let size = bytes.len() as u64;

        let (title, installed_rel, desc) = if clean_name.to_ascii_lowercase().ends_with(".zip") {
            let stem = clean_name
                .strip_suffix(".zip")
                .or_else(|| clean_name.strip_suffix(".ZIP"))
                .unwrap_or(&clean_name);
            let safe_folder: String = stem
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
                .collect();
            let extract_dir = mods_root.join(&safe_folder);
            let files = safe_extract_zip(&bytes, &extract_dir)?;
            (
                stem.to_string(),
                format!("{}/{}", hint.upload_target_dir, safe_folder),
                format!("Extracted {} files into {}/{}", files.len(), hint.upload_target_dir, safe_folder),
            )
        } else {
            let dest = mods_root.join(&clean_name);
            tokio::fs::write(&dest, &bytes).await?;
            (
                clean_name.clone(),
                format!("{}/{}", hint.upload_target_dir, clean_name),
                format!("Uploaded to {}/{}", hint.upload_target_dir, clean_name),
            )
        };

        let row_id = Uuid::new_v4().to_string();
        {
            let conn = store.db.lock().unwrap();
            conn.execute(
                "INSERT INTO server_mods (
                    id, server_id, source, workshop_id, mod_ids, title, description,
                    preview_url, file_size, enabled, installed_path, created_at, updated_at
                 ) VALUES (?1, ?2, 'upload', '', '[]', ?3, ?4, '', ?5, 1, ?6, ?7, ?8)",
                params![row_id, id, title, desc, size as i64, installed_rel, now, now],
            )?;
        }
        created.push(title);
    }

    if created.is_empty() {
        return Err(ApiError::bad_request("no mod files were uploaded"));
    }

    let mods = list_server_mods_db(&store, &id)?;
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "uploaded": created,
            "mods": mods,
        })),
    ))
}

pub async fn handle_sync_mods(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    if store.progress.get(&id).is_some_and(|p| p.active) {
        return Err(ApiError::conflict(
            "task_active",
            "another install, mod sync, or backup task is already running",
        ));
    }
    let mods = list_server_mods_db(&store, &id)?;
    let workshop_mods: Vec<ServerMod> = mods
        .iter()
        .filter(|m| m.enabled && m.source == "workshop" && !m.workshop_id.is_empty())
        .cloned()
        .collect();

    let server_dir = store.ensure_server_dir(&id)?;

    // If no workshop mods to download, sync config synchronously and return
    if workshop_mods.is_empty() {
        let synced = sync_mods_to_game_config(&srv, &server_dir, &mods)?;
        let msg = match synced {
            Some(path) => format!("Updated {path} (0 active Workshop mods)."),
            None => "No enabled Steam Workshop mods to download.".to_string(),
        };
        store.progress.finish(&id, "mods", msg.clone());
        return Ok((StatusCode::OK, Json(serde_json::json!({ "started": false, "message": msg }))));
    }

    if srv.workshop_app_id.trim().is_empty() {
        return Err(ApiError::bad_request(
            "Workshop Game AppID is empty; set it in Container & Runtime before downloading Workshop mods",
        ));
    }

    let store_clone = store.clone();
    tokio::spawn(async move {
        run_workshop_sync_job(store_clone, srv, workshop_mods).await;
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({ "started": true })),
    ))
}

async fn run_workshop_sync_job(store: ServerStore, srv: GameServer, workshop_mods: Vec<ServerMod>) {
    let sid = srv.id.clone();
    let app_id = srv.workshop_app_id.trim().to_string();
    store.progress.update(
        &sid,
        "mods",
        "preparing",
        format!("Preparing SteamCMD for {} Workshop mods...", workshop_mods.len()),
        5.0,
        0,
        workshop_mods.len() as u64,
        true,
    );

    let mount_strategy = store
        .docker
        .detect_data_mount_strategy(&store.cfg.host_data_dir, &store.cfg.data_dir)
        .await;
    let steamcmd_image = store.cfg.steamcmd_image.clone();

    let prog_clone = store.progress.clone();
    let sid_clone = sid.clone();
    if let Err(e) = store
        .docker
        .pull_image(&steamcmd_image, move |pct, msg, cur, tot| {
            prog_clone.update(&sid_clone, "mods", "pulling_steamcmd", msg, 5.0 + pct * 0.15, cur, tot, true);
        })
        .await
    {
        store
            .progress
            .fail(&sid, "mods", format!("SteamCMD image pull failed: {e}"));
        return;
    }

    let login = if srv.steam_username.trim().is_empty() {
        "anonymous".to_string()
    } else {
        srv.steam_username.trim().to_string()
    };

    let mut steam_args = format!(
        "if [ -x /home/steam/steamcmd/steamcmd.sh ]; then BIN=/home/steam/steamcmd/steamcmd.sh; else BIN=steamcmd; fi\n\"$BIN\" +force_install_dir /data +login {}",
        shell_escape(&login)
    );
    for m in &workshop_mods {
        steam_args.push_str(&format!(
            " +workshop_download_item {} {}",
            shell_escape(&app_id),
            shell_escape(&m.workshop_id)
        ));
    }
    steam_args.push_str(" +quit");

    // Ensure SteamCMD workshop output is persisted under /data/steamapps/workshop regardless of SteamCMD default dir
    let script = format!(
        "{steam_args}\n\
         STATUS=$?\n\
         if [ -d /home/steam/Steam/steamapps/workshop/content/{app_id} ]; then\n\
           mkdir -p /data/steamapps/workshop/content/{app_id}\n\
           cp -rf /home/steam/Steam/steamapps/workshop/content/{app_id}/* /data/steamapps/workshop/content/{app_id}/ 2>/dev/null || true\n\
         fi\n\
         exit $STATUS"
    );

    let cname = format!("ssm-mods-{}", &sid[..8.min(sid.len())]);
    let _ = store.docker.remove_container(&cname, true).await;

    let mount = DockerClient::build_mount_spec(&mount_strategy, &format!("servers/{sid}"), "/data");
    let cfg = serde_json::json!({
        "Image": steamcmd_image,
        "Entrypoint": ["/bin/sh", "-c"],
        "Cmd": [script],
        "Tty": true,
        "HostConfig": {
            "Mounts": [mount],
            "AutoRemove": false,
        }
    });

    let cid = match store.docker.create_container(&cname, cfg).await {
        Ok(c) => c,
        Err(e) => {
            store
                .progress
                .fail(&sid, "mods", format!("Failed to create mod sync container: {e}"));
            return;
        }
    };
    if let Err(e) = store.docker.start_container(&cid).await {
        let _ = store.docker.remove_container(&cid, true).await;
        store
            .progress
            .fail(&sid, "mods", format!("Failed to start SteamCMD: {e}"));
        return;
    }

    let total_mods = workshop_mods.len().max(1) as u64;
    let completed_mods = Arc::new(Mutex::new(0u64));
    let completed_clone = completed_mods.clone();
    let prog_clone = store.progress.clone();
    let sid_clone = sid.clone();
    let last_err = Arc::new(Mutex::new(String::new()));
    let last_err_clone = last_err.clone();

    let _ = store
        .docker
        .stream_logs_lines(&cid, 200, move |line| {
            let trimmed = line.trim();
            if trimmed.starts_with("Success. Downloaded item") {
                let mut done = completed_clone.lock().unwrap();
                *done += 1;
                let pct = 20.0 + (*done as f64 / total_mods as f64) * 72.0;
                prog_clone.update(&sid_clone, "mods", "downloading", trimmed, pct, *done, total_mods, true);
            } else if trimmed.starts_with("Downloading item") {
                let done = *completed_clone.lock().unwrap();
                let pct = 20.0 + (done as f64 / total_mods as f64) * 72.0;
                prog_clone.update(&sid_clone, "mods", "downloading", trimmed, pct, done, total_mods, true);
            } else if let Some((stage, pct, cur, tot)) = parse_steamcmd_progress_line(trimmed) {
                prog_clone.update(&sid_clone, "mods", "downloading", stage, 20.0 + pct * 0.72, cur, tot, true);
            } else if trimmed.contains("ERROR!") {
                *last_err_clone.lock().unwrap() = trimmed.to_string();
            }
            true
        })
        .await;

    let exit_code = store.docker.wait_container(&cid).await.unwrap_or(-1);
    let _ = store.docker.remove_container(&cid, true).await;

    let server_dir = store.server_dir(&sid);

    // For Project Zomboid, inspect downloaded mod.info files for exact Mod IDs
    if srv.template_id == "project_zomboid" {
        let ws_root = server_dir
            .join("steamapps")
            .join("workshop")
            .join("content")
            .join(&app_id);
        for m in &workshop_mods {
            let item_dir = ws_root.join(&m.workshop_id);
            let detected = scan_pz_mod_info_ids(&item_dir);
            if !detected.is_empty() {
                let conn = store.db.lock().unwrap();
                let _ = conn.execute(
                    "UPDATE server_mods SET mod_ids = ?1, installed_path = ?2, updated_at = ?3 WHERE id = ?4",
                    params![
                        serde_json::to_string(&detected).unwrap_or_else(|_| "[]".into()),
                        format!("steamapps/workshop/content/{app_id}/{}", m.workshop_id),
                        Utc::now().to_rfc3339(),
                        m.id
                    ],
                );
            }
        }
    }

    // Write game config file (.ini / GameUserSettings.ini)
    if let Ok(all_mods) = list_server_mods_db(&store, &sid) {
        let synced = sync_mods_to_game_config(&srv, &server_dir, &all_mods).ok().flatten();
        if exit_code == 0 {
            let suffix = synced
                .map(|p| format!(" and synced {p}"))
                .unwrap_or_default();
            store.progress.finish(
                &sid,
                "mods",
                format!("Downloaded {} Workshop mods{suffix}.", workshop_mods.len()),
            );
            return;
        }
    }

    let detail = last_err.lock().unwrap().clone();
    let msg = if detail.is_empty() {
        format!("Workshop download exited with code {exit_code}")
    } else {
        format!("Workshop download failed: {detail}")
    };
    store.progress.fail(&sid, "mods", msg);
}

fn shell_escape(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn extracts_workshop_ids_from_urls_and_lists() {
        let input = "\
            https://steamcommunity.com/sharedfiles/filedetails/?id=2169435993&searchtext=mod\n\
            https://steamcommunity.com/workshop/filedetails/?id=2392709985, 2169435993 731604991\
        ";
        assert_eq!(
            extract_workshop_ids(input),
            vec!["2169435993", "2392709985", "731604991"]
        );
    }

    #[test]
    fn parses_project_zomboid_mod_ids_from_description() {
        let desc = "[b]Workshop ID:[/b] 2169435993\n[b]Mod ID:[/b] ModOptions\nMod ID: ExtraSubMod, ThirdMod\n";
        assert_eq!(
            parse_pz_mod_ids_from_description(desc),
            vec!["ModOptions", "ExtraSubMod", "ThirdMod"]
        );
    }

    #[test]
    fn updates_pz_and_ark_ini_configs_cleanly() {
        let pz = "PVP=false\nMods=OldMod\nWorkshopItems=111\nMaxPlayers=16\n";
        let pz = update_ini_key(pz, "WorkshopItems", "2169435993;2392709985");
        let pz = update_ini_key(&pz, "Mods", "ModOptions;TsarsLib");
        assert!(pz.contains("PVP=false\n"));
        assert!(pz.contains("WorkshopItems=2169435993;2392709985\n"));
        assert!(pz.contains("Mods=ModOptions;TsarsLib\n"));
        assert!(pz.contains("MaxPlayers=16\n"));

        let ark = "[ServerSettings]\nDifficultyOffset=1.0\n\n[SessionSettings]\nSessionName=Ark\n";
        let ark = update_ini_section_key(ark, "ServerSettings", "ActiveMods", "731604991,895711211");
        assert!(ark.contains("ActiveMods=731604991,895711211\n"));
        assert!(ark.contains("[SessionSettings]\nSessionName=Ark\n"));
    }

    #[test]
    fn extracts_zip_mod_archive_and_blocks_traversal() {
        let tmp = TempDir::new().unwrap();
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut cursor);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("MyPlugin.dll", opts).unwrap();
            zip.write_all(b"MZ-dummy-plugin").unwrap();
            zip.start_file("../escape.txt", opts).unwrap();
            zip.write_all(b"blocked").unwrap();
            zip.finish().unwrap();
        }
        let dest = tmp.path().join("plugins");
        let files = safe_extract_zip(&cursor.into_inner(), &dest).unwrap();
        assert_eq!(files, vec!["MyPlugin.dll"]);
        assert!(dest.join("MyPlugin.dll").is_file());
        assert!(!tmp.path().join("escape.txt").exists());
    }

    #[test]
    fn scans_build42_mod_info_and_orders_dependencies_first() {
        let tmp = TempDir::new().unwrap();
        let ws = tmp.path().join("steamapps/workshop/content/108600");

        // Viewpoint (added first) uses common/mod.info and requires \ZombieBuddy
        let vp_dir = ws.join("3809306528/mods/Viewpoint/common");
        std::fs::create_dir_all(&vp_dir).unwrap();
        std::fs::write(vp_dir.join("mod.info"), "name=Viewpoint\nid=Viewpoint\nrequire=\\ZombieBuddy\n").unwrap();

        // ZombieBuddy (added second) uses 42/mod.info
        let zb_dir = ws.join("3619862853/mods/ZombieBuddy/42");
        std::fs::create_dir_all(&zb_dir).unwrap();
        std::fs::write(zb_dir.join("mod.info"), "name=ZombieBuddy\nid=ZombieBuddy\n").unwrap();

        assert_eq!(scan_pz_mod_info_ids(&ws.join("3809306528")), vec!["Viewpoint"]);
        assert_eq!(scan_pz_mod_info_ids(&ws.join("3619862853")), vec!["ZombieBuddy"]);
        assert_eq!(scan_pz_mod_requires(&ws.join("3809306528")), vec!["ZombieBuddy"]);

        let m_vp = ServerMod {
            id: "1".into(),
            server_id: "s1".into(),
            source: "workshop".into(),
            workshop_id: "3809306528".into(),
            mod_ids: vec!["Viewpoint".into()],
            title: "Project Viewpoint".into(),
            description: String::new(),
            preview_url: String::new(),
            file_size: 0,
            enabled: true,
            installed_path: String::new(),
            created_at: "2026-12-08T20:39:01Z".into(),
            updated_at: String::new(),
        };
        let m_zb = ServerMod {
            id: "2".into(),
            server_id: "s1".into(),
            source: "workshop".into(),
            workshop_id: "3619862853".into(),
            mod_ids: vec!["ZombieBuddy".into()],
            title: "ZombieBuddy".into(),
            description: String::new(),
            preview_url: String::new(),
            file_size: 0,
            enabled: true,
            installed_path: String::new(),
            created_at: "2026-12-08T20:40:07Z".into(),
            updated_at: String::new(),
        };

        let ordered = order_pz_mods_by_requires(&[&m_vp, &m_zb], &ws);
        assert_eq!(ordered[0].workshop_id, "3619862853");
        assert_eq!(ordered[1].workshop_id, "3809306528");
    }
}
