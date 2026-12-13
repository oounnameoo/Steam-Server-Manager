use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Config {
    pub addr: String,
    pub data_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub db_path: PathBuf,
    pub host_data_dir: String,
    pub docker_socket: String,
    pub steamcmd_image: String,
    pub http_only: bool,
    pub tls_redirect: bool,
    pub tls_cert: String,
    pub tls_key: String,
    pub tls_sans: Vec<String>,
}

impl Config {
    pub fn load() -> Self {
        let addr_raw = env_or("SSM_ADDR", ":8443");
        let addr = if addr_raw.starts_with(':') {
            format!("0.0.0.0{addr_raw}")
        } else {
            addr_raw
        };

        let data_dir = PathBuf::from(env_or("SSM_DATA_DIR", "/var/lib/ssm"));
        let backup_dir = env::var("SSM_BACKUP_DIR")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("backups"));
        let db_path = env::var("SSM_DB_PATH")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("ssm.db"));

        let docker_socket = env_or(
            "SSM_DOCKER_HOST",
            &env_or("DOCKER_HOST", "unix:///var/run/docker.sock"),
        );

        let http_only = parse_bool(&env_or("SSM_HTTP_ONLY", "false"));
        let tls_redirect = parse_bool(&env_or("SSM_TLS_REDIRECT", "true"));
        let tls_sans = env::var("SSM_TLS_SANS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();

        Self {
            addr,
            data_dir,
            backup_dir,
            db_path,
            host_data_dir: env::var("SSM_HOST_DATA_DIR").unwrap_or_default(),
            docker_socket,
            steamcmd_image: env_or("SSM_STEAMCMD_IMAGE", "cm2network/steamcmd:latest"),
            http_only,
            tls_redirect,
            tls_cert: env::var("SSM_TLS_CERT").unwrap_or_default(),
            tls_key: env::var("SSM_TLS_KEY").unwrap_or_default(),
            tls_sans,
        }
    }

    pub fn servers_dir(&self) -> PathBuf {
        self.data_dir.join("servers")
    }

    pub fn logos_dir(&self) -> PathBuf {
        self.data_dir.join("logos")
    }
}

fn env_or(key: &str, default: &str) -> String {
    env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn parse_bool(raw: &str) -> bool {
    matches!(raw.to_ascii_lowercase().as_str(), "true" | "1" | "yes")
}
