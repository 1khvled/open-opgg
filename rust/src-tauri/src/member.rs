//! Member / account integration for open-opgg.
//!
//! Everything here mirrors endpoints used by the official OP.GG desktop main
//! bundle (assets/main/main.js), so the imported renderer keeps working.
//!
//! # Integration in main.rs
//!
//! This module is intentionally not wired up yet (the task only adds the file).
//! To enable it, add "mod member;" next to the other modules.
//!
//! 1. Add the jar to AppState:
//!
//! ~~~ignore
//! struct AppState {
//!     // ...
//!     pub member: member::CookieJar,
//! }
//!
//! impl AppState {
//!     fn new() -> Self {
//!         Self {
//!             // ...
//!             member: member::CookieJar::load(),
//!         }
//!     }
//! }
//! ~~~
//!
//! 2. Replace the placeholder arms inside opgg_invoke (the renderer shim calls
//!    invokeRust("member:me", []), "member:trial", "member:sync-cookies",
//!    "member:logout" and "app:update:check" / "app:update:manual"):
//!
//! ~~~ignore
//! "member:me" => member::me(&state.http, &state.member).await,
//! "member:trial" => member::trial_status(&state.http, &state.member).await,
//! "member:sync-cookies" => match app.get_webview_window(member::LOGIN_WINDOW_LABEL) {
//!     Some(login) => member::sync_cookies(&login, &state.member).await,
//!     None => Ok(json!({ "ok": false, "reason": "no_login_window" })),
//! },
//! "member:logout" => member::logout(&state.member).await,
//! "app:update:check" | "app:update:manual" => {
//!     member::update_check(&state.http, APP_VERSION).await
//! }
//! ~~~
//!
//! 3. Open the login window from the UI (e.g. a new "member:login" arm):
//!    member::open_login_window(&app).map(|_| json!(true))
//!
//! ## Behaviour notes
//!
//! * me() returns the same shape the Electron app exposes to the renderer
//!   ({ mid, email, nickname, subscriptions, features }) and null for guests /
//!   expired tokens, so the renderer's existing checks keep working.
//! * The login window shares Tauri's default webview profile with the main
//!   window, which means harvested cookies already live in the same WebView2
//!   cookie store the app pages see: no re-injection step is needed (unlike
//!   Electron's sync-cookies). We still persist them so API calls work after
//!   the login window is closed or the app restarts.
//! * WebView cookie reads must happen off the UI thread: on Windows,
//!   WebviewWindow::cookies() deadlocks when called from a synchronous command
//!   or event handler. sync_cookies is async on purpose; call it from an async
//!   Tauri command.
//! * No credentials are hardcoded, nothing is sent anywhere except the OP.GG
//!   member API and (for update checks) the public GitHub releases API.
//!   There is no auto-install and no telemetry.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Window label used for the OP.GG login webview.
pub const LOGIN_WINDOW_LABEL: &str = "opgg-login";

/// OP.GG account web (the login page lives here).
pub const MEMBER_WEB: &str = "https://member.op.gg";
/// OP.GG member API (the bundle's "k" / member-api.op.gg base).
pub const MEMBER_API: &str = "https://member-api.op.gg";

/// Login page with the same redirect the Electron app uses.
pub const LOGIN_URL: &str =
    "https://member.op.gg/accounts/login?redirect_url=https%3A%2F%2Fmember.op.gg%2Faccounts%2Fcallback";

/// Public service key the official client sends with member API requests.
const OPGG_SERVICE: &str = "fPnBvZz8X4MJu3Z2RrfDcLTZFKUre77K";

/// Public GitHub releases endpoint used for the manual update check.
const RELEASES_URL: &str = "https://api.github.com/repos/1khvled/open-opgg/releases/latest";
const REPO_URL: &str = "https://github.com/1khvled/open-opgg";

const USER_AGENT: &str = concat!("OP.GG Desktop App/", env!("CARGO_PKG_VERSION"));

/// Cookie names the official client stores ("F" in the main bundle). Clearing
/// these is what member:logout does.
const AUTH_COOKIE_NAMES: &[&str] = &[
    "_ot",
    "_ot_member",
    "_ot_v2_refresh",
    "_ot_v2_refresh_at",
    "_ot_v2_member",
    "_ot_v2_member_game_profile",
    "_ot_guest",
];

// ---------------------------------------------------------------------------
// Cookie jar
// ---------------------------------------------------------------------------

/// One persisted cookie. Mirrors Chromium/Electron's cookie shape.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredCookie {
    pub domain: String,
    #[serde(default = "default_path")]
    pub path: String,
    pub name: String,
    pub value: String,
    /// Unix epoch seconds; None means a session cookie.
    #[serde(default)]
    pub expires: Option<i64>,
    #[serde(default)]
    pub http_only: bool,
    #[serde(default)]
    pub secure: bool,
}

fn default_path() -> String {
    "/".to_string()
}

impl StoredCookie {
    fn expired(&self, now: i64) -> bool {
        self.expires.map(|exp| exp <= now).unwrap_or(false)
    }
}

/// Thread-safe cookie jar persisted at %APPDATA%\open-opgg\cookies.json.
///
/// The path is resolved through dirs::config_dir() (the same root store.rs
/// uses), which is %APPDATA% on Windows.
pub struct CookieJar {
    path: PathBuf,
    cookies: Mutex<Vec<StoredCookie>>,
}

impl CookieJar {
    /// Default location: <config_dir>/open-opgg/cookies.json.
    pub fn load() -> Self {
        let path = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("open-opgg")
            .join("cookies.json");
        Self::at(path)
    }

    /// Load from an explicit path (useful for tests / portable mode).
    pub fn at(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let cookies = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<StoredCookie>>(&raw).ok())
            .unwrap_or_default();
        Self {
            path,
            cookies: Mutex::new(cookies),
        }
    }

    pub fn cookie_path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<StoredCookie>> {
        self.cookies
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Copy of everything currently stored (expired or not).
    pub fn snapshot(&self) -> Vec<StoredCookie> {
        self.lock().clone()
    }

    /// Merge cookies harvested from a webview (or anywhere else). Cookies are
    /// keyed by (domain, path, name); the newest value wins. Persists once.
    /// Returns the total number of cookies after the merge.
    pub fn merge(&self, incoming: impl IntoIterator<Item = StoredCookie>) -> usize {
        let mut guard = self.lock();
        for cookie in incoming {
            if cookie.name.is_empty() {
                continue;
            }
            let existing = guard.iter_mut().find(|stored| {
                stored.domain.eq_ignore_ascii_case(&cookie.domain)
                    && stored.path == cookie.path
                    && stored.name == cookie.name
            });
            match existing {
                Some(stored) => *stored = cookie,
                None => guard.push(cookie),
            }
        }
        let total = guard.len();
        drop(guard);
        self.save();
        total
    }

    /// Remove every auth cookie (logout). Returns how many were removed.
    pub fn clear_auth(&self) -> usize {
        let mut guard = self.lock();
        let before = guard.len();
        guard.retain(|cookie| !AUTH_COOKIE_NAMES.contains(&cookie.name.as_str()));
        let removed = before - guard.len();
        drop(guard);
        if removed > 0 {
            self.save();
        }
        removed
    }

    /// Value of a live cookie by name (last one wins, like a browser).
    pub fn value_of(&self, name: &str) -> Option<String> {
        let now = now_secs();
        self.lock()
            .iter()
            .rev()
            .find(|cookie| cookie.name == name && !cookie.expired(now))
            .map(|cookie| cookie.value.clone())
    }

    /// True when a member access token (or refresh token) is present.
    pub fn has_member_token(&self) -> bool {
        self.value_of("_ot").is_some() || self.value_of("_ot_v2_refresh").is_some()
    }

    /// Build a Cookie: header value for url, honouring domain, path, secure
    /// and expiry attributes. Expired cookies are skipped.
    pub fn header_for(&self, url: &str) -> String {
        let Ok(parsed) = Url::parse(url) else {
            return String::new();
        };
        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        if host.is_empty() {
            return String::new();
        }
        let secure_transport = parsed.scheme() == "https";
        let request_path = parsed.path();
        let now = now_secs();

        let guard = self.lock();
        let mut matched: Vec<(usize, String, String)> = Vec::new();
        for cookie in guard.iter() {
            if cookie.name.is_empty() || cookie.value.is_empty() {
                continue;
            }
            if cookie.secure && !secure_transport {
                continue;
            }
            if cookie.expired(now) {
                continue;
            }
            if !domain_matches(&host, &cookie.domain) {
                continue;
            }
            if !path_matches(request_path, &cookie.path) {
                continue;
            }
            matched.push((cookie.path.len(), cookie.name.clone(), cookie.value.clone()));
        }
        drop(guard);

        // RFC 6265: longer paths first.
        matched.sort_by(|a, b| b.0.cmp(&a.0));
        matched
            .into_iter()
            .map(|(_, name, value)| format!("{}={}", name, value))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Atomic write: full snapshot to cookies.json.tmp, then rename over the
    /// real file (same pattern as store.rs).
    fn save(&self) {
        let Some(parent) = self.path.parent() else {
            return;
        };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        let payload = {
            let guard = self.lock();
            match serde_json::to_vec_pretty(&*guard) {
                Ok(bytes) => bytes,
                Err(_) => return,
            }
        };
        let tmp = self.path.with_extension("json.tmp");
        if fs::write(&tmp, payload).is_ok() {
            if fs::rename(&tmp, &self.path).is_err() {
                let _ = fs::remove_file(&tmp);
            }
        }
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// RFC 6265 domain matching. Domain may be ".op.gg" or "op.gg".
fn domain_matches(host: &str, domain: &str) -> bool {
    let domain = domain.trim_start_matches('.').to_ascii_lowercase();
    if domain.is_empty() {
        return false;
    }
    host == domain || host.ends_with(&format!(".{}", domain))
}

/// RFC 6265 path matching.
fn path_matches(request_path: &str, cookie_path: &str) -> bool {
    let cookie_path = if cookie_path.is_empty() {
        "/"
    } else {
        cookie_path
    };
    if cookie_path == "/" {
        return true;
    }
    if !request_path.starts_with(cookie_path) {
        return false;
    }
    match request_path.as_bytes().get(cookie_path.len()) {
        None => true,
        Some(b'/') => true,
        Some(_) => cookie_path.ends_with('/'),
    }
}

// ---------------------------------------------------------------------------
// Login window + cookie harvesting
// ---------------------------------------------------------------------------

/// Open the OP.GG login page in a small dedicated window (480x760, like the
/// official compact login flow).
///
/// Prefer calling this from an async Tauri command; on Windows creating a
/// webview from a synchronous command can deadlock.
pub fn open_login_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    let url = Url::parse(LOGIN_URL).map_err(|e| format!("invalid login url: {e}"))?;
    let args = crate::browser_args();
    WebviewWindowBuilder::new(app, LOGIN_WINDOW_LABEL, WebviewUrl::External(url))
        .title("OP.GG Login")
        .additional_browser_args(&args)
        .inner_size(480.0, 760.0)
        .min_inner_size(420.0, 620.0)
        .resizable(true)
        .build()
        .map_err(|e| format!("failed to open login window: {e}"))
}

/// Convert a Tauri/webview cookie into our persisted shape.
///
/// This is the only place that touches Tauri's re-exported cookie crate
/// (tauri::webview::Cookie). If a future Tauri release changes that re-export,
/// only this function needs updating.
fn from_webview_cookie(cookie: &tauri::webview::Cookie<'_>) -> StoredCookie {
    let name = cookie.name().to_string();
    // Auth cookies are stored on the OP.GG parent domain, exactly like the
    // Electron client's sync-cookies step (which writes _ot for "op.gg").
    // Host-only cookies may also come back without a domain; normalising to
    // .op.gg keeps member-api.op.gg requests authenticated either way.
    let domain = cookie
        .domain()
        .map(|value| value.to_string())
        .unwrap_or_default();
    let domain = if name.starts_with("_ot") {
        let bare = domain.trim_start_matches('.').to_ascii_lowercase();
        if bare.is_empty() || bare.ends_with("op.gg") {
            ".op.gg".to_string()
        } else {
            domain
        }
    } else if domain.is_empty() {
        ".op.gg".to_string()
    } else {
        domain
    };
    let path = cookie
        .path()
        .map(|value| value.to_string())
        .unwrap_or_else(default_path);
    let expires = cookie
        .expires()
        .and_then(|exp| exp.datetime())
        .map(|dt| dt.unix_timestamp());

    StoredCookie {
        domain,
        path,
        name,
        value: cookie.value().to_string(),
        expires,
        http_only: cookie.http_only().unwrap_or(false),
        secure: cookie.secure().unwrap_or(false),
    }
}

/// Read every cookie from the webview and persist the OP.GG ones.
///
/// WebviewWindow::cookies() is stable public API in Tauri 2 (it re-exports the
/// cookie crate). Must be awaited from a non-UI thread, see module docs.
pub async fn pull_cookies(window: &WebviewWindow, jar: &CookieJar) -> Result<usize, String> {
    let cookies = window
        .cookies()
        .map_err(|e| format!("failed to read webview cookies: {e}"))?;
    let converted: Vec<StoredCookie> = cookies
        .iter()
        .map(from_webview_cookie)
        .filter(|cookie| cookie.name.starts_with("_ot"))
        .collect();
    Ok(jar.merge(converted))
}

/// Harvest cookies from the login window, persist them and report state.
pub async fn sync_cookies(window: &WebviewWindow, jar: &CookieJar) -> Result<Value, String> {
    let count = pull_cookies(window, jar).await?;
    Ok(json!({
        "ok": true,
        "cookies": count,
        "loggedIn": jar.has_member_token(),
    }))
}

/// Drop local auth cookies and persist. The member API session is stateless
/// (token based), so no server call is required.
pub async fn logout(jar: &CookieJar) -> Result<Value, String> {
    let removed = jar.clear_auth();
    Ok(json!({ "ok": true, "removed": removed }))
}

// ---------------------------------------------------------------------------
// Member API
// ---------------------------------------------------------------------------

fn member_request(
    http: &reqwest::Client,
    jar: &CookieJar,
    url: &str,
) -> Option<reqwest::RequestBuilder> {
    let cookie = jar.header_for(url);
    if cookie.is_empty() {
        return None;
    }
    let mut request = http
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", USER_AGENT)
        .header("X-OPGG-Service", OPGG_SERVICE)
        .header("Cookie", cookie);
    // The official client authenticates with Authorization: Bearer <_ot>;
    // send both so cookie-only sessions work too.
    if let Some(token) = jar.value_of("_ot") {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    Some(request)
}

/// GET a member API path and return the response envelope.
///
/// Ok(None) means "no session / not signed in" (missing cookies, 401, 403).
async fn member_get(
    http: &reqwest::Client,
    jar: &CookieJar,
    path: &str,
) -> Result<Option<Value>, String> {
    let url = format!("{}{}", MEMBER_API, path);
    let Some(request) = member_request(http, jar, &url) else {
        return Ok(None);
    };
    let response = request
        .send()
        .await
        .map_err(|e| format!("member request failed: {e}"))?;
    let status = response.status();
    if matches!(status.as_u16(), 401 | 403) {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(format!("member api returned {} for {}", status, path));
    }
    let body = response
        .json::<Value>()
        .await
        .map_err(|e| format!("invalid member json: {e}"))?;
    if body.is_null() {
        return Ok(None);
    }
    Ok(Some(body))
}

fn envelope_code(body: &Value) -> &str {
    body.get("code").and_then(Value::as_str).unwrap_or_default()
}

/// Normalize the API member payload to the shape the renderer expects
/// (currentMember() in the Electron bundle).
fn normalize_member(data: &Value) -> Value {
    let mid = data
        .get("mid")
        .and_then(Value::as_i64)
        .or_else(|| {
            data.get("mid")
                .and_then(Value::as_str)
                .and_then(|raw| raw.parse::<i64>().ok())
        })
        .map(|mid| json!(mid))
        .unwrap_or(Value::Null);

    let email = data.get("email").cloned().unwrap_or(Value::Null);
    let nickname = data
        .get("nick")
        .or_else(|| data.get("nickname"))
        .cloned()
        .unwrap_or(Value::Null);
    let subscriptions = data
        .get("subscriptions")
        .cloned()
        .unwrap_or_else(|| json!([]));

    let now = now_secs();
    let mut features: Vec<Value> = Vec::new();
    if let Some(list) = subscriptions.as_array() {
        for subscription in list {
            let active = subscription
                .get("expiry_at")
                .and_then(Value::as_i64)
                .map(|expiry| expiry > now)
                .unwrap_or(false);
            if active {
                if let Some(items) = subscription.get("features").and_then(Value::as_array) {
                    features.extend(items.iter().cloned());
                }
            }
        }
    }

    json!({
        "mid": mid,
        "email": email,
        "nickname": nickname,
        "subscriptions": subscriptions,
        "features": features,
    })
}

/// GET https://member-api.op.gg/v2/members/me
///
/// Returns { mid, email, nickname, subscriptions, features }, or null for
/// guests, expired tokens and withdrawn members.
pub async fn me(http: &reqwest::Client, jar: &CookieJar) -> Result<Value, String> {
    let Some(body) = member_get(http, jar, "/v2/members/me").await? else {
        return Ok(Value::Null);
    };
    if envelope_code(&body) != "SUCCESS" {
        // NOT_FOUND_MEMBER / MEMBER_STATUS_WITHDRAWING / POLICY_AGREEMENT_REQUIRED
        // all mean "not a usable session" for our purposes.
        return Ok(Value::Null);
    }
    let data = body.get("data").cloned().unwrap_or(Value::Null);
    if data.is_null() {
        return Ok(Value::Null);
    }
    Ok(normalize_member(&data))
}

/// GET https://member-api.op.gg/v2/trial-subscription/status
///
/// Returns the status object from the envelope (same value the bundle's
/// membership-trial-status handler returns), or null.
pub async fn trial_status(http: &reqwest::Client, jar: &CookieJar) -> Result<Value, String> {
    let Some(body) = member_get(http, jar, "/v2/trial-subscription/status").await? else {
        return Ok(Value::Null);
    };
    if envelope_code(&body) != "SUCCESS" {
        return Ok(Value::Null);
    }
    Ok(body.get("status").cloned().unwrap_or(Value::Null))
}

// ---------------------------------------------------------------------------
// Update check (manual, no auto-install)
// ---------------------------------------------------------------------------

fn version_key(version: &str) -> (u64, u64, u64) {
    let core = version
        .trim()
        .trim_start_matches(|c| c == 'v' || c == 'V')
        .split(|c| c == '-' || c == '+')
        .next()
        .unwrap_or_default();
    let mut parts = core.split('.').map(|part| {
        part.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u64>()
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// Query the public GitHub releases API for the newest release.
///
/// Returns { status: "idle" | "available", current, latest, url }. Never
/// downloads or installs anything.
pub async fn update_check(http: &reqwest::Client, current_version: &str) -> Result<Value, String> {
    let response = http
        .get(RELEASES_URL)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("update check failed: {e}"))?;

    let status = response.status();
    if status.as_u16() == 404 {
        return Err("no published releases yet".to_string());
    }
    if !status.is_success() {
        return Err(format!("update check returned {}", status));
    }

    let body = response
        .json::<Value>()
        .await
        .map_err(|e| format!("invalid release json: {e}"))?;

    let latest = body
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    if latest.is_empty() {
        return Err("release has no tag_name".to_string());
    }
    let url = body
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(REPO_URL)
        .to_string();

    let available = version_key(&latest) > version_key(current_version);

    Ok(json!({
        "status": if available { "available" } else { "idle" },
        "current": current_version,
        "latest": latest,
        "url": url,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(name: &str, domain: &str, path: &str, secure: bool) -> StoredCookie {
        StoredCookie {
            domain: domain.into(),
            path: path.into(),
            name: name.into(),
            value: format!("{}-value", name),
            expires: None,
            http_only: true,
            secure,
        }
    }

    #[test]
    fn header_respects_domain_path_secure_and_expiry() {
        let path = std::env::temp_dir().join("open-opgg-cookie-test.json");
        let jar = CookieJar::at(&path);
        jar.clear_auth();
        jar.merge(vec![
            cookie("_ot", ".op.gg", "/", true),
            cookie("scoped", ".op.gg", "/api", true),
            cookie("plain", "example.com", "/", false),
            StoredCookie {
                expires: Some(1),
                ..cookie("dead", ".op.gg", "/", true)
            },
        ]);

        let header = jar.header_for("https://member-api.op.gg/v2/members/me");
        assert!(header.contains("_ot=_ot-value"));
        assert!(header.contains("scoped=scoped-value"));
        assert!(!header.contains("plain="));
        assert!(!header.contains("dead="));

        assert_eq!(jar.header_for("http://member-api.op.gg/v2/members/me"), "");
        assert!(!jar
            .header_for("https://member-api.op.gg/other")
            .contains("scoped="));

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn version_compare_handles_prefixes() {
        assert!(version_key("v3.5.0") > version_key("3.4.4"));
        assert!(version_key("3.4.10") > version_key("3.4.9"));
        assert_eq!(version_key("v2.0.0-beta.1"), version_key("2.0.0"));
    }
}
