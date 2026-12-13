CREATE TABLE IF NOT EXISTS users (
    id            TEXT PRIMARY KEY,
    email         TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    totp_secret   TEXT NOT NULL DEFAULT '',
    totp_enabled  INTEGER NOT NULL DEFAULT 0,
    role          TEXT NOT NULL DEFAULT 'administrator',
    disabled      INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    id          TEXT PRIMARY KEY,
    user_id     TEXT NOT NULL,
    token_hash  TEXT NOT NULL UNIQUE,
    expires_at  TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);

CREATE TABLE IF NOT EXISTS servers (
    id                 TEXT PRIMARY KEY,
    name               TEXT NOT NULL,
    template_id        TEXT NOT NULL,
    game_name          TEXT NOT NULL,
    steam_app_id       TEXT NOT NULL DEFAULT '',
    steam_branch       TEXT NOT NULL DEFAULT '',
    workshop_app_id    TEXT NOT NULL DEFAULT '',
    workshop_ids       TEXT NOT NULL DEFAULT '[]',
    docker_image       TEXT NOT NULL,
    data_mount         TEXT NOT NULL DEFAULT '/data',
    start_command      TEXT NOT NULL DEFAULT '',
    stop_signal        TEXT NOT NULL DEFAULT 'SIGTERM',
    stop_command       TEXT NOT NULL DEFAULT '',
    ports_json         TEXT NOT NULL DEFAULT '[]',
    env_json           TEXT NOT NULL DEFAULT '{}',
    memory_mb          INTEGER NOT NULL DEFAULT 4096,
    cpu_limit          REAL NOT NULL DEFAULT 0.0,
    rcon_port          INTEGER NOT NULL DEFAULT 0,
    rcon_password      TEXT NOT NULL DEFAULT '',
    steam_username     TEXT NOT NULL DEFAULT 'anonymous',
    auto_update        INTEGER NOT NULL DEFAULT 0,
    auto_start         INTEGER NOT NULL DEFAULT 0,
    container_id       TEXT NOT NULL DEFAULT '',
    installed          INTEGER NOT NULL DEFAULT 0,
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS backups (
    id          TEXT PRIMARY KEY,
    server_id   TEXT NOT NULL,
    name        TEXT NOT NULL,
    filename    TEXT NOT NULL,
    size_bytes  INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL,
    FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_backups_server ON backups(server_id);
