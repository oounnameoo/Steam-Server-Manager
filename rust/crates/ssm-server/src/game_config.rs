use crate::error::ApiError;
use crate::mods::{update_ini_key, update_ini_section_key};
use crate::pz_sandbox::{SandboxConfigData, build_pz_sandbox_data, update_pz_sandbox_vars};
use crate::servers::{GameServer, ServerStore};
use axum::{
    Json,
    extract::{Path, State},
    response::IntoResponse,
};
use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path as StdPath;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigField {
    pub key: String,
    pub label: String,
    pub section: String,
    pub category: String,
    /// `"text" | "password" | "number" | "boolean"`
    pub field_type: String,
    pub value: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdvancedParamMeta {
    pub title: String,
    pub description: String,
}

#[derive(Debug, Serialize)]
pub struct GameConfigResponse {
    pub file_path: String,
    pub exists: bool,
    pub fields: Vec<ConfigField>,
    pub all_values: BTreeMap<String, String>,
    pub all_meta: BTreeMap<String, AdvancedParamMeta>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<SandboxConfigData>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlinePlayer {
    pub name: String,
    pub steam_id: String,
}

// --- Player Parsing Across Steam Games ---

pub fn parse_players_output(template_id: &str, raw: &str) -> Vec<OnlinePlayer> {
    let mut out = Vec::new();
    match template_id {
        "project_zomboid" => {
            // Project Zomboid formats:
            //   "Players connected (0): "
            //   "Players connected (2):\n-Alice\n-Bob"
            //   "Players connected (2): Alice, Bob"
            for line in raw.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(rest) = trimmed.strip_prefix('-') {
                    let name = rest.trim();
                    if !name.is_empty() {
                        out.push(OnlinePlayer {
                            name: name.to_string(),
                            steam_id: String::new(),
                        });
                    }
                    continue;
                }
                if trimmed.to_ascii_lowercase().starts_with("players connected")
                    && let Some((_, after_colon)) = trimmed.split_once(':')
                {
                    let tail = after_colon.trim();
                    if !tail.is_empty() {
                        for p in tail.split(',') {
                            let name = p.trim().trim_start_matches('-').trim();
                            if !name.is_empty() {
                                out.push(OnlinePlayer {
                                    name: name.to_string(),
                                    steam_id: String::new(),
                                });
                            }
                        }
                    }
                }
            }
        }
        "ark_se" => {
            // ARK `ListPlayers` format:
            //   "0. SurvivorName, 76561198012345678"
            //   "No Players Connected"
            for line in raw.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty()
                    || trimmed.to_ascii_lowercase().contains("no players")
                {
                    continue;
                }
                if let Some((_, rest)) = trimmed.split_once(". ")
                    && let Some((name, steam_id)) = rest.rsplit_once(',')
                {
                    let name = name.trim();
                    if !name.is_empty() {
                        out.push(OnlinePlayer {
                            name: name.to_string(),
                            steam_id: steam_id.trim().to_string(),
                        });
                    }
                }
            }
        }
        "palworld" => {
            // Palworld `ShowPlayers` CSV:
            //   "name,playeruid,steamid"
            //   "Alice,123456,76561198012345678"
            for (idx, line) in raw.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.is_empty()
                    || (idx == 0 && trimmed.to_ascii_lowercase().starts_with("name,"))
                {
                    continue;
                }
                let cols: Vec<&str> = trimmed.split(',').collect();
                if let Some(name) = cols.first().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    let steam_id = cols.get(2).map(|s| s.trim()).unwrap_or("").to_string();
                    out.push(OnlinePlayer {
                        name: name.to_string(),
                        steam_id,
                    });
                }
            }
        }
        _ => {
            for line in raw.lines() {
                let trimmed = line.trim();
                if let Some(name) = trimmed.strip_prefix('-').map(str::trim)
                    && !name.is_empty()
                {
                    out.push(OnlinePlayer {
                        name: name.to_string(),
                        steam_id: String::new(),
                    });
                }
            }
        }
    }
    out
}

pub fn players_rcon_command(template_id: &str) -> &'static str {
    match template_id {
        "ark_se" => "ListPlayers",
        "palworld" => "ShowPlayers",
        _ => "players",
    }
}

// --- INI & PalWorldSettings.ini Parsing ---

/// Converts CamelCase / snake_case INI keys into a readable title (e.g. `PVPLogToolChat` -> `PVP Log Tool Chat`).
pub fn humanize_param_key(key: &str) -> String {
    let custom_title = match key {
        "SafehouseAllowTrepass" => Some("Safehouse Allow Trespass"),
        "SafeHouseRemovalTime" => Some("Safehouse Removal Time (Hours)"),
        "FastForwardMultiplier" => Some("Sleep Fast-Forward Multiplier"),
        "UltraSpeedDoesnotAffectToAnimals" => Some("Ultra Speed Excludes Animals"),
        "server_browser_announced_ip" => Some("Server Browser Announced IP"),
        "PauseEmpty" => Some("Pause World When Empty"),
        "BloodSplatLifespanDays" => Some("Blood Splat Lifespan (Days)"),
        "ItemNumbersLimitPerContainer" => Some("Max Items Per Container"),
        "MaxAccountsPerUser" => Some("Max Accounts Per Steam User"),
        "DisableSafehouseWhenOwnerConnected" => Some("Disable Safehouse Protection While Owner Online"),
        "CarEngineAttractionModifier" => Some("Vehicle Engine Noise Range Multiplier"),
        "PVPMeleeDamageModifier" => Some("PVP Melee Damage Multiplier"),
        "PVPFirearmDamageModifier" => Some("PVP Firearm Damage Multiplier"),
        "PVPLogToolChat" => Some("Log PVP to Admin Chat"),
        "PVPLogToolFile" => Some("Log PVP to File"),
        "PlayerRespawnWithSelf" => Some("Allow Respawn At Death Coordinates"),
        "PlayerRespawnWithOther" => Some("Allow Respawn At Co-op Partner"),
        "DropOffWhiteListAfterDeath" => Some("Remove From Whitelist After Death"),
        "ResetID" => Some("World Soft-Reset ID"),
        "ServerPlayerID" => Some("Server Player Save ID"),
        "UPnP" => Some("UPnP Port Forwarding"),
        "SteamVAC" => Some("Steam VAC Anti-Cheat"),
        _ => None,
    };
    if let Some(t) = custom_title {
        return t.to_string();
    }

    let mut words: Vec<String> = Vec::new();
    for raw_part in key.split('_') {
        if raw_part.is_empty() {
            continue;
        }
        let chars: Vec<char> = raw_part.chars().collect();
        let mut cur = String::new();
        for (i, &ch) in chars.iter().enumerate() {
            let prev = i.checked_sub(1).and_then(|j| chars.get(j).copied());
            let next = chars.get(i + 1).copied();
            let boundary = i > 0
                && ch.is_uppercase()
                && (prev.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit())
                    || next.is_some_and(|n| n.is_lowercase()));
            if boundary && !cur.is_empty() {
                words.push(cur);
                cur = String::new();
            }
            cur.push(ch);
        }
        if !cur.is_empty() {
            words.push(cur);
        }
    }

    let formatted: Vec<String> = words
        .into_iter()
        .map(|w| match w.to_ascii_lowercase().as_str() {
            "pvp" => "PVP".into(),
            "pve" => "PVE".into(),
            "udp" => "UDP".into(),
            "tcp" => "TCP".into(),
            "rcon" => "RCON".into(),
            "ip" => "IP".into(),
            "id" => "ID".into(),
            "ui" => "UI".into(),
            "xp" => "XP".into(),
            "voip" => "VOIP".into(),
            "vac" => "VAC".into(),
            "upnp" => "UPnP".into(),
            "gm" => "GM".into(),
            "npc" => "NPC".into(),
            "npcs" => "NPCs".into(),
            "3d" => "3D".into(),
            _ => {
                let mut chs = w.chars();
                match chs.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chs.as_str()),
                    None => w,
                }
            }
        })
        .collect();
    formatted.join(" ")
}

fn fallback_param_description(key: &str) -> &'static str {
    match key {
        "ChatStreams" => "Comma-separated enabled chat channels (s=say, r=radio, a=admin, w=whisper, y=yell, sh=safehouse, f=faction, all=global).",
        "UsernameDisguises" => "Allow players with permissions or roles to disguise their overhead username.",
        "HideDisguisedUserName" => "Hide usernames completely while disguised.",
        "SwitchZombiesOwnershipEachUpdate" => "Reassign zombie simulation ownership dynamically across nearby clients.",
        "DenyLoginOnOverloadedServer" => "Reject new player logins temporarily when server tick time is overloaded.",
        "SafehouseDisableDisguises" => "Disable player name disguises inside claimed safehouses.",
        "War" => "Enable safehouse war declarations.",
        "SneakModeHideFromOtherPlayers" => "Hide sneaking players from other players behind obstacles.",
        "UltraSpeedDoesnotAffectToAnimals" => "Prevent sleep/fast-forward speed multipliers from accelerating animals.",
        "LoginQueueEnabled" => "Queue incoming players cleanly when many connect simultaneously.",
        "LoginQueueConnectTimeout" => "Seconds a queued player has to finish connecting before losing their slot.",
        "SpeedLimit" => "Maximum vehicle speed limit in MPH (Min: 10.00, Max: 150.00).",
        "SafehouseAllowFire" => "Allow fire damage inside player-claimed safehouses.",
        "AntiCheatSafety" | "AntiCheatSpeed" | "AntiCheatNoClip" | "AntiCheatHit"
        | "AntiCheatPacketException" | "AntiCheatPermission" | "AntiCheatXP"
        | "AntiCheatSafeHouse" | "AntiCheatPlayer" => {
            "Anti-cheat enforcement level: 1 = Ban, 2 = Kick, 3 = Log only, 4 = Disabled."
        }
        "ChatMessageSlowModeTime" => "Minimum seconds players must wait between chat messages.",
        "UDPPort" => "Secondary UDP port for direct RakNet connections (Default: 16262).",
        "SafetyDisconnectDelay" => "Seconds after disconnecting before PVP combat safety delay expires (Default: 60).",
        _ => "",
    }
}

fn parse_flat_ini_with_comments(
    content: &str,
) -> (BTreeMap<String, String>, BTreeMap<String, AdvancedParamMeta>) {
    let mut map = BTreeMap::new();
    let mut meta = BTreeMap::new();
    let mut pending_comments: Vec<String> = Vec::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            pending_comments.clear();
            continue;
        }
        if trimmed.starts_with('[') {
            pending_comments.clear();
            continue;
        }
        if let Some(comment) = trimmed.strip_prefix('#').or_else(|| trimmed.strip_prefix(';')) {
            let clean = comment.trim();
            if !clean.is_empty() {
                pending_comments.push(clean.to_string());
            }
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_string(), v.trim().to_string());
                let comment_desc = if pending_comments.is_empty() {
                    fallback_param_description(key).to_string()
                } else {
                    pending_comments.join(" ")
                };
                meta.insert(
                    key.to_string(),
                    AdvancedParamMeta {
                        title: humanize_param_key(key),
                        description: comment_desc,
                    },
                );
            }
            pending_comments.clear();
        } else {
            pending_comments.clear();
        }
    }
    (map, meta)
}

fn build_meta_for_values(
    values: &BTreeMap<String, String>,
    existing: &BTreeMap<String, AdvancedParamMeta>,
) -> BTreeMap<String, AdvancedParamMeta> {
    let mut out = BTreeMap::new();
    for key in values.keys() {
        if let Some(m) = existing.get(key) {
            out.insert(key.clone(), m.clone());
        } else {
            out.insert(
                key.clone(),
                AdvancedParamMeta {
                    title: humanize_param_key(key),
                    description: fallback_param_description(key).to_string(),
                },
            );
        }
    }
    out
}

fn parse_palworld_options(content: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("OptionSettings=(") {
            let inner = rest.trim_end_matches(')');
            let mut cur = String::new();
            let mut in_quotes = false;
            let mut parts = Vec::new();
            for ch in inner.chars() {
                if ch == '"' {
                    in_quotes = !in_quotes;
                    cur.push(ch);
                } else if ch == ',' && !in_quotes {
                    parts.push(cur.clone());
                    cur.clear();
                } else {
                    cur.push(ch);
                }
            }
            if !cur.is_empty() {
                parts.push(cur);
            }
            for part in parts {
                if let Some((k, v)) = part.split_once('=') {
                    let clean_v = v.trim().trim_matches('"').to_string();
                    map.insert(k.trim().to_string(), clean_v);
                }
            }
        }
    }
    map
}

fn update_palworld_options(content: &str, updates: &BTreeMap<String, String>) -> String {
    let mut merged = parse_palworld_options(content);
    for (k, v) in updates {
        merged.insert(k.clone(), v.clone());
    }
    let string_keys = [
        "ServerName",
        "ServerDescription",
        "ServerPassword",
        "AdminPassword",
        "PublicIP",
        "Region",
        "BanListURL",
        "Difficulty",
        "DeathPenalty",
    ];
    let serialized: Vec<String> = merged
        .iter()
        .map(|(k, v)| {
            if string_keys.contains(&k.as_str()) {
                format!("{k}=\"{}\"", v.replace('"', ""))
            } else {
                format!("{k}={v}")
            }
        })
        .collect();
    let option_line = format!("OptionSettings=({})", serialized.join(","));

    if content.contains("OptionSettings=(") {
        let mut lines = Vec::new();
        for line in content.lines() {
            if line.trim_start().starts_with("OptionSettings=(") {
                lines.push(option_line.clone());
            } else {
                lines.push(line.to_string());
            }
        }
        let mut out = lines.join("\n");
        out.push('\n');
        out
    } else {
        format!("[/Script/Pal.PalGameWorldSettings]\n{option_line}\n")
    }
}

fn pz_server_name(srv: &GameServer) -> &str {
    srv.env
        .get("SERVER_NAME")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("pzserver")
}

fn pz_ini_rel_path(srv: &GameServer) -> String {
    format!("Zomboid/Server/{}.ini", pz_server_name(srv))
}

fn pz_sandbox_rel_path(srv: &GameServer) -> String {
    format!("Zomboid/Server/{}_SandboxVars.lua", pz_server_name(srv))
}

#[allow(clippy::too_many_arguments)]
fn field(
    key: &str,
    label: &str,
    section: &str,
    category: &str,
    field_type: &str,
    val: &BTreeMap<String, String>,
    default: &str,
    description: &str,
) -> ConfigField {
    ConfigField {
        key: key.into(),
        label: label.into(),
        section: section.into(),
        category: category.into(),
        field_type: field_type.into(),
        value: val.get(key).cloned().unwrap_or_else(|| default.to_string()),
        description: description.into(),
    }
}

fn is_mod_managed_key(template_id: &str, key: &str) -> bool {
    match template_id {
        "project_zomboid" => {
            key.eq_ignore_ascii_case("Mods") || key.eq_ignore_ascii_case("WorkshopItems")
        }
        "ark_se" => key.eq_ignore_ascii_case("ActiveMods"),
        _ => false,
    }
}

/// Syncs RCON password / port changes made in Container & Runtime back into the
/// game's own config file when it already exists, keeping both tabs in lockstep.
pub fn sync_rcon_to_game_config(
    srv: &GameServer,
    server_dir: &StdPath,
    rcon_port_changed: bool,
    rcon_password_changed: bool,
) {
    if !rcon_port_changed && !rcon_password_changed {
        return;
    }
    match srv.template_id.as_str() {
        "project_zomboid" => {
            let abs = server_dir.join(pz_ini_rel_path(srv));
            if let Ok(mut content) = std::fs::read_to_string(&abs) {
                if rcon_password_changed {
                    content = update_ini_key(&content, "RCONPassword", &srv.rcon_password.replace(['\n', '\r'], ""));
                }
                if rcon_port_changed && srv.rcon_port > 0 {
                    content = update_ini_key(&content, "RCONPort", &srv.rcon_port.to_string());
                }
                let _ = std::fs::write(&abs, content);
            }
        }
        "ark_se" => {
            let abs = server_dir.join("ShooterGame/Saved/Config/LinuxServer/GameUserSettings.ini");
            if let Ok(mut content) = std::fs::read_to_string(&abs) {
                if rcon_password_changed {
                    content = update_ini_section_key(
                        &content,
                        "ServerSettings",
                        "ServerAdminPassword",
                        &srv.rcon_password.replace(['\n', '\r'], ""),
                    );
                }
                if rcon_port_changed && srv.rcon_port > 0 {
                    content = update_ini_section_key(
                        &content,
                        "ServerSettings",
                        "RCONPort",
                        &srv.rcon_port.to_string(),
                    );
                }
                let _ = std::fs::write(&abs, content);
            }
        }
        "palworld" => {
            let abs = server_dir.join("Pal/Saved/Config/LinuxServer/PalWorldSettings.ini");
            if let Ok(existing) = std::fs::read_to_string(&abs) {
                let mut updates = BTreeMap::new();
                if rcon_password_changed {
                    updates.insert("AdminPassword".into(), srv.rcon_password.replace(['\n', '\r'], ""));
                }
                if rcon_port_changed && srv.rcon_port > 0 {
                    updates.insert("RCONPort".into(), srv.rcon_port.to_string());
                }
                if !updates.is_empty() {
                    let updated = update_palworld_options(&existing, &updates);
                    let _ = std::fs::write(&abs, updated);
                }
            }
        }
        _ => {}
    }
}

pub fn read_game_config(srv: &GameServer, server_dir: &StdPath) -> GameConfigResponse {
    match srv.template_id.as_str() {
        "project_zomboid" => {
            let rel = pz_ini_rel_path(srv);
            let abs = server_dir.join(&rel);
            let exists = abs.is_file();
            let raw = std::fs::read_to_string(&abs).unwrap_or_default();
            let (mut values, mut all_meta) = parse_flat_ini_with_comments(&raw);
            values.retain(|k, _| !is_mod_managed_key("project_zomboid", k));
            all_meta.retain(|k, _| !is_mod_managed_key("project_zomboid", k));

            let fields = vec![
                field("PublicName", "Server Display Name", "", "Access & Identity", "text", &values, "My PZ Server", "Name shown to players in the in-game and Steam server browsers."),
                field("PublicDescription", "Server Description", "", "Access & Identity", "text", &values, "", "Short description displayed in the server browser."),
                field("Password", "Server Password", "", "Access & Identity", "password", &values, "", "Password required for players to join the server (leave blank for open passwordless join)."),
                field("Public", "Public Server Browser", "", "Access & Identity", "boolean", &values, "false", "List this server publicly in the in-game server browser."),
                field("Open", "Open Join (No Whitelist)", "", "Access & Identity", "boolean", &values, "true", "Allow new players to join without being pre-added to the whitelist."),
                field("MaxPlayers", "Max Players", "", "Access & Identity", "number", &values, "32", "Maximum concurrent players (excluding admins)."),
                field("ServerWelcomeMessage", "Welcome Message", "", "Access & Identity", "text", &values, "", "Message shown in chat when a player connects."),
                field("RCONPassword", "RCON Password", "", "Access & Identity", "password", &values, &srv.rcon_password, "Password used by the panel and RCON tools (automatically synced with Container & Runtime)."),
                field("PVP", "Enable PVP", "", "Gameplay & Rules", "boolean", &values, "true", "Allow players to injure and kill each other."),
                field("SafetySystem", "PVP Safety Toggle", "", "Gameplay & Rules", "boolean", &values, "true", "Allow individual players to toggle PVP mode on/off."),
                field("PauseEmpty", "Pause When Empty", "", "Gameplay & Rules", "boolean", &values, "true", "Freeze game time when no players are connected."),
                field("SleepAllowed", "Allow Sleep", "", "Gameplay & Rules", "boolean", &values, "false", "Allow players to sleep when tired."),
                field("SleepNeeded", "Sleep Required", "", "Gameplay & Rules", "boolean", &values, "false", "Players grow tired and need sleep (requires Allow Sleep)."),
                field("AllowCoop", "Allow Steam Co-op", "", "Gameplay & Rules", "boolean", &values, "true", "Allow Steam co-op / split-screen connections."),
                field("NoFire", "Disable Fire Spread", "", "Gameplay & Rules", "boolean", &values, "false", "Prevent fire from spreading across buildings and terrain."),
                field("PlayerSafehouse", "Player Safehouses", "", "Gameplay & Rules", "boolean", &values, "false", "Allow players to claim residential buildings as safehouses."),
                field("Faction", "Allow Factions", "", "Gameplay & Rules", "boolean", &values, "true", "Allow players to form factions."),
                field("VoiceEnable", "In-Game Voice Chat", "", "Gameplay & Rules", "boolean", &values, "true", "Enable proximity and radio VOIP."),
                field("Map", "Active Map(s)", "", "World & Maintenance", "text", &values, "Muldraugh, KY", "Semicolon-separated map folders (put modded maps before Muldraugh, KY)."),
                field("SpawnPoint", "Fixed Spawn Point (x,y,z)", "", "World & Maintenance", "text", &values, "0,0,0", "Force all new players to spawn at coordinates (0,0,0 = default spawn)."),
                field("SpawnItems", "Starter Items", "", "World & Maintenance", "text", &values, "", "Comma-separated items given to new characters (e.g. Base.Axe,Base.Bag_BigHikingBag)."),
                field("SaveWorldEveryMinutes", "Auto-Save Interval (min)", "", "World & Maintenance", "number", &values, "0", "Save loaded chunks automatically every N minutes (0 = disabled)."),
                field("PingLimit", "Ping Limit (ms)", "", "World & Maintenance", "number", &values, "0", "Kick players whose ping exceeds this limit (0 = disabled)."),
                field("SteamVAC", "Steam VAC Anti-Cheat", "", "World & Maintenance", "boolean", &values, "true", "Enable Valve Anti-Cheat."),
                field("DoLuaChecksum", "Lua Checksum Verification", "", "World & Maintenance", "boolean", &values, "true", "Verify client Lua files against the server. Turn OFF if Windows clients get 'Lua incorrect checksum' kicks on Linux/Docker servers with mods."),
                field("AntiCheatChecksum", "Checksum Anti-Cheat Action", "", "World & Maintenance", "number", &values, "2", "Action on checksum mismatch: 1 = Ban, 2 = Kick (default), 3 = Log only, 4 = Disabled."),
            ];

            let sb_rel = pz_sandbox_rel_path(srv);
            let sb_abs = server_dir.join(&sb_rel);
            let sb_exists = sb_abs.is_file();
            let sb_raw = std::fs::read_to_string(&sb_abs).unwrap_or_default();
            let sandbox = Some(build_pz_sandbox_data(
                sb_rel,
                sb_exists,
                &sb_raw,
                humanize_param_key,
            ));

            GameConfigResponse {
                file_path: rel,
                exists,
                fields,
                all_meta: build_meta_for_values(&values, &all_meta),
                all_values: values,
                sandbox,
            }
        }
        "ark_se" => {
            let rel = "ShooterGame/Saved/Config/LinuxServer/GameUserSettings.ini".to_string();
            let abs = server_dir.join(&rel);
            let exists = abs.is_file();
            let raw = std::fs::read_to_string(&abs).unwrap_or_default();
            let (mut values, mut all_meta) = parse_flat_ini_with_comments(&raw);
            values.retain(|k, _| !is_mod_managed_key("ark_se", k));
            all_meta.retain(|k, _| !is_mod_managed_key("ark_se", k));

            let fields = vec![
                field("SessionName", "Session Name", "SessionSettings", "Access & Identity", "text", &values, srv.env.get("SESSION_NAME").map(String::as_str).unwrap_or("SSM Ark Server"), "Server name displayed in the ARK browser."),
                field("ServerPassword", "Server Join Password", "ServerSettings", "Access & Identity", "password", &values, "", "Password required for players to connect (blank = public)."),
                field("ServerAdminPassword", "Admin / RCON Password", "ServerSettings", "Access & Identity", "password", &values, &srv.rcon_password, "Admin and RCON password."),
                field("ServerPVE", "PVE Mode", "ServerSettings", "Gameplay & Rules", "boolean", &values, "false", "Disable player-versus-player combat."),
                field("DifficultyOffset", "Difficulty Offset", "ServerSettings", "Gameplay & Rules", "number", &values, "1.0", "Scales wild dino levels and loot quality."),
                field("XPMultiplier", "XP Multiplier", "ServerSettings", "Gameplay & Rules", "number", &values, "1.0", "Experience gain multiplier."),
                field("TamingSpeedMultiplier", "Taming Speed Multiplier", "ServerSettings", "Gameplay & Rules", "number", &values, "1.0", "Speed of taming creatures."),
                field("HarvestAmountMultiplier", "Harvest Amount Multiplier", "ServerSettings", "Gameplay & Rules", "number", &values, "1.0", "Resource gathering yield multiplier."),
                field("ShowMapPlayerLocation", "Show Player on Map", "ServerSettings", "Gameplay & Rules", "boolean", &values, "true", "Display player marker on the in-game map."),
                field("AllowThirdPersonPlayer", "Allow Third Person", "ServerSettings", "Gameplay & Rules", "boolean", &values, "true", "Allow switching to third-person camera."),
            ];

            GameConfigResponse {
                file_path: rel,
                exists,
                fields,
                all_meta: build_meta_for_values(&values, &all_meta),
                all_values: values,
                sandbox: None,
            }
        }
        "palworld" => {
            let rel = "Pal/Saved/Config/LinuxServer/PalWorldSettings.ini".to_string();
            let abs = server_dir.join(&rel);
            let exists = abs.is_file();
            let raw = std::fs::read_to_string(&abs).unwrap_or_default();
            let values = parse_palworld_options(&raw);

            let fields = vec![
                field("ServerName", "Server Name", "", "Access & Identity", "text", &values, &srv.name, "Name shown in the Palworld server list."),
                field("ServerDescription", "Server Description", "", "Access & Identity", "text", &values, "", "Description shown to joining players."),
                field("ServerPassword", "Server Join Password", "", "Access & Identity", "password", &values, "", "Password required for players to join."),
                field("AdminPassword", "Admin / RCON Password", "", "Access & Identity", "password", &values, &srv.rcon_password, "Admin and RCON password."),
                field("ServerPlayerMaxNum", "Max Players", "", "Access & Identity", "number", &values, "16", "Maximum simultaneous players."),
                field("RCONEnabled", "Enable RCON", "", "Access & Identity", "boolean", &values, "True", "Enable Source RCON administration."),
                field("ExpRate", "XP Rate", "", "Gameplay & Rules", "number", &values, "1.000000", "Player & Pal experience rate."),
                field("PalCaptureRate", "Pal Capture Rate", "", "Gameplay & Rules", "number", &values, "1.000000", "Capture probability multiplier."),
                field("DeathPenalty", "Death Penalty", "", "Gameplay & Rules", "text", &values, "All", "None, Item, ItemAndEquipment, or All."),
            ];

            GameConfigResponse {
                file_path: rel,
                exists,
                fields,
                all_meta: build_meta_for_values(&values, &BTreeMap::new()),
                all_values: values,
                sandbox: None,
            }
        }
        "valheim" => {
            let values = srv.env.clone();
            let fields = vec![
                field("SERVER_NAME", "Server Name", "", "Access & Identity", "text", &values, "SSM Valheim", "Displayed in the Valheim server list."),
                field("WORLD_NAME", "World Name", "", "Access & Identity", "text", &values, "Dedicated", "Save world filename under /data/saves."),
                field("SERVER_PASSWORD", "Server Join Password", "", "Access & Identity", "password", &values, "secret123", "Password required for players to join (min 5 characters, cannot appear in server name)."),
                field("PUBLIC", "Public Listing (1 = Public, 0 = Private)", "", "Access & Identity", "number", &values, "0", "Set to 1 to publish to the community server list."),
            ];
            GameConfigResponse {
                file_path: "Container Environment (Valheim)".to_string(),
                exists: true,
                fields,
                all_meta: build_meta_for_values(&values, &BTreeMap::new()),
                all_values: values,
                sandbox: None,
            }
        }
        _ => {
            let values = srv.env.clone();
            GameConfigResponse {
                file_path: String::new(),
                exists: false,
                fields: Vec::new(),
                all_meta: build_meta_for_values(&values, &BTreeMap::new()),
                all_values: values,
                sandbox: None,
            }
        }
    }
}

pub fn max_players_from_config(srv: &GameServer, server_dir: &StdPath) -> Option<u32> {
    let cfg = read_game_config(srv, server_dir);
    cfg.all_values
        .get("MaxPlayers")
        .or_else(|| cfg.all_values.get("ServerPlayerMaxNum"))
        .or_else(|| srv.env.get("MAX_PLAYERS"))
        .and_then(|v| v.trim().parse::<u32>().ok())
}

// --- HTTP Handlers ---

pub async fn handle_get_game_config(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let server_dir = store.ensure_server_dir(&id)?;
    Ok(Json(read_game_config(&srv, &server_dir)))
}

#[derive(Deserialize)]
pub struct SaveGameConfigReq {
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    #[serde(default)]
    pub sandbox_values: BTreeMap<String, String>,
}

pub async fn handle_save_game_config(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Json(req): Json<SaveGameConfigReq>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(mut srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let server_dir = store.ensure_server_dir(&id)?;

    match srv.template_id.as_str() {
        "project_zomboid" => {
            let rel = pz_ini_rel_path(&srv);
            let abs = server_dir.join(&rel);
            if let Some(parent) = abs.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut content = std::fs::read_to_string(&abs).unwrap_or_default();
            for (k, v) in &req.values {
                let clean_k = k.trim();
                if clean_k.is_empty()
                    || clean_k.contains(['\n', '\r', '='])
                    || is_mod_managed_key("project_zomboid", clean_k)
                {
                    continue;
                }
                let clean_v = v.replace(['\n', '\r'], "");
                content = update_ini_key(&content, clean_k, &clean_v);
            }
            std::fs::write(&abs, &content)?;

            // Keep ssm's stored RCONPassword / RCONPort in sync if updated in pzserver.ini
            if let Some(new_rcon) = req.values.get("RCONPassword")
                && new_rcon != &srv.rcon_password
            {
                let conn = store.db.lock().unwrap();
                let _ = conn.execute(
                    "UPDATE servers SET rcon_password = ?1, updated_at = ?2 WHERE id = ?3",
                    params![new_rcon, Utc::now().to_rfc3339(), id],
                );
                srv.rcon_password = new_rcon.clone();
            }
            if let Some(port_str) = req.values.get("RCONPort")
                && let Ok(new_port) = port_str.trim().parse::<u16>()
                && new_port != srv.rcon_port
            {
                let conn = store.db.lock().unwrap();
                let _ = conn.execute(
                    "UPDATE servers SET rcon_port = ?1, updated_at = ?2 WHERE id = ?3",
                    params![i64::from(new_port), Utc::now().to_rfc3339(), id],
                );
                srv.rcon_port = new_port;
            }

            if !req.sandbox_values.is_empty() {
                let sb_abs = server_dir.join(pz_sandbox_rel_path(&srv));
                if sb_abs.is_file() {
                    let sb_raw = std::fs::read_to_string(&sb_abs)?;
                    let updated_sb = update_pz_sandbox_vars(&sb_raw, &req.sandbox_values);
                    std::fs::write(&sb_abs, updated_sb)?;
                }
            }
        }
        "ark_se" => {
            let rel = "ShooterGame/Saved/Config/LinuxServer/GameUserSettings.ini";
            let abs = server_dir.join(rel);
            if let Some(parent) = abs.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut content = std::fs::read_to_string(&abs).unwrap_or_default();
            for (k, v) in &req.values {
                let clean_k = k.trim();
                if clean_k.is_empty()
                    || clean_k.contains(['\n', '\r', '='])
                    || is_mod_managed_key("ark_se", clean_k)
                {
                    continue;
                }
                let section = if clean_k == "SessionName" {
                    "SessionSettings"
                } else {
                    "ServerSettings"
                };
                content = update_ini_section_key(&content, section, clean_k, &v.replace(['\n', '\r'], ""));
            }
            std::fs::write(&abs, &content)?;
            if let Some(new_rcon) = req.values.get("ServerAdminPassword") {
                let conn = store.db.lock().unwrap();
                let _ = conn.execute(
                    "UPDATE servers SET rcon_password = ?1, updated_at = ?2 WHERE id = ?3",
                    params![new_rcon, Utc::now().to_rfc3339(), id],
                );
                srv.rcon_password = new_rcon.clone();
            }
            if let Some(port_str) = req.values.get("RCONPort")
                && let Ok(new_port) = port_str.trim().parse::<u16>()
                && new_port != srv.rcon_port
            {
                let conn = store.db.lock().unwrap();
                let _ = conn.execute(
                    "UPDATE servers SET rcon_port = ?1, updated_at = ?2 WHERE id = ?3",
                    params![i64::from(new_port), Utc::now().to_rfc3339(), id],
                );
                srv.rcon_port = new_port;
            }

            if !req.sandbox_values.is_empty() {
                let sb_abs = server_dir.join(pz_sandbox_rel_path(&srv));
                if sb_abs.is_file() {
                    let sb_raw = std::fs::read_to_string(&sb_abs)?;
                    let updated_sb = update_pz_sandbox_vars(&sb_raw, &req.sandbox_values);
                    std::fs::write(&sb_abs, updated_sb)?;
                }
            }
        }
        "palworld" => {
            let rel = "Pal/Saved/Config/LinuxServer/PalWorldSettings.ini";
            let abs = server_dir.join(rel);
            if let Some(parent) = abs.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let existing = std::fs::read_to_string(&abs).unwrap_or_default();
            let updated = update_palworld_options(&existing, &req.values);
            std::fs::write(&abs, &updated)?;
            if let Some(new_rcon) = req.values.get("AdminPassword") {
                let conn = store.db.lock().unwrap();
                let _ = conn.execute(
                    "UPDATE servers SET rcon_password = ?1, updated_at = ?2 WHERE id = ?3",
                    params![new_rcon, Utc::now().to_rfc3339(), id],
                );
                srv.rcon_password = new_rcon.clone();
            }
            if let Some(port_str) = req.values.get("RCONPort")
                && let Ok(new_port) = port_str.trim().parse::<u16>()
                && new_port != srv.rcon_port
            {
                let conn = store.db.lock().unwrap();
                let _ = conn.execute(
                    "UPDATE servers SET rcon_port = ?1, updated_at = ?2 WHERE id = ?3",
                    params![i64::from(new_port), Utc::now().to_rfc3339(), id],
                );
                srv.rcon_port = new_port;
            }

            if !req.sandbox_values.is_empty() {
                let sb_abs = server_dir.join(pz_sandbox_rel_path(&srv));
                if sb_abs.is_file() {
                    let sb_raw = std::fs::read_to_string(&sb_abs)?;
                    let updated_sb = update_pz_sandbox_vars(&sb_raw, &req.sandbox_values);
                    std::fs::write(&sb_abs, updated_sb)?;
                }
            }
        }
        "valheim" => {
            for (k, v) in &req.values {
                if !k.trim().is_empty() {
                    srv.env.insert(k.trim().to_string(), v.clone());
                }
            }
            let env_json = serde_json::to_string(&srv.env).unwrap_or_else(|_| "{}".into());
            let conn = store.db.lock().unwrap();
            conn.execute(
                "UPDATE servers SET env_json = ?1, updated_at = ?2 WHERE id = ?3",
                params![env_json, Utc::now().to_rfc3339(), id],
            )?;
        }
        _ => {
            return Err(ApiError::bad_request(
                "this custom template uses files in the Files tab or env vars in Container & Runtime",
            ));
        }
    }

    Ok(Json(read_game_config(&srv, &server_dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pz_ark_and_palworld_player_lists() {
        let pz = "Players connected (2): \n-Alice\n-Bob Smith\n";
        let list = parse_players_output("project_zomboid", pz);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Alice");
        assert_eq!(list[1].name, "Bob Smith");

        let pz_empty = "Players connected (0): \n";
        assert!(parse_players_output("project_zomboid", pz_empty).is_empty());

        let ark = "0. SurvivorOne, 76561198000000001\n1. SurvivorTwo, 76561198000000002\n";
        let ark_list = parse_players_output("ark_se", ark);
        assert_eq!(ark_list.len(), 2);
        assert_eq!(ark_list[1].steam_id, "76561198000000002");

        let pal = "name,playeruid,steamid\nPalTamer,12345,76561198000000099\n";
        let pal_list = parse_players_output("palworld", pal);
        assert_eq!(pal_list.len(), 1);
        assert_eq!(pal_list[0].name, "PalTamer");
        assert_eq!(pal_list[0].steam_id, "76561198000000099");
    }

    #[test]
    fn parses_and_updates_palworld_option_settings() {
        let raw = "[/Script/Pal.PalGameWorldSettings]\nOptionSettings=(ServerName=\"Old\",ServerPassword=\"\",ServerPlayerMaxNum=16)\n";
        let mut updates = BTreeMap::new();
        updates.insert("ServerPassword".into(), "secret42".into());
        updates.insert("ServerPlayerMaxNum".into(), "32".into());
        let out = update_palworld_options(raw, &updates);
        assert!(out.contains("ServerPassword=\"secret42\""));
        assert!(out.contains("ServerPlayerMaxNum=32"));
    }

    #[test]
    fn hides_mod_managed_keys_and_syncs_rcon_to_pz_ini() {
        let tmp = tempfile::TempDir::new().unwrap();
        let ini_dir = tmp.path().join("Zomboid").join("Server");
        std::fs::create_dir_all(&ini_dir).unwrap();
        let ini = ini_dir.join("pzserver.ini");
        std::fs::write(
            &ini,
            "PublicName=Test\nMods=ZombieBuddy;Viewpoint\nWorkshopItems=3619862853;3809306528\nRCONPort=27015\nRCONPassword=oldpass\n",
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
            workshop_ids: vec![],
            docker_image: String::new(),
            data_mount: "/data".into(),
            start_command: String::new(),
            stop_signal: "SIGINT".into(),
            stop_command: "quit".into(),
            ports: vec![],
            env: BTreeMap::new(),
            memory_mb: 8192,
            cpu_limit: 0.0,
            rcon_port: 27016,
            rcon_password: "newpass".into(),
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

        let cfg = read_game_config(&srv, tmp.path());
        assert!(!cfg.all_values.contains_key("Mods"));
        assert!(!cfg.all_values.contains_key("WorkshopItems"));
        assert_eq!(cfg.all_values.get("PublicName").map(String::as_str), Some("Test"));

        sync_rcon_to_game_config(&srv, tmp.path(), true, true);
        let updated = std::fs::read_to_string(&ini).unwrap();
        assert!(updated.contains("RCONPort=27016\n"));
        assert!(updated.contains("RCONPassword=newpass\n"));
        assert!(updated.contains("Mods=ZombieBuddy;Viewpoint\n"));
    }

    #[test]
    fn parses_ini_comments_and_humanizes_param_titles() {
        let raw = "\
# PVP is logged to admin chat\n\
PVPLogToolChat=true\n\
\n\
# Minimum tile distance over which VOIP sounds can be heard.\n\
# Min: 0.00 Max: 100000.00\n\
VoiceMinDistance=10.0\n\
\n\
server_browser_announced_ip=\n";
        let (vals, meta) = parse_flat_ini_with_comments(raw);
        assert_eq!(vals.get("PVPLogToolChat").map(String::as_str), Some("true"));
        assert_eq!(meta["PVPLogToolChat"].title, "Log PVP to Admin Chat");
        assert_eq!(meta["PVPLogToolChat"].description, "PVP is logged to admin chat");
        assert_eq!(meta["VoiceMinDistance"].title, "Voice Min Distance");
        assert!(meta["VoiceMinDistance"].description.contains("Min: 0.00"));
        assert_eq!(meta["server_browser_announced_ip"].title, "Server Browser Announced IP");
        assert_eq!(humanize_param_key("SafehouseDaySurvivedToClaim"), "Safehouse Day Survived To Claim");
        assert_eq!(humanize_param_key("UDPPort"), "UDP Port");
    }
}
