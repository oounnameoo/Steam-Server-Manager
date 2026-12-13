use crate::error::ApiError;
use crate::game_config::{
    OnlinePlayer, max_players_from_config, parse_players_output, players_rcon_command,
};
use crate::servers::{GameServer, ServerStore};
use axum::{
    Json,
    extract::{Path, State},
    response::IntoResponse,
};
use chrono::{DateTime, NaiveDateTime, Utc};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path as StdPath, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPlayer {
    pub id: String,
    pub server_id: String,
    pub name: String,
    pub steam_id: String,
    pub character_name: String,
    pub role: String,
    pub world: String,
    pub pos_x: Option<f64>,
    pub pos_y: Option<f64>,
    pub pos_z: Option<f64>,
    pub is_dead: bool,
    pub is_banned: bool,
    pub ban_reason: String,
    pub online_now: bool,
    pub session_count: i64,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub notes: String,
}

#[derive(Debug, Serialize)]
pub struct PlayersResponse {
    pub supported: bool,
    pub online: bool,
    pub count: usize,
    pub max_players: Option<u32>,
    pub players: Vec<OnlinePlayer>,
    pub saved_players: Vec<SavedPlayer>,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub struct UpsertPlayerInput<'a> {
    pub server_id: &'a str,
    pub name: &'a str,
    pub steam_id: &'a str,
    pub character_name: Option<&'a str>,
    pub role: Option<&'a str>,
    pub world: Option<&'a str>,
    pub pos: Option<(f64, f64, f64)>,
    pub is_dead: Option<bool>,
    pub is_banned: Option<bool>,
    pub ban_reason: Option<&'a str>,
    pub seen_at: Option<&'a str>,
    pub mark_online: Option<bool>,
}

fn clean_steam_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "0"
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("null")
    {
        String::new()
    } else {
        trimmed.to_string()
    }
}

pub fn normalize_timestamp(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc).to_rfc3339());
    }
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Some(DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc).to_rfc3339());
        }
    }
    None
}

fn pick_earlier_ts(a: &str, b: &str) -> String {
    match (DateTime::parse_from_rfc3339(a), DateTime::parse_from_rfc3339(b)) {
        (Ok(da), Ok(db)) => {
            if da <= db {
                a.to_string()
            } else {
                b.to_string()
            }
        }
        _ => a.to_string(),
    }
}

fn pick_later_ts(a: &str, b: &str) -> String {
    match (DateTime::parse_from_rfc3339(a), DateTime::parse_from_rfc3339(b)) {
        (Ok(da), Ok(db)) => {
            if db >= da {
                b.to_string()
            } else {
                a.to_string()
            }
        }
        _ => b.to_string(),
    }
}

fn player_key_for(name: &str, steam_id: &str) -> String {
    let clean_name = name.trim().to_ascii_lowercase();
    if !clean_name.is_empty() {
        format!("name:{clean_name}")
    } else {
        format!("steam:{}", steam_id.trim())
    }
}

fn row_to_saved_player(r: &rusqlite::Row) -> rusqlite::Result<SavedPlayer> {
    Ok(SavedPlayer {
        id: r.get(0)?,
        server_id: r.get(1)?,
        name: r.get(2)?,
        steam_id: r.get(3)?,
        character_name: r.get(4)?,
        role: r.get(5)?,
        world: r.get(6)?,
        pos_x: r.get(7)?,
        pos_y: r.get(8)?,
        pos_z: r.get(9)?,
        is_dead: r.get::<_, i64>(10)? != 0,
        is_banned: r.get::<_, i64>(11)? != 0,
        ban_reason: r.get(12)?,
        online_now: r.get::<_, i64>(13)? != 0,
        session_count: r.get(14)?,
        first_seen_at: r.get(15)?,
        last_seen_at: r.get(16)?,
        notes: r.get(17)?,
    })
}

const SELECT_PLAYER_COLS: &str = "id, server_id, name, steam_id, character_name, role, world,
    pos_x, pos_y, pos_z, is_dead, is_banned, ban_reason, online_now, session_count,
    first_seen_at, last_seen_at, notes";

pub fn list_saved_players(conn: &Connection, server_id: &str) -> rusqlite::Result<Vec<SavedPlayer>> {
    let sql = format!(
        "SELECT {SELECT_PLAYER_COLS} FROM server_players
         WHERE server_id = ?1
         ORDER BY online_now DESC, last_seen_at DESC, LOWER(name) ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![server_id], row_to_saved_player)?;
    rows.collect()
}

pub fn get_saved_player(
    conn: &Connection,
    server_id: &str,
    player_id: &str,
) -> rusqlite::Result<Option<SavedPlayer>> {
    let sql = format!(
        "SELECT {SELECT_PLAYER_COLS} FROM server_players WHERE id = ?1 AND server_id = ?2"
    );
    conn.query_row(&sql, params![player_id, server_id], row_to_saved_player)
        .optional()
}

fn find_matching_player_row(
    conn: &Connection,
    server_id: &str,
    name: &str,
    steam_id: &str,
) -> rusqlite::Result<Option<(String, SavedPlayer)>> {
    let key = player_key_for(name, steam_id);
    let sql_by_key = format!(
        "SELECT player_key, {SELECT_PLAYER_COLS} FROM server_players
         WHERE server_id = ?1 AND player_key = ?2 LIMIT 1"
    );
    if let Some(found) = conn
        .query_row(&sql_by_key, params![server_id, key], |r| {
            let pkey: String = r.get(0)?;
            let player = SavedPlayer {
                id: r.get(1)?,
                server_id: r.get(2)?,
                name: r.get(3)?,
                steam_id: r.get(4)?,
                character_name: r.get(5)?,
                role: r.get(6)?,
                world: r.get(7)?,
                pos_x: r.get(8)?,
                pos_y: r.get(9)?,
                pos_z: r.get(10)?,
                is_dead: r.get::<_, i64>(11)? != 0,
                is_banned: r.get::<_, i64>(12)? != 0,
                ban_reason: r.get(13)?,
                online_now: r.get::<_, i64>(14)? != 0,
                session_count: r.get(15)?,
                first_seen_at: r.get(16)?,
                last_seen_at: r.get(17)?,
                notes: r.get(18)?,
            };
            Ok((pkey, player))
        })
        .optional()?
    {
        return Ok(Some(found));
    }

    if !steam_id.is_empty() {
        let sql_by_steam = format!(
            "SELECT player_key, {SELECT_PLAYER_COLS} FROM server_players
             WHERE server_id = ?1 AND steam_id = ?2 LIMIT 1"
        );
        return conn
            .query_row(&sql_by_steam, params![server_id, steam_id], |r| {
                let pkey: String = r.get(0)?;
                let player = SavedPlayer {
                    id: r.get(1)?,
                    server_id: r.get(2)?,
                    name: r.get(3)?,
                    steam_id: r.get(4)?,
                    character_name: r.get(5)?,
                    role: r.get(6)?,
                    world: r.get(7)?,
                    pos_x: r.get(8)?,
                    pos_y: r.get(9)?,
                    pos_z: r.get(10)?,
                    is_dead: r.get::<_, i64>(11)? != 0,
                    is_banned: r.get::<_, i64>(12)? != 0,
                    ban_reason: r.get(13)?,
                    online_now: r.get::<_, i64>(14)? != 0,
                    session_count: r.get(15)?,
                    first_seen_at: r.get(16)?,
                    last_seen_at: r.get(17)?,
                    notes: r.get(18)?,
                };
                Ok((pkey, player))
            })
            .optional();
    }

    Ok(None)
}

pub fn upsert_player(conn: &Connection, input: UpsertPlayerInput<'_>) -> rusqlite::Result<()> {
    let clean_name = input.name.trim();
    let clean_steam = clean_steam_id(input.steam_id);
    if clean_name.is_empty() && clean_steam.is_empty() {
        return Ok(());
    }
    let display_name = if clean_name.is_empty() {
        clean_steam.clone()
    } else {
        clean_name.to_string()
    };
    let now_ts = Utc::now().to_rfc3339();
    let seen_ts = input
        .seen_at
        .and_then(normalize_timestamp)
        .unwrap_or_else(|| now_ts.clone());

    if let Some((_existing_key, existing)) =
        find_matching_player_row(conn, input.server_id, &display_name, &clean_steam)?
    {
        let next_name = if !clean_name.is_empty() {
            clean_name.to_string()
        } else {
            existing.name
        };
        let next_steam = if !clean_steam.is_empty() {
            clean_steam
        } else {
            existing.steam_id
        };
        let next_char = match input.character_name.map(str::trim) {
            Some(c) if !c.is_empty() => c.to_string(),
            _ => existing.character_name,
        };
        let next_role = match input.role.map(str::trim) {
            Some(r) if !r.is_empty() => r.to_string(),
            _ => existing.role,
        };
        let next_world = match input.world.map(str::trim) {
            Some(w) if !w.is_empty() => w.to_string(),
            _ => existing.world,
        };
        let (px, py, pz) = match input.pos {
            Some((x, y, z)) => (Some(x), Some(y), Some(z)),
            None => (existing.pos_x, existing.pos_y, existing.pos_z),
        };
        let next_dead = input.is_dead.unwrap_or(existing.is_dead);
        let next_banned = input.is_banned.unwrap_or(existing.is_banned);
        let next_ban_reason = if !next_banned {
            String::new()
        } else if let Some(r) = input.ban_reason {
            r.trim().to_string()
        } else {
            existing.ban_reason
        };
        let next_online = input.mark_online.unwrap_or(existing.online_now);
        let next_sessions = if input.mark_online == Some(true) && !existing.online_now {
            existing.session_count + 1
        } else {
            existing.session_count.max(1)
        };
        let next_first = if input.seen_at.is_some() {
            pick_earlier_ts(&existing.first_seen_at, &seen_ts)
        } else {
            existing.first_seen_at
        };
        let next_last = if input.seen_at.is_some() || input.mark_online == Some(true) {
            pick_later_ts(&existing.last_seen_at, &seen_ts)
        } else {
            existing.last_seen_at
        };

        conn.execute(
            "UPDATE server_players
             SET name = ?1, steam_id = ?2, character_name = ?3, role = ?4, world = ?5,
                 pos_x = ?6, pos_y = ?7, pos_z = ?8, is_dead = ?9, is_banned = ?10,
                 ban_reason = ?11, online_now = ?12, session_count = ?13,
                 first_seen_at = ?14, last_seen_at = ?15
             WHERE id = ?16",
            params![
                next_name,
                next_steam,
                next_char,
                next_role,
                next_world,
                px,
                py,
                pz,
                if next_dead { 1 } else { 0 },
                if next_banned { 1 } else { 0 },
                next_ban_reason,
                if next_online { 1 } else { 0 },
                next_sessions,
                next_first,
                next_last,
                existing.id,
            ],
        )?;
        return Ok(());
    }

    let id = Uuid::new_v4().to_string();
    let pkey = player_key_for(&display_name, &clean_steam);
    let online = input.mark_online.unwrap_or(false);
    let dead = input.is_dead.unwrap_or(false);
    let banned = input.is_banned.unwrap_or(false);
    let (px, py, pz) = match input.pos {
        Some((x, y, z)) => (Some(x), Some(y), Some(z)),
        None => (None, None, None),
    };
    conn.execute(
        "INSERT INTO server_players (
            id, server_id, player_key, name, steam_id, character_name, role, world,
            pos_x, pos_y, pos_z, is_dead, is_banned, ban_reason,
            online_now, session_count, first_seen_at, last_seen_at, notes
         ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
            ?9, ?10, ?11, ?12, ?13, ?14,
            ?15, 1, ?16, ?17, ''
         )",
        params![
            id,
            input.server_id,
            pkey,
            display_name,
            clean_steam,
            input.character_name.unwrap_or("").trim(),
            input.role.unwrap_or("").trim(),
            input.world.unwrap_or("").trim(),
            px,
            py,
            pz,
            if dead { 1 } else { 0 },
            if banned { 1 } else { 0 },
            if banned {
                input.ban_reason.unwrap_or("").trim()
            } else {
                ""
            },
            if online { 1 } else { 0 },
            seen_ts,
            seen_ts,
        ],
    )?;
    Ok(())
}

pub fn record_rcon_online_players(
    conn: &Connection,
    server_id: &str,
    online_players: &[OnlinePlayer],
) -> rusqlite::Result<()> {
    let now_ts = Utc::now().to_rfc3339();
    let mut active_names: HashSet<String> = HashSet::new();
    let mut active_steams: HashSet<String> = HashSet::new();

    for p in online_players {
        let name_lower = p.name.trim().to_ascii_lowercase();
        let steam = clean_steam_id(&p.steam_id);
        if !name_lower.is_empty() {
            active_names.insert(name_lower);
        }
        if !steam.is_empty() {
            active_steams.insert(steam.clone());
        }
        upsert_player(
            conn,
            UpsertPlayerInput {
                server_id,
                name: &p.name,
                steam_id: &steam,
                seen_at: Some(&now_ts),
                mark_online: Some(true),
                ..Default::default()
            },
        )?;
    }

    let mut stmt = conn.prepare(
        "SELECT id, name, steam_id FROM server_players WHERE server_id = ?1 AND online_now = 1",
    )?;
    let online_rows: Vec<(String, String, String)> = stmt
        .query_map(params![server_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (row_id, name, steam) in online_rows {
        let still_online = (!name.trim().is_empty()
            && active_names.contains(&name.trim().to_ascii_lowercase()))
            || (!steam.trim().is_empty() && active_steams.contains(steam.trim()));
        if !still_online {
            conn.execute(
                "UPDATE server_players SET online_now = 0 WHERE id = ?1",
                params![row_id],
            )?;
        }
    }

    Ok(())
}

pub fn mark_all_offline(conn: &Connection, server_id: &str) {
    let _ = conn.execute(
        "UPDATE server_players SET online_now = 0 WHERE server_id = ?1 AND online_now = 1",
        params![server_id],
    );
}

#[derive(Debug, Default)]
struct DiskSnapshot {
    records: Vec<DiskPlayerRecord>,
    banned_steam_ids: HashMap<String, String>,
    banned_usernames: HashMap<String, String>,
    authoritative_bans_checked: bool,
}

#[derive(Debug)]
struct DiskPlayerRecord {
    name: String,
    steam_id: String,
    character_name: String,
    role: String,
    world: String,
    pos: Option<(f64, f64, f64)>,
    is_dead: Option<bool>,
    last_seen: Option<String>,
}

fn open_readonly_sqlite(path: &StdPath) -> Option<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let _ = conn.pragma_update(None, "busy_timeout", 250);
    Some(conn)
}

fn sqlite_table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(1) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        params![name],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

fn merge_disk_record(map: &mut HashMap<String, DiskPlayerRecord>, incoming: DiskPlayerRecord) {
    let key = if !incoming.name.trim().is_empty() {
        format!("name:{}", incoming.name.trim().to_ascii_lowercase())
    } else {
        format!("steam:{}", incoming.steam_id.trim())
    };
    if let Some(cur) = map.get_mut(&key) {
        if !incoming.name.trim().is_empty() {
            cur.name = incoming.name;
        }
        if !incoming.steam_id.is_empty() {
            cur.steam_id = incoming.steam_id;
        }
        if !incoming.character_name.is_empty() {
            cur.character_name = incoming.character_name;
        }
        if !incoming.role.is_empty() {
            cur.role = incoming.role;
        }
        if !incoming.world.is_empty() {
            cur.world = incoming.world;
        }
        if incoming.pos.is_some() {
            cur.pos = incoming.pos;
        }
        if incoming.is_dead.is_some() {
            cur.is_dead = incoming.is_dead;
        }
        if let Some(ts) = incoming.last_seen {
            cur.last_seen = Some(match cur.last_seen.take() {
                Some(prev) => pick_later_ts(&prev, &ts),
                None => ts,
            });
        }
    } else {
        map.insert(key, incoming);
    }
}

fn collect_pz_disk_snapshot(server_dir: &StdPath) -> DiskSnapshot {
    let mut snap = DiskSnapshot::default();
    let zomboid_dir = server_dir.join("Zomboid");
    if !zomboid_dir.is_dir() {
        return snap;
    }

    let mut merged: HashMap<String, DiskPlayerRecord> = HashMap::new();
    let db_dir = zomboid_dir.join("db");
    let mut db_paths: Vec<PathBuf> = std::fs::read_dir(&db_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("db"))
        .collect();
    db_paths.sort();

    // First collect character saves from Zomboid/Saves/Multiplayer/*/players.db
    // so we know which accounts actually have character saves on disk.
    let saves_mp = zomboid_dir.join("Saves").join("Multiplayer");
    let mut char_by_username: HashSet<String> = HashSet::new();
    let mut players_dbs: Vec<PathBuf> = std::fs::read_dir(&saves_mp)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("players.db"))
        .filter(|p| p.is_file())
        .collect();
    players_dbs.sort();

    for pdb in players_dbs {
        let Some(conn) = open_readonly_sqlite(&pdb) else {
            continue;
        };
        if !sqlite_table_exists(&conn, "networkPlayers") {
            continue;
        }
        let fallback_world = pdb
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let Ok(mut stmt) = conn.prepare(
            "SELECT COALESCE(world, ''), COALESCE(username, ''), COALESCE(name, ''),
                    COALESCE(CAST(steamid AS TEXT), ''), x, y, z, COALESCE(isDead, 0)
             FROM networkPlayers",
        ) else {
            continue;
        };
        let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<f64>>(4)?,
                r.get::<_, Option<f64>>(5)?,
                r.get::<_, Option<f64>>(6)?,
                r.get::<_, i64>(7)?,
            ))
        }) else {
            continue;
        };
        for row in rows.flatten() {
            let (world, username, char_name, steam_id, ox, oy, oz, is_dead) = row;
            let name = username.trim().to_string();
            if !name.is_empty() {
                char_by_username.insert(name.to_ascii_lowercase());
            }
            let pos = match (ox, oy, oz) {
                (Some(x), Some(y), Some(z)) => Some((x, y, z)),
                _ => None,
            };
            merge_disk_record(
                &mut merged,
                DiskPlayerRecord {
                    name,
                    steam_id: clean_steam_id(&steam_id),
                    character_name: char_name.trim().to_string(),
                    role: String::new(),
                    world: if world.trim().is_empty() {
                        fallback_world.clone()
                    } else {
                        world.trim().to_string()
                    },
                    pos,
                    is_dead: Some(is_dead != 0),
                    last_seen: None,
                },
            );
        }
    }

    // Now read Zomboid/db/*.db whitelist, role, bannedid, bannedip
    for db_path in db_paths {
        let Some(conn) = open_readonly_sqlite(&db_path) else {
            continue;
        };
        if sqlite_table_exists(&conn, "whitelist") {
            let has_role_table = sqlite_table_exists(&conn, "role");
            let sql = if has_role_table {
                "SELECT COALESCE(w.world, ''), COALESCE(w.username, ''),
                        COALESCE(w.lastConnection, ''), COALESCE(r.name, CAST(w.role AS TEXT), ''),
                        COALESCE(CAST(w.steamid AS TEXT), ''), COALESCE(w.displayName, '')
                 FROM whitelist w
                 LEFT JOIN role r ON w.role = r.id"
            } else {
                "SELECT COALESCE(world, ''), COALESCE(username, ''),
                        COALESCE(lastConnection, ''), COALESCE(CAST(role AS TEXT), ''),
                        COALESCE(CAST(steamid AS TEXT), ''), COALESCE(displayName, '')
                 FROM whitelist"
            };
            if let Ok(mut stmt) = conn.prepare(sql)
                && let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                })
            {
                for row in rows.flatten() {
                    let (world, username, last_conn, role, steam_id, display_name) = row;
                    let clean_name = username.trim().to_string();
                    let clean_steam = clean_steam_id(&steam_id);
                    let has_save = char_by_username.contains(&clean_name.to_ascii_lowercase());
                    // Project Zomboid creates a synthetic `admin` whitelist row even if no human ever logged in with it
                    if clean_name.eq_ignore_ascii_case("admin")
                        && last_conn.trim().is_empty()
                        && clean_steam.is_empty()
                        && !has_save
                    {
                        continue;
                    }
                    merge_disk_record(
                        &mut merged,
                        DiskPlayerRecord {
                            name: clean_name,
                            steam_id: clean_steam,
                            character_name: display_name.trim().to_string(),
                            role: role.trim().to_string(),
                            world: world.trim().to_string(),
                            pos: None,
                            is_dead: None,
                            last_seen: normalize_timestamp(&last_conn),
                        },
                    );
                }
            }
        }

        if sqlite_table_exists(&conn, "bannedid") {
            snap.authoritative_bans_checked = true;
            if let Ok(mut stmt) =
                conn.prepare("SELECT COALESCE(CAST(steamid AS TEXT), ''), COALESCE(reason, '') FROM bannedid")
                && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            {
                for (sid, reason) in rows.flatten() {
                    let clean_sid = clean_steam_id(&sid);
                    if !clean_sid.is_empty() {
                        snap.banned_steam_ids.insert(clean_sid, reason);
                    }
                }
            }
        }
        if sqlite_table_exists(&conn, "bannedip") {
            snap.authoritative_bans_checked = true;
            if let Ok(mut stmt) =
                conn.prepare("SELECT COALESCE(username, ''), COALESCE(reason, '') FROM bannedip")
                && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            {
                for (uname, reason) in rows.flatten() {
                    let key = uname.trim().to_ascii_lowercase();
                    if !key.is_empty() {
                        snap.banned_usernames.insert(key, reason);
                    }
                }
            }
        }
    }

    snap.records = merged.into_values().collect();
    snap
}

pub fn apply_pz_disk_snapshot(conn: &Connection, server_id: &str, server_dir: &StdPath) {
    let snap = collect_pz_disk_snapshot(server_dir);
    for rec in &snap.records {
        let banned_reason = snap
            .banned_steam_ids
            .get(&rec.steam_id)
            .or_else(|| snap.banned_usernames.get(&rec.name.to_ascii_lowercase()));
        let is_banned = if let Some(reason) = banned_reason {
            Some((true, reason.as_str()))
        } else if snap.authoritative_bans_checked {
            Some((false, ""))
        } else {
            None
        };
        let _ = upsert_player(
            conn,
            UpsertPlayerInput {
                server_id,
                name: &rec.name,
                steam_id: &rec.steam_id,
                character_name: if rec.character_name.is_empty() {
                    None
                } else {
                    Some(&rec.character_name)
                },
                role: if rec.role.is_empty() {
                    None
                } else {
                    Some(&rec.role)
                },
                world: if rec.world.is_empty() {
                    None
                } else {
                    Some(&rec.world)
                },
                pos: rec.pos,
                is_dead: rec.is_dead,
                is_banned: is_banned.map(|v| v.0),
                ban_reason: is_banned.map(|v| v.1),
                seen_at: rec.last_seen.as_deref(),
                mark_online: None,
            },
        );
    }
}

pub async fn sync_players_with_server(
    store: &ServerStore,
    srv: &GameServer,
) -> Result<PlayersResponse, ApiError> {
    let server_dir = store.ensure_server_dir(&srv.id)?;
    let max_players = max_players_from_config(srv, &server_dir);

    if srv.template_id == "project_zomboid" {
        let db = store.db.clone();
        let sid = srv.id.clone();
        let dir = server_dir.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let conn = db.lock().unwrap();
            apply_pz_disk_snapshot(&conn, &sid, &dir);
        })
        .await;
    }

    if srv.rcon_port == 0 {
        let conn = store.db.lock().unwrap();
        mark_all_offline(&conn, &srv.id);
        let saved_players = list_saved_players(&conn, &srv.id)?;
        return Ok(PlayersResponse {
            supported: false,
            online: false,
            count: 0,
            max_players,
            players: Vec::new(),
            saved_players,
            error: Some("RCON is not enabled for this server.".to_string()),
        });
    }

    match store
        .exec_rcon_on_server(srv, players_rcon_command(&srv.template_id))
        .await
    {
        Ok(raw) => {
            let online_players = parse_players_output(&srv.template_id, &raw);
            let conn = store.db.lock().unwrap();
            let _ = record_rcon_online_players(&conn, &srv.id, &online_players);
            let saved_players = list_saved_players(&conn, &srv.id)?;
            Ok(PlayersResponse {
                supported: true,
                online: true,
                count: online_players.len(),
                max_players,
                players: online_players,
                saved_players,
                error: None,
            })
        }
        Err(err) => {
            let conn = store.db.lock().unwrap();
            mark_all_offline(&conn, &srv.id);
            let saved_players = list_saved_players(&conn, &srv.id)?;
            Ok(PlayersResponse {
                supported: true,
                online: false,
                count: 0,
                max_players,
                players: Vec::new(),
                saved_players,
                error: Some(err.message),
            })
        }
    }
}

pub async fn handle_list_players(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    Ok(Json(sync_players_with_server(&store, &srv).await?))
}

pub async fn handle_sync_players(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    Ok(Json(sync_players_with_server(&store, &srv).await?))
}

#[derive(Deserialize)]
pub struct UpdatePlayerReq {
    #[serde(default)]
    pub notes: String,
}

pub async fn handle_update_player(
    State(store): State<ServerStore>,
    Path((id, player_id)): Path<(String, String)>,
    Json(req): Json<UpdatePlayerReq>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let clean_notes = req.notes.trim().chars().take(1000).collect::<String>();
    let conn = store.db.lock().unwrap();
    let changed = conn.execute(
        "UPDATE server_players SET notes = ?1 WHERE id = ?2 AND server_id = ?3",
        params![clean_notes, player_id, id],
    )?;
    if changed == 0 {
        return Err(ApiError::not_found("player record not found"));
    }
    let updated = get_saved_player(&conn, &id, &player_id)?
        .ok_or_else(|| ApiError::not_found("player record not found"))?;
    Ok(Json(updated))
}

pub async fn handle_delete_player(
    State(store): State<ServerStore>,
    Path((id, player_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let conn = store.db.lock().unwrap();
    let changed = conn.execute(
        "DELETE FROM server_players WHERE id = ?1 AND server_id = ?2",
        params![player_id, id],
    )?;
    if changed == 0 {
        return Err(ApiError::not_found("player record not found"));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct PlayerActionReq {
    /// `"kick" | "ban" | "unban" | "save" | "broadcast" | "grant_admin" | "remove_admin"`
    pub action: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub reason: String,
}

pub async fn handle_player_action(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Json(req): Json<PlayerActionReq>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let clean_target = req.target.trim().replace('"', "");
    let clean_reason = req.reason.trim().replace('"', "");

    let cmd = match (srv.template_id.as_str(), req.action.as_str()) {
        ("project_zomboid", "kick") => {
            if clean_target.is_empty() {
                return Err(ApiError::bad_request("player name is required"));
            }
            if clean_reason.is_empty() {
                format!("kickuser \"{clean_target}\"")
            } else {
                format!("kickuser \"{clean_target}\" -r \"{clean_reason}\"")
            }
        }
        ("project_zomboid", "ban") => {
            if clean_target.is_empty() {
                return Err(ApiError::bad_request("player name is required"));
            }
            if clean_reason.is_empty() {
                format!("banuser \"{clean_target}\"")
            } else {
                format!("banuser \"{clean_target}\" -r \"{clean_reason}\"")
            }
        }
        ("project_zomboid", "unban") => {
            if clean_target.is_empty() {
                return Err(ApiError::bad_request("player name is required"));
            }
            format!("unbanuser \"{clean_target}\"")
        }
        ("project_zomboid", "grant_admin") => {
            if clean_target.is_empty() {
                return Err(ApiError::bad_request("player name is required"));
            }
            format!("setaccesslevel \"{clean_target}\" \"admin\"")
        }
        ("project_zomboid", "remove_admin") => {
            if clean_target.is_empty() {
                return Err(ApiError::bad_request("player name is required"));
            }
            format!("setaccesslevel \"{clean_target}\" \"none\"")
        }
        ("project_zomboid", "save") => "save".to_string(),
        ("project_zomboid", "broadcast") => {
            if clean_reason.is_empty() {
                return Err(ApiError::bad_request("message text is required"));
            }
            format!("servermsg \"{clean_reason}\"")
        }
        ("ark_se", "kick") => format!("KickPlayer {clean_target}"),
        ("ark_se", "ban") => format!("BanPlayer {clean_target}"),
        ("ark_se", "unban") => format!("UnbanPlayer {clean_target}"),
        ("ark_se", "save") => "SaveWorld".to_string(),
        ("ark_se", "broadcast") => format!("Broadcast {clean_reason}"),
        ("palworld", "kick") => format!("KickPlayer {clean_target}"),
        ("palworld", "ban") => format!("BanPlayer {clean_target}"),
        ("palworld", "save") => "Save".to_string(),
        ("palworld", "broadcast") => format!("Broadcast {}", clean_reason.replace(' ', "_")),
        (_, "save") => "save".to_string(),
        _ => return Err(ApiError::bad_request("unsupported player action for this game")),
    };

    let output = store.exec_rcon_on_server(&srv, &cmd).await?;

    if !clean_target.is_empty() {
        let conn = store.db.lock().unwrap();
        match req.action.as_str() {
            "kick" => {
                let _ = conn.execute(
                    "UPDATE server_players SET online_now = 0 WHERE server_id = ?1 AND (LOWER(name) = LOWER(?2) OR steam_id = ?2)",
                    params![id, clean_target],
                );
            }
            "ban" => {
                let _ = conn.execute(
                    "UPDATE server_players SET is_banned = 1, ban_reason = ?1, online_now = 0 WHERE server_id = ?2 AND (LOWER(name) = LOWER(?3) OR steam_id = ?3)",
                    params![clean_reason, id, clean_target],
                );
            }
            "unban" => {
                let _ = conn.execute(
                    "UPDATE server_players SET is_banned = 0, ban_reason = '' WHERE server_id = ?1 AND (LOWER(name) = LOWER(?2) OR steam_id = ?2)",
                    params![id, clean_target],
                );
            }
            "grant_admin" => {
                let _ = conn.execute(
                    "UPDATE server_players SET role = 'admin' WHERE server_id = ?1 AND (LOWER(name) = LOWER(?2) OR steam_id = ?2)",
                    params![id, clean_target],
                );
            }
            "remove_admin" => {
                let _ = conn.execute(
                    "UPDATE server_players SET role = 'player' WHERE server_id = ?1 AND (LOWER(name) = LOWER(?2) OR steam_id = ?2)",
                    params![id, clean_target],
                );
            }
            _ => {}
        }
    }

    Ok(Json(serde_json::json!({ "ok": true, "command": cmd, "output": output })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use tempfile::TempDir;

    fn seed_server(conn: &Connection, id: &str) {
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO servers (id, name, template_id, game_name, docker_image, created_at, updated_at)
             VALUES (?1, 'Test PZ', 'project_zomboid', 'Project Zomboid', 'cm2network/steamcmd:latest', ?2, ?2)",
            params![id, now],
        )
        .unwrap();
    }

    #[test]
    fn merges_rcon_and_pz_disk_players_without_duplicates() {
        let tmp = TempDir::new().unwrap();
        let db = Db::open(&tmp.path().join("ssm.db")).unwrap();
        let conn = db.conn_arc();
        let conn = conn.lock().unwrap();
        seed_server(&conn, "srv-1");

        // Create synthetic Project Zomboid pzserver.db and players.db on disk
        let srv_dir = tmp.path().join("server");
        let db_dir = srv_dir.join("Zomboid").join("db");
        let save_dir = srv_dir
            .join("Zomboid")
            .join("Saves")
            .join("Multiplayer")
            .join("pzserver");
        std::fs::create_dir_all(&db_dir).unwrap();
        std::fs::create_dir_all(&save_dir).unwrap();

        let pz_db = Connection::open(db_dir.join("pzserver.db")).unwrap();
        pz_db
            .execute_batch(
                "CREATE TABLE role (id INTEGER PRIMARY KEY, name TEXT);
                 INSERT INTO role VALUES (2, 'user'), (7, 'admin');
                 CREATE TABLE whitelist (id INTEGER PRIMARY KEY, world TEXT, username TEXT, lastConnection TEXT, role INTEGER, steamid TEXT, displayName TEXT);
                 INSERT INTO whitelist VALUES (1, 'pzserver', 'admin', NULL, 7, NULL, NULL);
                 INSERT INTO whitelist VALUES (2, 'pzserver', 'UnName', '2026-12-10 13:14:43', 2, '76561198241497866', NULL);
                 CREATE TABLE bannedid (steamid TEXT, reason TEXT);
                 CREATE TABLE bannedip (ip TEXT, username TEXT, reason TEXT);",
            )
            .unwrap();

        let players_db = Connection::open(save_dir.join("players.db")).unwrap();
        players_db
            .execute_batch(
                "CREATE TABLE networkPlayers (id INTEGER PRIMARY KEY, world TEXT, username TEXT, name TEXT, steamid TEXT, x REAL, y REAL, z REAL, isDead INTEGER);
                 INSERT INTO networkPlayers VALUES (1, 'pzserver', 'UnName', 'Isaiah Loy', '76561198241497866', 10995.7, 9697.6, 0.0, 0);",
            )
            .unwrap();

        // First sync reads offline disk PZ save DBs cleanly with real lastConnection timestamp
        apply_pz_disk_snapshot(&conn, "srv-1", &srv_dir);
        let seeded = list_saved_players(&conn, "srv-1").unwrap();
        assert_eq!(seeded.len(), 1);
        assert_eq!(seeded[0].last_seen_at, "2026-12-10T13:14:43+00:00");
        assert!(!seeded[0].online_now);

        // Next RCON poll reports UnName online without SteamID -> merges cleanly
        record_rcon_online_players(
            &conn,
            "srv-1",
            &[OnlinePlayer {
                name: "UnName".into(),
                steam_id: String::new(),
            }],
        )
        .unwrap();

        let list = list_saved_players(&conn, "srv-1").unwrap();
        assert_eq!(list.len(), 1);
        let p = &list[0];
        assert_eq!(p.name, "UnName");
        assert_eq!(p.steam_id, "76561198241497866");
        assert_eq!(p.character_name, "Isaiah Loy");
        assert_eq!(p.role, "user");
        assert!(p.online_now);
        assert_eq!(p.pos_x, Some(10995.7));
        assert!(!p.is_dead);

        // Next RCON poll shows player disconnected -> remains in saved list as offline
        record_rcon_online_players(&conn, "srv-1", &[]).unwrap();
        let after = list_saved_players(&conn, "srv-1").unwrap();
        assert_eq!(after.len(), 1);
        assert!(!after[0].online_now);
        assert_eq!(after[0].steam_id, "76561198241497866");
    }
}
