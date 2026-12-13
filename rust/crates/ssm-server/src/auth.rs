use crate::error::ApiError;
use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};
use axum::{
    Json,
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

pub const SESSION_COOKIE_NAME: &str = "ssm_session";
pub const SESSION_HTTP_COOKIE_NAME: &str = "ssm_session_http";
pub const SESSION_COOKIE_NAMES: &[&str] = &[SESSION_COOKIE_NAME, SESSION_HTTP_COOKIE_NAME];
pub const CSRF_COOKIE_NAME: &str = "ssm_csrf";
pub const CSRF_HTTP_COOKIE_NAME: &str = "ssm_csrf_http";
pub const CSRF_COOKIE_NAMES: &[&str] = &[CSRF_COOKIE_NAME, CSRF_HTTP_COOKIE_NAME];
pub const CSRF_HEADER_NAME: &str = "x-csrf-token";
pub const MIN_PASSWORD_LEN: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub email: String,
    #[serde(skip_serializing)]
    pub password_hash: String,
    #[serde(skip_serializing)]
    pub totp_secret: String,
    pub totp_enabled: bool,
    pub passwordless_totp: bool,
    pub role: String,
    pub disabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

pub fn hash_password(password: &str) -> Result<String, ApiError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| ApiError::internal(format!("hash password: {e}")))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn hash_token(raw: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn generate_random_hex(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

#[derive(Clone)]
pub struct AuthStore {
    pub db: Arc<Mutex<Connection>>,
    pub secure_cookies: bool,
    pub link: Arc<crate::panel_link::PanelLink>,
    pub failed_logins: Arc<Mutex<HashMap<String, (u32, i64)>>>,
}

impl AuthStore {
    #[allow(dead_code)]
    pub fn new(db: Arc<Mutex<Connection>>, secure_cookies: bool) -> Self {
        Self {
            db,
            secure_cookies,
            link: Arc::new(crate::panel_link::PanelLink::disabled("ssm")),
            failed_logins: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn with_link(
        db: Arc<Mutex<Connection>>,
        secure_cookies: bool,
        link: Arc<crate::panel_link::PanelLink>,
    ) -> Self {
        Self {
            db,
            secure_cookies,
            link,
            failed_logins: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn check_login_rate_limit(&self, key: &str) -> Result<(), ApiError> {
        let now = Utc::now().timestamp();
        let mut map = self.failed_logins.lock().unwrap();
        if let Some((_count, locked_until)) = map.get(key).copied() {
            if now < locked_until {
                return Err(ApiError::new(
                    StatusCode::TOO_MANY_REQUESTS,
                    "rate_limited",
                    "too many failed sign-in attempts; please wait 60 seconds and try again",
                ));
            }
            if locked_until > 0 && now >= locked_until {
                map.remove(key);
            }
        }
        Ok(())
    }

    pub fn record_failed_login(&self, key: &str) {
        let now = Utc::now().timestamp();
        let mut map = self.failed_logins.lock().unwrap();
        let entry = map.entry(key.to_string()).or_insert((0, 0));
        if entry.1 > 0 && now >= entry.1 {
            *entry = (1, 0);
        } else {
            entry.0 += 1;
            if entry.0 >= 5 {
                entry.1 = now + 60;
            }
        }
    }

    pub fn clear_failed_login(&self, key: &str) {
        self.failed_logins.lock().unwrap().remove(key);
    }

    pub fn user_count(&self) -> Result<i64, ApiError> {
        self.link.sync_if_needed(&self.db)?;
        let conn = self.db.lock().unwrap();
        let count: i64 = conn.query_row("SELECT COUNT(1) FROM users", [], |r| r.get(0))?;
        Ok(count)
    }

    pub fn create_first_user(&self, email: &str, password_hash: &str) -> Result<User, ApiError> {
        let email = email.trim().to_lowercase();
        let now = Utc::now().to_rfc3339();
        let id = Uuid::new_v4().to_string();

        let conn = self.db.lock().unwrap();
        let count: i64 = conn.query_row("SELECT COUNT(1) FROM users", [], |r| r.get(0))?;
        if count > 0 {
            return Err(ApiError::conflict("onboarding_complete", "an administrator already exists"));
        }
        conn.execute(
            "INSERT INTO users (id, email, password_hash, totp_secret, totp_enabled, role, disabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, '', 0, 'administrator', 0, ?4, ?5)",
            params![id, email, password_hash, now, now],
        )?;
        drop(conn);
        self.get_user_by_id(&id)?
            .ok_or_else(|| ApiError::internal("created user missing"))
    }

    pub fn get_user_by_email(&self, email: &str) -> Result<Option<User>, ApiError> {
        self.link.sync_if_needed(&self.db)?;
        let email = email.trim().to_lowercase();
        let conn = self.db.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, email, password_hash, totp_secret, totp_enabled, COALESCE(passwordless_totp, 0), role, disabled, created_at, updated_at
             FROM users WHERE email = ?1",
        )?;
        stmt.query_row(params![email], row_to_user)
            .optional()
            .map_err(Into::into)
    }

    pub fn get_user_by_id(&self, id: &str) -> Result<Option<User>, ApiError> {
        self.link.sync_if_needed(&self.db)?;
        let conn = self.db.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, email, password_hash, totp_secret, totp_enabled, COALESCE(passwordless_totp, 0), role, disabled, created_at, updated_at
             FROM users WHERE id = ?1",
        )?;
        stmt.query_row(params![id], row_to_user)
            .optional()
            .map_err(Into::into)
    }

    pub fn create_session(&self, user_id: &str) -> Result<String, ApiError> {
        let raw = generate_random_hex(32);
        let hash = hash_token(&raw);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let expires = now + Duration::days(7);

        let conn = self.db.lock().unwrap();
        conn.execute(
            "INSERT INTO sessions (id, user_id, token_hash, expires_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, user_id, hash, expires.to_rfc3339(), now.to_rfc3339()],
        )?;
        Ok(raw)
    }

    pub fn validate_session(&self, raw_token: &str) -> Result<Option<User>, ApiError> {
        let hash = hash_token(raw_token);
        let row: Option<(String, String)> = {
            let conn = self.db.lock().unwrap();
            conn.query_row(
                "SELECT user_id, expires_at FROM sessions WHERE token_hash = ?1",
                params![hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
        };
        let Some((user_id, expires_at)) = row else {
            return Ok(None);
        };
        let Ok(exp) = DateTime::parse_from_rfc3339(&expires_at) else {
            return Ok(None);
        };
        if Utc::now() > exp.with_timezone(&Utc) {
            return Ok(None);
        }
        let Some(user) = self.get_user_by_id(&user_id)? else {
            return Ok(None);
        };
        if user.disabled {
            return Ok(None);
        }
        Ok(Some(user))
    }

    pub fn delete_session(&self, raw_token: &str) -> Result<(), ApiError> {
        let hash = hash_token(raw_token);
        let conn = self.db.lock().unwrap();
        conn.execute("DELETE FROM sessions WHERE token_hash = ?1", params![hash])?;
        Ok(())
    }

    pub fn should_set_secure_cookie(&self, req_headers: &HeaderMap) -> bool {
        if let Some(proto) = req_headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
        {
            let proto = proto.trim();
            if proto.eq_ignore_ascii_case("https") {
                return true;
            }
            if proto.eq_ignore_ascii_case("http") {
                return false;
            }
        }
        for hdr in [header::ORIGIN, header::REFERER] {
            if let Some(val) = req_headers.get(hdr).and_then(|v| v.to_str().ok()) {
                let lower = val.trim().to_ascii_lowercase();
                if lower.starts_with("http://") {
                    return false;
                }
                if lower.starts_with("https://") {
                    return true;
                }
            }
        }
        self.secure_cookies
    }

    pub fn build_session_cookie_for(
        &self,
        req_headers: &HeaderMap,
        raw_token: &str,
        max_age_secs: i64,
    ) -> String {
        if self.should_set_secure_cookie(req_headers) {
            format!(
                "{SESSION_COOKIE_NAME}={raw_token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}; Secure"
            )
        } else {
            format!(
                "{SESSION_HTTP_COOKIE_NAME}={raw_token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}"
            )
        }
    }

    pub fn build_csrf_cookie_for(&self, req_headers: &HeaderMap, token: &str) -> String {
        if self.should_set_secure_cookie(req_headers) {
            format!("{CSRF_COOKIE_NAME}={token}; Path=/; SameSite=Lax; Secure")
        } else {
            format!("{CSRF_HTTP_COOKIE_NAME}={token}; Path=/; SameSite=Lax")
        }
    }
}

fn row_to_user(row: &rusqlite::Row) -> rusqlite::Result<User> {
    Ok(User {
        id: row.get(0)?,
        email: row.get(1)?,
        password_hash: row.get(2)?,
        totp_secret: row.get(3)?,
        totp_enabled: row.get::<_, i64>(4)? != 0,
        passwordless_totp: row.get::<_, i64>(5)? != 0,
        role: row.get(6)?,
        disabled: row.get::<_, i64>(7)? != 0,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn extract_cookies(headers: &HeaderMap, names: &[&str]) -> Vec<String> {
    let mut values = Vec::new();
    for target in names {
        for val in headers.get_all(header::COOKIE) {
            let Ok(cookie_header) = val.to_str() else {
                continue;
            };
            for part in cookie_header.split(';') {
                let trimmed = part.trim();
                if let Some((k, v)) = trimmed.split_once('=')
                    && k.trim() == *target
                {
                    let v = v.trim();
                    if !v.is_empty() && !values.iter().any(|existing| existing == v) {
                        values.push(v.to_string());
                    }
                }
            }
        }
    }
    values
}

pub async fn auth_middleware(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    mut req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let path = req.uri().path().to_string();
    let method = req.method().clone();

    if !path.starts_with("/api/") {
        return Ok(next.run(req).await);
    }

    let is_safe = matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
    let csrf_exempt = matches!(
        path.as_str(),
        "/api/onboarding"
            | "/api/auth/login"
            | "/api/auth/login/methods"
            | "/api/auth/csrf"
            | "/api/auth/sso/exchange"
    );
    if !is_safe && !csrf_exempt {
        let cookie_csrfs = extract_cookies(req.headers(), CSRF_COOKIE_NAMES);
        let header_csrf = req
            .headers()
            .get(CSRF_HEADER_NAME)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let valid = match header_csrf {
            Some(h) => cookie_csrfs.iter().any(|c| c == h),
            None => false,
        };
        if !valid {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "csrf_invalid",
                "missing or invalid CSRF token",
            ));
        }
    }

    let public = matches!(
        path.as_str(),
        "/api/auth/csrf"
            | "/api/onboarding/status"
            | "/api/onboarding"
            | "/api/auth/login"
            | "/api/auth/login/methods"
            | "/api/auth/logout"
            | "/api/auth/link"
            | "/api/auth/sso/exchange"
            | "/api/health"
    );
    if public {
        return Ok(next.run(req).await);
    }

    let tokens = extract_cookies(req.headers(), SESSION_COOKIE_NAMES);
    if tokens.is_empty() {
        return Err(ApiError::unauthorized("authentication required"));
    }
    let mut authed_user = None;
    for token in tokens {
        if let Some(user) = auth.validate_session(&token)? {
            authed_user = Some(user);
            break;
        }
    }
    let Some(user) = authed_user else {
        return Err(ApiError::unauthorized("invalid or expired session"));
    };

    req.extensions_mut().insert(user);
    Ok(next.run(req).await)
}

// --- Handlers ---

pub async fn handle_health() -> impl IntoResponse {
    Json(serde_json::json!({ "ok": true }))
}

pub async fn handle_csrf(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    req_headers: HeaderMap,
) -> impl IntoResponse {
    let token = generate_random_hex(32);
    let cookie = auth.build_csrf_cookie_for(&req_headers, &token);
    let mut headers = HeaderMap::new();
    headers.insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    (headers, Json(serde_json::json!({ "csrf_token": token })))
}

pub async fn handle_onboarding_status(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
) -> Result<impl IntoResponse, ApiError> {
    let count = auth.user_count()?;
    Ok(Json(serde_json::json!({ "onboarding_required": count == 0 })))
}

#[derive(Deserialize)]
pub struct OnboardingReq {
    pub email: String,
    pub password: String,
}

pub async fn handle_onboarding(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    req_headers: HeaderMap,
    Json(req): Json<OnboardingReq>,
) -> Result<impl IntoResponse, ApiError> {
    let email = req.email.trim().to_lowercase();
    if email.is_empty() || req.password.len() < MIN_PASSWORD_LEN {
        return Err(ApiError::bad_request(
            "email and a password of at least 8 characters are required",
        ));
    }
    let hash = hash_password(&req.password)?;
    let user = auth.create_first_user(&email, &hash)?;
    auth.link.push_upsert_user(&auth.db, &user.id)?;
    let token = auth.create_session(&user.id)?;
    let cookie = auth.build_session_cookie_for(&req_headers, &token, 7 * 24 * 3600);
    let mut headers = HeaderMap::new();
    headers.insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    Ok((StatusCode::CREATED, headers, Json(user)))
}

#[derive(Deserialize)]
pub struct LoginMethodsReq {
    pub email: String,
}

pub async fn handle_login_methods(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    Json(req): Json<LoginMethodsReq>,
) -> Result<impl IntoResponse, ApiError> {
    let email = req.email.trim().to_lowercase();
    let user = if email.is_empty() {
        None
    } else {
        auth.get_user_by_email(&email)?
    };
    let passwordless_totp = user
        .as_ref()
        .map(|u| !u.disabled && u.totp_enabled && u.passwordless_totp)
        .unwrap_or(false);
    Ok(Json(serde_json::json!({
        "password": true,
        "passwordless_totp": passwordless_totp,
    })))
}

#[derive(Deserialize)]
pub struct LoginReq {
    pub email: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub totp_code: String,
}

pub async fn handle_login(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    req_headers: HeaderMap,
    Json(req): Json<LoginReq>,
) -> Result<impl IntoResponse, ApiError> {
    let email = req.email.trim().to_lowercase();
    auth.check_login_rate_limit(&email)?;

    let Some(user) = auth.get_user_by_email(&email)? else {
        auth.record_failed_login(&email);
        return Err(ApiError::unauthorized("invalid email or password"));
    };
    if user.disabled {
        return Err(ApiError::forbidden("account is disabled"));
    }

    if req.password.is_empty() {
        let code = req.totp_code.trim();
        if !user.totp_enabled || !user.passwordless_totp || code.is_empty() {
            auth.record_failed_login(&email);
            return Err(ApiError::unauthorized(
                "password is required, or enable passwordless 2FA sign-in with a valid code",
            ));
        }
        if !verify_totp_code(&user.totp_secret, code) {
            auth.record_failed_login(&email);
            return Err(ApiError::unauthorized("invalid two-factor authentication code"));
        }
    } else {
        if !verify_password(&req.password, &user.password_hash) {
            auth.record_failed_login(&email);
            return Err(ApiError::unauthorized("invalid email or password"));
        }
        if user.totp_enabled {
            let code = req.totp_code.trim();
            if code.is_empty() {
                return Err(ApiError::new(
                    StatusCode::UNAUTHORIZED,
                    "totp_required",
                    "two-factor authentication code required",
                ));
            }
            if !verify_totp_code(&user.totp_secret, code) {
                auth.record_failed_login(&email);
                return Err(ApiError::unauthorized("invalid two-factor authentication code"));
            }
        }
    }

    auth.clear_failed_login(&email);
    let token = auth.create_session(&user.id)?;
    let cookie = auth.build_session_cookie_for(&req_headers, &token, 7 * 24 * 3600);
    let mut headers = HeaderMap::new();
    headers.insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    Ok((headers, Json(user)))
}

pub async fn handle_logout(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    req_headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    for tok in extract_cookies(&req_headers, SESSION_COOKIE_NAMES) {
        let _ = auth.delete_session(&tok);
    }
    let mut headers = HeaderMap::new();
    let secure_flag = if auth.should_set_secure_cookie(&req_headers) {
        "; Secure"
    } else {
        ""
    };
    let https_clear =
        format!("{SESSION_COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure_flag}");
    let http_clear =
        format!("{SESSION_HTTP_COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    headers.append(header::SET_COOKIE, HeaderValue::from_str(&https_clear).unwrap());
    headers.append(header::SET_COOKIE, HeaderValue::from_str(&http_clear).unwrap());
    Ok((headers, Json(serde_json::json!({ "ok": true }))))
}

pub async fn handle_me(axum::Extension(user): axum::Extension<User>) -> impl IntoResponse {
    Json(user)
}

#[derive(Deserialize)]
pub struct UpdateAccountReq {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub current_password: String,
    #[serde(default)]
    pub new_password: String,
}

pub async fn handle_update_account(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    axum::Extension(user): axum::Extension<User>,
    Json(req): Json<UpdateAccountReq>,
) -> Result<impl IntoResponse, ApiError> {
    let email = if req.email.trim().is_empty() {
        user.email.clone()
    } else {
        req.email.trim().to_lowercase()
    };
    let mut password_hash = user.password_hash.clone();
    if !req.new_password.is_empty() {
        if req.new_password.len() < MIN_PASSWORD_LEN {
            return Err(ApiError::bad_request("new password must be at least 8 characters"));
        }
        if !verify_password(&req.current_password, &user.password_hash) {
            return Err(ApiError::unauthorized("current password is incorrect"));
        }
        password_hash = hash_password(&req.new_password)?;
    }

    let now = Utc::now().to_rfc3339();
    {
        let conn = auth.db.lock().unwrap();
        conn.execute(
            "UPDATE users SET email = ?1, password_hash = ?2, updated_at = ?3 WHERE id = ?4",
            params![email, password_hash, now, user.id],
        )?;
    }
    auth.link.push_upsert_user(&auth.db, &user.id)?;
    let updated = auth
        .get_user_by_id(&user.id)?
        .ok_or_else(|| ApiError::internal("updated user missing"))?;
    Ok(Json(updated))
}

// --- TOTP (RFC 6238 / HMAC-SHA1) ---

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for &b in data {
        buf = (buf << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(BASE32_ALPHABET[((buf >> bits) & 0x1f) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(BASE32_ALPHABET[((buf << (5 - bits)) & 0x1f) as usize] as char);
    }
    out
}

fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for ch in s.bytes() {
        if ch == b'=' || ch.is_ascii_whitespace() {
            continue;
        }
        let val = match ch.to_ascii_uppercase() {
            b'A'..=b'Z' => ch.to_ascii_uppercase() - b'A',
            b'2'..=b'7' => ch - b'2' + 26,
            _ => return None,
        };
        buf = (buf << 5) | u32::from(val);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let (chunks, _) = msg.as_chunks::<64>();
    for chunk in chunks {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    let mut k = if key.len() > 64 {
        sha1_digest(key).to_vec()
    } else {
        key.to_vec()
    };
    k.resize(64, 0);
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(data);
    let inner_hash = sha1_digest(&inner);

    let mut outer = Vec::with_capacity(84);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&inner_hash);
    sha1_digest(&outer)
}

fn totp_at(secret_b32: &str, step: u64) -> Option<String> {
    let key = base32_decode(secret_b32)?;
    let mac = hmac_sha1(&key, &step.to_be_bytes());
    let offset = (mac[19] & 0x0f) as usize;
    let bin = ((u32::from(mac[offset]) & 0x7f) << 24)
        | (u32::from(mac[offset + 1]) << 16)
        | (u32::from(mac[offset + 2]) << 8)
        | u32::from(mac[offset + 3]);
    Some(format!("{:06}", bin % 1_000_000))
}

#[cfg(test)]
pub(crate) fn current_totp_code(secret_b32: &str) -> Option<String> {
    let now_step = (Utc::now().timestamp().max(0) as u64) / 30;
    totp_at(secret_b32, now_step)
}

pub fn verify_totp_code(secret_b32: &str, code: &str) -> bool {
    let clean: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if clean.len() != 6 {
        return false;
    }
    let now_step = (Utc::now().timestamp().max(0) as u64) / 30;
    for delta in [0i64, -1, 1] {
        let step = (now_step as i64 + delta).max(0) as u64;
        if totp_at(secret_b32, step).as_deref() == Some(clean.as_str()) {
            return true;
        }
    }
    false
}

pub async fn handle_totp_status(axum::Extension(user): axum::Extension<User>) -> impl IntoResponse {
    Json(serde_json::json!({
        "totp_enabled": user.totp_enabled,
        "passwordless_totp": user.passwordless_totp,
    }))
}

pub async fn handle_totp_enroll(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    axum::Extension(user): axum::Extension<User>,
) -> Result<impl IntoResponse, ApiError> {
    let mut raw = [0u8; 20];
    rand::thread_rng().fill_bytes(&mut raw);
    let secret = base32_encode(&raw);
    let now = Utc::now().to_rfc3339();
    {
        let conn = auth.db.lock().unwrap();
        conn.execute(
            "UPDATE users SET totp_secret = ?1, totp_enabled = 0, updated_at = ?2 WHERE id = ?3",
            params![secret, now, user.id],
        )?;
    }
    let qr_uri = format!(
        "otpauth://totp/SSM:{}?secret={}&issuer=SSM",
        urlencoding::encode(&user.email),
        secret
    );
    let qr_svg = render_qr_svg(&qr_uri)?;
    Ok(Json(serde_json::json!({
        "secret": secret,
        "qr_uri": qr_uri,
        "qr_svg": qr_svg,
    })))
}

fn render_qr_svg(data: &str) -> Result<String, ApiError> {
    let code = qrcode::QrCode::new(data.as_bytes())
        .map_err(|e| ApiError::internal(format!("qr encode: {e}")))?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(192, 192)
        .dark_color(qrcode::render::svg::Color("#111827"))
        .light_color(qrcode::render::svg::Color("#ffffff"))
        .build())
}

#[derive(Deserialize)]
pub struct TotpCodeReq {
    pub code: String,
}

pub async fn handle_totp_confirm(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    axum::Extension(user): axum::Extension<User>,
    Json(req): Json<TotpCodeReq>,
) -> Result<impl IntoResponse, ApiError> {
    if user.totp_secret.is_empty() {
        return Err(ApiError::bad_request("TOTP enrollment not started"));
    }
    if !verify_totp_code(&user.totp_secret, &req.code) {
        return Err(ApiError::bad_request("invalid 6-digit verification code"));
    }
    let now = Utc::now().to_rfc3339();
    {
        let conn = auth.db.lock().unwrap();
        conn.execute(
            "UPDATE users SET totp_enabled = 1, passwordless_totp = 1, updated_at = ?1 WHERE id = ?2",
            params![now, user.id],
        )?;
    }
    auth.link.push_upsert_user(&auth.db, &user.id)?;
    Ok(Json(serde_json::json!({
        "totp_enabled": true,
        "passwordless_totp": true,
    })))
}

pub async fn handle_totp_disable(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    axum::Extension(user): axum::Extension<User>,
    Json(req): Json<TotpCodeReq>,
) -> Result<impl IntoResponse, ApiError> {
    if !user.totp_enabled {
        return Ok(Json(serde_json::json!({
            "totp_enabled": false,
            "passwordless_totp": false,
        })));
    }
    if !verify_totp_code(&user.totp_secret, &req.code) {
        return Err(ApiError::bad_request("invalid 6-digit verification code"));
    }
    let now = Utc::now().to_rfc3339();
    {
        let conn = auth.db.lock().unwrap();
        conn.execute(
            "UPDATE users SET totp_secret = '', totp_enabled = 0, passwordless_totp = 0, updated_at = ?1 WHERE id = ?2",
            params![now, user.id],
        )?;
    }
    auth.link.push_upsert_user(&auth.db, &user.id)?;
    Ok(Json(serde_json::json!({
        "totp_enabled": false,
        "passwordless_totp": false,
    })))
}

#[derive(Deserialize)]
pub struct PasswordlessTotpReq {
    pub enabled: bool,
}

pub async fn handle_totp_passwordless(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    axum::Extension(user): axum::Extension<User>,
    Json(req): Json<PasswordlessTotpReq>,
) -> Result<impl IntoResponse, ApiError> {
    if req.enabled && !user.totp_enabled {
        return Err(ApiError::bad_request(
            "enable two-factor authentication before enabling passwordless TOTP sign-in",
        ));
    }
    let now = Utc::now().to_rfc3339();
    {
        let conn = auth.db.lock().unwrap();
        conn.execute(
            "UPDATE users SET passwordless_totp = ?1, updated_at = ?2 WHERE id = ?3",
            params![if req.enabled { 1 } else { 0 }, now, user.id],
        )?;
    }
    auth.link.push_upsert_user(&auth.db, &user.id)?;
    Ok(Json(serde_json::json!({
        "totp_enabled": user.totp_enabled,
        "passwordless_totp": req.enabled,
    })))
}

pub async fn handle_link_status(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    req_uri: axum::http::Uri,
    req_headers: HeaderMap,
) -> impl IntoResponse {
    Json(
        auth.link
            .status_for(&req_headers, Some(&req_uri), auth.secure_cookies),
    )
}

pub async fn handle_sso_ticket(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    axum::Extension(user): axum::Extension<User>,
    req_uri: axum::http::Uri,
    req_headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    let ticket = auth.link.create_sso_ticket(
        &auth.db,
        &user.id,
        &user.email,
        &req_headers,
        Some(&req_uri),
        auth.secure_cookies,
    )?;
    Ok(Json(ticket))
}

#[derive(Deserialize)]
pub struct SsoExchangeReq {
    pub token: String,
}

pub async fn handle_sso_exchange(
    axum::extract::State(auth): axum::extract::State<AuthStore>,
    req_headers: HeaderMap,
    Json(req): Json<SsoExchangeReq>,
) -> Result<impl IntoResponse, ApiError> {
    let user_id = auth.link.exchange_sso_token(&auth.db, &req.token)?;
    let user = auth
        .get_user_by_id(&user_id)?
        .ok_or_else(|| ApiError::unauthorized("linked user missing"))?;
    let token = auth.create_session(&user.id)?;
    let cookie = auth.build_session_cookie_for(&req_headers, &token, 7 * 24 * 3600);
    let mut headers = HeaderMap::new();
    headers.insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    Ok((headers, Json(user)))
}
