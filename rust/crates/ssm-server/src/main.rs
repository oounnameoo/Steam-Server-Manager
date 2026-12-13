mod assets;
mod auth;
mod backups;
mod config;
mod db;
mod docker;
mod error;
mod files;
mod game_config;
mod metrics;
mod mods;
mod panel_link;
mod players;
mod progress;
mod pz_sandbox;
mod rcon;
mod routes;
mod servers;
mod steam_catalog;
mod templates;
mod tls;
mod world_reset;

use anyhow::Result;
use config::Config;
use db::Db;
use std::net::SocketAddr;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<()> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let cfg = Arc::new(Config::load());
    std::fs::create_dir_all(&cfg.data_dir)?;
    std::fs::create_dir_all(&cfg.backup_dir)?;
    std::fs::create_dir_all(cfg.servers_dir())?;

    let database = Db::open(&cfg.db_path)?;
    let db_conn = database.conn_arc();

    let link = Arc::new(
        panel_link::PanelLink::open(panel_link::LinkConfig::from_env("ssm"), &db_conn)
            .map_err(|e| anyhow::anyhow!(e.message))?,
    );
    let auth_store = auth::AuthStore::with_link(db_conn.clone(), !cfg.http_only, link);
    let server_store = servers::ServerStore::new(db_conn, cfg.clone());
    metrics::spawn_collector(server_store.clone());

    let app = routes::build_router(routes::AppState {
        auth: auth_store,
        servers: server_store,
    });

    let addr: SocketAddr = cfg.addr.parse()?;
    let mode = if cfg.http_only {
        "HTTP"
    } else if cfg.tls_redirect {
        "HTTPS, HTTP->HTTPS redirect enabled"
    } else {
        "HTTPS"
    };
    println!(
        "Steam Server Manager v{} listening on {} ({})",
        env!("CARGO_PKG_VERSION"),
        addr,
        mode
    );

    if cfg.http_only {
        let listener = tokio::net::TcpListener::bind(addr).await?;
        axum::serve(listener, app).await?;
    } else {
        let tls_cfg = tls::load_or_generate_tls(
            &cfg.data_dir,
            if cfg.tls_cert.is_empty() {
                None
            } else {
                Some(&cfg.tls_cert)
            },
            if cfg.tls_key.is_empty() {
                None
            } else {
                Some(&cfg.tls_key)
            },
            &cfg.tls_sans,
        )
        .await?;
        let acceptor = tls::TlsOrRedirectAcceptor::new(tls_cfg, cfg.tls_redirect, addr.port());
        axum_server::bind(addr)
            .acceptor(acceptor)
            .serve(app.into_make_service())
            .await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use serde_json::Value;
    use tempfile::TempDir;
    use tower::ServiceExt;

    fn test_app(tmp: &TempDir) -> axum::Router {
        let mut cfg = Config::load();
        cfg.data_dir = tmp.path().join("data");
        cfg.backup_dir = tmp.path().join("backups");
        cfg.db_path = tmp.path().join("ssm.db");
        cfg.http_only = true;
        cfg.docker_socket = "unix:///nonexistent/docker.sock".to_string();
        std::fs::create_dir_all(&cfg.data_dir).unwrap();
        std::fs::create_dir_all(&cfg.backup_dir).unwrap();
        std::fs::create_dir_all(cfg.servers_dir()).unwrap();

        let database = Db::open(&cfg.db_path).unwrap();
        let db_conn = database.conn_arc();
        let auth_store = auth::AuthStore::new(db_conn.clone(), false);
        let server_store = servers::ServerStore::new(db_conn, Arc::new(cfg));
        routes::build_router(routes::AppState {
            auth: auth_store,
            servers: server_store,
        })
    }

    #[tokio::test]
    async fn full_auth_totp_server_files_backup_flow() {
        let tmp = TempDir::new().unwrap();
        let app = test_app(&tmp);

        // 1. Onboarding required
        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/api/onboarding/status").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let v: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(v["onboarding_required"], true);

        // 2. Onboarding creates admin
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/onboarding")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"email":"admin@example.com","password":"password123"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let session_cookie = resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // 3. CSRF token
        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/api/auth/csrf").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let csrf_cookie = resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();
        let csrf_val: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        let csrf_token = csrf_val["csrf_token"].as_str().unwrap().to_string();
        let cookie_hdr = format!("{session_cookie}; {csrf_cookie}");

        // 4. Built-in templates include Project Zomboid, ARK, Palworld, Valheim, Custom
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/templates")
                    .header(header::COOKIE, &cookie_hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let tpls: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert!(tpls["templates"].as_array().unwrap().len() >= 6);

        // 5. Create Project Zomboid server
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/servers")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::from(r#"{"name":"Zomboid Main","template_id":"project_zomboid"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let srv: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        let srv_id = srv["id"].as_str().unwrap().to_string();
        assert_eq!(srv["steam_app_id"], "380870");

        // 6. Write, read, and download a config file
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/servers/{srv_id}/files/content"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::from(r#"{"path":"server.ini","content":"PVP=false\nMaxPlayers=16\n"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/servers/{srv_id}/files/download?path=server.ini"))
                    .header(header::COOKIE, &cookie_hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().get(header::CONTENT_LENGTH).is_some());
        let dl = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert!(String::from_utf8_lossy(&dl).contains("MaxPlayers=16"));

        // 7. Create backup and verify archive appears
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/servers/{srv_id}/backups"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::from(r#"{"name":"Pre-wipe"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::ACCEPTED);
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/servers/{srv_id}/backups"))
                    .header(header::COOKIE, &cookie_hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let blist: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(blist["backups"].as_array().unwrap().len(), 1);

        // 7b. Mods endpoint returns hint and empty mod list
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/servers/{srv_id}/mods"))
                    .header(header::COOKIE, &cookie_hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let mlist: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(mlist["hint"]["supports_workshop"], true);
        assert_eq!(mlist["hint"]["workshop_app_id"], "108600");
        assert!(mlist["mods"].as_array().unwrap().is_empty());

        // 7c. Game parameters endpoint updates Server Password in pzserver.ini and SandboxVars zombie spawning
        let sb_dir = tmp.path().join("data/servers").join(&srv_id).join("Zomboid/Server");
        std::fs::create_dir_all(&sb_dir).unwrap();
        let sb_path = sb_dir.join("pzserver_SandboxVars.lua");
        std::fs::write(
            &sb_path,
            "SandboxVars = {\n    VERSION = 6,\n    -- 1 = Insane\n    -- 4 = Normal\n    Zombies = 4,\n    ZombieConfig = {\n        RespawnHours = 0.0,\n    },\n}\n",
        )
        .unwrap();
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/servers/{srv_id}/config"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::from(
                        r#"{"values":{"Password":"join-secret","PublicName":"My Cozy PZ","MaxPlayers":"16","PVP":"false"},"sandbox_values":{"Zombies":"2","ZombieConfig.RespawnHours":"48.0"}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let cfg_res: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(cfg_res["exists"], true);
        assert_eq!(cfg_res["all_values"]["Password"], "join-secret");
        assert_eq!(cfg_res["all_values"]["PublicName"], "My Cozy PZ");
        assert_eq!(cfg_res["all_values"]["PVP"], "false");
        assert_eq!(cfg_res["sandbox"]["exists"], true);
        assert_eq!(cfg_res["sandbox"]["all_values"]["Zombies"], "2");
        assert_eq!(cfg_res["sandbox"]["all_values"]["ZombieConfig.RespawnHours"], "48.0");

        // 7d. Custom server logo upload -> fetch -> delete (reverts to Steam game artwork)
        let boundary = "----SSMLogoBoundary";
        let mut mp_body: Vec<u8> = Vec::new();
        mp_body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"icon.png\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        let tiny_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01";
        mp_body.extend_from_slice(tiny_png);
        mp_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/servers/{srv_id}/logo"))
                    .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::from(mp_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let logo_srv: Value =
            serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(logo_srv["has_custom_logo"], true);
        assert!(logo_srv["logo_url"].as_str().unwrap().starts_with(&format!("/api/servers/{srv_id}/logo?v=")));

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/servers/{srv_id}/logo"))
                    .header(header::COOKIE, &cookie_hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers().get(header::CONTENT_TYPE).unwrap(), "image/png");
        let got_png = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&got_png[..], tiny_png);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/servers/{srv_id}/logo"))
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let reset_srv: Value =
            serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(reset_srv["has_custom_logo"], false);
        assert!(reset_srv["logo_url"].as_str().unwrap().contains("/108600/header.jpg"));

        // 7e. Steam AppID database lookup auto-resolves client AppID -> dedicated server config
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/steam/lookup?input=251570")
                    .header(header::COOKIE, &cookie_hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let looked: Value =
            serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(looked["source"], "curated");
        assert_eq!(looked["steam_app_id"], "294420");
        assert_eq!(looked["matched_client_app_id"], true);
        assert!(!looked["ports"].as_array().unwrap().is_empty());

        // 7f. Metrics endpoint records initial sample and returns time-series payload
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/servers/{srv_id}/metrics?range=1h"))
                    .header(header::COOKIE, &cookie_hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let met: Value =
            serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(met["range"], "1h");
        assert_eq!(met["samples"].as_array().unwrap().len(), 1);
        assert_eq!(met["current"]["online"], false);

        // 8. TOTP 2FA enroll -> confirm -> login enforcement
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/totp/enroll")
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let enroll: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert!(enroll["qr_svg"].as_str().unwrap_or_default().contains("<svg"));
        let secret = enroll["secret"].as_str().unwrap().to_string();
        let code = auth::current_totp_code(&secret).unwrap();

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/totp/enroll/confirm")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::from(serde_json::json!({ "code": code }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let confirm: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(confirm["passwordless_totp"], true);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"email":"admin@example.com","password":"password123"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        let err: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(err["error"]["code"], "totp_required");

        // 8b. Toggling passwordless OFF blocks passwordless login, toggling ON allows it without password
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/totp/passwordless")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::from(r#"{"enabled":false}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(serde_json::json!({
                        "email": "admin@example.com",
                        "password": "",
                        "totp_code": code,
                    }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/totp/passwordless")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::from(r#"{"enabled":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let pwless: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(pwless["passwordless_totp"], true);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(serde_json::json!({
                        "email": "admin@example.com",
                        "password": "",
                        "totp_code": code,
                    }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // 8c. Disabling 2FA automatically disables passwordless TOTP, and failed attempts rate-limit
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/totp/disable")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &cookie_hdr)
                    .header("X-CSRF-Token", &csrf_token)
                    .body(Body::from(serde_json::json!({ "code": code }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let dis: Value = serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(dis["passwordless_totp"], false);

        for _ in 0..5 {
            let r = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/auth/login")
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(r#"{"email":"admin@example.com","password":"wrongpass"}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        }
        let limited = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"email":"admin@example.com","password":"wrongpass"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    }
}
