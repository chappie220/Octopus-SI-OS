use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use octopus_protocol::{ApiError, valid_token};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::proxy::{self, ProxiedClient};

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_CSS: &str = include_str!("../web/app.css");
const APP_JS: &str = include_str!("../web/app.js");
const GLYPH_PNG: &[u8] = include_bytes!("../../client/assets/octopus-glyph.png");

const SESSION_COOKIE: &str = "octopus_session";
const SESSION_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_SESSIONS: usize = 64;
const TURNSTILE_VERIFY_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";
const TURNSTILE_ACTION: &str = "agent_login";
const TURNSTILE_TTL: Duration = Duration::from_secs(5 * 60);
const AUTH_BODY_LIMIT: usize = 16 * 1024;

#[derive(Clone)]
pub struct WebAuth {
    token_hash: [u8; 32],
    admin: Option<AdminCredentials>,
    turnstile: Option<Arc<Turnstile>>,
    public_origin: Option<Url>,
    sessions: Arc<Mutex<HashMap<[u8; 32], Instant>>>,
}

#[derive(Clone)]
struct AdminCredentials {
    username_hash: [u8; 32],
    secret_hash: [u8; 32],
}

struct Turnstile {
    site_key: String,
    secret: String,
    verify_url: Url,
    client: ProxiedClient,
    state: Mutex<TurnstileState>,
}

#[derive(Default)]
struct TurnstileState {
    pending: HashSet<[u8; 32]>,
    redeemed: HashMap<[u8; 32], Instant>,
}

#[derive(Serialize)]
struct AuthConfigResponse {
    authenticated: bool,
    token_login: bool,
    admin_login: bool,
    turnstile_site_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TokenLoginRequest {
    token: String,
    #[serde(default)]
    turnstile_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdminLoginRequest {
    username: String,
    password: String,
    #[serde(default)]
    turnstile_token: Option<String>,
}

#[derive(Deserialize)]
struct TurnstileSiteverifyResponse {
    success: Option<bool>,
    hostname: Option<String>,
    action: Option<String>,
}

impl WebAuth {
    pub fn from_env(token_hash: [u8; 32]) -> Result<Self> {
        let public_origin = read_trimmed_env("OCTOPUS_AGENT_PUBLIC_ORIGIN")?
            .map(|raw| parse_public_origin(&raw))
            .transpose()?;

        let admin_user = read_trimmed_env("OCTOPUS_CLIENT_ADMIN_USERNAME")?;
        let admin_secret = read_raw_env("OCTOPUS_CLIENT_ADMIN_SECRET")?;
        let admin = match (admin_user, admin_secret) {
            (Some(username), Some(secret)) => {
                ensure!(
                    username.chars().count() <= 128,
                    "OCTOPUS_CLIENT_ADMIN_USERNAME must be at most 128 characters"
                );
                ensure!(
                    secret.trim().len() >= 8,
                    "OCTOPUS_CLIENT_ADMIN_SECRET must be at least 8 characters"
                );
                Some(AdminCredentials {
                    username_hash: Sha256::digest(username.as_bytes()).into(),
                    secret_hash: Sha256::digest(secret.as_bytes()).into(),
                })
            }
            (None, None) => None,
            _ => anyhow::bail!(
                "Set both OCTOPUS_CLIENT_ADMIN_USERNAME and OCTOPUS_CLIENT_ADMIN_SECRET to enable administrator sign-in"
            ),
        };

        let site_key = read_trimmed_env("OCTOPUS_TURNSTILE_SITE_KEY")?;
        let ts_secret = read_trimmed_env("OCTOPUS_TURNSTILE_SECRET_KEY")?;
        let turnstile = match (site_key, ts_secret) {
            (Some(site_key), Some(secret)) => {
                let client = proxy::build_client(
                    Client::builder()
                        .redirect(reqwest::redirect::Policy::none())
                        .connect_timeout(Duration::from_secs(5))
                        .timeout(Duration::from_secs(10)),
                )?;
                Some(Arc::new(Turnstile {
                    site_key,
                    secret,
                    verify_url: Url::parse(TURNSTILE_VERIFY_URL)?,
                    client,
                    state: Mutex::new(TurnstileState::default()),
                }))
            }
            (None, None) => None,
            _ => anyhow::bail!(
                "Set both OCTOPUS_TURNSTILE_SITE_KEY and OCTOPUS_TURNSTILE_SECRET_KEY to enable Cloudflare Turnstile"
            ),
        };

        Ok(Self {
            token_hash,
            admin,
            turnstile,
            public_origin,
            sessions: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn router(&self) -> Router {
        let auth_routes = Router::new()
            .route("/config", get(auth_config))
            .route("/token", post(login_with_token))
            .route("/login", post(login_with_admin))
            .route("/logout", post(logout))
            .layer(DefaultBodyLimit::max(AUTH_BODY_LIMIT))
            .with_state(self.clone());

        Router::new()
            .route("/", get(serve_index))
            .route("/assets/app.css", get(serve_css))
            .route("/assets/app.js", get(serve_js))
            .route("/assets/octopus-glyph.png", get(serve_glyph))
            .nest("/auth", auth_routes)
            .with_state(self.clone())
    }

    pub fn verify_bearer(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .is_some_and(|token| self.matches_token(token))
    }

    pub fn matches_token(&self, token: &str) -> bool {
        valid_token(token) && bool::from(self.token_hash.ct_eq(Sha256::digest(token).as_slice()))
    }

    pub fn verify_session(&self, headers: &HeaderMap, method: &Method) -> bool {
        if !self.same_origin_ok(headers) {
            return false;
        }
        if !matches!(*method, Method::GET | Method::HEAD) && !has_web_header(headers) {
            return false;
        }
        self.has_valid_session_cookie(headers)
    }

    fn has_valid_session_cookie(&self, headers: &HeaderMap) -> bool {
        let Some(raw) = extract_cookie(headers, SESSION_COOKIE) else {
            return false;
        };
        if !valid_token(raw) {
            return false;
        }
        let digest: [u8; 32] = Sha256::digest(raw.as_bytes()).into();
        let Ok(mut sessions) = self.sessions.lock() else {
            return false;
        };
        let now = Instant::now();
        sessions.retain(|_, expires| *expires > now);
        sessions.contains_key(&digest)
    }

    fn issue_session(&self) -> Result<String> {
        let token = format!(
            "{:x}{:x}",
            Uuid::new_v4().as_simple(),
            Uuid::new_v4().as_simple()
        );
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("Session store lock was lost"))?;
        let now = Instant::now();
        sessions.retain(|_, expires| *expires > now);
        while sessions.len() >= MAX_SESSIONS {
            if let Some(oldest) = sessions
                .iter()
                .min_by_key(|(_, expires)| **expires)
                .map(|(key, _)| *key)
            {
                sessions.remove(&oldest);
            } else {
                break;
            }
        }
        sessions.insert(digest, now + SESSION_TTL);
        Ok(token)
    }

    fn revoke_session(&self, headers: &HeaderMap) {
        if let Some(raw) = extract_cookie(headers, SESSION_COOKIE)
            && valid_token(raw)
        {
            let digest: [u8; 32] = Sha256::digest(raw.as_bytes()).into();
            if let Ok(mut sessions) = self.sessions.lock() {
                sessions.remove(&digest);
            }
        }
    }

    fn is_secure_request(&self, headers: &HeaderMap) -> bool {
        if self
            .public_origin
            .as_ref()
            .is_some_and(|origin| origin.scheme() == "https")
        {
            return true;
        }
        headers
            .get("x-forwarded-proto")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|proto| {
                proto
                    .split(',')
                    .next()
                    .is_some_and(|first| first.trim().eq_ignore_ascii_case("https"))
            })
    }

    fn same_origin_ok(&self, headers: &HeaderMap) -> bool {
        if let Some(fetch_site) = headers
            .get("sec-fetch-site")
            .and_then(|value| value.to_str().ok())
            && !matches!(fetch_site, "same-origin" | "none")
        {
            return false;
        }
        let Some(origin_header) = headers
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
        else {
            return true;
        };
        let Ok(origin_url) = Url::parse(origin_header) else {
            return false;
        };
        if let Some(public) = &self.public_origin {
            return origin_url.scheme() == public.scheme()
                && origin_url.host_str() == public.host_str()
                && origin_url.port_or_known_default() == public.port_or_known_default();
        }
        let Some(host_header) = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
        else {
            return false;
        };
        let origin_host = match origin_url.port() {
            Some(port) => format!("{}:{port}", origin_url.host_str().unwrap_or_default()),
            None => origin_url.host_str().unwrap_or_default().to_owned(),
        };
        origin_host.eq_ignore_ascii_case(host_header.trim())
    }

    fn expected_turnstile_hostname(&self, headers: &HeaderMap) -> Option<String> {
        if let Some(public) = &self.public_origin {
            return public.host_str().map(str::to_owned);
        }
        let host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())?
            .trim();
        let host_only = if let Some(rest) = host.strip_prefix('[') {
            rest.split_once(']')?.0
        } else {
            host.split_once(':').map_or(host, |(h, _)| h)
        };
        if host_only.is_empty() {
            None
        } else {
            Some(host_only.to_ascii_lowercase())
        }
    }

    fn csp_header(&self) -> HeaderValue {
        if self.turnstile.is_some() {
            HeaderValue::from_static(
                "default-src 'self'; style-src 'self'; img-src 'self' data:; script-src 'self' https://challenges.cloudflare.com; frame-src 'self' https://challenges.cloudflare.com; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
            )
        } else {
            HeaderValue::from_static(
                "default-src 'self'; style-src 'self'; img-src 'self' data:; script-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
            )
        }
    }
}

pub async fn authenticate_api(
    State(auth): State<WebAuth>,
    request: Request,
    next: Next,
) -> Response {
    let valid = auth.verify_bearer(request.headers())
        || auth.verify_session(request.headers(), request.method());
    let mut response = if valid {
        next.run(request).await
    } else {
        api_error(StatusCode::UNAUTHORIZED, "Invalid connection token")
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

impl Turnstile {
    async fn verify(&self, token: Option<&str>, expected_hostname: &str) -> Result<(), (StatusCode, &'static str)> {
        let token = token.map(str::trim).unwrap_or_default();
        if token.is_empty() || token.len() > 2048 {
            return Err((
                StatusCode::BAD_REQUEST,
                "Complete a new human verification and try again.",
            ));
        }
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        {
            let mut state = self.state.lock().map_err(|_| {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Human verification is temporarily unavailable. Try again.",
                )
            })?;
            let now = Instant::now();
            state.redeemed.retain(|_, expires| *expires > now);
            if state.pending.contains(&digest) || state.redeemed.contains_key(&digest) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Complete a new human verification and try again.",
                ));
            }
            state.pending.insert(digest);
        }

        let form_body = format!(
            "secret={}&response={}",
            form_urlencode(&self.secret),
            form_urlencode(token)
        );
        let send_result = self
            .client
            .post(self.verify_url.clone())
            .header(
                header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(form_body)
            .send()
            .await;

        let outcome = match send_result {
            Ok(response) if response.status().is_success() => {
                match response.json::<TurnstileSiteverifyResponse>().await {
                    Ok(parsed) => {
                        let ok = parsed.success == Some(true)
                            && parsed
                                .hostname
                                .as_deref()
                                .is_some_and(|host| host.eq_ignore_ascii_case(expected_hostname))
                            && parsed.action.as_deref() == Some(TURNSTILE_ACTION);
                        if ok {
                            Ok(())
                        } else {
                            Err((
                                StatusCode::FORBIDDEN,
                                "Complete a new human verification and try again.",
                            ))
                        }
                    }
                    Err(_) => Err((
                        StatusCode::SERVICE_UNAVAILABLE,
                        "Human verification is temporarily unavailable. Try again.",
                    )),
                }
            }
            _ => Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "Human verification is temporarily unavailable. Try again.",
            )),
        };

        if let Ok(mut state) = self.state.lock() {
            state.pending.remove(&digest);
            if outcome.is_ok() {
                state.redeemed.insert(digest, Instant::now() + TURNSTILE_TTL);
            }
        }
        outcome
    }
}

async fn serve_index(State(auth): State<WebAuth>) -> Response {
    asset_response(
        &auth,
        "text/html; charset=utf-8",
        "no-cache",
        Body::from(INDEX_HTML),
    )
}

async fn serve_css(State(auth): State<WebAuth>) -> Response {
    asset_response(
        &auth,
        "text/css; charset=utf-8",
        "no-cache",
        Body::from(APP_CSS),
    )
}

async fn serve_js(State(auth): State<WebAuth>) -> Response {
    asset_response(
        &auth,
        "text/javascript; charset=utf-8",
        "no-cache",
        Body::from(APP_JS),
    )
}

async fn serve_glyph(State(auth): State<WebAuth>) -> Response {
    asset_response(
        &auth,
        "image/png",
        "public, max-age=86400",
        Body::from(GLYPH_PNG),
    )
}

fn asset_response(
    auth: &WebAuth,
    content_type: &'static str,
    cache_control: &'static str,
    body: Body,
) -> Response {
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    apply_security_headers(headers, auth.csp_header());
    response
}

async fn auth_config(State(auth): State<WebAuth>, headers: HeaderMap) -> Response {
    let authenticated = auth.has_valid_session_cookie(&headers);
    let mut response = Json(AuthConfigResponse {
        authenticated,
        token_login: true,
        admin_login: auth.admin.is_some(),
        turnstile_site_key: auth
            .turnstile
            .as_ref()
            .map(|ts| ts.site_key.clone()),
    })
    .into_response();
    apply_auth_headers(response.headers_mut(), &auth);
    response
}

async fn login_with_token(
    State(auth): State<WebAuth>,
    headers: HeaderMap,
    Json(input): Json<TokenLoginRequest>,
) -> Response {
    if !auth.same_origin_ok(&headers) || !has_web_header(&headers) {
        return auth_error(&auth, StatusCode::FORBIDDEN, "Unexpected request origin");
    }
    if let Some(turnstile) = &auth.turnstile {
        let Some(hostname) = auth.expected_turnstile_hostname(&headers) else {
            return auth_error(&auth, StatusCode::BAD_REQUEST, "Invalid host header");
        };
        if let Err((status, message)) = turnstile
            .verify(input.turnstile_token.as_deref(), &hostname)
            .await
        {
            return auth_error(&auth, status, message);
        }
    }
    if !auth.matches_token(input.token.trim()) {
        return auth_error(&auth, StatusCode::UNAUTHORIZED, "Invalid connection token");
    }
    let Ok(session_id) = auth.issue_session() else {
        return auth_error(
            &auth,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not create session",
        );
    };
    session_ok_response(&auth, &headers, &session_id)
}

async fn login_with_admin(
    State(auth): State<WebAuth>,
    headers: HeaderMap,
    Json(input): Json<AdminLoginRequest>,
) -> Response {
    if !auth.same_origin_ok(&headers) || !has_web_header(&headers) {
        return auth_error(&auth, StatusCode::FORBIDDEN, "Unexpected request origin");
    }
    let Some(admin) = &auth.admin else {
        return auth_error(
            &auth,
            StatusCode::BAD_REQUEST,
            "Administrator sign-in is not configured on this server",
        );
    };
    if let Some(turnstile) = &auth.turnstile {
        let Some(hostname) = auth.expected_turnstile_hostname(&headers) else {
            return auth_error(&auth, StatusCode::BAD_REQUEST, "Invalid host header");
        };
        if let Err((status, message)) = turnstile
            .verify(input.turnstile_token.as_deref(), &hostname)
            .await
        {
            return auth_error(&auth, status, message);
        }
    }
    let user_hash = Sha256::digest(input.username.trim().as_bytes());
    let pass_hash = Sha256::digest(input.password.as_bytes());
    let user_ok = admin.username_hash.ct_eq(user_hash.as_slice());
    let pass_ok = admin.secret_hash.ct_eq(pass_hash.as_slice());
    if !bool::from(user_ok & pass_ok) {
        return auth_error(
            &auth,
            StatusCode::UNAUTHORIZED,
            "Invalid username or password",
        );
    }
    let Ok(session_id) = auth.issue_session() else {
        return auth_error(
            &auth,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not create session",
        );
    };
    session_ok_response(&auth, &headers, &session_id)
}

async fn logout(State(auth): State<WebAuth>, headers: HeaderMap) -> Response {
    if !auth.same_origin_ok(&headers) || !has_web_header(&headers) {
        return auth_error(&auth, StatusCode::FORBIDDEN, "Unexpected request origin");
    }
    auth.revoke_session(&headers);
    let mut cookie = format!("{SESSION_COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0");
    if auth.is_secure_request(&headers) {
        cookie.push_str("; Secure");
    }
    let mut response = Json(serde_json::json!({ "ok": true })).into_response();
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    apply_auth_headers(response.headers_mut(), &auth);
    response
}

fn session_ok_response(auth: &WebAuth, headers: &HeaderMap, session_id: &str) -> Response {
    let mut cookie = format!(
        "{SESSION_COOKIE}={session_id}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}",
        SESSION_TTL.as_secs()
    );
    if auth.is_secure_request(headers) {
        cookie.push_str("; Secure");
    }
    let mut response = Json(serde_json::json!({ "ok": true })).into_response();
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    apply_auth_headers(response.headers_mut(), auth);
    response
}

fn auth_error(auth: &WebAuth, status: StatusCode, message: &str) -> Response {
    let mut response = api_error(status, message);
    apply_auth_headers(response.headers_mut(), auth);
    response
}

fn api_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(ApiError {
            error: message.into(),
        }),
    )
        .into_response()
}

fn apply_auth_headers(headers: &mut HeaderMap, auth: &WebAuth) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    apply_security_headers(headers, auth.csp_header());
}

fn apply_security_headers(headers: &mut HeaderMap, csp: HeaderValue) {
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(HeaderName::from_static("content-security-policy"), csp);
}

fn has_web_header(headers: &HeaderMap) -> bool {
    headers
        .get("x-octopus-web")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value == "1")
}

fn extract_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(raw) = value.to_str() else {
            continue;
        };
        for pair in raw.split(';') {
            if let Some((key, val)) = pair.trim().split_once('=')
                && key.trim() == name
            {
                return Some(val.trim());
            }
        }
    }
    None
}

fn parse_public_origin(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).context("Invalid OCTOPUS_AGENT_PUBLIC_ORIGIN")?;
    ensure!(
        url.scheme() == "https"
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "OCTOPUS_AGENT_PUBLIC_ORIGIN must be an HTTPS origin such as https://agent.example.com"
    );
    Ok(url)
}

fn read_trimmed_env(key: &str) -> Result<Option<String>> {
    match std::env::var(key) {
        Ok(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_owned()))
            }
        }
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Invalid {key}")),
    }
}

fn read_raw_env(key: &str) -> Result<Option<String>> {
    match std::env::var(key) {
        Ok(value) => {
            if value.trim().is_empty() {
                Ok(None)
            } else {
                Ok(Some(value))
            }
        }
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Invalid {key}")),
    }
}

fn form_urlencode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => {
                use std::fmt::Write as _;
                let _ = write!(&mut out, "%{byte:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, routing::post};

    #[test]
    fn public_origin_validation_enforces_https_origin_only() {
        assert!(parse_public_origin("https://agent.example.com").is_ok());
        assert!(parse_public_origin("http://agent.example.com").is_err());
        assert!(parse_public_origin("https://agent.example.com/sub").is_err());
        assert!(parse_public_origin("https://user:pass@agent.example.com").is_err());
    }

    #[tokio::test]
    async fn turnstile_verifies_once_and_rejects_replay_and_wrong_host() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = Router::new().route(
            "/turnstile/v0/siteverify",
            post(|body: String| async move {
                assert!(body.contains("secret=fixture-secret"));
                if body.contains("response=good-token") {
                    Json(serde_json::json!({
                        "success": true,
                        "hostname": "agent.example.com",
                        "action": "agent_login"
                    }))
                } else {
                    Json(serde_json::json!({
                        "success": false
                    }))
                }
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let ts = Turnstile {
            site_key: "site-key".into(),
            secret: "fixture-secret".into(),
            verify_url: Url::parse(&format!("http://{addr}/turnstile/v0/siteverify")).unwrap(),
            client: proxy::build_client_direct(Client::builder()).unwrap(),
            state: Mutex::new(TurnstileState::default()),
        };

        assert!(ts.verify(Some("bad-token"), "agent.example.com").await.is_err());
        assert!(ts.verify(Some("good-token"), "other.example.com").await.is_err());
        assert!(ts.verify(Some("good-token"), "agent.example.com").await.is_ok());
        // Replay must fail closed
        assert!(ts.verify(Some("good-token"), "agent.example.com").await.is_err());

        server.abort();
    }
}
