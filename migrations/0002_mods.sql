CREATE TABLE IF NOT EXISTS server_mods (
    id              TEXT PRIMARY KEY,
    server_id       TEXT NOT NULL,
    source          TEXT NOT NULL DEFAULT 'workshop',
    workshop_id     TEXT NOT NULL DEFAULT '',
    mod_ids         TEXT NOT NULL DEFAULT '[]',
    title           TEXT NOT NULL,
    description     TEXT NOT NULL DEFAULT '',
    preview_url     TEXT NOT NULL DEFAULT '',
    file_size       INTEGER NOT NULL DEFAULT 0,
    enabled         INTEGER NOT NULL DEFAULT 1,
    installed_path  TEXT NOT NULL DEFAULT '',
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_server_mods_server ON server_mods(server_id);
