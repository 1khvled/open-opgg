#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auto;
mod champion;
mod lcu;
mod mayhem;
mod member;
mod overlay;
mod store;

use champion::ChampionQuery;
use lcu::Lcu;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

const APP_VERSION: &str = "3.4.4";
/// The actual desktop app version (Cargo), not the spoofed renderer version.
const RELEASE_VERSION: &str = env!("CARGO_PKG_VERSION");
const BROWSER_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --disable-site-isolation-trials --disable-background-networking --disable-component-update --disable-breakpad --no-first-run --disable-sync --disable-extensions --js-flags=--max-old-space-size=256";

pub(crate) fn browser_args() -> String {
    std::env::var("OPEN_OPGG_BROWSER_ARGS").unwrap_or_else(|_| BROWSER_ARGS.to_string())
}

#[derive(Clone, serde::Serialize)]
struct Geo {
    ip: Option<String>,
    country_code: String,
    region: String,
}

impl Default for Geo {
    fn default() -> Self {
        Self {
            ip: None,
            country_code: "US".into(),
            region: "na".into(),
        }
    }
}

struct AppState {
    store: Mutex<store::Store>,
    lcu: Mutex<Lcu>,
    http: reqwest::Client,
    last_champion: Mutex<Option<Value>>,
    last_live_champion: Mutex<i64>,
    last_overlay_phase: Mutex<String>,
    last_champions_event: Mutex<Option<Value>>,
    live_status: Mutex<Value>,
    auto: Mutex<auto::AutoTracker>,
    last_status: Mutex<String>,
    mayhem_catalog: Mutex<Option<(String, Vec<mayhem::Augment>)>>,
    mayhem_event: Mutex<Option<Value>>,
    last_skill_order: Mutex<Option<Value>>,
    last_skill_level: Mutex<i64>,
    member: member::CookieJar,
    geo: Mutex<Geo>,
    overlay_enabled: AtomicBool,
    overlay_visible: AtomicBool,
    overlay_auto: AtomicBool,
    overlay_ready: AtomicBool,
    capture_in_progress: AtomicBool,
    started: Instant,
}

struct TrayHolder(Mutex<Option<tauri::tray::TrayIcon>>);

impl AppState {
    fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent("OP.GG Desktop App")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let mut store = store::Store::load();
        /* The renderer's fileCache reads were never wired to these keys; they
        were only bloating settings.json (5.3 MB on this machine) and the
        bootstrap injected into every window. Fetch meta over the network
        instead and keep the store small. */
        store.remove_prefix("fileCache.");
        Self {
            store: Mutex::new(store),
            lcu: Mutex::new(Lcu::new()),
            http,
            last_champion: Mutex::new(None),
            last_live_champion: Mutex::new(0),
            last_overlay_phase: Mutex::new(String::new()),
            last_champions_event: Mutex::new(None),
            live_status: Mutex::new(json!({})),
            auto: Mutex::new(auto::AutoTracker::new()),
            last_status: Mutex::new(String::new()),
            mayhem_catalog: Mutex::new(None),
            mayhem_event: Mutex::new(None),
            last_skill_order: Mutex::new(None),
            last_skill_level: Mutex::new(0),
            member: member::CookieJar::load(),
            geo: Mutex::new(Geo::default()),
            overlay_enabled: AtomicBool::new(true),
            overlay_visible: AtomicBool::new(false),
            overlay_auto: AtomicBool::new(false),
            overlay_ready: AtomicBool::new(false),
            capture_in_progress: AtomicBool::new(false),
            started: Instant::now(),
        }
    }
}

fn region_for_country(country: &str) -> &'static str {
    match country.to_uppercase().as_str() {
        "KR" => "kr",
        "JP" => "jp",
        "CN" => "cn",
        "TW" | "HK" | "MO" => "tw",
        "BR" => "br",
        "TR" => "tr",
        "RU" => "ru",
        "VN" => "vn",
        "SG" | "MY" | "ID" | "PH" | "TH" => "sg",
        "AU" | "NZ" => "oce",
        "MX" => "lan",
        "AR" | "CL" | "CO" | "PE" => "las",
        "GB" | "DE" | "FR" | "ES" | "IT" | "PL" | "NL" | "BE" | "SE" | "NO" | "DK" | "FI"
        | "IE" | "PT" | "AT" | "CH" | "CZ" | "GR" | "HU" | "RO" => "euw",
        _ => "na",
    }
}

fn status_map(state: &AppState) -> Value {
    let store = state.store.lock().unwrap();
    let geo = state.geo.lock().unwrap();
    let lcu = state.lcu.lock().unwrap();
    let locale = store.get_str("i18n").unwrap_or_else(|| "en".into());
    let summoner = lcu.summoner.clone().unwrap_or(Value::Null);
    let puuid = summoner.get("puuid").cloned().unwrap_or(Value::Null);
    let display_name = summoner
        .get("gameName")
        .cloned()
        .or_else(|| summoner.get("displayName").cloned())
        .unwrap_or(Value::Null);
    let live = state.live_status.lock().unwrap().clone();

    let mut map = json!({
        "app.locale": locale,
        "app.region": geo.region,
        "app.version": APP_VERSION,
        "app.remoteDraftStage": false,
        "lol:config.region": geo.region,
        "lol:config.region.webRegion": geo.region,
        "lol:config.locale": locale,
        "lol:config.background": false,
        "lol:config.installed": true,
        "lol:config.running": lcu.running,
        "lol:config.phase": lcu.phase,
        "lol:config.championId": lcu.champion_id,
        "lol:config.position": lcu.position,
        "lol:game.gameId": Value::Null,
        "lol:game.phase": lcu.phase,
        "lol:game.queueId": lcu.queue_id,
        "lol:game.mapId": lcu.map_id,
        "lol:game.summoner": summoner,
        "lol:game.summoner.puuid": puuid,
        "lol:game.summoner.displayName": display_name,
        "member": Value::Null,
        "valorant:valorant-phase": "None",
    });
    if let (Some(map), Some(live)) = (map.as_object_mut(), live.as_object()) {
        for (key, value) in live {
            map.insert(key.clone(), value.clone());
        }
    }
    if let Some(event) = state.mayhem_event.lock().unwrap().clone() {
        if let Some(map) = map.as_object_mut() {
            map.insert("lol:mayhem.gepEvent".into(), event);
            map.insert("lol:mayhem.gepConfirmed".into(), json!(true));
        }
    }
    Value::Object(map.as_object().cloned().unwrap_or_default())
}

fn opgg_locale(locale: &str) -> String {
    let lower = locale.to_lowercase();
    if lower.starts_with("zh-cn") || lower.starts_with("zh_cn") {
        return "zh_CN".into();
    }
    if lower.starts_with("zh-tw") || lower.starts_with("zh_tw") {
        return "zh_TW".into();
    }
    let language = lower.split(|c| c == '_' || c == '-').next().unwrap_or("en");
    match language {
        "ko" | "kr" => "ko_KR",
        "ja" | "jp" => "ja_JP",
        "sc" => "zh_CN",
        "tc" => "zh_TW",
        "fr" => "fr_FR",
        "de" => "de_DE",
        "es" => "es_ES",
        "it" => "it_IT",
        "pl" => "pl_PL",
        "pt" => "pt_BR",
        "ru" => "ru_RU",
        "tr" => "tr_TR",
        "ar" => "ar_SA",
        "th" => "th_TH",
        "vi" => "vi_VN",
        "id" => "id_ID",
        "nl" => "nl_NL",
        _ => "en_US",
    }
    .to_string()
}

fn identity_keys(value: &Value) -> Vec<String> {
    let mut keys = Vec::new();
    for field in ["summonerName", "riotIdGameName", "riotId", "name"] {
        if let Some(text) = value.get(field).and_then(|item| item.as_str()) {
            let key = text
                .trim()
                .to_lowercase()
                .split('#')
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if !key.is_empty() {
                keys.push(key);
            }
        }
    }
    keys
}

fn same_player(active: &Value, player: &Value) -> bool {
    let active_keys = identity_keys(active);
    let player_keys = identity_keys(player);
    active_keys
        .iter()
        .any(|key| player_keys.iter().any(|other| other == key))
}

fn mayhem_ocr(
    frame: &mayhem::Frame,
    locale: &str,
    catalog: &[mayhem::Augment],
) -> Result<(Vec<mayhem::OcrLine>, Vec<mayhem::Hit>), String> {
    let mut lines = mayhem::recognize(frame, locale)?;
    let mut hits = mayhem::detect(&lines, catalog, frame.width, frame.height);
    let low_score = hits.iter().any(|hit| hit.score < mayhem::MIN_SCORE);
    if hits.len() < 3 || low_score {
        /* A real game screenshot can make the OCR engine return no lines at
        all because of the large card art. The middle title band is a much
        cleaner input; use it when the full frame does not produce three
        confident cards. */
        let cropped = mayhem::center_crop(frame);
        if let Ok(cropped_lines) = mayhem::recognize(&cropped, locale) {
            let cropped_hits =
                mayhem::detect(&cropped_lines, catalog, cropped.width, cropped.height);
            let best_min =
                |items: &[mayhem::Hit]| items.iter().map(|hit| hit.score).fold(1.0f64, f64::min);
            if cropped_hits.len() > hits.len()
                || (cropped_hits.len() == hits.len() && best_min(&cropped_hits) > best_min(&hits))
            {
                lines = cropped_lines;
                hits = cropped_hits;
            }
        }
    }
    Ok((lines, hits))
}

async fn mayhem_catalog_for(
    state: &AppState,
    locale: &str,
) -> Result<Vec<mayhem::Augment>, String> {
    let localized = opgg_locale(locale);
    let mut catalog = mayhem::fetch_catalog(&state.http, &localized)
        .await
        .unwrap_or_default();
    if localized != "en_US" {
        if let Ok(english) = mayhem::fetch_catalog(&state.http, "en_US").await {
            catalog.extend(english);
        }
    }
    if catalog.is_empty() {
        return Err("aram-augments: both catalog fetches failed".to_string());
    }
    Ok(catalog)
}

async fn mayhem_catalog(state: &AppState) -> Result<Vec<mayhem::Augment>, String> {
    /* The game card titles use the League client language, not the OP.GG
    settings language. The LCU reports it as fr_FR/ko_KR/...; fall back to
    the app locale when the client is not connected. */
    let client_locale = {
        let lcu = state.lcu.lock().unwrap();
        lcu.client_locale.clone()
    };
    let locale = if client_locale.is_empty() {
        state
            .store
            .lock()
            .unwrap()
            .get_str("i18n")
            .unwrap_or_else(|| "en".into())
    } else {
        client_locale
    };
    if let Some((cached_locale, catalog)) = state.mayhem_catalog.lock().unwrap().clone() {
        if cached_locale == locale {
            return Ok(catalog);
        }
    }
    let catalog = mayhem_catalog_for(state, &locale).await?;
    *state.mayhem_catalog.lock().unwrap() = Some((locale, catalog.clone()));
    Ok(catalog)
}

fn bootstrap_js(state: &AppState) -> String {
    let store = state.store.lock().unwrap().all();
    let geo = state.geo.lock().unwrap().clone();
    let locale = state
        .store
        .lock()
        .unwrap()
        .get_str("i18n")
        .unwrap_or_else(|| "en".into());
    let summoner = state
        .lcu
        .lock()
        .unwrap()
        .summoner
        .clone()
        .unwrap_or(Value::Null);
    let boot = json!({
        "status": status_map(state),
        "store": store,
        "fileCache": {},
        "geo": {
            "countryCode": geo.country_code,
            "region": geo.region,
            "ip": geo.ip
        },
        "locale": locale,
        "version": APP_VERSION,
        "platform": "win32",
        "summoner": summoner,
        "member": Value::Null
    });
    format!(
        "window.__OPGG_BOOTSTRAP__ = {};",
        serde_json::to_string(&boot).unwrap_or_else(|_| "null".into())
    )
}

#[cfg(windows)]
fn trim_working_set() {
    use std::collections::HashSet;
    use sysinfo::{Pid, ProcessesToUpdate, System};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows::Win32::System::Threading::{
        OpenProcess, SetProcessWorkingSetSize, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA,
    };

    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let root = Pid::from_u32(std::process::id());
    let mut ids: HashSet<Pid> = HashSet::new();
    ids.insert(root);
    loop {
        let mut changed = false;
        for (pid, process) in sys.processes() {
            if let Some(parent) = process.parent() {
                if ids.contains(&parent) && !ids.contains(pid) {
                    ids.insert(*pid);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }

    for pid in ids {
        let Ok(handle) = (unsafe {
            OpenProcess(
                PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA,
                false,
                pid.as_u32(),
            )
        }) else {
            continue;
        };
        unsafe {
            let _ = EmptyWorkingSet(handle);
            let _ = SetProcessWorkingSetSize(handle, usize::MAX, usize::MAX);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(windows)]
fn set_webview_memory_target(window: &WebviewWindow, low: bool) {
    let _ = window.with_webview(move |webview| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core::Interface;
        let controller = webview.controller();
        if let Ok(core) = controller.cast::<ICoreWebView2_19>() {
            let level = if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            unsafe {
                let _ = core.SetMemoryUsageTargetLevel(level);
            }
        }
    });
}

#[cfg(windows)]
fn park_offscreen(window: &WebviewWindow) {
    // Test-only: keep the webview alive and paintable while nothing is visible
    // on the user's desktop. Used by OPEN_OPGG_HEADLESS.
    let _ = window.set_position(tauri::LogicalPosition::new(-10000.0, -10000.0));
    let _ = window.show();
}

fn create_main_window(app: &AppHandle, state: &AppState) -> tauri::Result<WebviewWindow> {
    let init = bootstrap_js(state);
    let args = browser_args();
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("OP.GG")
        .inner_size(1280.0, 720.0)
        .min_inner_size(1024.0, 640.0)
        .maximized(false)
        .decorations(false)
        .resizable(true)
        .visible(false)
        .initialization_script(init)
        .additional_browser_args(&args)
        .build()?;
    if std::env::var("OPEN_OPGG_HEADLESS").is_err() {
        let _ = window.show();
    } else {
        #[cfg(windows)]
        park_offscreen(&window);
    }
    #[cfg(windows)]
    {
        // LOW memory target is opt-in: on this renderer it raised idle CPU, so
        // the default is Chromium's normal target plus the idle trim below.
        if std::env::var("OPEN_OPGG_MEMORY_LOW").is_ok() {
            set_webview_memory_target(&window, true);
        }
    }
    Ok(window)
}

fn create_overlay_window(app: &AppHandle, state: &AppState) -> tauri::Result<WebviewWindow> {
    let init = bootstrap_js(state);
    let args = browser_args();
    /* A new page must report ready before its state is replayed. */
    state.overlay_ready.store(false, Ordering::Relaxed);
    let window =
        WebviewWindowBuilder::new(app, "overlay", WebviewUrl::App("overlay/index.html".into()))
            .title("OP.GG Overlay")
            .inner_size(620.0, 430.0)
            .min_inner_size(320.0, 220.0)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(true)
            .visible(false)
            .initialization_script(init)
            .additional_browser_args(&args)
            .build()?;
    let _ = window.set_ignore_cursor_events(true);
    set_webview_memory_target(&window, true);
    let _ = overlay::reset_overlay(&window);
    append_log(&format!(
        "create_overlay built label={} windows={:?}",
        window.label(),
        app.webview_windows().keys().cloned().collect::<Vec<_>>()
    ));
    Ok(window)
}

fn replay_overlay_state(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        /* The overlay shim posts overlay:ready once its bundle is mounted.
        Waiting for it removes the fixed 1400 ms race; the loop is only a
        fallback for a page that never reports (3 s max, 100 ms step). */
        for _ in 0..30 {
            let ready = app
                .try_state::<AppState>()
                .map(|state| state.overlay_ready.load(Ordering::Relaxed))
                .unwrap_or(false);
            if ready {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let state = app.state::<AppState>();
        let event = state.last_champions_event.lock().unwrap().clone();
        if let Some(event) = event {
            let _ = app.emit(
                "opgg-push",
                json!({ "channel": "champions", "data": event }),
            );
        }
        let phase = state.lcu.lock().unwrap().phase.clone();
        if phase == "ChampSelect" || phase == "InProgress" {
            let _ = app.emit(
                "opgg-push",
                json!({ "channel": "overlay-page", "data": "/lol" }),
            );
        }

        /* The official overlay lays its panels out from the game-window
        geometry, then builds them on `overlay-reset`. Without these two
        pushes the React tree mounts but every panel stays empty. */
        if let Some(overlay) = app.get_webview_window("overlay") {
            let scale = overlay.scale_factor().unwrap_or(1.0);
            if let Ok(size) = overlay.inner_size() {
                let logical = size.to_logical::<f64>(scale);
                let _ = app.emit(
                    "opgg-push",
                    json!({
                        "channel": "lol-overlay-skill-size",
                        "data": {
                            "width": logical.width,
                            "height": logical.height,
                            "scaleFactor": scale,
                            "globalScale": 1.0,
                            "minimapScale": 1.0,
                            "flipMiniMap": false
                        }
                    }),
                );
            }
            let _ = app.emit(
                "opgg-push",
                json!({ "channel": "overlay-reset", "data": null }),
            );
        }

        let status = status_map(&state);
        let _ = app.emit(
            "opgg-push",
            json!({ "channel": "__status", "data": status }),
        );

        let data = state.last_champion.lock().unwrap().clone();
        if let Some(data) = data {
            publish_build_data(&app, &state, &data);
        }
    });
}

fn show_overlay(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        if state.capture_in_progress.load(Ordering::Relaxed) {
            return;
        }
    }
    if let Some(window) = app.get_webview_window("overlay") {
        if std::env::var("OPEN_OPGG_HEADLESS").is_ok() {
            #[cfg(windows)]
            park_offscreen(&window);
        } else {
            let _ = overlay::reset_overlay(&window);
            let _ = overlay::show_no_activate(&window);
        }
        if let Some(state) = app.try_state::<AppState>() {
            state.overlay_visible.store(true, Ordering::Relaxed);
        }
        replay_overlay_state(app);
        return;
    }

    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    match create_overlay_window(app, &state) {
        Ok(window) => {
            append_log("overlay create ok");
            if std::env::var("OPEN_OPGG_HEADLESS").is_ok() {
                #[cfg(windows)]
                park_offscreen(&window);
            } else {
                let _ = overlay::reset_overlay(&window);
                let _ = overlay::show_no_activate(&window);
            }
            state.overlay_visible.store(true, Ordering::Relaxed);
            replay_overlay_state(app);
        }
        Err(error) => append_log(&format!("overlay create failed: {}", error)),
    }
}

fn hide_overlay(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("overlay") {
        let _ = window.close();
    }
    if let Some(state) = app.try_state::<AppState>() {
        state.overlay_visible.store(false, Ordering::Relaxed);
        state.overlay_auto.store(false, Ordering::Relaxed);
    }
}

fn set_overlay_enabled(app: &AppHandle, enabled: bool) {
    // Enabling the service does not create/show the overlay; the hotkey or an
    // in-game state transition does. This keeps the lazy-memory win on boot.
    if let Some(state) = app.try_state::<AppState>() {
        state.overlay_enabled.store(enabled, Ordering::Relaxed);
    }
    if !enabled {
        hide_overlay(app);
    }
}

fn toggle_overlay(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        /* A manual toggle takes ownership: the poller must not auto-hide it. */
        state.overlay_auto.store(false, Ordering::Relaxed);
    }
    let visible = app
        .try_state::<AppState>()
        .map(|state| state.overlay_visible.load(Ordering::Relaxed))
        .unwrap_or(false);
    if visible {
        hide_overlay(app);
    } else {
        show_overlay(app);
    }
}

fn set_overlay_ignore(app: &AppHandle, ignore: bool) {
    if let Some(window) = app.get_webview_window("overlay") {
        let _ = window.set_ignore_cursor_events(ignore);
    }
}

fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open OP.GG", true, None::<&str>)?;
    let overlay = MenuItem::with_id(app, "overlay", "Toggle overlay", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &overlay, &settings, &separator, &quit])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
            "overlay" => toggle_overlay(app),
            "settings" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                    let _ = window.eval(
                        "window.dispatchEvent(new CustomEvent('opgg:navigate', { detail: '/lol/settings' }))",
                    );
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let tray = builder.build(app)?;
    app.manage(TrayHolder(Mutex::new(Some(tray))));
    Ok(())
}

fn register_shortcuts(app: &AppHandle) -> tauri::Result<()> {
    let _ = app
        .global_shortcut()
        .register(Shortcut::new(Some(Modifiers::CONTROL), Code::KeyG));
    let _ = app.global_shortcut().register(Shortcut::new(
        Some(Modifiers::CONTROL | Modifiers::SHIFT),
        Code::KeyO,
    ));
    /* Shift+Tab is not registered: it stole a game/scoreboard key globally
    and only ever made the HUD permanently click-through. */
    Ok(())
}

async fn detect_geo(app: AppHandle) {
    let state = app.state::<AppState>();
    let url = "https://geo-internal.op.gg/api/current-ip";
    let result = state
        .http
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await;
    if let Ok(response) = result {
        if let Ok(body) = response.json::<Value>().await {
            let country = body
                .get("countryCode")
                .and_then(|v| v.as_str())
                .unwrap_or("US")
                .to_uppercase();
            let ip = body
                .get("ip")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let region = region_for_country(&country).to_string();
            {
                let mut geo = state.geo.lock().unwrap();
                geo.country_code = country;
                geo.region = region;
                geo.ip = ip;
            }
            let status = status_map(&state);
            let _ = app.emit(
                "opgg-push",
                json!({ "channel": "__status", "data": status }),
            );
        }
    }
}

fn clear_mayhem_event(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        *state.mayhem_event.lock().unwrap() = None;
    }
    let _ = app.emit(
        "opgg-push",
        json!({
            "channel": "__status",
            "data": {
                "lol:mayhem.gepEvent": null,
                "lol:mayhem.gepConfirmed": null
            }
        }),
    );
}

/// Push the champion's recommended items and skill order into the official
/// overlay's own stores. The renderer reads stratumLolItemBuildV3 for the
/// item panel and listens for lol-skill-data for the skill panel; it does not
/// derive them from the status map.
fn publish_build_data(app: &AppHandle, state: &AppState, data: &Value) {
    if !data.is_object() {
        return;
    }
    let ids = data
        .pointer("/core_items/0/ids")
        .or_else(|| data.pointer("/starter_items/0/ids"))
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_i64())
                .map(|item| item.to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !ids.is_empty() {
        let value = ids.join(",");
        state
            .store
            .lock()
            .unwrap()
            .set("stratumLolItemBuildV3".into(), json!(value));
        let _ = app.emit(
            "opgg-push",
            json!({
                "channel": "__store",
                "key": "stratumLolItemBuildV3",
                "value": value
            }),
        );
        let _ = app.emit(
            "opgg-push",
            json!({
                "channel": "__store",
                "key": "stratumLolItemBuildV3SelectedIndex",
                "value": 0
            }),
        );
    }
    if let Some(order) = data.pointer("/skills/0/order") {
        *state.last_skill_order.lock().unwrap() = Some(order.clone());
        let _ = app.emit(
            "opgg-push",
            json!({ "channel": "lol-skill-data", "data": order }),
        );
    }
}

fn publish_mayhem(app: &AppHandle, state: &AppState, hits: &[mayhem::Hit]) {
    let locale = state
        .store
        .lock()
        .unwrap()
        .get_str("i18n")
        .unwrap_or_else(|| "en".into());
    let event = mayhem::event(hits, &locale);
    *state.mayhem_event.lock().unwrap() = Some(event.clone());
    let _ = app.emit(
        "opgg-push",
        json!({
            "channel": "__status",
            "data": {
                "lol:mayhem.gepEvent": event,
                "lol:mayhem.gepConfirmed": true
            }
        }),
    );
}

/// Keeps the full-screen HUD aligned when the game window is moved or its
/// resolution changes, and hides it whenever the game is not foreground so it
/// never floats over the desktop. The poll is cheap (two Win32 rect reads every
/// 2 s) and does nothing while the HUD is inactive or a capture is in flight.
/// Test-only: a file that stands in for "the game is foreground" so the
/// hide/show lifecycle can be driven offline. Never set in production.
fn forced_focus() -> bool {
    std::env::var("OPEN_OPGG_FORCE_FOCUS_FILE")
        .ok()
        .map(|path| std::path::Path::new(&path).exists())
        .unwrap_or(false)
}

async fn overlay_lifecycle_watch(app: AppHandle) {
    let test_mode = std::env::var("OPEN_OPGG_MAYHEM_TEST_WINDOW").is_ok()
        || std::env::var("OPEN_OPGG_HEADLESS").is_ok();
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        if test_mode {
            continue;
        }
        let Some(state) = app.try_state::<AppState>() else {
            continue;
        };
        if !state.overlay_visible.load(Ordering::Relaxed)
            || state.capture_in_progress.load(Ordering::Relaxed)
        {
            continue;
        }
        let phase = state.lcu.lock().unwrap().phase.clone();
        if phase != "InProgress" {
            continue;
        }
        let Some(window) = app.get_webview_window("overlay") else {
            continue;
        };
        if !(forced_focus() || overlay::is_league_foreground()) {
            if overlay::is_window_visible(&window) {
                let _ = overlay::hide_window(&window);
                append_log("overlay hidden: game not foreground");
            }
            continue;
        }
        if !overlay::is_window_visible(&window) {
            let _ = overlay::reset_overlay(&window);
            let _ = overlay::show_no_activate(&window);
            append_log("overlay shown: game foreground");
            continue;
        }
        let Some(hwnd) = overlay::find_league_window() else {
            continue;
        };
        let Some(rect) = overlay::league_client_rect(hwnd) else {
            continue;
        };
        if !rect.is_usable() {
            continue;
        }
        let mismatch = window
            .outer_position()
            .map(|pos| (pos.x - rect.x).abs() > 2 || (pos.y - rect.y).abs() > 2)
            .unwrap_or(true)
            || window
                .inner_size()
                .map(|size| {
                    (size.width as i32 - rect.width).abs() > 2
                        || (size.height as i32 - rect.height).abs() > 2
                })
                .unwrap_or(true);
        if mismatch {
            let _ = overlay::reset_overlay(&window);
        }
    }
}

/// Watches Mayhem level-ups, captures the game client without the overlay on
/// top, OCRs the three augment titles and publishes the official
/// `lol:mayhem.gepEvent` status. No game-process access.
async fn mayhem_watch(app: AppHandle) {
    /* The smoke scripts drive a fake OCR window; they cannot be "League
    foreground", so the focus/game-time gates are bypassed there. */
    let test_mode = std::env::var("OPEN_OPGG_MAYHEM_TEST_WINDOW").is_ok()
        || std::env::var("OPEN_OPGG_MAYHEM_TEST_HOOK").is_ok();
    let warm_locale = {
        let state = app.state::<AppState>();
        let lcu = state.lcu.lock().unwrap();
        if lcu.client_locale.is_empty() {
            "en_US".to_string()
        } else {
            lcu.client_locale.clone()
        }
    };
    if let Err(error) = mayhem::warm(&warm_locale) {
        append_log(&format!("mayhem: OCR warm-up failed: {error}"));
    } else {
        append_log("mayhem: OCR engine ready");
    }
    append_log("mayhem: watcher ready");
    /* Blind verification hook: no League client required. The named test
    window is captured and OCR'd once, through the exact production path. */
    if let Ok(title) = std::env::var("OPEN_OPGG_MAYHEM_TEST_HOOK") {
        tokio::time::sleep(Duration::from_secs(2)).await;
        if let Ok((x, y, width, height)) = mayhem::window_screen_rect(&title) {
            if let Ok(frame) = mayhem::capture_rect(x, y, width, height) {
                let test_locale = {
                    let state = app.state::<AppState>();
                    let lcu = state.lcu.lock().unwrap();
                    lcu.client_locale.clone()
                };
                let catalog = {
                    let state = app.state::<AppState>();
                    mayhem_catalog(&state).await.unwrap_or_default()
                };
                if let Ok((lines, hits)) = mayhem_ocr(&frame, &test_locale, &catalog) {
                    append_log(&format!(
                        "mayhem: test window OCR lines={} hits={}",
                        lines.len(),
                        hits.len()
                    ));
                    if hits.len() >= 3 {
                        let state = app.state::<AppState>();
                        publish_mayhem(&app, &state, &hits);
                        append_log("mayhem: test window published");
                    }
                }
            }
        } else {
            append_log(&format!("mayhem: test window not found: {title}"));
        }
    }

    let mut last_tier = 0i64;
    let mut warmed_locale = warm_locale.clone();
    let mut pending_level = 0i64;
    let mut pending_deadline: Option<Instant> = None;
    let mut fail_shots = 0usize;
    let mut event_active = false;
    let mut capture_until: Option<Instant> = None;
    let mut next_ocr = Instant::now();

    loop {
        let state = app.state::<AppState>();
        let (phase, queue, map_id, client_locale) = {
            let lcu = state.lcu.lock().unwrap();
            (
                lcu.phase.clone(),
                lcu.queue_id,
                lcu.map_id.clone(),
                lcu.client_locale.clone(),
            )
        };
        let mayhem_map =
            map_id.eq_ignore_ascii_case("KIWI") || map_id.eq_ignore_ascii_case("KIWI_JADE");
        let mayhem = queue == 2400 || queue == 2450 || mayhem_map;

        if phase != "InProgress" || !mayhem {
            if event_active {
                clear_mayhem_event(&app);
                event_active = false;
            }
            last_tier = 0;
            pending_level = 0;
            pending_deadline = None;
            fail_shots = 0;
            capture_until = None;
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        }

        if client_locale != warmed_locale {
            if let Err(error) = mayhem::warm(&client_locale) {
                append_log(&format!(
                    "mayhem: OCR warm-up failed ({client_locale}): {error}"
                ));
            }
            warmed_locale = client_locale.clone();
        }
        if phase == "InProgress" && mayhem {
            /* Warm the catalog outside the 6 s capture window. */
            let _ = mayhem_catalog(&state).await;
        }

        let (level, dead, game_time) = {
            let live = state.live_status.lock().unwrap();
            let level = live
                .get("lol:game:live:active_player")
                .and_then(|player| player.get("level"))
                .and_then(|value| value.as_i64())
                .unwrap_or(0);
            let active = live
                .get("lol:game:live:active_player")
                .cloned()
                .unwrap_or(Value::Null);
            let dead = live
                .get("lol:game:live:player_list")
                .and_then(|value| value.as_array())
                .and_then(|players| players.iter().find(|player| same_player(&active, player)))
                .and_then(|player| player.get("isDead"))
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            let game_time = live
                .get("lol:game:live:game_time")
                .and_then(|value| value.as_f64())
                .unwrap_or(0.0);
            (level, dead, game_time)
        };
        let focused = test_mode || forced_focus() || overlay::is_league_foreground();
        let game_ready = test_mode || game_time >= 3.0;

        /* ARAM: Mayhem offers augments at spawn and at levels 7, 11 and 15.
        The first screen is reported as level 1 or 3 depending on the patch.
        Use a tier watermark so skipped levels (6 -> 8) still trigger. */
        let tier = if level >= 15 {
            15
        } else if level >= 11 {
            11
        } else if level >= 7 {
            7
        } else if level >= 3 {
            3
        } else if level >= 1 {
            1
        } else {
            0
        };
        let now = Instant::now();
        if tier > 0 && tier != last_tier && game_ready {
            last_tier = tier;
            pending_level = tier;
            pending_deadline = if focused {
                Some(now + Duration::from_secs(120))
            } else {
                None
            };
            if focused {
                /* Try briefly at the level-up even if not dead, as insurance
                against a late isDead flag; retry on death below. */
                capture_until = Some(now + Duration::from_secs(3));
                next_ocr = now + Duration::from_millis(600);
            }
            append_log(&format!(
                "mayhem: level {level} tier {tier}, augment pending (focused={focused})"
            ));
        }

        /* A player who alt-tabs during the offer gets a fresh 2 min window
        when they return, instead of the always-on OCR loop this used to
        run while the game sat in the background. */
        if focused && pending_level > 0 && pending_deadline.is_none() {
            pending_deadline = Some(now + Duration::from_secs(120));
            capture_until = Some(now + Duration::from_secs(6));
            next_ocr = now + Duration::from_millis(600);
            append_log(&format!(
                "mayhem: tier {pending_level} capture resumed (game foreground)"
            ));
        }
        if pending_level > 0
            && pending_deadline
                .map(|deadline| now > deadline)
                .unwrap_or(false)
        {
            append_log(&format!("mayhem: tier {pending_level} capture expired"));
            pending_level = 0;
            pending_deadline = None;
            capture_until = None;
        }

        let window_open = capture_until
            .map(|deadline| now <= deadline)
            .unwrap_or(false);
        /* Never capture a backgrounded game: BitBlt would read whatever is
        on top of the game window (the desktop/browser). Keep pending_level
        so the capture reopens when the player returns. */
        let need_capture =
            focused && pending_level > 0 && (pending_level <= 3 || dead || window_open);
        if need_capture && !window_open {
            capture_until = Some(now + Duration::from_secs(6));
            next_ocr = now + Duration::from_millis(600);
            append_log(&format!(
                "mayhem: tier {pending_level} capture window (dead={dead}, focused={focused})"
            ));
        }
        if !need_capture {
            capture_until = None;
        }

        if pending_level > 0
            && focused
            && capture_until
                .map(|deadline| now <= deadline)
                .unwrap_or(false)
            && now >= next_ocr
        {
            next_ocr = now + Duration::from_secs(2);
            let catalog = mayhem_catalog(&state).await.unwrap_or_default();
            let attempt_start = Instant::now();
            state.capture_in_progress.store(true, Ordering::Relaxed);
            let had_overlay = state.overlay_visible.load(Ordering::Relaxed);
            if had_overlay {
                if let Some(overlay) = app.get_webview_window("overlay") {
                    let _ = overlay::hide_window(&overlay);
                }
                tokio::time::sleep(Duration::from_millis(180)).await;
            }

            let mut capture_source = "none";
            let frame = if let Ok(title) = std::env::var("OPEN_OPGG_MAYHEM_TEST_WINDOW") {
                if std::env::var("OPEN_OPGG_MAYHEM_FORCE_WGC").is_ok() {
                    capture_source = "wgc-test";
                    mayhem::window_hwnd(&title).and_then(|hwnd| mayhem::capture_wgc(hwnd).ok())
                } else {
                    capture_source = "screen-test";
                    mayhem::window_screen_rect(&title)
                        .and_then(|(x, y, width, height)| mayhem::capture_rect(x, y, width, height))
                        .ok()
                }
            } else if let Some(hwnd) = overlay::find_league_window() {
                if let Some(rect) = overlay::league_client_rect(hwnd) {
                    capture_source = "bitblt";
                    let mut frame =
                        mayhem::capture_rect(rect.x, rect.y, rect.width, rect.height).ok();
                    if frame.as_ref().map(mayhem::is_mostly_black).unwrap_or(true) {
                        capture_source = "wgc";
                        frame = mayhem::capture_wgc(hwnd).ok();
                    }
                    frame
                } else {
                    None
                }
            } else {
                None
            };
            let capture_ms = attempt_start.elapsed().as_millis() as u64;

            if had_overlay {
                if let Some(overlay) = app.get_webview_window("overlay") {
                    /* Geometry does not change while the HUD is hidden for a
                    capture; re-docking here used to scan every window and
                    delayed the OCR by several seconds. */
                    let _ = overlay::show_no_activate(&overlay);
                }
            }
            state.capture_in_progress.store(false, Ordering::Relaxed);

            if let Some(frame) = frame {
                let ocr_start = Instant::now();
                match mayhem_ocr(&frame, &client_locale, &catalog) {
                    Ok((lines, hits)) => {
                        let ocr_ms = ocr_start.elapsed().as_millis() as u64;
                        let confident = hits.len() == 3
                            && hits.iter().all(|hit| hit.score >= mayhem::MIN_SCORE);
                        let hit_json: Vec<Value> = hits
                            .iter()
                            .map(|hit| {
                                json!({
                                    "id": hit.id,
                                    "name": hit.name,
                                    "score": hit.score,
                                    "x": hit.x
                                })
                            })
                            .collect();
                        let mut entry = json!({
                            "event": "ocr",
                            "level": level,
                            "pending": pending_level,
                            "dead": dead,
                            "source": capture_source,
                            "capture_ms": capture_ms,
                            "ocr_ms": ocr_ms,
                            "catalog": catalog.len(),
                            "lines": lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>(),
                            "line_heights": lines.iter().take(24).map(|line| {
                                line.words.iter().map(|word| word.height).fold(0.0, f32::max)
                            }).collect::<Vec<_>>(),
                            "frame_size": [frame.width, frame.height],
                            "hits": hit_json,
                            "confident": confident
                        });

                        if confident {
                            publish_mayhem(&app, &state, &hits);
                            std::thread::spawn(trim_working_set);
                            event_active = true;
                            pending_level = 0;
                            pending_deadline = None;
                            capture_until = None;
                            entry["published"] = json!(true);
                            entry["total_ms"] = json!(attempt_start.elapsed().as_millis() as u64);
                            mayhem_log(&entry);
                            append_log(&format!(
                                "mayhem: published {}",
                                hits.iter()
                                    .map(|hit| hit.name.as_str())
                                    .collect::<Vec<_>>()
                                    .join(" | ")
                            ));
                        } else {
                            entry["published"] = json!(false);
                            entry["reason"] = json!(if hits.len() < 3 {
                                "fewer-than-3"
                            } else {
                                "low-confidence"
                            });
                            if fail_shots < 3 {
                                let path = mayhem_log_path().with_file_name(format!(
                                    "mayhem-fail-{}.png",
                                    chrono::Utc::now().timestamp_millis()
                                ));
                                let cropped = mayhem::center_crop(&frame);
                                if mayhem::save_png(&cropped, &path.to_string_lossy()).is_ok() {
                                    entry["frame"] = json!(path.to_string_lossy());
                                    fail_shots += 1;
                                }
                            }
                            mayhem_log(&entry);
                            append_log(&format!(
                                "mayhem: skipped OCR ({}): {:?}",
                                entry["reason"],
                                hits.iter().map(|hit| hit.name.as_str()).collect::<Vec<_>>()
                            ));
                        }
                    }
                    Err(error) => {
                        mayhem_log(&json!({
                            "event": "ocr-error",
                            "level": level,
                            "dead": dead,
                            "source": capture_source,
                            "capture_ms": capture_ms,
                            "error": error
                        }));
                        append_log(&format!("mayhem: OCR failed: {error}"));
                    }
                }
            } else {
                mayhem_log(&json!({
                    "event": "capture-error",
                    "level": level,
                    "dead": dead,
                    "source": capture_source,
                    "capture_ms": capture_ms,
                    "error": "no frame"
                }));
            }
        }

        let delay = if event_active { 1500 } else { 500 };
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
}

async fn poll_lcu(app: AppHandle) {
    loop {
        let state = app.state::<AppState>();
        let mut snapshot = { state.lcu.lock().unwrap().clone() };
        let was_running = snapshot.running;
        let ok = snapshot.refresh().await;

        {
            let mut lcu = state.lcu.lock().unwrap();
            lcu.lock = snapshot.lock.clone();
            lcu.running = snapshot.running;
            lcu.summoner = snapshot.summoner.clone();
            lcu.phase = snapshot.phase.clone();
            lcu.champion_id = snapshot.champion_id;
            lcu.queue_id = snapshot.queue_id;
            lcu.map_id = snapshot.map_id.clone();
            lcu.client_locale = snapshot.client_locale.clone();
            lcu.position = snapshot.position.clone();
            lcu.solo_rank = snapshot.solo_rank.clone();
            lcu.last_ready_check = snapshot.last_ready_check.clone();
            lcu.last_discovery = snapshot.last_discovery;
        }

        if !ok && was_running {
            let _ = app.emit(
                "opgg-push",
                json!({ "channel": "lcu-disconnected", "data": {} }),
            );
        }

        if snapshot.running {
            let phase_changed = {
                let mut last = state.last_overlay_phase.lock().unwrap();
                let interesting = snapshot.phase == "ChampSelect" || snapshot.phase == "InProgress";
                if interesting && *last != snapshot.phase {
                    *last = snapshot.phase.clone();
                    true
                } else {
                    if !interesting {
                        last.clear();
                    }
                    false
                }
            };
            if phase_changed {
                let _ = app.emit(
                    "opgg-push",
                    json!({ "channel": "overlay-page", "data": "/lol" }),
                );
                if snapshot.phase == "InProgress" && state.overlay_enabled.load(Ordering::Relaxed) {
                    state.overlay_auto.store(true, Ordering::Relaxed);
                    show_overlay(&app);
                }
            }
            if snapshot.phase != "InProgress"
                && snapshot.phase != "ChampSelect"
                && state.overlay_auto.load(Ordering::Relaxed)
            {
                hide_overlay(&app);
            }

            let champion_id = snapshot.champion_id;
            if champion_id <= 0 {
                *state.last_live_champion.lock().unwrap() = 0;
            } else {
                let should_broadcast = {
                    let mut last = state.last_live_champion.lock().unwrap();
                    if *last != champion_id {
                        *last = champion_id;
                        true
                    } else {
                        false
                    }
                };
                if should_broadcast {
                    let lane = match snapshot.position.to_uppercase().as_str() {
                        "TOP" => "top",
                        "JUNGLE" => "jungle",
                        "MIDDLE" | "MID" => "mid",
                        "BOTTOM" | "ADC" => "adc",
                        "UTILITY" | "SUPPORT" => "support",
                        _ => "mid",
                    }
                    .to_string();
                    let region = state.geo.lock().unwrap().region.to_uppercase();
                    let query = ChampionQuery {
                        lane: lane.clone(),
                        champion_id,
                        queue_id: snapshot.queue_id.max(420),
                        is_live: true,
                        region,
                        tier: "emerald_plus".into(),
                        target_champion: -1,
                        version: String::new(),
                        role: String::new(),
                    };
                    let map_id = snapshot.map_id.clone();
                    if let Ok(payload) = champion::fetch(&state.http, &query, &map_id).await {
                        *state.last_champion.lock().unwrap() =
                            Some(payload.get("data").cloned().unwrap_or(Value::Null));
                        let event = json!({
                            "queueId": snapshot.queue_id,
                            "data": payload.get("data").cloned().unwrap_or(Value::Null),
                            "tips": payload.get("tips").cloned().unwrap_or(Value::Null),
                            "lane": lane,
                            "liveOP": Value::Null,
                            "assignedPosition": snapshot.position,
                            "mapId": snapshot.map_id,
                        });
                        *state.last_champions_event.lock().unwrap() = Some(event.clone());
                        let _ = app.emit(
                            "opgg-push",
                            json!({ "channel": "champions", "data": event }),
                        );
                        publish_build_data(
                            &app,
                            &state,
                            payload.get("data").unwrap_or(&Value::Null),
                        );
                    }
                }
            }
        }

        if snapshot.running {
            let settings = { auto::AutoSettings::from_store(&state.store.lock().unwrap()) };
            let data = {
                state
                    .last_champion
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or(Value::Null)
            };

            if snapshot.phase == "ChampSelect" && snapshot.champion_id > 0 {
                let plan = {
                    state.auto.lock().unwrap().should_fire(
                        &settings,
                        snapshot.champion_id,
                        snapshot.queue_id,
                        &data,
                    )
                };
                if plan.runes {
                    if let Err(error) = auto::apply_runes(&snapshot, &data).await {
                        eprintln!("[auto] runes: {}", error);
                    }
                }
                if plan.spells {
                    if let Err(error) = auto::apply_spells_with(&snapshot, &data, &settings).await {
                        eprintln!("[auto] spells: {}", error);
                    }
                }
                if plan.items {
                    if let Some(summoner_id) = auto::summoner_id(&snapshot.summoner) {
                        let name = auto::champion_name(&snapshot, snapshot.champion_id).await;
                        if let Err(error) =
                            auto::apply_items(&snapshot, &data, summoner_id, &name).await
                        {
                            eprintln!("[auto] items: {}", error);
                        }
                    }
                }
            } else {
                state.auto.lock().unwrap().reset();
            }

            if let Err(error) = auto::maybe_auto_accept(&snapshot, &settings).await {
                eprintln!("[auto] accept: {}", error);
            }
        }

        if snapshot.phase == "InProgress" {
            let client = { state.lcu.lock().unwrap().client.clone() };
            let live_url = std::env::var("OPEN_OPGG_LIVE_URL")
                .unwrap_or_else(|_| "https://127.0.0.1:2999/liveclientdata/allgamedata".into());
            if let Ok(response) = client.get(&live_url).send().await {
                if let Ok(value) = response.json::<Value>().await {
                    let game_time = value
                        .pointer("/gameData/gameTime")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let diff = json!({
                        "time": game_time,
                        "gameTime": game_time,
                        "cs": value.pointer("/activePlayer/scores/creepScore").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        "gold": value.pointer("/activePlayer/currentGold").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        "position": "M",
                    });
                    let mut next_ability_level = 0i64;
                    if let Some(abilities) = value.pointer("/activePlayer/abilities") {
                        for key in ["Q", "W", "E", "R"] {
                            if let Some(level) = abilities
                                .get(key)
                                .and_then(|v| v.get("abilityLevel"))
                                .and_then(|v| v.as_i64())
                            {
                                next_ability_level += level;
                            }
                        }
                    }
                    let champion_level = value
                        .pointer("/activePlayer/level")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    let next_ability_level =
                        if next_ability_level > 0 && next_ability_level != champion_level {
                            json!(next_ability_level)
                        } else {
                            Value::Null
                        };
                    let live = json!({
                        "lol:game:live:player_list": value.get("allPlayers").cloned().unwrap_or(json!([])),
                        "lol:game:live:active_player": value.get("activePlayer").cloned().unwrap_or(Value::Null),
                        "lol:game:live:event_data": value.pointer("/events/Events").cloned().unwrap_or(json!([])),
                        "lol:game:live:stats": value.pointer("/activePlayer/championStats").cloned().unwrap_or(Value::Null),
                        "lol:game:live:summoners": value.pointer("/activePlayer/summonerSpells").cloned().unwrap_or(Value::Null),
                        "lol:game:live:diff": diff,
                        "lol:game:live:game_time": value.pointer("/gameData/gameTime").cloned().unwrap_or(json!(0)),
                        "lol:game:live:next_ability_level": next_ability_level,
                        "lol:game:live:ingame": true,
                        "lol:game:phase:loading": false,
                    });
                    *state.live_status.lock().unwrap() = live;
                }
            }
        } else {
            *state.live_status.lock().unwrap() = json!({
                "lol:game:live:ingame": false,
                "lol:game:phase:loading": snapshot.phase == "GameStart",
            });
        }

        /* Emit once the live block has refreshed, so the overlay sees the same
        game state the poller just read instead of a one-cycle-stale copy. */
        let status = status_map(&state);
        let status_text = serde_json::to_string(&status).unwrap_or_default();
        let should_emit = {
            let mut last = state.last_status.lock().unwrap();
            if *last != status_text {
                *last = status_text;
                true
            } else {
                false
            }
        };
        if should_emit {
            let _ = app.emit(
                "opgg-push",
                json!({ "channel": "__status", "data": status }),
            );
        }

        /* The skill panel keys its visibility on the next ability level, so
        the order sent at level 3 is not enough once level 4 opens the next
        slot. Re-send it on every champion-level change. */
        let skill_level = state
            .live_status
            .lock()
            .unwrap()
            .get("lol:game:live:active_player")
            .and_then(|player| player.get("level"))
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        let level_changed = {
            let mut last = state.last_skill_level.lock().unwrap();
            if *last != skill_level {
                *last = skill_level;
                true
            } else {
                false
            }
        };
        if level_changed && skill_level > 0 {
            if let Some(order) = state.last_skill_order.lock().unwrap().clone() {
                let _ = app.emit(
                    "opgg-push",
                    json!({ "channel": "lol-skill-data", "data": order }),
                );
            }
        }

        let delay = if ok { 1000 } else { 3000 };
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
}

fn arg_at(args: &[Value], index: usize) -> Option<Value> {
    args.get(index).cloned()
}

fn arg_str(args: &[Value], index: usize) -> Option<String> {
    args.get(index)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn mayhem_log_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("open-opgg")
        .join("logs")
        .join("mayhem.jsonl")
}

/// Structured, append-only diagnostics for the OCR watcher. One JSON object per
/// line so a real match can be analysed without guessing from text logs.
fn mayhem_log(entry: &Value) {
    let path = mayhem_log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 5 * 1024 * 1024 {
            let rotated = path.with_extension("jsonl.1");
            let _ = std::fs::rename(&path, rotated);
        }
    }
    let mut line = entry.clone();
    if let Some(object) = line.as_object_mut() {
        object.insert(
            "at".into(),
            json!(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        );
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(file, "{}", line);
    }
}

fn append_log(line: &str) {
    let dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("open-opgg")
        .join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("overlay.log"))
    {
        use std::io::Write;
        let _ = writeln!(file, "{} {}", chrono::Utc::now().to_rfc3339(), line);
    }
}

fn log_renderer(payload: &Value) {
    let dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("open-opgg")
        .join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let line = format!(
        "{} {}\n",
        chrono::Utc::now().to_rfc3339(),
        serde_json::to_string(payload).unwrap_or_default()
    );
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("renderer.log"))
    {
        use std::io::Write;
        let _ = file.write_all(line.as_bytes());
    }
}

#[tauri::command]
async fn opgg_invoke(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    channel: String,
    args: Vec<Value>,
) -> Result<Value, String> {
    match channel.as_str() {
        "call-lcu" => {
            let spec = arg_at(&args, 0).unwrap_or(Value::Null);
            let lcu = { state.lcu.lock().unwrap().clone() };
            lcu.call(&spec).await.map(Value::String)
        }
        "current-summoner" => {
            let lcu = { state.lcu.lock().unwrap().clone() };
            lcu.get_json("/lol-summoner/v1/current-summoner").await
        }
        "is-lol-running" => {
            let running = state.lcu.lock().unwrap().running;
            Ok(json!(running))
        }
        "get-champion-data" => {
            let query = ChampionQuery::from_args(&args);
            let map_id = state.lcu.lock().unwrap().map_id.clone();
            let data = champion::fetch(&state.http, &query, &map_id).await?;
            *state.last_champion.lock().unwrap() =
                Some(data.get("data").cloned().unwrap_or(Value::Null));
            Ok(data)
        }
        "get-perk-page" => {
            let spec = arg_at(&args, 0).unwrap_or(Value::Null);
            let index = spec.get("page").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let last = state.last_champion.lock().unwrap().clone();
            Ok(last
                .and_then(|data| champion::perk_page(&data, index))
                .unwrap_or(Value::Null))
        }
        "champion-recommendation" => Ok(json!({ "mostChampion": { "champion_stats": [] } })),
        "lol:set-auto-setting" => {
            let key = arg_str(&args, 0).unwrap_or_default();
            let value = arg_at(&args, 1).unwrap_or(Value::Bool(false));
            let path = match key.as_str() {
                "autorune" => "lol.autoSettings.autorune",
                "autoitem" => "lol.autoSettings.autoitem",
                "isSpell" => "lol.autoSettings.isSpell",
                "autoaccept" => "lol.autoSettings.autoaccept",
                "spell" => "lol.autoSettings.spellLocation",
                _ => "lol.autoSettings.unknown",
            };
            state.store.lock().unwrap().set(path.to_string(), value);
            Ok(json!(true))
        }
        "game:current-gameflow" => {
            let lcu = { state.lcu.lock().unwrap().clone() };
            lcu.get_json("/lol-gameflow/v1/gameflow-phase").await
        }
        "game:end-of-game-stats" => {
            let lcu = { state.lcu.lock().unwrap().clone() };
            lcu.get_json("/lol-end-of-game/v1/eog-stats-block").await
        }
        "game:quick-play-metadata" => Ok(Value::Null),
        "game:perk-pages" => Ok(json!([])),
        "game:apply-perk-pages" => {
            let pages = arg_at(&args, 0).unwrap_or(json!([]));
            let lcu = { state.lcu.lock().unwrap().clone() };
            lcu.apply_perk_pages(&pages).await
        }
        "game:summoner-by-ids" => Ok(json!([])),
        "update-champion-lane" => {
            let args_copy = args.clone();
            let app_copy = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = app_copy.state::<AppState>();
                let query = ChampionQuery::from_args(&args_copy);
                let map_id = state.lcu.lock().unwrap().map_id.clone();
                if let Ok(data) = champion::fetch(&state.http, &query, &map_id).await {
                    *state.last_champion.lock().unwrap() =
                        Some(data.get("data").cloned().unwrap_or(Value::Null));
                }
            });
            Ok(Value::Null)
        }
        "mypage-career" => Ok(Value::Null),
        "lol-friends" => {
            let lcu = { state.lcu.lock().unwrap().clone() };
            lcu.get_json("/lol-chat/v1/friends").await
        }
        "lol-add-friend" => {
            let body = arg_at(&args, 0).unwrap_or(json!({}));
            let lcu = { state.lcu.lock().unwrap().clone() };
            lcu.request("POST", "/lol-chat/v1/friends", Some(&body))
                .await
                .map(Value::String)
        }
        "lol-invite-player" => {
            let body = arg_at(&args, 0).unwrap_or(json!([]));
            let lcu = { state.lcu.lock().unwrap().clone() };
            lcu.request("POST", "/lol-lobby/v2/lobby/invitations", Some(&body))
                .await
                .map(Value::String)
        }
        "lol-collections" => Ok(json!({})),
        "games.status" => Ok(json!({})),
        "online-status" => Ok(json!(true)),
        "lol:remote-draft:set-enabled" => {
            let enabled = arg_at(&args, 0).and_then(|v| v.as_bool()).unwrap_or(false);
            state
                .store
                .lock()
                .unwrap()
                .set("lol.remoteDraftEnabled".into(), json!(enabled));
            Ok(json!(true))
        }
        "remove-item-set" => {
            let summoner = { state.lcu.lock().unwrap().summoner.clone() };
            if let Some(summoner) = summoner {
                if let Some(summoner_id) = auto::summoner_id(&Some(summoner)) {
                    let lcu = { state.lcu.lock().unwrap().clone() };
                    let path = format!("/lol-item-sets/v1/item-sets/{}/sets", summoner_id);
                    if let Ok(text) = lcu.request("GET", &path, None).await {
                        if let Ok(mut value) = serde_json::from_str::<Value>(&text) {
                            if let Some(sets) =
                                value.get_mut("itemSets").and_then(|v| v.as_array_mut())
                            {
                                sets.retain(|set| {
                                    !set.get("title")
                                        .and_then(|v| v.as_str())
                                        .map(|t| t.starts_with("OP.GG"))
                                        .unwrap_or(false)
                                });
                            }
                            let _ = lcu.request("PUT", &path, Some(&value)).await;
                        }
                    }
                }
            }
            Ok(json!(true))
        }
        "member:login" => {
            let app_copy = app.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            app.run_on_main_thread(move || {
                let result = member::open_login_window(&app_copy)
                    .map(|_| ())
                    .map_err(|error| error.to_string());
                let _ = tx.send(result);
            })
            .map_err(|error| error.to_string())?;
            match rx.recv_timeout(Duration::from_secs(15)) {
                Ok(Ok(())) => Ok(json!(true)),
                Ok(Err(error)) => Err(error),
                Err(error) => Err(format!("login window timeout: {}", error)),
            }
        }
        "member:me" => member::me(&state.http, &state.member).await,
        "member:trial" => member::trial_status(&state.http, &state.member).await,
        "member:sync-cookies" => match app.get_webview_window(member::LOGIN_WINDOW_LABEL) {
            Some(login) => member::sync_cookies(&login, &state.member).await,
            None => Ok(json!({ "ok": false, "reason": "no_login_window" })),
        },
        "member:logout" => member::logout(&state.member).await,
        "get-region-league" => Ok(json!(state.geo.lock().unwrap().region)),
        "overlay:get-status" => Ok(json!({
            "enabled": state.overlay_enabled.load(Ordering::Relaxed),
            "visible": state.overlay_visible.load(Ordering::Relaxed)
        })),
        "overlay:toggle" => {
            toggle_overlay(&app);
            Ok(json!(true))
        }
        "overlay:set-ignore" => {
            let mut ignore = true;
            if let Some(value) = args.first() {
                ignore = value
                    .get("ignore")
                    .and_then(|v| v.as_bool())
                    .or_else(|| value.as_bool())
                    .unwrap_or(true);
            }
            set_overlay_ignore(&app, ignore);
            Ok(json!(true))
        }
        "overlay:set-enabled" => {
            let enabled = arg_at(&args, 0)
                .and_then(|v| {
                    v.get("enabled")
                        .and_then(|x| x.as_bool())
                        .or_else(|| v.as_bool())
                })
                .unwrap_or(false);
            set_overlay_enabled(&app, enabled);
            Ok(json!(true))
        }
        "overlay:dock-to-league" => {
            let anchor = arg_at(&args, 0)
                .and_then(|v| {
                    v.get("anchor")
                        .and_then(|a| a.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_else(|| "right".to_string());
            match app.get_webview_window("overlay") {
                Some(overlay) => {
                    let (x, y, width, height) = overlay::dock_overlay(&overlay, &anchor)?;
                    Ok(json!({ "x": x, "y": y, "width": width, "height": height }))
                }
                None => Err("overlay window has not been created".into()),
            }
        }
        "overlay:get-bounds" => match app.get_webview_window("overlay") {
            Some(overlay) => {
                let scale = overlay.scale_factor().unwrap_or(1.0);
                let origin = overlay
                    .outer_position()
                    .map_err(|e| e.to_string())?
                    .to_logical::<f64>(scale);
                let extent = overlay
                    .inner_size()
                    .map_err(|e| e.to_string())?
                    .to_logical::<f64>(scale);
                Ok(json!({
                    "x": origin.x,
                    "y": origin.y,
                    "width": extent.width,
                    "height": extent.height,
                    "scale": scale,
                    "leagueForeground": overlay::is_league_foreground(),
                    "leagueRunning": overlay::find_league_window().is_some(),
                }))
            }
            None => Ok(Value::Null),
        },
        "overlay-reset" => {
            if let Some(overlay) = app.get_webview_window("overlay") {
                overlay::reset_overlay(&overlay)?;
            }
            Ok(json!(true))
        }
        "set-overlay-bounds" => {
            if let (Some(x), Some(y), Some(w), Some(h)) = (
                arg_at(&args, 0).and_then(|v| v.get("x").and_then(|x| x.as_f64())),
                arg_at(&args, 0).and_then(|v| v.get("y").and_then(|x| x.as_f64())),
                arg_at(&args, 0).and_then(|v| v.get("width").and_then(|x| x.as_f64())),
                arg_at(&args, 0).and_then(|v| v.get("height").and_then(|x| x.as_f64())),
            ) {
                if let Some(overlay) = app.get_webview_window("overlay") {
                    let _ = overlay.set_position(tauri::LogicalPosition::new(x, y));
                    let _ = overlay.set_size(tauri::LogicalSize::new(w, h));
                }
            }
            Ok(json!(true))
        }
        "set-hotkeys" => {
            let payload = arg_at(&args, 0).unwrap_or(Value::Null);
            state
                .store
                .lock()
                .unwrap()
                .set("overlay_hotkeys".into(), payload);
            Ok(json!(true))
        }
        "setHeight" => {
            if let Some(height) = arg_at(&args, 0).and_then(|v| v.as_f64()) {
                if height > 200.0 {
                    let _ = window.set_size(tauri::LogicalSize::new(1280.0, height.min(720.0)));
                }
            }
            Ok(json!(true))
        }
        "app-cache:size" => Ok(json!(0)),
        "app-cache:clear" => Ok(json!(true)),
        "app:open-external" => {
            if let Some(url) = arg_at(&args, 0).and_then(|v| {
                v.get("url")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| v.as_str().map(|s| s.to_string()))
            }) {
                if url.starts_with("http://") || url.starts_with("https://") {
                    let _ = open::that(url);
                }
            }
            Ok(json!(true))
        }
        "http-proxy" => {
            let spec = arg_at(&args, 0).unwrap_or(Value::Null);
            let url = spec
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "http-proxy needs a url".to_string())?;
            let allowed = (url.starts_with("https://desktop-api.op.gg/")
                || url.starts_with("https://desktop.op.gg/"))
                && !url.contains("/event/")
                && !url.contains("/tracking");
            if !allowed {
                return Err("http-proxy blocked url".to_string());
            }
            let method = spec
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET")
                .to_uppercase();
            let body = spec.get("body").filter(|v| !v.is_null());
            let request =
                reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
            let mut req = state
                .http
                .request(request, url)
                .header("User-Agent", "OP.GG Desktop App")
                .header("Accept", "application/json");
            if let Some(value) = body {
                if let Some(text) = value.as_str() {
                    req = req
                        .header("Content-Type", "application/json")
                        .body(text.to_string());
                } else {
                    req = req.json(value);
                }
            }
            let response = req.send().await.map_err(|e| e.to_string())?;
            let status = response.status().as_u16();
            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/json")
                .to_string();
            let text = response.text().await.map_err(|e| e.to_string())?;
            Ok(json!({ "status": status, "body": text, "contentType": content_type }))
        }
        "system-info:summary" => Ok(json!({
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "platform": "win32",
            "locale": state.store.lock().unwrap().get_str("i18n").unwrap_or_else(|| "en".into()),
        })),
        "app:update:check" | "app:update:manual" => {
            member::update_check(&state.http, RELEASE_VERSION).await
        }
        "recorder:get-save-dir" => Ok(json!("")),
        "recorder:list-videos" => Ok(json!([])),
        "recorder:get-latest-video" => Ok(Value::Null),
        "recorder:get-target-source" => Ok(Value::Null),
        "mayhem:catalog" => {
            let catalog = mayhem_catalog(&state).await?;
            Ok(json!({
                "count": catalog.len(),
                "sample": catalog.iter().take(3).map(|a| json!({"id": a.id, "key": a.key, "name": a.name})).collect::<Vec<_>>()
            }))
        }
        "mayhem:ocr-image" => {
            let path = arg_at(&args, 0)
                .and_then(|v| v.as_str().map(str::to_owned))
                .ok_or_else(|| "image path is required".to_string())?;
            let locale = arg_at(&args, 1)
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| state.lcu.lock().unwrap().client_locale.clone());
            let frame = mayhem::load_image(&path)?;
            let catalog = mayhem_catalog_for(&state, &locale).await?;
            let (lines, hits) = mayhem_ocr(&frame, &locale, &catalog)?;
            Ok(json!({
                "lines": lines.iter().map(|line| line.text.clone()).collect::<Vec<_>>(),
                "matches": hits,
                "event": mayhem::event(&hits, &locale)
            }))
        }
        "mayhem:ocr-screen" => {
            let frame = mayhem::capture_primary()?;
            let locale = state.lcu.lock().unwrap().client_locale.clone();
            let catalog = mayhem_catalog(&state).await?;
            let (lines, hits) = mayhem_ocr(&frame, &locale, &catalog)?;
            Ok(json!({
                "width": frame.width,
                "height": frame.height,
                "lines": lines.iter().map(|line| line.text.clone()).collect::<Vec<_>>(),
                "matches": hits,
                "event": mayhem::event(&hits, &locale)
            }))
        }
        "mayhem:ocr-rect" => {
            let rect = arg_at(&args, 0).unwrap_or(Value::Null);
            let x = rect.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let y = rect.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let width = rect.get("width").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let height = rect.get("height").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let frame = mayhem::capture_rect(x, y, width, height)?;
            let locale = state.lcu.lock().unwrap().client_locale.clone();
            let catalog = mayhem_catalog(&state).await?;
            let (lines, hits) = mayhem_ocr(&frame, &locale, &catalog)?;
            Ok(json!({
                "width": frame.width,
                "height": frame.height,
                "lines": lines.iter().map(|line| line.text.clone()).collect::<Vec<_>>(),
                "matches": hits,
                "event": mayhem::event(&hits, &locale)
            }))
        }
        "mayhem:diagnostics" => {
            let path = mayhem_log_path();
            let content = std::fs::read_to_string(&path).unwrap_or_default();
            let entries: Vec<&str> = content.lines().rev().take(50).collect();
            Ok(json!({
                "path": path.to_string_lossy(),
                "entries": entries.into_iter().rev().collect::<Vec<_>>()
            }))
        }
        "mayhem:event" => Ok(state
            .mayhem_event
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(Value::Null)),
        "mayhem:push" => {
            let event = arg_at(&args, 0).unwrap_or(Value::Null);
            let _ = app.emit(
                "opgg-push",
                json!({
                    "channel": "__status",
                    "data": {
                        "lol:mayhem.gepEvent": event,
                        "lol:mayhem.gepConfirmed": true
                    }
                }),
            );
            Ok(json!(true))
        }
        "mayhem:clear" => {
            let _ = app.emit(
                "opgg-push",
                json!({
                    "channel": "__status",
                    "data": {
                        "lol:mayhem.gepEvent": null,
                        "lol:mayhem.gepConfirmed": null
                    }
                }),
            );
            Ok(json!(true))
        }
        _ => Ok(Value::Null),
    }
}

#[tauri::command]
fn opgg_send(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    channel: String,
    payload: Value,
) -> Result<(), String> {
    match channel.as_str() {
        "overlay:ready" => {
            if window.label() == "overlay" {
                if let Some(state) = app.try_state::<AppState>() {
                    state.overlay_ready.store(true, Ordering::Relaxed);
                }
            }
        }
        "window-minimize" => {
            let _ = window.minimize();
        }
        "window-close" => {
            let _ = window.hide();
        }
        "app-restart" => {
            app.restart();
        }
        "default-window" => {
            let _ = window.show();
            let _ = window.set_focus();
        }
        "setHeight" => {
            if let Some(height) = payload.as_f64() {
                if height > 200.0 {
                    let _ = window.set_size(tauri::LogicalSize::new(1280.0, height.min(720.0)));
                }
            }
        }
        "app:open-external" => {
            if let Some(url) = payload
                .get("url")
                .and_then(|v| v.as_str())
                .or_else(|| payload.as_str())
            {
                if url.starts_with("http://") || url.starts_with("https://") {
                    let _ = open::that(url);
                }
            }
        }
        "store:set" => {
            if let (Some(key), Some(value)) = (
                payload.get("key").and_then(|v| v.as_str()),
                payload.get("value"),
            ) {
                state
                    .store
                    .lock()
                    .unwrap()
                    .set(key.to_string(), value.clone());
            }
        }
        "store:remove" => {
            if let Some(key) = payload.get("key").and_then(|v| v.as_str()) {
                state.store.lock().unwrap().remove(key);
            }
        }
        /* The renderer keeps these meta blobs in its own memory. Persisting
        them in settings.json added ~5 MB per locale and was never read
        back (fileCacheGet only reads fileCacheData), so drop the writes. */
        "file-cache:set" | "file-cache:remove" => {}
        "i18n-changed" => {
            if let Some(locale) = payload.as_str() {
                state
                    .store
                    .lock()
                    .unwrap()
                    .set("i18n".into(), json!(locale));
            }
        }
        "app-log:write" => log_renderer(&payload),
        "overlay:set-enabled" => {
            let enabled = payload
                .get("enabled")
                .and_then(|v| v.as_bool())
                .or_else(|| payload.as_bool())
                .unwrap_or(false);
            set_overlay_enabled(&app, enabled);
        }
        "game:update-perk-pages"
        | "game:update-perk-page"
        | "update-perk-page"
        | "update-perk-pages" => {
            let index = payload.get("page").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let last = state.last_champion.lock().unwrap().clone();
            if let Some(page) = last.and_then(|data| champion::perk_page(&data, index)) {
                let pages = json!([page]);
                let lcu = { state.lcu.lock().unwrap().clone() };
                tauri::async_runtime::spawn(async move {
                    let _ = lcu.apply_perk_pages(&pages).await;
                });
            }
        }
        "update-champion-lane" => {
            let app_copy = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = app_copy.state::<AppState>();
                let values = payload.as_array().cloned().unwrap_or_default();
                let query = ChampionQuery::from_args(&values);
                let map_id = state.lcu.lock().unwrap().map_id.clone();
                if let Ok(data) = champion::fetch(&state.http, &query, &map_id).await {
                    *state.last_champion.lock().unwrap() =
                        Some(data.get("data").cloned().unwrap_or(Value::Null));
                }
            });
        }
        "set-perk-page" => {
            let pages = json!([payload]);
            let lcu = { state.lcu.lock().unwrap().clone() };
            tauri::async_runtime::spawn(async move {
                let _ = lcu.apply_perk_pages(&pages).await;
            });
        }
        "spell" | "update-spell-set" => {
            let last = state.last_champion.lock().unwrap().clone();
            if let Some(spells) = last.and_then(|data| champion::best_spells(&data)) {
                let lcu = { state.lcu.lock().unwrap().clone() };
                tauri::async_runtime::spawn(async move {
                    let _ = lcu.apply_spells(spells.0, spells.1).await;
                });
            }
        }
        "lol-champion-refresh" | "reloadIngameData" => {}
        "status:export" => {
            let status = status_map(&state);
            let dir = dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("open-opgg");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(
                dir.join("status.json"),
                serde_json::to_vec_pretty(&status).unwrap_or_default(),
            );
        }
        _ => {}
    }
    Ok(())
}

fn main() {
    let shortcut_plugin = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            if shortcut.matches(Modifiers::CONTROL, Code::KeyG)
                || shortcut.matches(Modifiers::CONTROL | Modifiers::SHIFT, Code::KeyO)
            {
                toggle_overlay(app);
            }
        })
        .build();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            for arg in argv {
                if arg.starts_with("opgg://") {
                    handle_deep_link(app, &arg);
                }
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(shortcut_plugin)
        .invoke_handler(tauri::generate_handler![opgg_invoke, opgg_send])
        .setup(|app| {
            let state = AppState::new();
            app.manage(state);

            {
                let state = app.state::<AppState>();
                create_main_window(app.handle(), &state)?;
            }

            create_tray(app.handle())?;
            register_shortcuts(app.handle())?;

            if let Err(error) = app.deep_link().register("opgg") {
                eprintln!("deep link registration: {}", error);
            }
            let handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    handle_deep_link(&handle, url.as_str());
                }
            });

            if std::env::var("OPEN_OPGG_OVERLAY_AUTOSTART").is_ok() {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1400)).await;
                    let state = handle.state::<AppState>();
                    match create_overlay_window(&handle, &state) {
                        Ok(overlay) => {
                            #[cfg(windows)]
                            park_offscreen(&overlay);
                            state.overlay_visible.store(true, Ordering::Relaxed);
                        }
                        Err(error) => append_log(&format!("overlay autostart failed: {}", error)),
                    }
                });
            }

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(poll_lcu(handle));

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(mayhem_watch(handle));

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(overlay_lifecycle_watch(handle));

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(detect_geo(handle));

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "overlay" {
                match event {
                    WindowEvent::CloseRequested { .. } => append_log("overlay CloseRequested"),
                    WindowEvent::Destroyed => {
                        /* Closing the HUD by any path must clear the flags;
                        otherwise the next toggle thinks it is still open. */
                        append_log("overlay Destroyed");
                        if let Some(state) = window.app_handle().try_state::<AppState>() {
                            state.overlay_visible.store(false, Ordering::Relaxed);
                            state.overlay_auto.store(false, Ordering::Relaxed);
                            state.overlay_ready.store(false, Ordering::Relaxed);
                        }
                    }
                    _ => {}
                }
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            #[cfg(windows)]
            if let WindowEvent::Focused(false) = event {
                if window.label() == "main" {
                    std::thread::spawn(trim_working_set);
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Open OP.GG");
}

fn handle_deep_link(app: &AppHandle, url: &str) {
    let lower = url.to_lowercase();
    if lower.contains("overlay-position-reset") {
        if let Some(overlay) = app.get_webview_window("overlay") {
            let _ = overlay.center();
        }
    } else if lower.contains("desktop-position-reset") {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.center();
            let _ = window.show();
            let _ = window.set_focus();
        }
    } else if lower.contains("overlay") {
        toggle_overlay(app);
    } else if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}
