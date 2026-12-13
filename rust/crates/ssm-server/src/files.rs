use crate::error::ApiError;
use crate::servers::ServerStore;
use axum::{
    Json,
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path as StdPath, PathBuf};
use tokio_util::io::ReaderStream;

const MAX_EDIT_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB

#[derive(Debug, Serialize)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_directory: bool,
    pub size_bytes: u64,
    pub modified_at: String,
}

#[derive(Deserialize)]
pub struct PathQuery {
    #[serde(default)]
    pub path: String,
}

pub fn safe_resolve(root: &StdPath, rel: &str) -> Result<PathBuf, ApiError> {
    let mut normalized = PathBuf::new();
    for comp in StdPath::new(rel.trim_start_matches('/')).components() {
        match comp {
            Component::Normal(c) => normalized.push(c),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ApiError::bad_request("invalid path traversal"));
            }
        }
    }
    let joined = root.join(&normalized);
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    if joined.exists() {
        let canon = joined
            .canonicalize()
            .map_err(|_| ApiError::not_found("path not found"))?;
        if !canon.starts_with(&canon_root) {
            return Err(ApiError::forbidden("path escapes server directory"));
        }
        return Ok(canon);
    }
    // The target does not exist yet: check the deepest ancestor that does, so a
    // symlinked folder several levels up cannot redirect a new file or mkdir.
    let mut probe = Some(joined.as_path());
    while let Some(dir) = probe {
        if dir
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
            && !dir.exists()
        {
            return Err(ApiError::forbidden("path escapes server directory"));
        }
        if dir.exists() {
            let canon_dir = dir
                .canonicalize()
                .map_err(|_| ApiError::bad_request("invalid parent directory"))?;
            if !canon_dir.starts_with(&canon_root) {
                return Err(ApiError::forbidden("path escapes server directory"));
            }
            break;
        }
        if !dir.starts_with(root) {
            break;
        }
        probe = dir.parent();
    }
    Ok(joined)
}

fn build_content_disposition(filename: &str) -> String {
    let ascii_fallback: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let fallback = if ascii_fallback.is_empty() {
        "download".to_string()
    } else {
        ascii_fallback
    };
    let encoded = urlencoding::encode(filename);
    format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

pub async fn handle_list_files(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Query(q): Query<PathQuery>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let root = store.ensure_server_dir(&id)?;
    let target = safe_resolve(&root, &q.path)?;
    if !target.is_dir() {
        return Err(ApiError::not_found("directory not found"));
    }

    let clean_rel = q.path.trim().trim_matches('/');
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&target)? {
        let entry = entry?;
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().to_string();
        let rel_path = if clean_rel.is_empty() {
            name.clone()
        } else {
            format!("{clean_rel}/{name}")
        };
        let modified_at = meta
            .modified()
            .ok()
            .map(DateTime::<Utc>::from)
            .map(|d| d.to_rfc3339())
            .unwrap_or_default();
        entries.push(FileEntry {
            name,
            path: rel_path,
            is_directory: meta.is_dir(),
            size_bytes: if meta.is_dir() { 0 } else { meta.len() },
            modified_at,
        });
    }
    entries.sort_by(|a, b| {
        b.is_directory
            .cmp(&a.is_directory)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(Json(serde_json::json!({
        "path": clean_rel,
        "entries": entries,
    })))
}

pub async fn handle_read_file(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Query(q): Query<PathQuery>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let root = store.ensure_server_dir(&id)?;
    let target = safe_resolve(&root, &q.path)?;
    let meta = std::fs::metadata(&target).map_err(|_| ApiError::not_found("file not found"))?;
    if meta.is_dir() {
        return Err(ApiError::bad_request("cannot read a directory as text"));
    }
    if meta.len() > MAX_EDIT_BYTES {
        return Err(ApiError::bad_request(
            "file is larger than 2 MiB; download it instead",
        ));
    }
    let bytes = tokio::fs::read(&target).await?;
    let content = String::from_utf8(bytes)
        .map_err(|_| ApiError::bad_request("file is binary and cannot be edited as text"))?;
    Ok(Json(serde_json::json!({
        "path": q.path.trim_matches('/'),
        "content": content,
    })))
}

#[derive(Deserialize)]
pub struct WriteFileReq {
    pub path: String,
    pub content: String,
}

pub async fn handle_write_file(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Json(req): Json<WriteFileReq>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let root = store.ensure_server_dir(&id)?;
    let target = safe_resolve(&root, &req.path)?;
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&target, req.content.as_bytes()).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct MkdirReq {
    pub path: String,
}

pub async fn handle_mkdir(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Json(req): Json<MkdirReq>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let root = store.ensure_server_dir(&id)?;
    let target = safe_resolve(&root, &req.path)?;
    tokio::fs::create_dir_all(&target).await?;
    Ok((StatusCode::CREATED, Json(serde_json::json!({ "ok": true }))))
}

pub async fn handle_delete_file(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Query(q): Query<PathQuery>,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    if q.path.trim().trim_matches('/').is_empty() {
        return Err(ApiError::bad_request("cannot delete server root directory"));
    }
    let root = store.ensure_server_dir(&id)?;
    let target = safe_resolve(&root, &q.path)?;
    if !target.exists() {
        return Err(ApiError::not_found("file or directory not found"));
    }
    if target.is_dir() {
        tokio::fs::remove_dir_all(&target).await?;
    } else {
        tokio::fs::remove_file(&target).await?;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn handle_download_file(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Query(q): Query<PathQuery>,
) -> Result<Response, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let root = store.ensure_server_dir(&id)?;
    let target = safe_resolve(&root, &q.path)?;
    let meta = tokio::fs::metadata(&target)
        .await
        .map_err(|_| ApiError::not_found("file not found"))?;
    if meta.is_dir() {
        return Err(ApiError::bad_request("cannot download a directory directly"));
    }
    let file = tokio::fs::File::open(&target)
        .await
        .map_err(|_| ApiError::not_found("file not found"))?;
    let fname = target
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "download".to_string());
    let mime = mime_guess::from_path(&target).first_or_octet_stream();
    let stream = ReaderStream::with_capacity(file, 64 * 1024);

    let mut resp = Response::new(Body::from_stream(stream));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime.as_ref())
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    resp.headers_mut().insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&meta.len().to_string()).unwrap(),
    );
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&build_content_disposition(&fname))
            .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    Ok(resp)
}

pub async fn handle_upload_file(
    State(store): State<ServerStore>,
    Path(id): Path<String>,
    Query(q): Query<PathQuery>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, ApiError> {
    if store.get_server_raw(&id)?.is_none() {
        return Err(ApiError::not_found("server not found"));
    }
    let root = store.ensure_server_dir(&id)?;
    let base_dir = safe_resolve(&root, &q.path)?;
    tokio::fs::create_dir_all(&base_dir).await?;

    let mut uploaded = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("invalid multipart upload: {e}")))?
    {
        let Some(fname) = field.file_name().map(ToString::to_string) else {
            continue;
        };
        let clean_name = StdPath::new(&fname)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if clean_name.is_empty() {
            continue;
        }
        let rel = if q.path.trim().trim_matches('/').is_empty() {
            clean_name.clone()
        } else {
            format!("{}/{clean_name}", q.path.trim().trim_matches('/'))
        };
        let dest = safe_resolve(&root, &rel)?;
        let data = field
            .bytes()
            .await
            .map_err(|e| ApiError::bad_request(format!("read uploaded file: {e}")))?;
        tokio::fs::write(&dest, &data).await?;
        uploaded.push(clean_name);
    }

    Ok((StatusCode::CREATED, Json(serde_json::json!({ "uploaded": uploaded }))))
}

#[cfg(all(test, unix))]
mod tests {
    use super::safe_resolve;

    #[test]
    fn safe_resolve_blocks_traversal_and_symlink_escapes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(root.join("Config")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
        std::os::unix::fs::symlink(tmp.path().join("missing"), root.join("dangling")).unwrap();

        assert!(safe_resolve(&root, "../outside").is_err());
        assert!(safe_resolve(&root, "escape").is_err());
        assert!(safe_resolve(&root, "escape/new.ini").is_err());
        assert!(safe_resolve(&root, "escape/deep/nested/new.ini").is_err());
        assert!(safe_resolve(&root, "dangling").is_err());
        assert!(safe_resolve(&root, "Config/server.ini").is_ok());
        assert!(safe_resolve(&root, "Config/new/dir/a.ini").is_ok());
    }
}
