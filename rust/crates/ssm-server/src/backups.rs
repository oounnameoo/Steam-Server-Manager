use crate::error::ApiError;
use crate::servers::ServerStore;
use axum::{
    Json,
    body::Body,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::Utc;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::{Component, Path as StdPath, PathBuf};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct BackupRecord {
    pub id: String,
    pub server_id: String,
    pub name: String,
    pub filename: String,
    pub size_bytes: u64,
    pub created_at: String,
}

fn collect_files_recursive(dir: &StdPath, base: &StdPath, out: &mut Vec<(PathBuf, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_files_recursive(&p, base, out);
        } else if meta.is_file()
            && let Ok(rel) = p.strip_prefix(base).map(PathBuf::from)
        {
            out.push((p, rel));
        }
    }
}

pub async fn handle_list_backups(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let conn = store.db.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT id, server_id, name, filename, size_bytes, created_at
         FROM backups WHERE server_id = ?1 ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map(params![id], |r| {
        Ok(BackupRecord {
            id: r.get(0)?,
            server_id: r.get(1)?,
            name: r.get(2)?,
            filename: r.get(3)?,
            size_bytes: r.get::<_, i64>(4)? as u64,
            created_at: r.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(Json(serde_json::json!({ "backups": out })))
}

#[derive(Deserialize, Default)]
pub struct CreateBackupReq {
    #[serde(default)]
    pub name: String,
}

pub async fn handle_create_backup(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<impl IntoResponse, ApiError> {
    let Some(srv) = store.get_server_raw(&id)? else {
        return Err(ApiError::not_found("server not found"));
    };
    if store.progress.get(&id).is_some_and(|p| p.active) {
        return Err(ApiError::conflict(
            "task_active",
            "another task is already running for this server",
        ));
    }
    let req: CreateBackupReq = if body.is_empty() {
        CreateBackupReq::default()
    } else {
        serde_json::from_slice(&body).unwrap_or_default()
    };

    let backup_id = Uuid::new_v4().to_string();
    let now = Utc::now();
    let label = if req.name.trim().is_empty() {
        format!("{} {}", srv.name, now.format("%Y-%m-%d %H:%M"))
    } else {
        req.name.trim().to_string()
    };
    let filename = format!("{}_{}.tar.gz", &id[..8.min(id.len())], now.format("%Y%m%d_%H%M%S"));
    let backup_path = store.cfg.backup_dir.join(&filename);
    let src_dir = store.ensure_server_dir(&id)?;
    let _ = std::fs::create_dir_all(&store.cfg.backup_dir);

    let store_clone = store.clone();
    let sid = id.clone();
    let b_id = backup_id.clone();
    let b_name = label.clone();
    let b_file = filename.clone();
    let created_at = now.to_rfc3339();

    tokio::task::spawn_blocking(move || {
        store_clone.progress.update(
            &sid,
            "backup",
            "scanning",
            "Scanning server files...",
            5.0,
            0,
            0,
            true,
        );
        let mut files = Vec::new();
        collect_files_recursive(&src_dir, &src_dir, &mut files);
        let total = files.len().max(1) as u64;

        let res: Result<u64, String> = (|| {
            let out_file = File::create(&backup_path).map_err(|e| e.to_string())?;
            let enc = GzEncoder::new(out_file, Compression::fast());
            let mut tar = tar::Builder::new(enc);
            for (idx, (abs, rel)) in files.iter().enumerate() {
                let _ = tar.append_path_with_name(abs, rel);
                if idx % 20 == 0 || idx + 1 == files.len() {
                    let done = (idx + 1) as u64;
                    let pct = 5.0 + (done as f64 / total as f64) * 93.0;
                    store_clone.progress.update(
                        &sid,
                        "backup",
                        "archiving",
                        format!("Archiving file {done} of {total}..."),
                        pct,
                        done,
                        total,
                        true,
                    );
                }
            }
            let enc = tar.into_inner().map_err(|e| e.to_string())?;
            enc.finish().map_err(|e| e.to_string())?;
            let size = std::fs::metadata(&backup_path).map(|m| m.len()).unwrap_or(0);
            Ok(size)
        })();

        match res {
            Ok(size_bytes) => {
                let conn = store_clone.db.lock().unwrap();
                let _ = conn.execute(
                    "INSERT INTO backups (id, server_id, name, filename, size_bytes, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![b_id, sid, b_name, b_file, size_bytes as i64, created_at],
                );
                store_clone
                    .progress
                    .finish(&sid, "backup", "Backup archive created.");
            }
            Err(err) => {
                let _ = std::fs::remove_file(&backup_path);
                store_clone
                    .progress
                    .fail(&sid, "backup", format!("Backup failed: {err}"));
            }
        }
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({ "id": backup_id, "name": label, "filename": filename })),
    ))
}

pub async fn handle_download_backup(
    State(store): State<ServerStore>,
    Path(backup_id): Path<String>,
) -> Result<Response, ApiError> {
    let filename: String = {
        let conn = store.db.lock().unwrap();
        conn.query_row(
            "SELECT filename FROM backups WHERE id = ?1",
            params![backup_id],
            |r| r.get(0),
        )
        .map_err(|_| ApiError::not_found("backup not found"))?
    };
    let path = store.cfg.backup_dir.join(&filename);
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|_| ApiError::not_found("backup file missing on disk"))?;
    let file = tokio::fs::File::open(&path).await?;
    let stream = ReaderStream::with_capacity(file, 64 * 1024);

    let mut resp = Response::new(Body::from_stream(stream));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/gzip"),
    );
    resp.headers_mut().insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&meta.len().to_string()).unwrap(),
    );
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

pub async fn handle_restore_backup(
    State(store): State<ServerStore>,
    Path(backup_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let (server_id, filename): (String, String) = {
        let conn = store.db.lock().unwrap();
        conn.query_row(
            "SELECT server_id, filename FROM backups WHERE id = ?1",
            params![backup_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| ApiError::not_found("backup not found"))?
    };
    let archive_path = store.cfg.backup_dir.join(&filename);
    if !archive_path.is_file() {
        return Err(ApiError::not_found("backup archive missing on disk"));
    }
    let dest_dir = store.ensure_server_dir(&server_id)?;
    let store_clone = store.clone();
    let sid = server_id.clone();

    tokio::task::spawn_blocking(move || {
        store_clone.progress.update(
            &sid,
            "restore",
            "extracting",
            "Restoring backup archive...",
            20.0,
            0,
            0,
            true,
        );
        let res: Result<(), String> = (|| {
            let f = File::open(&archive_path).map_err(|e| e.to_string())?;
            let dec = GzDecoder::new(f);
            let mut archive = tar::Archive::new(dec);
            for entry in archive.entries().map_err(|e| e.to_string())? {
                let mut entry = entry.map_err(|e| e.to_string())?;
                let rel = entry.path().map_err(|e| e.to_string())?.into_owned();
                if rel
                    .components()
                    .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
                {
                    continue;
                }
                // `unpack_in` refuses to write through symlinks that earlier
                // entries planted, so an archive cannot escape `dest_dir`.
                let _ = entry.unpack_in(&dest_dir);
            }
            Ok(())
        })();

        match res {
            Ok(()) => store_clone
                .progress
                .finish(&sid, "restore", "Backup restored cleanly."),
            Err(e) => store_clone
                .progress
                .fail(&sid, "restore", format!("Restore failed: {e}")),
        }
    });

    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "started": true }))))
}

pub async fn handle_delete_backup(
    State(store): State<ServerStore>,
    Path(backup_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let filename: String = {
        let conn = store.db.lock().unwrap();
        conn.query_row(
            "SELECT filename FROM backups WHERE id = ?1",
            params![backup_id],
            |r| r.get(0),
        )
        .map_err(|_| ApiError::not_found("backup not found"))?
    };
    {
        let conn = store.db.lock().unwrap();
        conn.execute("DELETE FROM backups WHERE id = ?1", params![backup_id])?;
    }
    let _ = std::fs::remove_file(store.cfg.backup_dir.join(filename));
    Ok(Json(serde_json::json!({ "ok": true })))
}
