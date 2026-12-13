CREATE TABLE IF NOT EXISTS server_players (
    id             TEXT PRIMARY KEY,
    server_id      TEXT NOT NULL,
    player_key     TEXT NOT NULL,
    name           TEXT NOT NULL,
    steam_id       TEXT NOT NULL DEFAULT '',
    character_name TEXT NOT NULL DEFAULT '',
    role           TEXT NOT NULL DEFAULT '',
    world          TEXT NOT NULL DEFAULT '',
    pos_x          REAL,
    pos_y          REAL,
    pos_z          REAL,
    is_dead        INTEGER NOT NULL DEFAULT 0,
    is_banned      INTEGER NOT NULL DEFAULT 0,
    ban_reason     TEXT NOT NULL DEFAULT '',
    online_now     INTEGER NOT NULL DEFAULT 0,
    session_count  INTEGER NOT NULL DEFAULT 0,
    first_seen_at  TEXT NOT NULL,
    last_seen_at   TEXT NOT NULL,
    notes          TEXT NOT NULL DEFAULT '',
    FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE,
    UNIQUE (server_id, player_key)
);

CREATE INDEX IF NOT EXISTS idx_server_players_server
    ON server_players(server_id, online_now DESC, last_seen_at DESC);
