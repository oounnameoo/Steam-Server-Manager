use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortMapping {
    pub host_port: u16,
    pub container_port: u16,
    /// `"tcp"` or `"udp"`
    pub protocol: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameTemplate {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub category: String,
    pub steam_app_id: String,
    pub workshop_app_id: String,
    pub docker_image: String,
    pub data_mount: String,
    pub start_command: String,
    pub stop_signal: String,
    pub stop_command: String,
    pub default_memory_mb: i64,
    pub default_rcon_port: u16,
    pub ports: Vec<PortMapping>,
    pub default_env: BTreeMap<String, String>,
    pub disk_hint_gb: u32,
    pub logo_url: String,
}

pub fn builtin_templates() -> Vec<GameTemplate> {
    vec![
        GameTemplate {
            id: "project_zomboid".into(),
            name: "Project Zomboid".into(),
            summary: "Dedicated survival server with Steam Workshop mod support and Source RCON.".into(),
            category: "Survival".into(),
            steam_app_id: "380870".into(),
            workshop_app_id: "108600".into(),
            docker_image: "cm2network/steamcmd:latest".into(),
            data_mount: "/data".into(),
            start_command: "bash /data/start-server.sh -servername \"${SERVER_NAME:-pzserver}\" -cachedir=/data/Zomboid -adminpassword \"${ADMIN_PASSWORD:-changeme}\"".into(),
            stop_signal: "SIGTERM".into(),
            stop_command: "quit".into(),
            default_memory_mb: 8192,
            default_rcon_port: 27015,
            ports: vec![
                PortMapping {
                    host_port: 16261,
                    container_port: 16261,
                    protocol: "udp".into(),
                    label: "Game UDP".into(),
                },
                PortMapping {
                    host_port: 16262,
                    container_port: 16262,
                    protocol: "udp".into(),
                    label: "Direct Connection UDP".into(),
                },
                PortMapping {
                    host_port: 27015,
                    container_port: 27015,
                    protocol: "tcp".into(),
                    label: "RCON TCP".into(),
                },
            ],
            default_env: BTreeMap::from([
                ("SERVER_NAME".into(), "pzserver".into()),
                ("ADMIN_PASSWORD".into(), "changeme".into()),
            ]),
            disk_hint_gb: 6,
            logo_url: "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/108600/header.jpg".into(),
        },
        GameTemplate {
            id: "ark_se".into(),
            name: "ARK: Survival Evolved".into(),
            summary: "Full ARK dedicated server supporting custom maps, clusters, Workshop mods, and RCON.".into(),
            category: "Survival".into(),
            steam_app_id: "376030".into(),
            workshop_app_id: "346110".into(),
            docker_image: "cm2network/steamcmd:latest".into(),
            data_mount: "/data".into(),
            start_command: "/data/ShooterGame/Binaries/Linux/ShooterGameServer \"${ARK_MAP:-TheIsland}?listen?SessionName=${SESSION_NAME:-SSM Ark Server}?Port=7777?QueryPort=27015?RCONEnabled=True?RCONPort=27020?ServerAdminPassword=${ADMIN_PASSWORD:-changeme}?MaxPlayers=${MAX_PLAYERS:-20}\" -server -log".into(),
            stop_signal: "SIGTERM".into(),
            stop_command: "DoExit".into(),
            default_memory_mb: 12288,
            default_rcon_port: 27020,
            ports: vec![
                PortMapping {
                    host_port: 7777,
                    container_port: 7777,
                    protocol: "udp".into(),
                    label: "Game UDP".into(),
                },
                PortMapping {
                    host_port: 7778,
                    container_port: 7778,
                    protocol: "udp".into(),
                    label: "Raw Socket UDP".into(),
                },
                PortMapping {
                    host_port: 27015,
                    container_port: 27015,
                    protocol: "udp".into(),
                    label: "Steam Query UDP".into(),
                },
                PortMapping {
                    host_port: 27020,
                    container_port: 27020,
                    protocol: "tcp".into(),
                    label: "RCON TCP".into(),
                },
            ],
            default_env: BTreeMap::from([
                ("ARK_MAP".into(), "TheIsland".into()),
                ("SESSION_NAME".into(), "SSM Ark Server".into()),
                ("ADMIN_PASSWORD".into(), "changeme".into()),
                ("MAX_PLAYERS".into(), "20".into()),
            ]),
            disk_hint_gb: 28,
            logo_url: "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/346110/header.jpg".into(),
        },
        GameTemplate {
            id: "palworld".into(),
            name: "Palworld".into(),
            summary: "Dedicated Palworld server with multi-threaded tick options and RCON administration.".into(),
            category: "Survival".into(),
            steam_app_id: "2394010".into(),
            workshop_app_id: String::new(),
            docker_image: "cm2network/steamcmd:latest".into(),
            data_mount: "/data".into(),
            start_command: "/data/PalServer.sh -port=8211 -players=\"${MAX_PLAYERS:-16}\" -useperfthreads -NoAsyncLoadingThread -UseMultithreadForDS".into(),
            stop_signal: "SIGINT".into(),
            stop_command: "Shutdown 5".into(),
            default_memory_mb: 12288,
            default_rcon_port: 25575,
            ports: vec![
                PortMapping {
                    host_port: 8211,
                    container_port: 8211,
                    protocol: "udp".into(),
                    label: "Game UDP".into(),
                },
                PortMapping {
                    host_port: 27015,
                    container_port: 27015,
                    protocol: "udp".into(),
                    label: "Steam Query UDP".into(),
                },
                PortMapping {
                    host_port: 25575,
                    container_port: 25575,
                    protocol: "tcp".into(),
                    label: "RCON TCP".into(),
                },
            ],
            default_env: BTreeMap::from([
                ("MAX_PLAYERS".into(), "16".into()),
                ("ADMIN_PASSWORD".into(), "changeme".into()),
            ]),
            disk_hint_gb: 8,
            logo_url: "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1623730/header.jpg".into(),
        },
        GameTemplate {
            id: "valheim".into(),
            name: "Valheim".into(),
            summary: "Lightweight Viking co-op dedicated server with world persistence under /data/saves.".into(),
            category: "Co-op".into(),
            steam_app_id: "896660".into(),
            workshop_app_id: String::new(),
            docker_image: "cm2network/steamcmd:latest".into(),
            data_mount: "/data".into(),
            start_command: "export LD_LIBRARY_PATH=\"/data/linux64:${LD_LIBRARY_PATH:-}\" && export SteamAppId=892970 && exec /data/valheim_server.x86_64 -name \"${SERVER_NAME:-SSM Valheim}\" -port 2456 -world \"${WORLD_NAME:-Dedicated}\" -password \"${SERVER_PASSWORD:-secret123}\" -savedir /data/saves -public \"${PUBLIC:-0}\"".into(),
            stop_signal: "SIGINT".into(),
            stop_command: String::new(),
            default_memory_mb: 4096,
            default_rcon_port: 0,
            ports: vec![
                PortMapping {
                    host_port: 2456,
                    container_port: 2456,
                    protocol: "udp".into(),
                    label: "Game UDP".into(),
                },
                PortMapping {
                    host_port: 2457,
                    container_port: 2457,
                    protocol: "udp".into(),
                    label: "Query UDP".into(),
                },
                PortMapping {
                    host_port: 2458,
                    container_port: 2458,
                    protocol: "udp".into(),
                    label: "Extra UDP".into(),
                },
            ],
            default_env: BTreeMap::from([
                ("SERVER_NAME".into(), "SSM Valheim".into()),
                ("WORLD_NAME".into(), "Dedicated".into()),
                ("SERVER_PASSWORD".into(), "secret123".into()),
                ("PUBLIC".into(), "0".into()),
            ]),
            disk_hint_gb: 3,
            logo_url: "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/892970/header.jpg".into(),
        },
        GameTemplate {
            id: "custom_steam".into(),
            name: "Custom Steam AppID".into(),
            summary: "Install and host any SteamCMD dedicated server by entering its Steam AppID, ports, and launch command.".into(),
            category: "Custom".into(),
            steam_app_id: String::new(),
            workshop_app_id: String::new(),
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
            disk_hint_gb: 5,
            logo_url: String::new(),
        },
        GameTemplate {
            id: "custom_docker".into(),
            name: "Custom Docker Image".into(),
            summary: "Run any game server Docker image (Factorio, Terraria, Satisfactory, Rust, CS2, ARK Ascended, etc.) with full panel control.".into(),
            category: "Custom".into(),
            steam_app_id: String::new(),
            workshop_app_id: String::new(),
            docker_image: String::new(),
            data_mount: "/data".into(),
            start_command: String::new(),
            stop_signal: "SIGTERM".into(),
            stop_command: String::new(),
            default_memory_mb: 4096,
            default_rcon_port: 0,
            ports: Vec::new(),
            default_env: BTreeMap::new(),
            disk_hint_gb: 5,
            logo_url: String::new(),
        },
    ]
}

pub fn find_template(id: &str) -> Option<GameTemplate> {
    builtin_templates().into_iter().find(|t| t.id == id)
}

/// Resolves the default Steam Store artwork URL for a server when no custom logo is uploaded.
pub fn default_logo_url_for(template_id: &str, workshop_app_id: &str, steam_app_id: &str) -> String {
    if let Some(tpl) = find_template(template_id)
        && !tpl.logo_url.is_empty()
    {
        return tpl.logo_url;
    }
    if let Some(url) = crate::steam_catalog::curated_logo_url_for(steam_app_id) {
        return url;
    }
    let app = if !workshop_app_id.trim().is_empty()
        && workshop_app_id.trim().chars().all(|c| c.is_ascii_digit())
    {
        workshop_app_id.trim()
    } else if !steam_app_id.trim().is_empty()
        && steam_app_id.trim().chars().all(|c| c.is_ascii_digit())
    {
        steam_app_id.trim()
    } else {
        return String::new();
    };
    format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app}/header.jpg")
}
