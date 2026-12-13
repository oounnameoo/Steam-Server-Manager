use crate::{assets, auth, backups, files, game_config, metrics, mods, players, servers, steam_catalog, world_reset};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, patch, post},
};

#[derive(Clone)]
pub struct AppState {
    pub auth: auth::AuthStore,
    pub servers: servers::ServerStore,
}

impl axum::extract::FromRef<AppState> for auth::AuthStore {
    fn from_ref(s: &AppState) -> Self {
        s.auth.clone()
    }
}

impl axum::extract::FromRef<AppState> for servers::ServerStore {
    fn from_ref(s: &AppState) -> Self {
        s.servers.clone()
    }
}

pub fn build_router(state: AppState) -> Router {
    let auth_state = state.auth.clone();
    Router::new()
        .route("/api/health", get(auth::handle_health))
        // Auth & 2FA
        .route("/api/auth/csrf", get(auth::handle_csrf))
        .route("/api/onboarding/status", get(auth::handle_onboarding_status))
        .route("/api/onboarding", post(auth::handle_onboarding))
        .route("/api/auth/login", post(auth::handle_login))
        .route("/api/auth/login/methods", post(auth::handle_login_methods))
        .route("/api/auth/logout", post(auth::handle_logout))
        .route("/api/auth/link", get(auth::handle_link_status))
        .route("/api/auth/sso/ticket", post(auth::handle_sso_ticket))
        .route("/api/auth/sso/exchange", post(auth::handle_sso_exchange))
        .route("/api/auth/me", get(auth::handle_me).patch(auth::handle_update_account))
        .route("/api/auth/totp", get(auth::handle_totp_status))
        .route("/api/auth/totp/enroll", post(auth::handle_totp_enroll))
        .route("/api/auth/totp/enroll/confirm", post(auth::handle_totp_confirm))
        .route("/api/auth/totp/disable", post(auth::handle_totp_disable))
        .route("/api/auth/totp/passwordless", post(auth::handle_totp_passwordless))
        // Templates & System
        .route("/api/templates", get(servers::handle_list_templates))
        .route("/api/steam/lookup", get(steam_catalog::handle_steam_lookup))
        .route("/api/system/capacity", get(servers::handle_host_capacity))
        // Servers
        .route(
            "/api/servers",
            get(servers::handle_list_servers).post(servers::handle_create_server),
        )
        .route(
            "/api/servers/{id}",
            get(servers::handle_get_server)
                .patch(servers::handle_update_server)
                .delete(servers::handle_delete_server),
        )
        .route(
            "/api/servers/{id}/logo",
            get(servers::handle_get_server_logo)
                .post(servers::handle_upload_server_logo)
                .delete(servers::handle_delete_server_logo)
                .layer(DefaultBodyLimit::max(4 * 1024 * 1024)),
        )
        .route("/api/servers/{id}/install", post(servers::handle_install_server))
        .route("/api/servers/{id}/start", post(servers::handle_start_server))
        .route("/api/servers/{id}/stop", post(servers::handle_stop_server))
        .route("/api/servers/{id}/kill", post(servers::handle_kill_server))
        .route("/api/servers/{id}/restart", post(servers::handle_restart_server))
        .route("/api/servers/{id}/world/reset", post(world_reset::handle_reset_world))
        .route("/api/servers/{id}/stats", get(servers::handle_server_stats))
        .route("/api/servers/{id}/metrics", get(metrics::handle_get_metrics))
        .route(
            "/api/servers/{id}/metrics/sample",
            post(metrics::handle_sample_metrics_now),
        )
        .route("/api/servers/{id}/console", get(servers::handle_console_tail))
        .route("/api/servers/{id}/console/stream", get(servers::handle_console_stream))
        .route("/api/servers/{id}/rcon", post(servers::handle_rcon_command))
        .route("/api/servers/{id}/players", get(players::handle_list_players))
        .route("/api/servers/{id}/players/sync", post(players::handle_sync_players))
        .route("/api/servers/{id}/players/action", post(players::handle_player_action))
        .route(
            "/api/servers/{id}/players/{player_id}",
            patch(players::handle_update_player).delete(players::handle_delete_player),
        )
        .route(
            "/api/servers/{id}/config",
            get(game_config::handle_get_game_config).put(game_config::handle_save_game_config),
        )
        .route("/api/servers/{id}/task", get(servers::handle_task_progress))
        .route("/api/servers/{id}/task/events", get(servers::handle_task_events))
        // Mods & Steam Workshop
        .route("/api/servers/{id}/mods", get(mods::handle_list_mods))
        .route("/api/servers/{id}/mods/lookup", post(mods::handle_workshop_lookup))
        .route("/api/servers/{id}/mods/workshop", post(mods::handle_add_workshop_mods))
        .route("/api/servers/{id}/mods/sync", post(mods::handle_sync_mods))
        .route(
            "/api/servers/{id}/mods/upload",
            post(mods::handle_upload_mod).layer(DefaultBodyLimit::max(512 * 1024 * 1024)),
        )
        .route(
            "/api/servers/{id}/mods/{mod_id}",
            patch(mods::handle_update_mod).delete(mods::handle_delete_mod),
        )
        // Files
        .route("/api/servers/{id}/files", get(files::handle_list_files).delete(files::handle_delete_file))
        .route(
            "/api/servers/{id}/files/content",
            get(files::handle_read_file).put(files::handle_write_file),
        )
        .route("/api/servers/{id}/files/mkdir", post(files::handle_mkdir))
        .route("/api/servers/{id}/files/download", get(files::handle_download_file))
        .route(
            "/api/servers/{id}/files/upload",
            post(files::handle_upload_file).layer(DefaultBodyLimit::max(512 * 1024 * 1024)),
        )
        // Backups
        .route(
            "/api/servers/{id}/backups",
            get(backups::handle_list_backups).post(backups::handle_create_backup),
        )
        .route("/api/backups/{id}/download", get(backups::handle_download_backup))
        .route("/api/backups/{id}/restore", post(backups::handle_restore_backup))
        .route("/api/backups/{id}", delete(backups::handle_delete_backup))
        .fallback(assets::serve_spa)
        .layer(middleware::from_fn_with_state(auth_state, auth::auth_middleware))
        .with_state(state)
}
