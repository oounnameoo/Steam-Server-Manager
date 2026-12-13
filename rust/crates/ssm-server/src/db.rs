use anyhow::{Context, Result};
use rusqlite::Connection;
use std::path::Path;
use std::sync::{Arc, Mutex};

const MIGRATION_0001: &str = include_str!("../../../../migrations/0001_init.sql");
const MIGRATION_0002: &str = include_str!("../../../../migrations/0002_mods.sql");
const MIGRATION_0003: &str = include_str!("../../../../migrations/0003_metrics.sql");
const MIGRATION_0004: &str = include_str!("../../../../migrations/0004_passwordless_totp.sql");
const MIGRATION_0005: &str = include_str!("../../../../migrations/0005_players.sql");

pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).context("create database directory")?;
        }
        let conn = Connection::open(path).context("open sqlite database")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.execute_batch(MIGRATION_0001)
            .context("apply initial sqlite schema")?;
        conn.execute_batch(MIGRATION_0002)
            .context("apply mods sqlite schema")?;
        conn.execute_batch(MIGRATION_0003)
            .context("apply metrics sqlite schema")?;
        let has_pwless: bool = conn
            .query_row(
                "SELECT COUNT(1) > 0 FROM pragma_table_info('users') WHERE name = 'passwordless_totp'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if !has_pwless {
            conn.execute_batch(MIGRATION_0004)
                .context("apply passwordless totp sqlite migration")?;
        }
        conn.execute_batch(MIGRATION_0005)
            .context("apply players sqlite schema")?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn conn_arc(&self) -> Arc<Mutex<Connection>> {
        self.conn.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn opens_and_applies_schema() {
        let tmp = TempDir::new().unwrap();
        let db = Db::open(&tmp.path().join("test.db")).unwrap();
        let conn = db.conn_arc();
        let conn = conn.lock().unwrap();
        let tables: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('users','sessions','servers','backups','server_mods','server_metrics','server_players')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 7);
    }
}
