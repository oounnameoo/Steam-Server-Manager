use crate::error::ApiError;
use crate::templates::{PortMapping, builtin_templates, default_logo_url_for};
use axum::{Json, extract::Query, response::IntoResponse};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize)]
pub struct SteamLookupResponse {
    pub query_app_id: String,
    /// `"curated"` (built-in dedicated server database) or `"steam_live"` (live SteamCMD PICS API)
    pub source: String,
    pub matched_client_app_id: bool,
    pub name: String,
    pub game_name: String,
    pub summary: String,
    pub template_id: String,
    pub steam_app_id: String,
    pub workshop_app_id: String,
    pub logo_url: String,
    pub docker_image: String,
    pub data_mount: String,
    pub start_command: String,
    pub stop_signal: String,
    pub stop_command: String,
    pub default_memory_mb: i64,
    pub default_rcon_port: u16,
    pub ports: Vec<PortMapping>,
    pub default_env: BTreeMap<String, String>,
    pub branches: Vec<String>,
    pub os_list: Vec<String>,
    pub windows_only: bool,
    pub warning: Option<String>,
}

struct CuratedSteamProfile {
    server_app_id: &'static str,
    client_app_id: &'static str,
    workshop_app_id: &'static str,
    game_name: &'static str,
    summary: &'static str,
    docker_image: &'static str,
    start_command: &'static str,
    stop_signal: &'static str,
    stop_command: &'static str,
    memory_mb: i64,
    rcon_port: u16,
    ports: &'static [(u16, &'static str, &'static str)],
    env: &'static [(&'static str, &'static str)],
    windows_only: bool,
    warning: Option<&'static str>,
}

const CURATED_CATALOG: &[CuratedSteamProfile] = &[
    CuratedSteamProfile {
        server_app_id: "294420",
        client_app_id: "251570",
        workshop_app_id: "",
        game_name: "7 Days to Die",
        summary: "Voxel survival horde dedicated server with XML config and telnet/web management.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "bash /data/startserver.sh -configfile=/data/serverconfig.xml",
        stop_signal: "SIGTERM",
        stop_command: "",
        memory_mb: 8192,
        rcon_port: 0,
        ports: &[
            (26900, "tcp", "Game TCP"),
            (26900, "udp", "Game UDP"),
            (26901, "udp", "Steam Query UDP"),
            (26902, "udp", "Extra UDP"),
            (8081, "tcp", "Telnet Admin"),
        ],
        env: &[],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "258550",
        client_app_id: "252490",
        workshop_app_id: "",
        game_name: "Rust",
        summary: "Dedicated Rust survival server with WebRCON and procedural world generation.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "export LD_LIBRARY_PATH=\"/data/RustDedicated_Data/Plugins/x86_64:${LD_LIBRARY_PATH:-}\" && exec /data/RustDedicated -batchmode +server.port 28015 +server.hostname \"${SERVER_NAME:-SSM Rust Server}\" +server.identity \"${SERVER_IDENTITY:-ssm}\" +server.maxplayers \"${MAX_PLAYERS:-50}\" +server.worldsize \"${WORLD_SIZE:-3000}\" +rcon.port 28016 +rcon.password \"${RCON_PASSWORD:-changeme}\" +rcon.web 1 -logfile /dev/stdout",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 8192,
        rcon_port: 28016,
        ports: &[
            (28015, "udp", "Game UDP"),
            (28016, "tcp", "RCON TCP"),
            (28082, "tcp", "Rust+ App"),
        ],
        env: &[
            ("SERVER_NAME", "SSM Rust Server"),
            ("SERVER_IDENTITY", "ssm"),
            ("MAX_PLAYERS", "50"),
            ("WORLD_SIZE", "3000"),
            ("RCON_PASSWORD", "changeme"),
        ],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "1690800",
        client_app_id: "526870",
        workshop_app_id: "",
        game_name: "Satisfactory",
        summary: "Co-op factory-building dedicated server with HTTPS API and UDP gameplay on port 7777.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "exec /data/FactoryServer.sh -log -unattended",
        stop_signal: "SIGTERM",
        stop_command: "",
        memory_mb: 8192,
        rcon_port: 0,
        ports: &[
            (7777, "udp", "Game UDP"),
            (7777, "tcp", "Server API TCP"),
        ],
        env: &[],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "730",
        client_app_id: "730",
        workshop_app_id: "730",
        game_name: "Counter-Strike 2",
        summary: "Counter-Strike 2 dedicated server with Source RCON and Steam Workshop maps.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "exec /data/game/bin/linuxsteamrt64/cs2 -dedicated +map \"${START_MAP:-de_dust2}\" +maxplayers \"${MAX_PLAYERS:-16}\" +sv_setsteamaccount \"${GSLT_TOKEN:-}\" +rcon_password \"${RCON_PASSWORD:-changeme}\"",
        stop_signal: "SIGINT",
        stop_command: "quit",
        memory_mb: 4096,
        rcon_port: 27015,
        ports: &[
            (27015, "udp", "Game UDP"),
            (27015, "tcp", "RCON TCP"),
            (27020, "udp", "SourceTV UDP"),
        ],
        env: &[
            ("START_MAP", "de_dust2"),
            ("MAX_PLAYERS", "16"),
            ("GSLT_TOKEN", ""),
            ("RCON_PASSWORD", "changeme"),
        ],
        windows_only: false,
        warning: Some("Set GSLT_TOKEN in environment variables for public Steam server listing."),
    },
    CuratedSteamProfile {
        server_app_id: "4020",
        client_app_id: "4000",
        workshop_app_id: "4000",
        game_name: "Garry's Mod",
        summary: "Sandbox dedicated server with Steam Workshop collection support and Source RCON.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "exec /data/srcds_run -game garrysmod -norestart -port 27015 +gamemode \"${GAMEMODE:-sandbox}\" +map \"${START_MAP:-gm_flatgrass}\" +maxplayers \"${MAX_PLAYERS:-16}\" +rcon_password \"${RCON_PASSWORD:-changeme}\"",
        stop_signal: "SIGINT",
        stop_command: "quit",
        memory_mb: 4096,
        rcon_port: 27015,
        ports: &[
            (27015, "udp", "Game UDP"),
            (27015, "tcp", "RCON TCP"),
        ],
        env: &[
            ("GAMEMODE", "sandbox"),
            ("START_MAP", "gm_flatgrass"),
            ("MAX_PLAYERS", "16"),
            ("RCON_PASSWORD", "changeme"),
        ],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "222860",
        client_app_id: "550",
        workshop_app_id: "550",
        game_name: "Left 4 Dead 2",
        summary: "Co-op zombie shooter dedicated server with Source RCON.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "exec /data/srcds_run -game left4dead2 -norestart -port 27015 +map \"${START_MAP:-c1m1_hotel}\" +rcon_password \"${RCON_PASSWORD:-changeme}\"",
        stop_signal: "SIGINT",
        stop_command: "quit",
        memory_mb: 2048,
        rcon_port: 27015,
        ports: &[
            (27015, "udp", "Game UDP"),
            (27015, "tcp", "RCON TCP"),
        ],
        env: &[
            ("START_MAP", "c1m1_hotel"),
            ("RCON_PASSWORD", "changeme"),
        ],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "232250",
        client_app_id: "440",
        workshop_app_id: "440",
        game_name: "Team Fortress 2",
        summary: "Team Fortress 2 dedicated server with Source RCON.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "exec /data/srcds_run -game tf -norestart -port 27015 +map \"${START_MAP:-cp_dustbowl}\" +maxplayers \"${MAX_PLAYERS:-24}\" +rcon_password \"${RCON_PASSWORD:-changeme}\"",
        stop_signal: "SIGINT",
        stop_command: "quit",
        memory_mb: 2048,
        rcon_port: 27015,
        ports: &[
            (27015, "udp", "Game UDP"),
            (27015, "tcp", "RCON TCP"),
        ],
        env: &[
            ("START_MAP", "cp_dustbowl"),
            ("MAX_PLAYERS", "24"),
            ("RCON_PASSWORD", "changeme"),
        ],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "223350",
        client_app_id: "221100",
        workshop_app_id: "221100",
        game_name: "DayZ",
        summary: "DayZ Linux dedicated server with Steam Workshop mod support.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "exec /data/DayZServer -config=/data/serverDZ.cfg -port=2302 -profiles=/data/profiles -dologs -adminlog -netlog",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 8192,
        rcon_port: 0,
        ports: &[
            (2302, "udp", "Game UDP"),
            (2305, "udp", "Steam Query UDP"),
            (27016, "udp", "Steam Port UDP"),
        ],
        env: &[],
        windows_only: false,
        warning: Some("DayZ server downloads via SteamCMD require a Steam account that owns DayZ (anonymous login is blocked by Steam)."),
    },
    CuratedSteamProfile {
        server_app_id: "1963720",
        client_app_id: "1621690",
        workshop_app_id: "",
        game_name: "Core Keeper",
        summary: "Underground sandbox co-op dedicated server with Game ID join support.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "bash /data/_launch.sh -world \"${WORLD_INDEX:-0}\" -worldname \"${WORLD_NAME:-CoreKeeperWorld}\" -maxplayers \"${MAX_PLAYERS:-8}\"",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 4096,
        rcon_port: 0,
        ports: &[(27015, "udp", "Game UDP")],
        env: &[
            ("WORLD_INDEX", "0"),
            ("WORLD_NAME", "CoreKeeperWorld"),
            ("MAX_PLAYERS", "8"),
        ],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "1110390",
        client_app_id: "304930",
        workshop_app_id: "304930",
        game_name: "Unturned",
        summary: "Unturned Linux dedicated server with Steam Workshop mods.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "bash /data/ServerHelper.sh +InternetServer/\"${SERVER_ID:-SSM}\"",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 4096,
        rcon_port: 0,
        ports: &[
            (27015, "udp", "Game UDP"),
            (27016, "udp", "Steam Query UDP"),
        ],
        env: &[("SERVER_ID", "SSM")],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "343050",
        client_app_id: "322330",
        workshop_app_id: "322330",
        game_name: "Don't Starve Together",
        summary: "Co-op wilderness survival dedicated server with Steam Workshop mods.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "cd /data/bin64 && exec ./dontstarve_dedicated_server_nullrenderer_x64 -persistent_storage_root /data/save -conf_dir DoNotStarveTogether -cluster \"${CLUSTER_NAME:-Cluster_1}\" -shard \"${SHARD_NAME:-Master}\"",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 2048,
        rcon_port: 0,
        ports: &[
            (10999, "udp", "Master Shard UDP"),
            (11000, "udp", "Caves Shard UDP"),
        ],
        env: &[
            ("CLUSTER_NAME", "Cluster_1"),
            ("SHARD_NAME", "Master"),
        ],
        windows_only: false,
        warning: Some("Place your Klei cluster_token.txt inside /data/save/DoNotStarveTogether/Cluster_1/ via the Files tab before starting."),
    },
    CuratedSteamProfile {
        server_app_id: "1281930",
        client_app_id: "105600",
        workshop_app_id: "105600",
        game_name: "tModLoader (Terraria)",
        summary: "Modded Terraria dedicated server with Steam Workshop support.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "bash /data/start-tModLoaderServer.sh -nosteam -port 7777 -maxplayers \"${MAX_PLAYERS:-8}\" -pass \"${SERVER_PASSWORD:-}\" -autocreate \"${WORLD_SIZE:-2}\" -world \"/data/Worlds/${WORLD_NAME:-World}.wld\"",
        stop_signal: "SIGTERM",
        stop_command: "",
        memory_mb: 2048,
        rcon_port: 0,
        ports: &[(7777, "tcp", "Game TCP")],
        env: &[
            ("MAX_PLAYERS", "8"),
            ("WORLD_NAME", "World"),
            ("WORLD_SIZE", "2"),
            ("SERVER_PASSWORD", ""),
        ],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "232130",
        client_app_id: "232090",
        workshop_app_id: "232090",
        game_name: "Killing Floor 2",
        summary: "Co-op wave survival dedicated server with WebAdmin and Workshop maps.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "exec /data/Binaries/Win64/KFGameSteamServer.bin.x86_64 \"${START_MAP:-KF-BurningParis}\"",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 4096,
        rcon_port: 0,
        ports: &[
            (7777, "udp", "Game UDP"),
            (27015, "udp", "Steam Query UDP"),
            (20560, "udp", "Steam Port UDP"),
            (8080, "tcp", "WebAdmin TCP"),
        ],
        env: &[("START_MAP", "KF-BurningParis")],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "233780",
        client_app_id: "107410",
        workshop_app_id: "107410",
        game_name: "Arma 3",
        summary: "Tactical military sandbox dedicated server with Steam Workshop mod support.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "exec /data/arma3server_x64 -name=server -config=/data/server.cfg -port=2302",
        stop_signal: "SIGTERM",
        stop_command: "",
        memory_mb: 6144,
        rcon_port: 0,
        ports: &[
            (2302, "udp", "Game UDP"),
            (2303, "udp", "Steam Query UDP"),
            (2304, "udp", "Steam UDP"),
            (2305, "udp", "VON UDP"),
            (2306, "udp", "BattlEye UDP"),
        ],
        env: &[],
        windows_only: false,
        warning: Some("Arma 3 server downloads via SteamCMD require a Steam account (anonymous login is not supported by Bohemia)."),
    },
    CuratedSteamProfile {
        server_app_id: "1169370",
        client_app_id: "1169040",
        workshop_app_id: "1169040",
        game_name: "Necesse",
        summary: "Top-down settlement & survival dedicated server.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "bash /data/StartServer-nogui.sh -world \"${WORLD_NAME:-necesse}\" -slots \"${MAX_PLAYERS:-10}\" -port 14159 -password \"${SERVER_PASSWORD:-}\"",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 2048,
        rcon_port: 0,
        ports: &[(14159, "udp", "Game UDP")],
        env: &[
            ("WORLD_NAME", "necesse"),
            ("MAX_PLAYERS", "10"),
            ("SERVER_PASSWORD", ""),
        ],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "739590",
        client_app_id: "382310",
        workshop_app_id: "",
        game_name: "Eco",
        summary: "Civilization-building ecosystem survival dedicated server.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "exec /data/EcoServer -nogui",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 4096,
        rcon_port: 0,
        ports: &[
            (3000, "udp", "Game UDP"),
            (3001, "tcp", "Web UI TCP"),
        ],
        env: &[],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "3017310",
        client_app_id: "2646460",
        workshop_app_id: "",
        game_name: "Soulmask",
        summary: "Tribal survival sandbox dedicated server with RCON support.",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "bash /data/StartServer.sh -SteamServerName=\"${SERVER_NAME:-SSM Soulmask}\" -MaxPlayers=\"${MAX_PLAYERS:-20}\" -Port=8777 -QueryPort=27015 -EchoPort=18888 -psw=\"${SERVER_PASSWORD:-}\" -adminpsw=\"${ADMIN_PASSWORD:-changeme}\"",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 8192,
        rcon_port: 18888,
        ports: &[
            (8777, "udp", "Game UDP"),
            (27015, "udp", "Steam Query UDP"),
            (18888, "tcp", "RCON TCP"),
        ],
        env: &[
            ("SERVER_NAME", "SSM Soulmask"),
            ("MAX_PLAYERS", "20"),
            ("SERVER_PASSWORD", ""),
            ("ADMIN_PASSWORD", "changeme"),
        ],
        windows_only: false,
        warning: None,
    },
    CuratedSteamProfile {
        server_app_id: "427520",
        client_app_id: "427520",
        workshop_app_id: "",
        game_name: "Factorio",
        summary: "Automated factory-building headless dedicated server with RCON.",
        docker_image: "factoriotools/factorio:stable",
        start_command: "",
        stop_signal: "SIGINT",
        stop_command: "",
        memory_mb: 2048,
        rcon_port: 27015,
        ports: &[
            (34197, "udp", "Game UDP"),
            (27015, "tcp", "RCON TCP"),
        ],
        env: &[],
        windows_only: false,
        warning: Some("Using official headless Docker image factoriotools/factorio:stable (clear Steam AppID to skip SteamCMD if you do not own Factorio on a dedicated Steam account)."),
    },
    // Windows-only Steam dedicated servers (auto-flagged with Wine/Proton guidance)
    CuratedSteamProfile {
        server_app_id: "1829350",
        client_app_id: "1604030",
        workshop_app_id: "",
        game_name: "V Rising",
        summary: "Vampire survival action RPG dedicated server (Windows binary — requires Wine/Proton image).",
        docker_image: "trueosiris/vrising:latest",
        start_command: "",
        stop_signal: "SIGTERM",
        stop_command: "",
        memory_mb: 6144,
        rcon_port: 25575,
        ports: &[
            (9876, "udp", "Game UDP"),
            (9877, "udp", "Query UDP"),
        ],
        env: &[
            ("SERVERNAME", "SSM V Rising"),
            ("WORLDNAME", "world1"),
        ],
        windows_only: true,
        warning: Some("V Rising Dedicated Server (1829350) only publishes Windows binaries. Pre-selected Wine Docker image trueosiris/vrising:latest (clear Steam AppID to let the image manage downloads)."),
    },
    CuratedSteamProfile {
        server_app_id: "2278520",
        client_app_id: "1203620",
        workshop_app_id: "",
        game_name: "Enshrouded",
        summary: "Co-op survival action RPG dedicated server (Windows binary — requires Wine/Proton image).",
        docker_image: "sknnr/enshrouded-dedicated-server:latest",
        start_command: "",
        stop_signal: "SIGTERM",
        stop_command: "",
        memory_mb: 8192,
        rcon_port: 0,
        ports: &[
            (15636, "udp", "Game UDP"),
            (15637, "udp", "Steam Query UDP"),
        ],
        env: &[
            ("SERVER_NAME", "SSM Enshrouded"),
            ("SERVER_SLOTS", "16"),
        ],
        windows_only: true,
        warning: Some("Enshrouded Dedicated Server (2278520) only publishes Windows binaries. Pre-selected Wine Docker image sknnr/enshrouded-dedicated-server:latest (clear Steam AppID to let the image manage downloads)."),
    },
    CuratedSteamProfile {
        server_app_id: "2430930",
        client_app_id: "2399830",
        workshop_app_id: "",
        game_name: "ARK: Survival Ascended",
        summary: "Unreal Engine 5 ARK dedicated server (Windows binary — requires Proton/Wine image).",
        docker_image: "mschnitzer/asa-linux-server:latest",
        start_command: "",
        stop_signal: "SIGTERM",
        stop_command: "DoExit",
        memory_mb: 16384,
        rcon_port: 27020,
        ports: &[
            (7777, "udp", "Game UDP"),
            (7778, "udp", "Query UDP"),
            (27020, "tcp", "RCON TCP"),
        ],
        env: &[
            ("ASA_START_PARAMS", "TheIsland_WP?listen?SessionName=SSM-ASA?Port=7777?RCONEnabled=True?RCONPort=27020?ServerAdminPassword=changeme"),
        ],
        windows_only: true,
        warning: Some("ARK: Survival Ascended Dedicated Server (2430930) only publishes Windows binaries and requires ~16 GB RAM. Pre-selected Proton image mschnitzer/asa-linux-server:latest."),
    },
    CuratedSteamProfile {
        server_app_id: "443030",
        client_app_id: "440900",
        workshop_app_id: "440900",
        game_name: "Conan Exiles",
        summary: "Open-world barbarian survival dedicated server (Windows binary — requires Wine image).",
        docker_image: "cm2network/steamcmd:latest",
        start_command: "",
        stop_signal: "SIGTERM",
        stop_command: "",
        memory_mb: 8192,
        rcon_port: 25575,
        ports: &[
            (7777, "udp", "Game UDP"),
            (7778, "udp", "Ping UDP"),
            (27015, "udp", "Steam Query UDP"),
            (25575, "tcp", "RCON TCP"),
        ],
        env: &[],
        windows_only: true,
        warning: Some("Conan Exiles Dedicated Server (443030) only publishes Windows binaries. Use a Wine-capable Docker image instead of native Linux SteamCMD."),
    },
    CuratedSteamProfile {
        server_app_id: "2465200",
        client_app_id: "1326470",
        workshop_app_id: "",
        game_name: "Sons of the Forest",
        summary: "Co-op survival horror dedicated server (Windows binary — requires Wine image).",
        docker_image: "jammsen/sons-of-the-forest-dedicated-server:latest",
        start_command: "",
        stop_signal: "SIGTERM",
        stop_command: "",
        memory_mb: 6144,
        rcon_port: 0,
        ports: &[
            (8766, "udp", "Game UDP"),
            (27016, "udp", "Steam Query UDP"),
            (9700, "udp", "Blob Sync UDP"),
        ],
        env: &[],
        windows_only: true,
        warning: Some("Sons of the Forest Dedicated Server (2465200) only publishes Windows binaries. Pre-selected Wine Docker image jammsen/sons-of-the-forest-dedicated-server:latest."),
    },
    CuratedSteamProfile {
        server_app_id: "2857200",
        client_app_id: "427410",
        workshop_app_id: "",
        game_name: "Abiotic Factor",
        summary: "Co-op sci-fi survival crafting dedicated server (Windows binary — requires Wine image).",
        docker_image: "pleut/abiotic-factor-linux-docker:latest",
        start_command: "",
        stop_signal: "SIGTERM",
        stop_command: "",
        memory_mb: 6144,
        rcon_port: 0,
        ports: &[
            (7777, "udp", "Game UDP"),
            (27015, "udp", "Steam Query UDP"),
        ],
        env: &[
            ("ServerPassword", ""),
            ("MaxServerPlayers", "6"),
        ],
        windows_only: true,
        warning: Some("Abiotic Factor Dedicated Server (2857200) only publishes Windows binaries. Pre-selected Wine Docker image pleut/abiotic-factor-linux-docker:latest."),
    },
];

/// Extracts a numeric Steam AppID from raw digits or a Steam Store / SteamDB URL.
pub fn extract_steam_app_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) && trimmed.len() <= 12 {
        return Some(trimmed.to_string());
    }
    // Support URLs like https://store.steampowered.com/app/251570/... or https://steamdb.info/app/294420/
    if let Some(idx) = trimmed.find("/app/") {
        let rest = &trimmed[idx + 5..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && digits.len() <= 12 {
            return Some(digits);
        }
    }
    // Fallback: grab first numeric token with at least 2 digits
    for tok in trimmed.split(|c: char| !c.is_ascii_digit()) {
        if tok.len() >= 2 && tok.len() <= 12 {
            return Some(tok.to_string());
        }
    }
    None
}

/// Checks built-in structured templates and curated dedicated server catalog first.
pub fn lookup_curated(app_id: &str) -> Option<SteamLookupResponse> {
    // 1. Check built-in structured templates (so PZ, ARK SE, Palworld, Valheim keep full Server Config & Players support!)
    let template_client_map = [
        ("project_zomboid", "108600"),
        ("ark_se", "346110"),
        ("palworld", "1623730"),
        ("valheim", "892970"),
    ];
    for tpl in builtin_templates() {
        if tpl.steam_app_id.is_empty() {
            continue;
        }
        let client_id = template_client_map
            .iter()
            .find(|(tid, _)| *tid == tpl.id)
            .map(|(_, cid)| *cid)
            .unwrap_or("");
        let matched_server = tpl.steam_app_id == app_id;
        let matched_client = !client_id.is_empty() && client_id == app_id;
        if matched_server || matched_client {
            return Some(SteamLookupResponse {
                query_app_id: app_id.to_string(),
                source: "curated".into(),
                matched_client_app_id: matched_client && !matched_server,
                name: format!("{} Server", tpl.name),
                game_name: tpl.name,
                summary: tpl.summary,
                template_id: tpl.id,
                steam_app_id: tpl.steam_app_id,
                workshop_app_id: tpl.workshop_app_id,
                logo_url: tpl.logo_url,
                docker_image: tpl.docker_image,
                data_mount: tpl.data_mount,
                start_command: tpl.start_command,
                stop_signal: tpl.stop_signal,
                stop_command: tpl.stop_command,
                default_memory_mb: tpl.default_memory_mb,
                default_rcon_port: tpl.default_rcon_port,
                ports: tpl.ports,
                default_env: tpl.default_env,
                branches: Vec::new(),
                os_list: vec!["linux".into()],
                windows_only: false,
                warning: None,
            });
        }
    }

    // 2. Check curated catalog of 24+ popular Steam dedicated servers
    for entry in CURATED_CATALOG {
        let matched_server = entry.server_app_id == app_id;
        let matched_client = entry.client_app_id == app_id;
        if matched_server || matched_client {
            let ports = entry
                .ports
                .iter()
                .map(|(p, proto, label)| PortMapping {
                    host_port: *p,
                    container_port: *p,
                    protocol: (*proto).to_string(),
                    label: (*label).to_string(),
                })
                .collect();
            let default_env = entry
                .env
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect();
            let logo_app = if !entry.client_app_id.is_empty() {
                entry.client_app_id
            } else {
                entry.server_app_id
            };
            return Some(SteamLookupResponse {
                query_app_id: app_id.to_string(),
                source: "curated".into(),
                matched_client_app_id: matched_client && !matched_server,
                name: format!("{} Server", entry.game_name),
                game_name: entry.game_name.to_string(),
                summary: entry.summary.to_string(),
                template_id: "custom_steam".into(),
                steam_app_id: entry.server_app_id.to_string(),
                workshop_app_id: entry.workshop_app_id.to_string(),
                logo_url: default_logo_url_for("custom_steam", logo_app, entry.server_app_id),
                docker_image: entry.docker_image.to_string(),
                data_mount: "/data".into(),
                start_command: entry.start_command.to_string(),
                stop_signal: entry.stop_signal.to_string(),
                stop_command: entry.stop_command.to_string(),
                default_memory_mb: entry.memory_mb,
                default_rcon_port: entry.rcon_port,
                ports,
                default_env,
                branches: Vec::new(),
                os_list: if entry.windows_only {
                    vec!["windows".into()]
                } else {
                    vec!["linux".into()]
                },
                windows_only: entry.windows_only,
                warning: entry.warning.map(ToString::to_string),
            });
        }
    }

    None
}

#[derive(Debug, Default)]
pub struct ParsedSteamPics {
    pub name: String,
    pub app_type: String,
    pub parent_app_id: String,
    pub os_list: Vec<String>,
    pub linux_start_command: String,
    pub branches: Vec<String>,
}

/// Parses a JSON payload from `https://api.steamcmd.net/v1/info/{appid}`.
pub fn parse_steamcmd_pics(app_id: &str, val: &Value) -> Option<ParsedSteamPics> {
    let app = val.get("data")?.get(app_id)?;
    let common = app.get("common")?;
    let name = common
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return None;
    }
    let app_type = common
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let parent_app_id = common
        .get("parent")
        .and_then(|v| v.as_str().map(ToString::to_string).or_else(|| v.as_u64().map(|n| n.to_string())))
        .unwrap_or_default();
    let os_list: Vec<String> = common
        .get("oslist")
        .and_then(Value::as_str)
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut linux_start_command = String::new();
    if let Some(launch_map) = app.get("config").and_then(|c| c.get("launch")).and_then(Value::as_object) {
        let mut keys: Vec<&String> = launch_map.keys().collect();
        keys.sort();
        for k in keys {
            let entry = &launch_map[k];
            let entry_os = entry
                .get("config")
                .and_then(|c| c.get("oslist"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let exe = entry
                .get("executable")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if exe.is_empty() || exe.to_ascii_lowercase().ends_with(".txt") {
                continue;
            }
            if entry_os.contains("linux")
                || (entry_os.is_empty() && (exe.ends_with(".sh") || !exe.to_ascii_lowercase().ends_with(".exe")))
            {
                let args = entry
                    .get("arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let clean_exe = exe.replace('\\', "/").trim_start_matches("./").to_string();
                linux_start_command = if args.is_empty() {
                    format!("/data/{clean_exe}")
                } else {
                    format!("/data/{clean_exe} {args}")
                };
                break;
            }
        }
    }

    let mut branches: Vec<String> = app
        .get("depots")
        .and_then(|d| d.get("branches"))
        .and_then(Value::as_object)
        .map(|m| {
            m.keys()
                .filter(|b| !b.eq_ignore_ascii_case("local"))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    branches.sort();
    // Put "public" first if present
    if let Some(pos) = branches.iter().position(|b| b == "public") {
        let pub_b = branches.remove(pos);
        branches.insert(0, pub_b);
    }
    branches.truncate(12);

    Some(ParsedSteamPics {
        name,
        app_type,
        parent_app_id,
        os_list,
        linux_start_command,
        branches,
    })
}

async fn fetch_steamcmd_pics(app_id: &str, timeout_secs: u64) -> Option<ParsedSteamPics> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .user_agent("Steam-Server-Manager/0.1")
        .build()
        .ok()?;
    let url = format!("https://api.steamcmd.net/v1/info/{}", urlencoding::encode(app_id));
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    parse_steamcmd_pics(app_id, &val)
}

async fn fetch_steam_store_summary(app_id: &str) -> Option<(String, String, String)> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .user_agent("Steam-Server-Manager/0.1")
        .build()
        .ok()?;
    let url = format!(
        "https://store.steampowered.com/api/appdetails?appids={}",
        urlencoding::encode(app_id)
    );
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    let entry = val.get(app_id)?;
    if entry.get("success").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let data = entry.get("data")?;
    let name = data.get("name").and_then(Value::as_str)?.trim().to_string();
    let summary = data
        .get("short_description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let header_image = data
        .get("header_image")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    Some((name, summary, header_image))
}

/// Returns the client game Steam Store header URL for any curated dedicated server AppID.
pub fn curated_logo_url_for(steam_app_id: &str) -> Option<String> {
    let trimmed = steam_app_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    for entry in CURATED_CATALOG {
        if entry.server_app_id == trimmed || entry.client_app_id == trimmed {
            let art_app = if !entry.client_app_id.is_empty() {
                entry.client_app_id
            } else {
                entry.server_app_id
            };
            return Some(format!(
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{art_app}/header.jpg"
            ));
        }
    }
    None
}

#[derive(Deserialize)]
pub struct SteamLookupQuery {
    #[serde(default)]
    pub input: String,
}

pub async fn handle_steam_lookup(
    Query(q): Query<SteamLookupQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(app_id) = extract_steam_app_id(&q.input) else {
        return Err(ApiError::bad_request(
            "enter a valid numeric Steam AppID or Steam Store URL",
        ));
    };

    // 1. Curated database match (instant, complete ports + start command + RAM + RCON)
    if let Some(mut curated) = lookup_curated(&app_id) {
        // Opportunistically enrich live Steam branches with a fast 3s timeout
        if let Some(pics) = fetch_steamcmd_pics(&curated.steam_app_id, 3).await
            && !pics.branches.is_empty()
        {
            curated.branches = pics.branches;
        }
        return Ok(Json(curated));
    }

    // 2. Live SteamCMD PICS database lookup (works for any AppID on Steam!)
    if let Some(pics) = fetch_steamcmd_pics(&app_id, 8).await {
        let windows_only = pics.os_list.iter().any(|o| o == "windows")
            && !pics.os_list.iter().any(|o| o == "linux");
        let logo_app = if !pics.parent_app_id.is_empty() {
            pics.parent_app_id.as_str()
        } else {
            app_id.as_str()
        };
        let clean_game_name = pics
            .name
            .replace(" Dedicated Server", "")
            .replace(" Server", "")
            .trim()
            .to_string();
        let display_game = if clean_game_name.is_empty() {
            pics.name.clone()
        } else {
            clean_game_name
        };

        let mut warnings = Vec::new();
        if windows_only {
            warnings.push(
                "Steam lists this AppID as Windows-only (no native Linux depot). Use a Wine/Proton Docker image or community game server image.",
            );
        }
        if pics.app_type.eq_ignore_ascii_case("game") {
            warnings.push(
                "This appears to be a client Game AppID rather than a Dedicated Server Tool AppID. Check SteamDB if the game uses a separate Dedicated Server AppID.",
            );
        }
        if pics.linux_start_command.is_empty() && !windows_only {
            warnings.push(
                "Steam metadata did not include a Linux launch command — review the Start Command and Ports after installing game files.",
            );
        }

        let summary = format!(
            "Resolved live from Steam PICS database ({}). Review ports and start command before launching.",
            if pics.app_type.is_empty() { "Steam App" } else { &pics.app_type }
        );

        return Ok(Json(SteamLookupResponse {
            query_app_id: app_id.clone(),
            source: "steam_live".into(),
            matched_client_app_id: false,
            name: if pics.name.to_ascii_lowercase().contains("server") {
                pics.name.clone()
            } else {
                format!("{} Server", pics.name)
            },
            game_name: display_game,
            summary,
            template_id: "custom_steam".into(),
            steam_app_id: app_id.clone(),
            workshop_app_id: pics.parent_app_id.clone(),
            logo_url: default_logo_url_for("custom_steam", logo_app, &app_id),
            docker_image: "cm2network/steamcmd:latest".into(),
            data_mount: "/data".into(),
            start_command: pics.linux_start_command,
            stop_signal: "SIGTERM".into(),
            stop_command: String::new(),
            default_memory_mb: 4096,
            default_rcon_port: 0,
            ports: vec![PortMapping {
                host_port: 27015,
                container_port: 27015,
                protocol: "udp".into(),
                label: "Game Port".into(),
            }],
            default_env: BTreeMap::new(),
            branches: pics.branches,
            os_list: pics.os_list,
            windows_only,
            warning: if warnings.is_empty() {
                None
            } else {
                Some(warnings.join(" "))
            },
        }));
    }

    // 3. Fallback to Steam Store API (useful for client game AppIDs not cached on steamcmd.net)
    if let Some((name, desc, header_img)) = fetch_steam_store_summary(&app_id).await {
        return Ok(Json(SteamLookupResponse {
            query_app_id: app_id.clone(),
            source: "steam_live".into(),
            matched_client_app_id: false,
            name: format!("{name} Server"),
            game_name: name,
            summary: if desc.is_empty() {
                "Resolved from Steam Store API. Verify Dedicated Server AppID, ports, and start command.".into()
            } else {
                desc
            },
            template_id: "custom_steam".into(),
            steam_app_id: app_id.clone(),
            workshop_app_id: app_id.clone(),
            logo_url: if header_img.is_empty() {
                default_logo_url_for("custom_steam", &app_id, &app_id)
            } else {
                header_img
            },
            docker_image: "cm2network/steamcmd:latest".into(),
            data_mount: "/data".into(),
            start_command: String::new(),
            stop_signal: "SIGTERM".into(),
            stop_command: String::new(),
            default_memory_mb: 4096,
            default_rcon_port: 0,
            ports: vec![PortMapping {
                host_port: 27015,
                container_port: 27015,
                protocol: "udp".into(),
                label: "Game Port".into(),
            }],
            default_env: BTreeMap::new(),
            branches: Vec::new(),
            os_list: Vec::new(),
            windows_only: false,
            warning: Some(
                "Resolved from the Steam Store (client game). Verify whether this game uses a separate Dedicated Server AppID and configure its ports and start command.".into(),
            ),
        }));
    }

    Err(ApiError::not_found(format!(
        "Steam AppID {app_id} was not found in the server catalog or Steam database"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_steam_app_ids_from_digits_and_urls() {
        assert_eq!(extract_steam_app_id("294420").as_deref(), Some("294420"));
        assert_eq!(
            extract_steam_app_id("https://store.steampowered.com/app/251570/7_Days_to_Die/")
                .as_deref(),
            Some("251570")
        );
        assert_eq!(
            extract_steam_app_id("https://steamdb.info/app/1690800/depots/").as_deref(),
            Some("1690800")
        );
        assert_eq!(extract_steam_app_id("not-an-id"), None);
    }

    #[test]
    fn resolves_curated_configs_by_server_or_client_appid() {
        // Dedicated server AppID
        let s = lookup_curated("294420").expect("7DTD server");
        assert_eq!(s.source, "curated");
        assert_eq!(s.steam_app_id, "294420");
        assert!(!s.matched_client_app_id);
        assert!(s.logo_url.contains("/251570/header.jpg"));
        assert!(!s.ports.is_empty());

        // Client game AppID maps automatically to dedicated server AppID!
        let c = lookup_curated("251570").expect("7DTD client");
        assert_eq!(c.steam_app_id, "294420");
        assert!(c.matched_client_app_id);

        // Built-in structured template match (Project Zomboid client AppID 108600)
        let pz = lookup_curated("108600").expect("PZ client");
        assert_eq!(pz.template_id, "project_zomboid");
        assert_eq!(pz.steam_app_id, "380870");
        assert!(pz.matched_client_app_id);

        // Windows-only dedicated server flags warning
        let vr = lookup_curated("1829350").expect("V Rising");
        assert!(vr.windows_only);
        assert!(vr.warning.is_some());
    }

    #[test]
    fn parses_live_steamcmd_pics_payload() {
        let sample = serde_json::json!({
            "data": {
                "1690800": {
                    "common": {
                        "name": "Satisfactory Dedicated Server",
                        "type": "Tool",
                        "parent": "526870",
                        "oslist": "windows,linux"
                    },
                    "config": {
                        "launch": {
                            "0": {
                                "config": { "oslist": "windows" },
                                "executable": "FactoryServer.exe",
                                "arguments": "-log"
                            },
                            "1": {
                                "config": { "oslist": "linux" },
                                "executable": "FactoryServer.sh",
                                "arguments": "-unattended"
                            }
                        }
                    },
                    "depots": {
                        "branches": {
                            "experimental": {},
                            "public": {}
                        }
                    }
                }
            }
        });
        let parsed = parse_steamcmd_pics("1690800", &sample).expect("parsed");
        assert_eq!(parsed.name, "Satisfactory Dedicated Server");
        assert_eq!(parsed.parent_app_id, "526870");
        assert_eq!(parsed.linux_start_command, "/data/FactoryServer.sh -unattended");
        assert_eq!(parsed.branches, vec!["public", "experimental"]);
    }
}
