use anyhow::{Context, Result, anyhow};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper::{Method, Request, StatusCode, header};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use tokio::net::{TcpStream, UnixStream};

#[derive(Clone, Debug)]
pub enum DockerEndpoint {
    Unix(String),
    Tcp(String),
}

#[derive(Clone, Debug)]
pub enum DataMountStrategy {
    BindHostDir(String),
    NamedVolumeSubpath { volume_name: String },
}

#[derive(Clone, Debug)]
pub struct DockerClient {
    endpoint: DockerEndpoint,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerEngineInfo {
    pub connected: bool,
    pub version: String,
    pub operating_system: String,
    pub architecture: String,
    pub ncpu: u64,
    pub mem_total_bytes: u64,
    pub containers_running: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerStatusInfo {
    pub id: String,
    pub state: String,
    pub running: bool,
    pub oom_killed: bool,
    pub started_at: String,
    pub exit_code: i64,
    pub ip_address: String,
    pub networks: HashMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContainerStats {
    pub online: bool,
    pub cpu_percent: f64,
    pub cpu_cores: u64,
    pub memory_bytes: u64,
    pub memory_limit_bytes: u64,
    pub memory_percent: f64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    pub block_read_bytes: u64,
    pub block_write_bytes: u64,
    pub pids: u64,
}

impl DockerClient {
    pub fn from_uri(uri: &str) -> Self {
        let trimmed = uri.trim();
        if let Some(path) = trimmed.strip_prefix("unix://") {
            Self {
                endpoint: DockerEndpoint::Unix(path.to_string()),
            }
        } else if let Some(host) = trimmed
            .strip_prefix("tcp://")
            .or_else(|| trimmed.strip_prefix("http://"))
        {
            Self {
                endpoint: DockerEndpoint::Tcp(host.trim_end_matches('/').to_string()),
            }
        } else if trimmed.starts_with('/') {
            Self {
                endpoint: DockerEndpoint::Unix(trimmed.to_string()),
            }
        } else {
            Self {
                endpoint: DockerEndpoint::Unix("/var/run/docker.sock".to_string()),
            }
        }
    }

    async fn send_request(
        &self,
        method: Method,
        path: &str,
        json_body: Option<Value>,
    ) -> Result<hyper::Response<hyper::body::Incoming>> {
        let body_bytes = match json_body {
            Some(v) => Bytes::from(serde_json::to_vec(&v)?),
            None => Bytes::new(),
        };
        let mut req_builder = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "docker");
        if !body_bytes.is_empty() {
            req_builder = req_builder
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::CONTENT_LENGTH, body_bytes.len());
        }
        let req = req_builder.body(Full::new(body_bytes))?;

        match &self.endpoint {
            DockerEndpoint::Unix(sock_path) => {
                let stream = UnixStream::connect(sock_path)
                    .await
                    .with_context(|| format!("connect to Docker socket {sock_path}"))?;
                let io = TokioIo::new(stream);
                let (mut sender, conn) = http1::handshake(io).await.context("Docker HTTP handshake")?;
                tokio::spawn(async move {
                    let _ = conn.await;
                });
                sender.send_request(req).await.context("send Docker request")
            }
            DockerEndpoint::Tcp(addr) => {
                let stream = TcpStream::connect(addr)
                    .await
                    .with_context(|| format!("connect to Docker TCP {addr}"))?;
                let io = TokioIo::new(stream);
                let (mut sender, conn) = http1::handshake(io).await.context("Docker HTTP handshake")?;
                tokio::spawn(async move {
                    let _ = conn.await;
                });
                sender.send_request(req).await.context("send Docker request")
            }
        }
    }

    async fn request_json(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<(StatusCode, Value)> {
        let resp = self.send_request(method, path, body).await?;
        let status = resp.status();
        let bytes = resp.into_body().collect().await?.to_bytes();
        let val = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
        };
        Ok((status, val))
    }

    pub async fn engine_info(&self) -> DockerEngineInfo {
        match self.request_json(Method::GET, "/info", None).await {
            Ok((status, val)) if status.is_success() => DockerEngineInfo {
                connected: true,
                version: val["ServerVersion"].as_str().unwrap_or("unknown").to_string(),
                operating_system: val["OperatingSystem"]
                    .as_str()
                    .unwrap_or("Linux")
                    .to_string(),
                architecture: val["Architecture"].as_str().unwrap_or("x86_64").to_string(),
                ncpu: val["NCPU"].as_u64().unwrap_or(0),
                mem_total_bytes: val["MemTotal"].as_u64().unwrap_or(0),
                containers_running: val["ContainersRunning"].as_u64().unwrap_or(0),
                error: None,
            },
            Ok((status, val)) => DockerEngineInfo {
                connected: false,
                version: String::new(),
                operating_system: String::new(),
                architecture: String::new(),
                ncpu: 0,
                mem_total_bytes: 0,
                containers_running: 0,
                error: Some(format!("Docker API {status}: {}", docker_error_msg(&val))),
            },
            Err(e) => DockerEngineInfo {
                connected: false,
                version: String::new(),
                operating_system: String::new(),
                architecture: String::new(),
                ncpu: 0,
                mem_total_bytes: 0,
                containers_running: 0,
                error: Some(e.to_string()),
            },
        }
    }

    /// Auto-detects how `/var/lib/ssm` is mounted into the `ssm` container so sibling game
    /// containers mount the exact same directory via either a host bind path or Docker Volume Subpath.
    pub async fn detect_data_mount_strategy(
        &self,
        configured_host_dir: &str,
        container_data_dir: &Path,
    ) -> DataMountStrategy {
        if !configured_host_dir.trim().is_empty() {
            return DataMountStrategy::BindHostDir(
                configured_host_dir.trim().trim_end_matches('/').to_string(),
            );
        }

        let target = container_data_dir.to_string_lossy().to_string();
        let hostname = std::env::var("HOSTNAME").unwrap_or_default();
        if !hostname.trim().is_empty()
            && let Ok((status, val)) = self
                .request_json(Method::GET, &format!("/containers/{hostname}/json"), None)
                .await
            && status.is_success()
            && let Some(mounts) = val["Mounts"].as_array()
        {
            for m in mounts {
                let dest = m["Destination"].as_str().unwrap_or("");
                if dest.trim_end_matches('/') == target.trim_end_matches('/') {
                    let typ = m["Type"].as_str().unwrap_or("");
                    if typ == "volume"
                        && let Some(name) = m["Name"].as_str().filter(|s| !s.is_empty())
                    {
                        return DataMountStrategy::NamedVolumeSubpath {
                            volume_name: name.to_string(),
                        };
                    }
                    if typ == "bind"
                        && let Some(src) = m["Source"].as_str().filter(|s| !s.is_empty())
                    {
                        return DataMountStrategy::BindHostDir(
                            src.trim_end_matches('/').to_string(),
                        );
                    }
                }
            }
        }

        // Running natively on host (not in a container) -> container_data_dir IS the host path
        DataMountStrategy::BindHostDir(target.trim_end_matches('/').to_string())
    }

    pub fn build_mount_spec(
        strategy: &DataMountStrategy,
        subpath: &str,
        target: &str,
    ) -> Value {
        let clean_sub = subpath.trim_start_matches('/');
        match strategy {
            DataMountStrategy::BindHostDir(host_root) => serde_json::json!({
                "Type": "bind",
                "Source": format!("{host_root}/{clean_sub}"),
                "Target": target,
            }),
            DataMountStrategy::NamedVolumeSubpath { volume_name } => serde_json::json!({
                "Type": "volume",
                "Source": volume_name,
                "Target": target,
                "VolumeOptions": {
                    "Subpath": clean_sub,
                }
            }),
        }
    }

    pub async fn pull_image<F>(&self, image: &str, mut on_progress: F) -> Result<()>
    where
        F: FnMut(f64, String, u64, u64),
    {
        let encoded = urlencoding::encode(image);
        let resp = self
            .send_request(
                Method::POST,
                &format!("/images/create?fromImage={encoded}"),
                None,
            )
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let bytes = resp.into_body().collect().await?.to_bytes();
            let val: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            return Err(anyhow!(
                "pull image {image} failed ({status}): {}",
                docker_error_msg(&val)
            ));
        }

        let mut body = resp.into_body();
        let mut buf = Vec::new();
        let mut layer_progress: HashMap<String, (u64, u64)> = HashMap::new();

        while let Some(frame_res) = body.frame().await {
            let frame = frame_res.context("read image pull stream")?;
            if let Ok(chunk) = frame.into_data() {
                buf.extend_from_slice(&chunk);
                while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
                    let line: Vec<u8> = buf.drain(..=pos).collect();
                    let Ok(val) = serde_json::from_slice::<Value>(&line) else {
                        continue;
                    };
                    if let Some(err) = val["error"].as_str() {
                        return Err(anyhow!("pull image {image}: {err}"));
                    }
                    let id = val["id"].as_str().unwrap_or("").to_string();
                    let status_text = val["status"].as_str().unwrap_or("Pulling image");
                    let cur = val["progressDetail"]["current"].as_u64().unwrap_or(0);
                    let tot = val["progressDetail"]["total"].as_u64().unwrap_or(0);
                    if !id.is_empty() && tot > 0 {
                        layer_progress.insert(id.clone(), (cur.min(tot), tot));
                    }
                    let sum_cur: u64 = layer_progress.values().map(|(c, _)| *c).sum();
                    let sum_tot: u64 = layer_progress.values().map(|(_, t)| *t).sum();
                    let pct = if sum_tot > 0 {
                        ((sum_cur as f64 / sum_tot as f64) * 100.0).clamp(0.0, 99.0)
                    } else {
                        10.0
                    };
                    let msg = if id.is_empty() {
                        status_text.to_string()
                    } else {
                        format!("{status_text} ({id})")
                    };
                    on_progress(pct, msg, sum_cur, sum_tot);
                }
            }
        }
        Ok(())
    }

    pub async fn create_container(&self, name: &str, config: Value) -> Result<String> {
        let encoded = urlencoding::encode(name);
        let (status, val) = self
            .request_json(
                Method::POST,
                &format!("/containers/create?name={encoded}"),
                Some(config),
            )
            .await?;
        if !status.is_success() {
            return Err(anyhow!(
                "create container {name} failed ({status}): {}",
                docker_error_msg(&val)
            ));
        }
        val["Id"]
            .as_str()
            .map(ToString::to_string)
            .ok_or_else(|| anyhow!("Docker did not return container ID"))
    }

    pub async fn start_container(&self, id: &str) -> Result<()> {
        let (status, val) = self
            .request_json(Method::POST, &format!("/containers/{id}/start"), None)
            .await?;
        if status.is_success() || status == StatusCode::NOT_MODIFIED {
            return Ok(());
        }
        Err(anyhow!(
            "start container failed ({status}): {}",
            docker_error_msg(&val)
        ))
    }

    pub async fn stop_container(&self, id: &str, timeout_secs: u64) -> Result<()> {
        let (status, val) = self
            .request_json(
                Method::POST,
                &format!("/containers/{id}/stop?t={timeout_secs}"),
                None,
            )
            .await?;
        if status.is_success()
            || status == StatusCode::NOT_MODIFIED
            || status == StatusCode::NOT_FOUND
        {
            return Ok(());
        }
        Err(anyhow!(
            "stop container failed ({status}): {}",
            docker_error_msg(&val)
        ))
    }

    pub async fn kill_container(&self, id: &str) -> Result<()> {
        let (status, val) = self
            .request_json(Method::POST, &format!("/containers/{id}/kill"), None)
            .await?;
        if status.is_success()
            || status == StatusCode::NOT_FOUND
            || status == StatusCode::CONFLICT
        {
            return Ok(());
        }
        Err(anyhow!(
            "kill container failed ({status}): {}",
            docker_error_msg(&val)
        ))
    }

    pub async fn remove_container(&self, id: &str, force: bool) -> Result<()> {
        let (status, val) = self
            .request_json(
                Method::DELETE,
                &format!("/containers/{id}?force={force}"),
                None,
            )
            .await?;
        if status.is_success() || status == StatusCode::NOT_FOUND {
            return Ok(());
        }
        Err(anyhow!(
            "remove container failed ({status}): {}",
            docker_error_msg(&val)
        ))
    }

    pub async fn wait_container(&self, id: &str) -> Result<i64> {
        let (status, val) = self
            .request_json(Method::POST, &format!("/containers/{id}/wait"), None)
            .await?;
        if !status.is_success() {
            return Err(anyhow!(
                "wait container failed ({status}): {}",
                docker_error_msg(&val)
            ));
        }
        Ok(val["StatusCode"].as_i64().unwrap_or(0))
    }

    pub async fn inspect_container(&self, id: &str) -> Result<Option<ContainerStatusInfo>> {
        let (status, val) = self
            .request_json(Method::GET, &format!("/containers/{id}/json"), None)
            .await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(anyhow!(
                "inspect container failed ({status}): {}",
                docker_error_msg(&val)
            ));
        }
        let state = val["State"]["Status"]
            .as_str()
            .unwrap_or("stopped")
            .to_string();
        let running = val["State"]["Running"].as_bool().unwrap_or(false);
        let oom_killed = val["State"]["OOMKilled"].as_bool().unwrap_or(false);
        let started_at = val["State"]["StartedAt"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let exit_code = val["State"]["ExitCode"].as_i64().unwrap_or(0);

        let mut ip_address = val["NetworkSettings"]["IPAddress"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let mut networks = HashMap::new();
        if let Some(nets) = val["NetworkSettings"]["Networks"].as_object() {
            for (net_name, net) in nets {
                if let Some(ip) = net["IPAddress"].as_str().filter(|s| !s.is_empty()) {
                    networks.insert(net_name.clone(), ip.to_string());
                    if ip_address.is_empty() {
                        ip_address = ip.to_string();
                    }
                }
            }
        }

        Ok(Some(ContainerStatusInfo {
            id: val["Id"].as_str().unwrap_or(id).to_string(),
            state,
            running,
            oom_killed,
            started_at,
            exit_code,
            ip_address,
            networks,
        }))
    }

    /// Detects the primary Docker network attached to the `ssm` panel container itself.
    pub async fn detect_self_network(&self) -> Option<String> {
        let hostname = std::env::var("HOSTNAME").ok()?;
        let hostname = hostname.trim();
        if hostname.is_empty() {
            return None;
        }
        let (status, val) = self
            .request_json(Method::GET, &format!("/containers/{hostname}/json"), None)
            .await
            .ok()?;
        if !status.is_success() {
            return None;
        }
        let nets = val["NetworkSettings"]["Networks"].as_object()?;
        // Prefer a user-defined Compose network over default "bridge"
        for name in nets.keys() {
            if name != "bridge" && name != "host" && name != "none" {
                return Some(name.clone());
            }
        }
        nets.keys().next().cloned()
    }

    /// Attaches a running container to a Docker network live (no container restart required).
    pub async fn connect_container_to_network(&self, network: &str, container_id: &str) -> Result<()> {
        let encoded = urlencoding::encode(network);
        let (status, val) = self
            .request_json(
                Method::POST,
                &format!("/networks/{encoded}/connect"),
                Some(serde_json::json!({ "Container": container_id })),
            )
            .await?;
        if status.is_success()
            || status == StatusCode::FORBIDDEN
            || status == StatusCode::CONFLICT
        {
            return Ok(());
        }
        let msg = docker_error_msg(&val);
        if msg.to_ascii_lowercase().contains("already exists") {
            return Ok(());
        }
        Err(anyhow!(
            "connect container to network {network} failed ({status}): {msg}"
        ))
    }

    pub async fn container_stats(&self, id: &str) -> Result<ContainerStats> {
        let (status, val) = self
            .request_json(
                Method::GET,
                &format!("/containers/{id}/stats?stream=false&one-shot=false"),
                None,
            )
            .await?;
        if !status.is_success() {
            return Ok(ContainerStats::default());
        }

        let cpu_total = val["cpu_stats"]["cpu_usage"]["total_usage"]
            .as_u64()
            .unwrap_or(0);
        let pre_cpu_total = val["precpu_stats"]["cpu_usage"]["total_usage"]
            .as_u64()
            .unwrap_or(0);
        let sys_cpu = val["cpu_stats"]["system_cpu_usage"].as_u64().unwrap_or(0);
        let pre_sys_cpu = val["precpu_stats"]["system_cpu_usage"].as_u64().unwrap_or(0);
        let online_cpus = val["cpu_stats"]["online_cpus"]
            .as_u64()
            .or_else(|| {
                val["cpu_stats"]["cpu_usage"]["percpu_usage"]
                    .as_array()
                    .map(|a| a.len() as u64)
            })
            .unwrap_or(1)
            .max(1);

        let cpu_delta = cpu_total.saturating_sub(pre_cpu_total) as f64;
        let sys_delta = sys_cpu.saturating_sub(pre_sys_cpu) as f64;
        let cpu_percent = if sys_delta > 0.0 && cpu_delta > 0.0 {
            (cpu_delta / sys_delta) * (online_cpus as f64) * 100.0
        } else {
            0.0
        };

        let raw_mem = val["memory_stats"]["usage"].as_u64().unwrap_or(0);
        let cache = val["memory_stats"]["stats"]["inactive_file"]
            .as_u64()
            .or_else(|| val["memory_stats"]["stats"]["cache"].as_u64())
            .unwrap_or(0);
        let memory_bytes = raw_mem.saturating_sub(cache);
        let memory_limit_bytes = val["memory_stats"]["limit"].as_u64().unwrap_or(0);
        let memory_percent = if memory_limit_bytes > 0 {
            (memory_bytes as f64 / memory_limit_bytes as f64) * 100.0
        } else {
            0.0
        };

        let mut net_rx_bytes = 0u64;
        let mut net_tx_bytes = 0u64;
        if let Some(nets) = val["networks"].as_object() {
            for iface in nets.values() {
                net_rx_bytes += iface["rx_bytes"].as_u64().unwrap_or(0);
                net_tx_bytes += iface["tx_bytes"].as_u64().unwrap_or(0);
            }
        }

        // Use max across block devices to avoid double-counting stacked DM/LVM + NVMe entries.
        let mut block_read_bytes = 0u64;
        let mut block_write_bytes = 0u64;
        if let Some(io) = val["blkio_stats"]["io_service_bytes_recursive"].as_array() {
            for item in io {
                let op = item["op"].as_str().unwrap_or("").to_ascii_lowercase();
                let v = item["value"].as_u64().unwrap_or(0);
                if op == "read" {
                    block_read_bytes = block_read_bytes.max(v);
                } else if op == "write" {
                    block_write_bytes = block_write_bytes.max(v);
                }
            }
        }
        let pids = val["pids_stats"]["current"].as_u64().unwrap_or(0);

        Ok(ContainerStats {
            online: true,
            cpu_percent: (cpu_percent * 100.0).round() / 100.0,
            cpu_cores: online_cpus,
            memory_bytes,
            memory_limit_bytes,
            memory_percent: (memory_percent * 100.0).round() / 100.0,
            net_rx_bytes,
            net_tx_bytes,
            block_read_bytes,
            block_write_bytes,
            pids,
        })
    }

    pub async fn fetch_logs_tail(&self, id: &str, tail: usize) -> Result<Vec<String>> {
        let resp = self
            .send_request(
                Method::GET,
                &format!("/containers/{id}/logs?stdout=1&stderr=1&tail={tail}"),
                None,
            )
            .await?;
        if !resp.status().is_success() {
            return Ok(Vec::new());
        }
        let bytes = resp.into_body().collect().await?.to_bytes();
        let text = demux_docker_stream(&bytes);
        Ok(text.lines().map(|l| l.to_string()).collect())
    }

    /// Streams live log lines from a container into `on_line` until the container stops or receiver drops.
    pub async fn stream_logs_lines<F>(&self, id: &str, tail: usize, mut on_line: F) -> Result<()>
    where
        F: FnMut(String) -> bool,
    {
        let resp = self
            .send_request(
                Method::GET,
                &format!("/containers/{id}/logs?stdout=1&stderr=1&follow=1&tail={tail}"),
                None,
            )
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("logs stream returned {}", resp.status()));
        }

        let mut body = resp.into_body();
        let mut raw_buf = Vec::new();
        let mut line_buf = String::new();
        let mut is_multiplexed: Option<bool> = None;

        while let Some(frame_res) = body.frame().await {
            let Ok(frame) = frame_res else { break };
            let Ok(chunk) = frame.into_data() else { continue };
            raw_buf.extend_from_slice(&chunk);

            // Detect Docker multiplexed 8-byte frames vs TTY raw stream
            if is_multiplexed.is_none() && raw_buf.len() >= 8 {
                is_multiplexed = Some(
                    matches!(raw_buf[0], 1 | 2)
                        && raw_buf[1] == 0
                        && raw_buf[2] == 0
                        && raw_buf[3] == 0,
                );
            }

            if is_multiplexed == Some(true) {
                while raw_buf.len() >= 8 {
                    let frame_len = u32::from_be_bytes([
                        raw_buf[4], raw_buf[5], raw_buf[6], raw_buf[7],
                    ]) as usize;
                    if raw_buf.len() < 8 + frame_len {
                        break;
                    }
                    let payload = &raw_buf[8..8 + frame_len];
                    line_buf.push_str(&String::from_utf8_lossy(payload));
                    raw_buf.drain(..8 + frame_len);
                }
            } else if is_multiplexed == Some(false) {
                line_buf.push_str(&String::from_utf8_lossy(&raw_buf));
                raw_buf.clear();
            }

            while let Some(pos) = line_buf.find(['\n', '\r']) {
                let line = line_buf[..pos].trim().to_string();
                line_buf.drain(..=pos);
                if !line.is_empty() && !on_line(line) {
                    return Ok(());
                }
            }
        }

        if !raw_buf.is_empty() && is_multiplexed != Some(true) {
            line_buf.push_str(&String::from_utf8_lossy(&raw_buf));
        }
        if !line_buf.trim().is_empty() {
            let _ = on_line(line_buf.trim_end_matches('\r').to_string());
        }
        Ok(())
    }
}

fn docker_error_msg(val: &Value) -> String {
    val["message"]
        .as_str()
        .map(ToString::to_string)
        .unwrap_or_else(|| val.to_string())
}

pub fn demux_docker_stream(bytes: &[u8]) -> String {
    if bytes.len() >= 8
        && matches!(bytes[0], 1 | 2)
        && bytes[1] == 0
        && bytes[2] == 0
        && bytes[3] == 0
    {
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i + 8 <= bytes.len() {
            let len =
                u32::from_be_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]])
                    as usize;
            i += 8;
            if i + len > bytes.len() {
                out.extend_from_slice(&bytes[i..]);
                break;
            }
            out.extend_from_slice(&bytes[i..i + len]);
            i += len;
        }
        return String::from_utf8_lossy(&out).to_string();
    }
    String::from_utf8_lossy(bytes).to_string()
}

pub fn parse_steamcmd_progress_line(line: &str) -> Option<(String, f64, u64, u64)> {
    // Example: "Update state (0x61) downloading, progress: 42.15 (412000000 / 977461447)"
    let lower = line.to_ascii_lowercase();
    let idx = lower.find("progress:")?;
    let after = line[idx + "progress:".len()..].trim();
    let pct_str = after.split_whitespace().next()?;
    let percent: f64 = pct_str.parse().ok()?;

    let stage = if lower.contains("downloading") {
        "Downloading game files via SteamCMD"
    } else if lower.contains("verifying") {
        "Verifying game files"
    } else if lower.contains("preallocating") {
        "Preallocating disk space"
    } else if lower.contains("committing") || lower.contains("staging") {
        "Committing Steam installation"
    } else {
        "Updating via SteamCMD"
    };

    let (mut cur, mut tot) = (0u64, 0u64);
    if let (Some(open), Some(close)) = (after.find('('), after.find(')'))
        && close > open
    {
        let inner = &after[open + 1..close];
        if let Some((a, b)) = inner.split_once('/') {
            cur = a.trim().parse().unwrap_or(0);
            tot = b.trim().parse().unwrap_or(0);
        }
    }
    Some((stage.to_string(), percent.clamp(0.0, 100.0), cur, tot))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demuxes_docker_multiplexed_frames() {
        let mut frame = vec![1, 0, 0, 0, 0, 0, 0, 6];
        frame.extend_from_slice(b"hello\n");
        frame.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 6]);
        frame.extend_from_slice(b"world\n");
        assert_eq!(demux_docker_stream(&frame), "hello\nworld\n");
    }

    #[test]
    fn parses_steamcmd_download_progress_lines() {
        let line = "Update state (0x61) downloading, progress: 67.40 (412000000 / 611275964)";
        let (stage, pct, cur, tot) = parse_steamcmd_progress_line(line).unwrap();
        assert!(stage.contains("Downloading"));
        assert!((pct - 67.40).abs() < 0.01);
        assert_eq!(cur, 412_000_000);
        assert_eq!(tot, 611_275_964);
    }
}
