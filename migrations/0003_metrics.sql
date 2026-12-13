CREATE TABLE IF NOT EXISTS server_metrics (
    server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
    recorded_at INTEGER NOT NULL,
    online INTEGER NOT NULL,
    cpu_percent REAL,
    cpu_cores INTEGER NOT NULL DEFAULT 1,
    memory_bytes REAL,
    memory_limit_bytes REAL,
    net_rx_bytes REAL,
    net_tx_bytes REAL,
    net_rx_rate REAL,
    net_tx_rate REAL,
    block_read_bytes REAL,
    block_write_bytes REAL,
    pids INTEGER,
    players INTEGER,
    PRIMARY KEY (server_id, recorded_at)
);

CREATE INDEX IF NOT EXISTS idx_server_metrics_retention ON server_metrics(recorded_at);
