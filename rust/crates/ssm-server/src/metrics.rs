use crate::error::ApiError;
use crate::game_config::{max_players_from_config, parse_players_output, players_rcon_command};
use crate::servers::{GameServer, ServerStore, container_name};
use axum::{
    Json,
    extract::{Path, Query, State},
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path as StdPath;
use std::sync::{Arc, Mutex};

const SAMPLE_INTERVAL_SECS: u64 = 30;
const RETENTION_SECS: i64 = 7 * 24 * 3600;
const DISK_CACHE_TTL_SECS: i64 = 300;

#[derive(Clone, Debug)]
struct PrevNetSample {
    recorded_at: i64,
    rx_bytes: f64,
    tx_bytes: f64,
}

#[derive(Clone, Default)]
pub struct MetricsCache {
    prev_net: Arc<Mutex<HashMap<String, PrevNetSample>>>,
    disk_bytes: Arc<Mutex<HashMap<String, (i64, u64)>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricsRange {
    M15,
    H1,
    H6,
    H24,
    D7,
}

impl MetricsRange {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.unwrap_or("1h").trim() {
            "15m" => Self::M15,
            "6h" => Self::H6,
            "24h" => Self::H24,
            "7d" => Self::D7,
            _ => Self::H1,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::M15 => "15m",
            Self::H1 => "1h",
            Self::H6 => "6h",
            Self::H24 => "24h",
            Self::D7 => "7d",
        }
    }

    pub fn window_secs(self) -> i64 {
        match self {
            Self::M15 => 15 * 60,
            Self::H1 => 3600,
            Self::H6 => 6 * 3600,
            Self::H24 => 24 * 3600,
            Self::D7 => 7 * 24 * 3600,
        }
    }

    pub fn resolution_secs(self) -> i64 {
        match self {
            Self::M15 | Self::H1 => 30,
            Self::H6 => 120,
            Self::H24 => 480,
            Self::D7 => 3600,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricSample {
    pub timestamp: i64,
    pub online: bool,
    pub cpu_percent: Option<f64>,
    pub memory_bytes: Option<f64>,
    pub memory_limit_bytes: Option<f64>,
    pub net_rx_rate: Option<f64>,
    pub net_tx_rate: Option<f64>,
    pub players: Option<i64>,
    pub pids: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MetricsCurrent {
    pub online: bool,
    pub cpu_percent: f64,
    pub cpu_cores: u64,
    pub memory_bytes: u64,
    pub memory_limit_bytes: u64,
    pub memory_percent: f64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    pub net_rx_rate: f64,
    pub net_tx_rate: f64,
    pub block_read_bytes: u64,
    pub block_write_bytes: u64,
    pub pids: u64,
    pub players: Option<usize>,
    pub max_players: Option<u32>,
    pub uptime_seconds: u64,
    pub disk_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct MetricsSummary {
    pub avg_cpu: f64,
    pub peak_cpu: f64,
    pub avg_memory_bytes: f64,
    pub peak_memory_bytes: f64,
    pub peak_players: i64,
    pub avg_net_rx_rate: f64,
    pub peak_net_rx_rate: f64,
    pub avg_net_tx_rate: f64,
    pub peak_net_tx_rate: f64,
    pub uptime_percent: f64,
    pub sample_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerMetricsResponse {
    pub range: String,
    pub start: i64,
    pub end: i64,
    pub resolution_seconds: i64,
    pub sample_interval_seconds: u64,
    pub current: MetricsCurrent,
    pub summary: MetricsSummary,
    pub samples: Vec<MetricSample>,
}

/// Iterative directory size walk that skips symlinks to stay bounded inside the server tree.
pub fn compute_dir_size_bytes(root: &StdPath) -> u64 {
    if !root.exists() {
        return 0;
    }
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file()
                && let Ok(meta) = entry.metadata()
            {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

async fn cached_disk_bytes(store: &ServerStore, server_id: &str) -> u64 {
    let now = Utc::now().timestamp();
    if let Some(&(ts, bytes)) = store.metrics_cache.disk_bytes.lock().unwrap().get(server_id)
        && now - ts < DISK_CACHE_TTL_SECS
    {
        return bytes;
    }
    let dir = store.server_dir(server_id);
    let computed = tokio::task::spawn_blocking(move || compute_dir_size_bytes(&dir))
        .await
        .unwrap_or(0);
    store
        .metrics_cache
        .disk_bytes
        .lock()
        .unwrap()
        .insert(server_id.to_string(), (now, computed));
    computed
}

fn parse_uptime_seconds(started_at: &str, now: i64) -> u64 {
    if started_at.trim().is_empty() {
        return 0;
    }
    DateTime::parse_from_rfc3339(started_at)
        .map(|dt| now.saturating_sub(dt.timestamp()).max(0) as u64)
        .unwrap_or(0)
}

fn compute_rate(prev: Option<&PrevNetSample>, now: i64, cur_rx: f64, cur_tx: f64) -> (Option<f64>, Option<f64>) {
    let Some(p) = prev else {
        return (None, None);
    };
    let dt = (now - p.recorded_at) as f64;
    if dt <= 0.0 || cur_rx < p.rx_bytes || cur_tx < p.tx_bytes {
        return (None, None);
    }
    let rx_rate = ((cur_rx - p.rx_bytes) / dt * 100.0).round() / 100.0;
    let tx_rate = ((cur_tx - p.tx_bytes) / dt * 100.0).round() / 100.0;
    (Some(rx_rate), Some(tx_rate))
}

#[allow(clippy::too_many_arguments)]
fn insert_sample_row(
    conn: &Connection,
    server_id: &str,
    recorded_at: i64,
    online: bool,
    cpu_percent: Option<f64>,
    cpu_cores: u64,
    memory_bytes: Option<f64>,
    memory_limit_bytes: Option<f64>,
    net_rx_bytes: Option<f64>,
    net_tx_bytes: Option<f64>,
    net_rx_rate: Option<f64>,
    net_tx_rate: Option<f64>,
    block_read_bytes: Option<f64>,
    block_write_bytes: Option<f64>,
    pids: Option<i64>,
    players: Option<i64>,
) {
    let _ = conn.execute(
        "INSERT OR REPLACE INTO server_metrics (
            server_id, recorded_at, online, cpu_percent, cpu_cores,
            memory_bytes, memory_limit_bytes, net_rx_bytes, net_tx_bytes,
            net_rx_rate, net_tx_rate, block_read_bytes, block_write_bytes, pids, players
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            server_id,
            recorded_at,
            if online { 1 } else { 0 },
            cpu_percent,
            cpu_cores as i64,
            memory_bytes,
            memory_limit_bytes,
            net_rx_bytes,
            net_tx_bytes,
            net_rx_rate,
            net_tx_rate,
            block_read_bytes,
            block_write_bytes,
            pids,
            players,
        ],
    );
}

pub async fn collect_one_server(store: &ServerStore, srv: &GameServer) -> MetricSample {
    let now = Utc::now().timestamp();
    let target = if !srv.container_id.is_empty() {
        srv.container_id.clone()
    } else {
        container_name(&srv.id)
    };

    let running = store
        .docker
        .inspect_container(&target)
        .await
        .ok()
        .flatten()
        .is_some_and(|i| i.running);

    if !running {
        store.metrics_cache.prev_net.lock().unwrap().remove(&srv.id);
        let conn = store.db.lock().unwrap();
        crate::players::mark_all_offline(&conn, &srv.id);
        insert_sample_row(
            &conn, &srv.id, now, false, None, 1, None, None, None, None, None, None, None, None,
            None, None,
        );
        return MetricSample {
            timestamp: now,
            online: false,
            cpu_percent: None,
            memory_bytes: None,
            memory_limit_bytes: None,
            net_rx_rate: None,
            net_tx_rate: None,
            players: None,
            pids: None,
        };
    }

    let stats = store.docker.container_stats(&target).await.unwrap_or_default();
    if !stats.online {
        let conn = store.db.lock().unwrap();
        crate::players::mark_all_offline(&conn, &srv.id);
        insert_sample_row(
            &conn, &srv.id, now, false, None, 1, None, None, None, None, None, None, None, None,
            None, None,
        );
        return MetricSample {
            timestamp: now,
            online: false,
            cpu_percent: None,
            memory_bytes: None,
            memory_limit_bytes: None,
            net_rx_rate: None,
            net_tx_rate: None,
            players: None,
            pids: None,
        };
    }

    let rx = stats.net_rx_bytes as f64;
    let tx = stats.net_tx_bytes as f64;
    let (rx_rate, tx_rate) = {
        let mut guard = store.metrics_cache.prev_net.lock().unwrap();
        let prev = guard.get(&srv.id);
        let rates = compute_rate(prev, now, rx, tx);
        guard.insert(
            srv.id.clone(),
            PrevNetSample {
                recorded_at: now,
                rx_bytes: rx,
                tx_bytes: tx,
            },
        );
        rates
    };

    let (players, online_roster): (Option<i64>, Option<Vec<crate::game_config::OnlinePlayer>>) =
        if srv.rcon_port > 0 {
            let cmd = players_rcon_command(&srv.template_id);
            match tokio::time::timeout(
                std::time::Duration::from_secs(3),
                store.exec_rcon_on_server(srv, cmd),
            )
            .await
            {
                Ok(Ok(raw)) => {
                    let parsed = parse_players_output(&srv.template_id, &raw);
                    (Some(parsed.len() as i64), Some(parsed))
                }
                _ => (None, None),
            }
        } else {
            (None, None)
        };

    if let Some(roster) = online_roster.as_ref() {
        let conn = store.db.lock().unwrap();
        let _ = crate::players::record_rcon_online_players(&conn, &srv.id, roster);
    }
    if srv.template_id == "project_zomboid" {
        let conn = store.db.lock().unwrap();
        let server_dir = store.server_dir(&srv.id);
        crate::players::apply_pz_disk_snapshot(&conn, &srv.id, &server_dir);
    }

    let mem = stats.memory_bytes as f64;
    let mem_lim = if stats.memory_limit_bytes > 0 {
        stats.memory_limit_bytes as f64
    } else {
        (srv.memory_mb.max(256) as f64) * 1024.0 * 1024.0
    };

    {
        let conn = store.db.lock().unwrap();
        insert_sample_row(
            &conn,
            &srv.id,
            now,
            true,
            Some(stats.cpu_percent),
            stats.cpu_cores.max(1),
            Some(mem),
            Some(mem_lim),
            Some(rx),
            Some(tx),
            rx_rate,
            tx_rate,
            Some(stats.block_read_bytes as f64),
            Some(stats.block_write_bytes as f64),
            Some(stats.pids as i64),
            players,
        );
    }

    MetricSample {
        timestamp: now,
        online: true,
        cpu_percent: Some(stats.cpu_percent),
        memory_bytes: Some(mem),
        memory_limit_bytes: Some(mem_lim),
        net_rx_rate: rx_rate,
        net_tx_rate: tx_rate,
        players,
        pids: Some(stats.pids as i64),
    }
}

pub async fn collect_all_servers(store: &ServerStore) {
    let Ok(servers) = store.list_servers_raw() else {
        return;
    };
    let mut handles = Vec::with_capacity(servers.len());
    for srv in servers {
        let s = store.clone();
        handles.push(tokio::spawn(async move {
            let _ = collect_one_server(&s, &srv).await;
        }));
    }
    for h in handles {
        let _ = h.await;
    }

    // Prune samples older than 7 days
    let cutoff = Utc::now().timestamp() - RETENTION_SECS;
    let conn = store.db.lock().unwrap();
    let _ = conn.execute("DELETE FROM server_metrics WHERE recorded_at < ?1", params![cutoff]);
}

pub fn spawn_collector(store: ServerStore) {
    tokio::spawn(async move {
        // Take initial baseline shortly after startup
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        collect_all_servers(&store).await;

        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(SAMPLE_INTERVAL_SECS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            collect_all_servers(&store).await;
        }
    });
}

#[derive(Debug, Clone)]
pub struct RawMetricRow {
    pub recorded_at: i64,
    pub online: bool,
    pub cpu_percent: Option<f64>,
    pub memory_bytes: Option<f64>,
    pub memory_limit_bytes: Option<f64>,
    pub net_rx_rate: Option<f64>,
    pub net_tx_rate: Option<f64>,
    pub pids: Option<i64>,
    pub players: Option<i64>,
}

fn avg_opt(vals: &[Option<f64>]) -> Option<f64> {
    let mut sum = 0.0;
    let mut cnt = 0usize;
    for v in vals.iter().flatten() {
        if v.is_finite() {
            sum += *v;
            cnt += 1;
        }
    }
    if cnt > 0 {
        Some((sum / cnt as f64 * 100.0).round() / 100.0)
    } else {
        None
    }
}

pub fn aggregate_samples(rows: &[RawMetricRow], resolution_secs: i64) -> Vec<MetricSample> {
    if rows.is_empty() {
        return Vec::new();
    }
    if resolution_secs <= 30 {
        return rows
            .iter()
            .map(|r| MetricSample {
                timestamp: r.recorded_at,
                online: r.online,
                cpu_percent: r.cpu_percent,
                memory_bytes: r.memory_bytes,
                memory_limit_bytes: r.memory_limit_bytes,
                net_rx_rate: r.net_rx_rate,
                net_tx_rate: r.net_tx_rate,
                players: r.players,
                pids: r.pids,
            })
            .collect();
    }

    let mut buckets: HashMap<i64, Vec<&RawMetricRow>> = HashMap::new();
    for r in rows {
        let b = (r.recorded_at / resolution_secs) * resolution_secs;
        buckets.entry(b).or_default().push(r);
    }
    let mut keys: Vec<i64> = buckets.keys().copied().collect();
    keys.sort_unstable();

    keys.into_iter()
        .map(|ts| {
            let group = &buckets[&ts];
            let online = group.iter().any(|r| r.online);
            let cpus: Vec<_> = group.iter().map(|r| r.cpu_percent).collect();
            let mems: Vec<_> = group.iter().map(|r| r.memory_bytes).collect();
            let lims: Vec<_> = group.iter().map(|r| r.memory_limit_bytes).collect();
            let rxs: Vec<_> = group.iter().map(|r| r.net_rx_rate).collect();
            let txs: Vec<_> = group.iter().map(|r| r.net_tx_rate).collect();
            let players = group.iter().filter_map(|r| r.players).max();
            let pids = group.iter().filter_map(|r| r.pids).max();

            MetricSample {
                timestamp: ts,
                online,
                cpu_percent: avg_opt(&cpus),
                memory_bytes: avg_opt(&mems),
                memory_limit_bytes: avg_opt(&lims),
                net_rx_rate: avg_opt(&rxs),
                net_tx_rate: avg_opt(&txs),
                players,
                pids,
            }
        })
        .collect()
}

pub fn summarize_samples(samples: &[MetricSample]) -> MetricsSummary {
    if samples.is_empty() {
        return MetricsSummary::default();
    }
    let mut cpu_sum = 0.0;
    let mut cpu_cnt = 0usize;
    let mut peak_cpu = 0.0f64;

    let mut mem_sum = 0.0;
    let mut mem_cnt = 0usize;
    let mut peak_mem = 0.0f64;

    let mut rx_sum = 0.0;
    let mut rx_cnt = 0usize;
    let mut peak_rx = 0.0f64;

    let mut tx_sum = 0.0;
    let mut tx_cnt = 0usize;
    let mut peak_tx = 0.0f64;

    let mut peak_players = 0i64;
    let mut online_cnt = 0usize;

    for s in samples {
        if s.online {
            online_cnt += 1;
        }
        if let Some(c) = s.cpu_percent {
            cpu_sum += c;
            cpu_cnt += 1;
            peak_cpu = peak_cpu.max(c);
        }
        if let Some(m) = s.memory_bytes {
            mem_sum += m;
            mem_cnt += 1;
            peak_mem = peak_mem.max(m);
        }
        if let Some(r) = s.net_rx_rate {
            rx_sum += r;
            rx_cnt += 1;
            peak_rx = peak_rx.max(r);
        }
        if let Some(t) = s.net_tx_rate {
            tx_sum += t;
            tx_cnt += 1;
            peak_tx = peak_tx.max(t);
        }
        if let Some(p) = s.players {
            peak_players = peak_players.max(p);
        }
    }

    let round2 = |v: f64| (v * 100.0).round() / 100.0;
    MetricsSummary {
        avg_cpu: if cpu_cnt > 0 { round2(cpu_sum / cpu_cnt as f64) } else { 0.0 },
        peak_cpu: round2(peak_cpu),
        avg_memory_bytes: if mem_cnt > 0 { (mem_sum / mem_cnt as f64).round() } else { 0.0 },
        peak_memory_bytes: peak_mem.round(),
        peak_players,
        avg_net_rx_rate: if rx_cnt > 0 { round2(rx_sum / rx_cnt as f64) } else { 0.0 },
        peak_net_rx_rate: round2(peak_rx),
        avg_net_tx_rate: if tx_cnt > 0 { round2(tx_sum / tx_cnt as f64) } else { 0.0 },
        peak_net_tx_rate: round2(peak_tx),
        uptime_percent: round2((online_cnt as f64 / samples.len() as f64) * 100.0),
        sample_count: samples.len(),
    }
}

#[derive(Deserialize)]
pub struct MetricsQuery {
    pub range: Option<String>,
}

pub async fn handle_get_metrics(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Query(q): Query<MetricsQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    let range = MetricsRange::parse(q.range.as_deref());
    let now = Utc::now().timestamp();
    let start = now - range.window_secs();

    // Ensure at least a fresh sample if none recorded in the last 20s
    let latest_ts: Option<i64> = {
        let conn = store.db.lock().unwrap();
        conn.query_row(
            "SELECT MAX(recorded_at) FROM server_metrics WHERE server_id = ?1",
            params![id],
            |r| r.get(0),
        )
        .unwrap_or(None)
    };
    let latest_sample = if latest_ts.is_none_or(|ts| now - ts >= 20) {
        Some(collect_one_server(&store, &srv).await)
    } else {
        None
    };

    let rows: Vec<RawMetricRow> = {
        let conn = store.db.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT recorded_at, online, cpu_percent, memory_bytes, memory_limit_bytes,
                    net_rx_rate, net_tx_rate, pids, players
             FROM server_metrics
             WHERE server_id = ?1 AND recorded_at >= ?2
             ORDER BY recorded_at ASC",
        )?;
        let iter = stmt.query_map(params![id, start], |r| {
            Ok(RawMetricRow {
                recorded_at: r.get(0)?,
                online: r.get::<_, i64>(1)? != 0,
                cpu_percent: r.get(2)?,
                memory_bytes: r.get(3)?,
                memory_limit_bytes: r.get(4)?,
                net_rx_rate: r.get(5)?,
                net_tx_rate: r.get(6)?,
                pids: r.get(7)?,
                players: r.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for item in iter {
            out.push(item?);
        }
        out
    };

    let samples = aggregate_samples(&rows, range.resolution_secs());
    let summary = summarize_samples(&samples);

    let target = if !srv.container_id.is_empty() {
        srv.container_id.clone()
    } else {
        container_name(&srv.id)
    };
    let status_info = store.docker.inspect_container(&target).await.ok().flatten();
    let stats = if status_info.as_ref().is_some_and(|i| i.running) {
        store.docker.container_stats(&target).await.unwrap_or_default()
    } else {
        Default::default()
    };

    let (rx_rate, tx_rate, latest_players) = {
        let last = rows.last();
        let rx = latest_sample
            .as_ref()
            .and_then(|s| s.net_rx_rate)
            .or_else(|| last.and_then(|r| r.net_rx_rate))
            .unwrap_or(0.0);
        let tx = latest_sample
            .as_ref()
            .and_then(|s| s.net_tx_rate)
            .or_else(|| last.and_then(|r| r.net_tx_rate))
            .unwrap_or(0.0);
        let pl = latest_sample
            .as_ref()
            .and_then(|s| s.players)
            .or_else(|| last.and_then(|r| r.players))
            .map(|p| p.max(0) as usize);
        (rx, tx, pl)
    };

    let server_dir = store.ensure_server_dir(&id)?;
    let max_players = max_players_from_config(&srv, &server_dir);
    let disk_bytes = cached_disk_bytes(&store, &id).await;
    let uptime_seconds = status_info
        .as_ref()
        .filter(|i| i.running)
        .map(|i| parse_uptime_seconds(&i.started_at, now))
        .unwrap_or(0);

    let current = MetricsCurrent {
        online: stats.online,
        cpu_percent: stats.cpu_percent,
        cpu_cores: stats.cpu_cores,
        memory_bytes: stats.memory_bytes,
        memory_limit_bytes: if stats.memory_limit_bytes > 0 {
            stats.memory_limit_bytes
        } else {
            (srv.memory_mb.max(256) as u64) * 1024 * 1024
        },
        memory_percent: stats.memory_percent,
        net_rx_bytes: stats.net_rx_bytes,
        net_tx_bytes: stats.net_tx_bytes,
        net_rx_rate: rx_rate,
        net_tx_rate: tx_rate,
        block_read_bytes: stats.block_read_bytes,
        block_write_bytes: stats.block_write_bytes,
        pids: stats.pids,
        players: latest_players,
        max_players,
        uptime_seconds,
        disk_bytes,
    };

    Ok(Json(ServerMetricsResponse {
        range: range.as_str().to_string(),
        start,
        end: now,
        resolution_seconds: range.resolution_secs(),
        sample_interval_seconds: SAMPLE_INTERVAL_SECS,
        current,
        summary,
        samples,
    }))
}

pub async fn handle_sample_metrics_now(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    // Force a fresh disk measurement too when manually sampled
    store.metrics_cache.disk_bytes.lock().unwrap().remove(&id);
    let sample = collect_one_server(&store, &srv).await;
    let disk_bytes = cached_disk_bytes(&store, &id).await;
    Ok(Json(serde_json::json!({
        "ok": true,
        "sample": sample,
        "disk_bytes": disk_bytes,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_rates_and_skips_counter_resets() {
        let prev = PrevNetSample {
            recorded_at: 100,
            rx_bytes: 1_000.0,
            tx_bytes: 500.0,
        };
        let (rx, tx) = compute_rate(Some(&prev), 130, 4_000.0, 2_000.0);
        assert_eq!(rx, Some(100.0));
        assert_eq!(tx, Some(50.0));

        // Counter reset after container restart
        assert_eq!(compute_rate(Some(&prev), 130, 100.0, 50.0), (None, None));
        assert_eq!(compute_rate(None, 130, 100.0, 50.0), (None, None));
    }

    #[test]
    fn aggregates_buckets_and_computes_summary() {
        let rows = vec![
            RawMetricRow {
                recorded_at: 120,
                online: true,
                cpu_percent: Some(20.0),
                memory_bytes: Some(1_000.0),
                memory_limit_bytes: Some(4_000.0),
                net_rx_rate: Some(100.0),
                net_tx_rate: Some(50.0),
                pids: Some(40),
                players: Some(2),
            },
            RawMetricRow {
                recorded_at: 150,
                online: true,
                cpu_percent: Some(40.0),
                memory_bytes: Some(2_000.0),
                memory_limit_bytes: Some(4_000.0),
                net_rx_rate: Some(300.0),
                net_tx_rate: Some(150.0),
                pids: Some(44),
                players: Some(5),
            },
            RawMetricRow {
                recorded_at: 240,
                online: false,
                cpu_percent: None,
                memory_bytes: None,
                memory_limit_bytes: None,
                net_rx_rate: None,
                net_tx_rate: None,
                pids: None,
                players: None,
            },
        ];

        let agg = aggregate_samples(&rows, 120);
        assert_eq!(agg.len(), 2);
        assert_eq!(agg[0].cpu_percent, Some(30.0));
        assert_eq!(agg[0].players, Some(5));
        assert_eq!(agg[0].pids, Some(44));
        assert!(!agg[1].online);

        let sum = summarize_samples(&agg);
        assert_eq!(sum.avg_cpu, 30.0);
        assert_eq!(sum.peak_cpu, 30.0);
        assert_eq!(sum.peak_players, 5);
        assert_eq!(sum.uptime_percent, 50.0);
        assert_eq!(sum.sample_count, 2);
    }
}
