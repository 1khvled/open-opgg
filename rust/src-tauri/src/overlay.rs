//! Windows overlay geometry for the `overlay` WebviewWindow.
//!
//! The overlay window is built in `main.rs` (transparent, always-on-top,
//! click-through, labelled `overlay`). This module only *measures and moves* it:
//! no drawing, no process injection, no automation - just `user32` geometry so the
//! window can sit flush against the League of Legends client, correctly scaled for
//! the monitor the game is running on.
//!
//! # Wiring it into `main.rs`
//!
//! Declare `mod overlay;` next to the other modules, then add the three command
//! arms below to the `invoke` dispatcher (which already returns
//! `Result<serde_json::Value, String>`):
//!
//! ```text
//! mod overlay;
//! ...
//! "overlay:dock-to-league" => {
//!     let anchor = arg_at(&args, 0)
//!         .and_then(|v| v.get("anchor").and_then(|a| a.as_str()).map(str::to_owned))
//!         .unwrap_or_else(|| "right".to_string());
//!     match app.get_webview_window("overlay") {
//!         Some(overlay) => {
//!             let (x, y, width, height) = overlay::dock_overlay(&overlay, &anchor)?;
//!             Ok(json!({ "x": x, "y": y, "width": width, "height": height }))
//!         }
//!         None => Err("overlay window has not been created".into()),
//!     }
//! }
//! "overlay-reset" => match app.get_webview_window("overlay") {
//!     Some(overlay) => {
//!         overlay::reset_overlay(&overlay)?;
//!         Ok(json!(true))
//!     }
//!     None => Err("overlay window has not been created".into()),
//! },
//! "overlay:get-bounds" => match app.get_webview_window("overlay") {
//!     Some(overlay) => {
//!         let scale = overlay.scale_factor().unwrap_or(1.0);
//!         let origin = overlay.outer_position().map_err(|e| e.to_string())?.to_logical::<f64>(scale);
//!         let extent = overlay.inner_size().map_err(|e| e.to_string())?.to_logical::<f64>(scale);
//!         Ok(json!({
//!             "x": origin.x,
//!             "y": origin.y,
//!             "width": extent.width,
//!             "height": extent.height,
//!             "scale": scale,
//!             "leagueForeground": overlay::is_league_foreground(),
//!             "leagueRunning": overlay::find_league_window().is_some(),
//!         }))
//!     }
//!     None => Ok(Value::Null),
//! },
//! ```
//!
//! `overlay-reset` already exists in `main.rs` (it only calls
//! `window.center()`); replace that arm with the version above so the window also
//! gets a sane size when reset.
//!
//! # Coordinate spaces
//!
//! Everything Win32 returns here is in *physical* screen pixels. Docking converts
//! them to logical (DPI independent) units for the caller, but places the window
//! with `PhysicalPosition`/`PhysicalSize` using the *game's* DPI scale, because
//! Tauri resolves `LogicalPosition` against the overlay's current monitor - which
//! may not be the monitor the game is on, and would otherwise land the overlay a
//! few percent off on mixed-DPI setups.

#![allow(dead_code)]

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT, TRUE};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetClientRect, GetForegroundWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, ShowWindow, GA_ROOT, SW_HIDE, SW_SHOWNOACTIVATE,
};

/// Window class used by the League of Legends game client.
const RIOT_WINDOW_CLASS: &str = "RiotWindowClass";
/// Executable name of the in-game process (lower-case, for comparisons).
const LEAGUE_PROCESS: &str = "league of legends.exe";
/// Default overlay size, kept in sync with `inner_size` in `create_overlay_window`.
pub const DEFAULT_WIDTH: f64 = 620.0;
/// Default overlay height, kept in sync with `inner_size` in `create_overlay_window`.
pub const DEFAULT_HEIGHT: f64 = 430.0;

/// Gap between the game's client area and a docked overlay, in logical pixels.
const DOCK_MARGIN: f64 = 12.0;
/// Narrowest sensible side panel.
const MIN_SIDE_WIDTH: f64 = 300.0;
/// Widest side panel (matches the overlay's default width).
const MAX_SIDE_WIDTH: f64 = 640.0;
/// Shortest sensible docked strip.
const MIN_HEIGHT: f64 = 200.0;
/// Tallest top/bottom strip.
const MAX_BAR_HEIGHT: f64 = 460.0;
/// How long a process-name lookup is reused before hitting `sysinfo` again.
const PID_CACHE_TTL: Duration = Duration::from_secs(5);

/// Physical bounds of a window, in screen pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    /// A rect is only useful if it actually has an area.
    pub fn is_usable(&self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// Converts the task's `isize` window id into a Win32 handle.
///
/// `isize` is what crosses the Tauri command boundary; it is never dereferenced,
/// only handed back to `user32`.
fn to_hwnd(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

/// Converts a Win32 handle back into the `isize` used by the public API.
fn from_hwnd(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

/// Turns a NUL-terminated UTF-16 buffer plus the length Win32 reported into a
/// `String`. Win32 reports 0 for "failed" and 0 for "empty", so both map to
/// an empty string, which is what the callers want.
fn wide_to_string(buf: &[u16], len: i32) -> String {
    if len <= 0 {
        return String::new();
    }
    let end = (len as usize).min(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// State shared with the `EnumWindows` callback.
struct WindowSearch {
    /// When non-empty, only windows owned by one of these process ids qualify.
    pids: Vec<u32>,
    /// Highest scoring candidate so far: `(score, hwnd)`.
    best: Option<(i32, isize)>,
}

impl WindowSearch {
    fn consider(&mut self, hwnd: HWND) {
        let score = score_window(hwnd, &self.pids);
        if score > 0 && self.best.map_or(true, |(best, _)| score > best) {
            self.best = Some((score, from_hwnd(hwnd)));
        }
    }
}

/// Scores a candidate window; 0 means "not the game".
///
/// Class and title are the strong signals (that is what the Riot client sets);
/// the owning process is only used by the slow fallback path, where the pid
/// match is itself enough to identify the window.
fn test_title() -> Option<String> {
    std::env::var("OPEN_OPGG_LEAGUE_TITLE")
        .ok()
        .filter(|title| !title.is_empty())
}

fn score_window(hwnd: HWND, pids: &[u32]) -> i32 {
    // SAFETY: `hwnd` comes from `EnumWindows`, so it is a live top-level
    // handle for the duration of the callback. Buffers are owned by this frame and
    // the API is given their exact lengths.
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));

        let scoped = !pids.is_empty();
        if scoped && !pids.contains(&pid) {
            return 0;
        }

        let mut class_buf = [0u16; 256];
        let class_len = GetClassNameW(hwnd, &mut class_buf);
        let class = wide_to_string(&class_buf, class_len);

        let mut title_buf = [0u16; 512];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        let title = wide_to_string(&title_buf, title_len);

        /* Test-only override: match a named fake game window instead of the
        real client. Never active in production. */
        if let Some(wanted) = test_title() {
            let hit = title.eq_ignore_ascii_case(&wanted);
            return if hit {
                20 + if IsWindowVisible(hwnd).as_bool() {
                    2
                } else {
                    0
                }
            } else {
                0
            };
        }

        let client_class = class.eq_ignore_ascii_case("RCLIENT");
        let class_hit = class.eq_ignore_ascii_case(RIOT_WINDOW_CLASS);
        /* RCLIENT is the launcher/lobby. It must never be mistaken for the
        game, even though its title is also "League of Legends". */
        let title_hit = !client_class && title.to_ascii_lowercase().contains("league of legends");

        if !class_hit && !title_hit && !scoped {
            return 0;
        }

        let mut score = 0;
        if class_hit {
            score += 8;
        }
        if title_hit {
            score += 4;
        }
        if scoped {
            score += 4;
        }
        if IsWindowVisible(hwnd).as_bool() {
            score += 2;
        }
        score
    }
}

/// `EnumWindows` callback. Returns TRUE so enumeration continues: the best
/// candidate is picked at the end rather than the first match found.
unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the pointer to the `WindowSearch` owned by
    // `run_window_search`, which keeps it alive for the whole synchronous call and
    // does not touch it while `EnumWindows` runs.
    let search = &mut *(lparam.0 as *mut WindowSearch);
    search.consider(hwnd);
    TRUE
}

/// Runs one `EnumWindows` pass and returns the best matching top-level window.
fn run_window_search(pids: Vec<u32>) -> Option<isize> {
    let mut search = WindowSearch { pids, best: None };
    let state = std::ptr::addr_of_mut!(search);
    // SAFETY: `state` points at a stack value that outlives this call, and the
    // callback only reaches it through that pointer. The returned `Result` is
    // `Err` only when the callback stops enumeration early, which it never does,
    // so the result carries no information here.
    let _ = unsafe { EnumWindows(Some(enum_windows_proc), LPARAM(state as isize)) };
    search.best.map(|(_, hwnd)| hwnd)
}

/// Finds the League of Legends game window.
///
/// Primary pass matches the window class `RiotWindowClass` or a title containing
/// "League of Legends". If the client is branded differently, the fallback
/// resolves the `League of Legends.exe` process and picks the best window owned
/// by it.
pub fn find_league_window() -> Option<isize> {
    if test_title().is_some() {
        return run_window_search(Vec::new());
    }
    if let Some(hwnd) = run_window_search(Vec::new()) {
        return Some(hwnd);
    }
    let pids = league_process_ids();
    if pids.is_empty() {
        return None;
    }
    run_window_search(pids)
}

/// Cached pid list for the in-game process, so the slow `sysinfo` walk is not
/// repeated on every overlay tick when the game is closed.
static LEAGUE_PIDS: OnceLock<Mutex<Option<(Instant, Vec<u32>)>>> = OnceLock::new();

fn league_process_ids() -> Vec<u32> {
    let cache = LEAGUE_PIDS.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((at, pids)) = guard.as_ref() {
            if at.elapsed() < PID_CACHE_TTL {
                return pids.clone();
            }
        }
    }

    let pids = scan_league_processes();
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((Instant::now(), pids.clone()));
    }
    pids
}

fn scan_league_processes() -> Vec<u32> {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes()
        .iter()
        .filter(|(_, process)| {
            let name = process.name().to_string_lossy().to_ascii_lowercase();
            name == LEAGUE_PROCESS || name.starts_with("league of legends")
        })
        .map(|(pid, _)| pid.as_u32())
        .collect()
}

/// Client area of `hwnd` in physical screen pixels.
///
/// `GetClientRect` only returns client-relative coordinates, so the origin and the
/// bottom-right corner are pushed through `ClientToScreen`; the result is the area
/// the game actually renders into, excluding any window chrome.
pub fn league_client_rect(hwnd: isize) -> Option<Rect> {
    if hwnd == 0 {
        return None;
    }
    let win = to_hwnd(hwnd);

    // SAFETY: `win` is a caller-supplied handle. Both out-parameters are stack
    // values; `user32` only writes to them. A stale handle makes the calls fail,
    // which is reported as `None` rather than UB.
    unsafe {
        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        GetClientRect(win, &mut client).ok()?;

        let mut top_left = POINT { x: 0, y: 0 };
        let mut bottom_right = POINT {
            x: client.right,
            y: client.bottom,
        };

        if !ClientToScreen(win, &mut top_left).as_bool() {
            return None;
        }
        if !ClientToScreen(win, &mut bottom_right).as_bool() {
            return None;
        }

        let rect = Rect {
            x: top_left.x,
            y: top_left.y,
            width: bottom_right.x - top_left.x,
            height: bottom_right.y - top_left.y,
        };
        rect.is_usable().then_some(rect)
    }
}

/// DPI scale factor of a window's monitor (`96 dpi` -> 1.0).
///
/// Falls back to the system DPI for an invalid handle, then to 1.0, and clamps to
/// a plausible range so a bogus value can never be used as a divisor.
pub fn dpi_scale(hwnd: isize) -> f64 {
    let dpi = if hwnd == 0 {
        // SAFETY: no pointers involved.
        unsafe { GetDpiForSystem() }
    } else {
        // SAFETY: `hwnd` is a caller-supplied handle; an invalid one makes the
        // call return 0 instead of misbehaving.
        unsafe { GetDpiForWindow(to_hwnd(hwnd)) }
    };

    if dpi == 0 {
        return 1.0;
    }
    (dpi as f64 / 96.0).clamp(0.5, 4.0)
}

/// Normalises an anchor string coming from the UI layer.
fn normalize_anchor(anchor: &str) -> &'static str {
    match anchor.trim().to_ascii_lowercase().as_str() {
        "left" => "left",
        "top" => "top",
        "bottom" => "bottom",
        "center" | "centre" => "center",
        _ => "right",
    }
}

/// Pure anchor maths: logical game rect in, logical overlay rect out.
///
/// Side anchors take a ~30% wide, full-height panel; top/bottom anchors take a
/// full-width strip; `center` gets a compact card. Every result is clamped to the
/// space actually available inside the game's client area.
fn anchored_rect(gx: f64, gy: f64, gw: f64, gh: f64, anchor: &str) -> (f64, f64, f64, f64) {
    let margin = DOCK_MARGIN;
    let avail_width = (gw - 2.0 * margin).max(120.0);
    let avail_height = (gh - 2.0 * margin).max(120.0);

    let side_width = (gw * 0.30)
        .clamp(MIN_SIDE_WIDTH, MAX_SIDE_WIDTH)
        .min(avail_width);
    let bar_height = (gh * 0.30)
        .clamp(MIN_HEIGHT, MAX_BAR_HEIGHT)
        .min(avail_height);

    match normalize_anchor(anchor) {
        "left" => (gx + margin, gy + margin, side_width, avail_height),
        "top" => (gx + margin, gy + margin, avail_width, bar_height),
        "bottom" => (
            gx + margin,
            gy + gh - margin - bar_height,
            avail_width,
            bar_height,
        ),
        "center" => {
            let width = (gw * 0.45).clamp(360.0, 760.0).min(avail_width);
            let height = (gh * 0.55).clamp(280.0, 700.0).min(avail_height);
            (
                gx + (gw - width) / 2.0,
                gy + (gh - height) / 2.0,
                width,
                height,
            )
        }
        // "right" and any unknown value: the default OP.GG dock.
        _ => (
            gx + gw - margin - side_width,
            gy + margin,
            side_width,
            avail_height,
        ),
    }
}

/// Applies a logical rect to the overlay.
///
/// The conversion to physical pixels uses `scale` (the game's DPI) on purpose -
/// see the module docs - so the overlay lands exactly on the game's monitor.
fn place(
    window: &WebviewWindow,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scale: f64,
) -> Result<(), String> {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };

    let physical_width = (width * scale).round().max(1.0) as u32;
    let physical_height = (height * scale).round().max(1.0) as u32;
    let physical_x = (x * scale).round() as i32;
    let physical_y = (y * scale).round() as i32;

    window
        .set_size(PhysicalSize::new(physical_width, physical_height))
        .map_err(|e| format!("could not resize the overlay: {e}"))?;
    window
        .set_position(PhysicalPosition::new(physical_x, physical_y))
        .map_err(|e| format!("could not move the overlay: {e}"))?;
    Ok(())
}

/// Docks the overlay against the League of Legends client.
///
/// `anchor` is one of `left`, `right`, `top`, `bottom`, `center`; anything
/// else (e.g. an old settings value) falls back to `right`.
///
/// Returns the applied rect in logical pixels, so the caller can echo it back to
/// the renderer and keep its own layout in sync.
pub fn dock_overlay(window: &WebviewWindow, anchor: &str) -> Result<(f64, f64, f64, f64), String> {
    let hwnd = find_league_window()
        .ok_or_else(|| "League of Legends is not running: no game window found".to_string())?;
    let rect = league_client_rect(hwnd)
        .ok_or_else(|| "could not read the League of Legends client area".to_string())?;
    let scale = dpi_scale(hwnd);

    let game_x = rect.x as f64 / scale;
    let game_y = rect.y as f64 / scale;
    let game_width = rect.width as f64 / scale;
    let game_height = rect.height as f64 / scale;

    let (x, y, width, height) = anchored_rect(game_x, game_y, game_width, game_height, anchor);
    place(window, x, y, width, height, scale)?;
    Ok((x, y, width, height))
}

/// Fits the overlay over the League game window, or over the primary monitor
/// when the game is not running. The official HUD is a full-screen layer: its
/// panels are positioned in game coordinates, so a small floating window would
/// clip every panel.
pub fn reset_overlay(window: &WebviewWindow) -> Result<(), String> {
    if let Some(hwnd) = find_league_window() {
        if let Some(rect) = league_client_rect(hwnd) {
            if rect.is_usable() {
                window
                    .set_position(PhysicalPosition::new(rect.x, rect.y))
                    .map_err(|e| format!("could not move the overlay: {e}"))?;
                window
                    .set_size(PhysicalSize::new(
                        rect.width.max(1) as u32,
                        rect.height.max(1) as u32,
                    ))
                    .map_err(|e| format!("could not resize the overlay: {e}"))?;
                return Ok(());
            }
        }
    }

    let monitor = window
        .primary_monitor()
        .map_err(|e| format!("could not read the primary monitor: {e}"))?
        .ok_or_else(|| "no primary monitor reported".to_string())?;
    let monitor_size = monitor.size();
    let monitor_origin = monitor.position();

    window
        .set_position(PhysicalPosition::new(monitor_origin.x, monitor_origin.y))
        .map_err(|e| format!("could not move the overlay: {e}"))?;
    window
        .set_size(PhysicalSize::new(monitor_size.width, monitor_size.height))
        .map_err(|e| format!("could not resize the overlay: {e}"))?;
    Ok(())
}

/// Shows the overlay without activating it.
///
/// A normal `ShowWindow(SW_SHOW)` steals focus from the full-screen game, which
/// minimizes it on exclusive-fullscreen setups. The HUD must appear above the
/// game while the game keeps keyboard focus.
/// Hides the overlay through Win32.
///
/// Tauri's `window.hide()` did not change the OS visibility of this
/// transparent/no-activate window (verified with IsWindowVisible), so the HUD
/// stayed on screen. ShowWindow(SW_HIDE) is the primitive that actually works.
pub fn hide_window(window: &WebviewWindow) -> Result<(), String> {
    let hwnd = window
        .hwnd()
        .map_err(|e| format!("could not read overlay hwnd: {e}"))?;
    unsafe {
        let _ = ShowWindow(to_hwnd(hwnd.0 as isize), SW_HIDE);
    }
    Ok(())
}

/// True when the OS reports the overlay window visible.
pub fn is_window_visible(window: &WebviewWindow) -> bool {
    window
        .hwnd()
        .map(|hwnd| unsafe { IsWindowVisible(to_hwnd(hwnd.0 as isize)).as_bool() })
        .unwrap_or(false)
}

pub fn show_no_activate(window: &WebviewWindow) -> Result<(), String> {
    let hwnd = window
        .hwnd()
        .map_err(|e| format!("could not read overlay hwnd: {e}"))?;
    unsafe {
        let _ = ShowWindow(to_hwnd(hwnd.0 as isize), SW_SHOWNOACTIVATE);
    }
    Ok(())
}

/// True when the League of Legends window (or one of its children) has focus.
///
/// Used to show/hide the overlay with the game. Returns `false` when the game is
/// not running, so callers never have to unwrap.
pub fn is_league_foreground() -> bool {
    let Some(target) = find_league_window() else {
        return false;
    };

    // SAFETY: both calls only read window state and take handles by value; a
    // null (`HWND(0)`) result is checked before use.
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() {
            return false;
        }
        if from_hwnd(foreground) == target {
            return true;
        }
        // The focused window can be a child (the rendering surface); compare its
        // top-level ancestor against the game window we found.
        let root = GetAncestor(foreground, GA_ROOT);
        !root.0.is_null() && from_hwnd(root) == target
    }
}
