//! Mayhem augment detection without touching the game process.
//!
//! The shipped desktop app gets the three offered augments from Overwolf's
//! Game Events Package. A plain Rust process cannot load that package, so this
//! module reads the same information from the screen: capture the game client
//! area, run the built-in Windows OCR engine, and match the card titles against
//! the 276-entry ARAM augment catalog. The result is published through the same
//! `lol:mayhem.gepEvent` status key the official overlay already understands.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;

use windows::Foundation::Rect;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect};

const CATALOG_URL: &str = "https://lol-api-champion.op.gg/api/meta/aram-augments";
/// Minimum per-card confidence accepted before the HUD is allowed to publish.
pub const MIN_SCORE: f64 = 0.9;

/// WinRT OCR engine creation loads the language model; keep one engine per
/// locale for the life of the process so the first in-game capture does not pay
/// that cost.
static OCR_ENGINES: OnceLock<Mutex<HashMap<String, OcrEngine>>> = OnceLock::new();

fn ocr_tag(locale: &str) -> String {
    let lower = locale.to_lowercase();
    let tag = if lower.is_empty() { "en-US" } else { locale };
    tag.replace('_', "-")
}

fn ocr_engine(locale: &str) -> Result<OcrEngine, String> {
    let tag = ocr_tag(locale);
    let cache = OCR_ENGINES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(engine) = cache.lock().unwrap().get(&tag) {
        return Ok(engine.clone());
    }

    let engine = Language::CreateLanguage(&HSTRING::from(tag.as_str()))
        .ok()
        .and_then(|language| OcrEngine::TryCreateFromLanguage(&language).ok())
        .or_else(|| {
            Language::CreateLanguage(&HSTRING::from("en-US"))
                .ok()
                .and_then(|language| OcrEngine::TryCreateFromLanguage(&language).ok())
        })
        .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
        .ok_or_else(|| "no Windows OCR language is installed".to_string())?;
    cache.lock().unwrap().insert(tag, engine.clone());
    Ok(engine)
}

/// Load the OCR language model ahead of the first card screen.
pub fn warm(locale: &str) -> Result<(), String> {
    ocr_engine(locale).map(|_| ())
}

#[derive(Clone, Debug)]
pub struct Augment {
    pub id: i64,
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct OcrWord {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug)]
pub struct OcrLine {
    pub text: String,
    pub words: Vec<OcrWord>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Hit {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub recognized_text: String,
    pub score: f64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Fetch the ARAM: Mayhem augment catalog (id, key, localized name).
pub async fn fetch_catalog(http: &reqwest::Client, locale: &str) -> Result<Vec<Augment>, String> {
    let url = format!("{CATALOG_URL}?hl={locale}");
    let body: Value = http
        .get(&url)
        .header("User-Agent", "OP.GG Desktop App")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let list = body
        .get("data")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "aram-augments: missing data array".to_string())?;
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let id = entry.get("id").and_then(|v| v.as_i64());
        let name = entry.get("name").and_then(|v| v.as_str());
        let key = entry.get("key").and_then(|v| v.as_str()).unwrap_or("");
        if let (Some(id), Some(name)) = (id, name) {
            out.push(Augment {
                id,
                key: key.to_string(),
                name: name.to_string(),
            });
        }
    }
    if out.is_empty() {
        return Err("aram-augments: empty catalog".to_string());
    }
    Ok(out)
}

fn win_err(error: windows::core::Error) -> String {
    error.message().to_string()
}

/// OCR one BGRA frame. The engine is created for en-US when available and
/// falls back to the user profile languages.
pub fn recognize(frame: &Frame, locale: &str) -> Result<Vec<OcrLine>, String> {
    let buffer = CryptographicBuffer::CreateFromByteArray(&frame.pixels).map_err(win_err)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        frame.width as i32,
        frame.height as i32,
    )
    .map_err(win_err)?;

    let engine = ocr_engine(locale)?;

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(win_err)?
        .get()
        .map_err(win_err)?;

    let mut out = Vec::new();
    let lines = result.Lines().map_err(win_err)?;
    for line in lines {
        let text = line.Text().map(|s| s.to_string()).unwrap_or_default();
        let mut words = Vec::new();
        if let Ok(list) = line.Words() {
            for word in list {
                let text = word.Text().map(|s| s.to_string()).unwrap_or_default();
                if text.trim().is_empty() {
                    continue;
                }
                let rect = word.BoundingRect().unwrap_or(Rect {
                    X: 0.0,
                    Y: 0.0,
                    Width: 0.0,
                    Height: 0.0,
                });
                words.push(OcrWord {
                    text,
                    x: rect.X,
                    y: rect.Y,
                    width: rect.Width,
                    height: rect.Height,
                });
            }
        }
        if !words.is_empty() {
            out.push(OcrLine { text, words });
        }
    }
    Ok(out)
}

fn deaccent(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' | 'ǹ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        'œ' => 'o',
        'æ' => 'a',
        'ß' => 's',
        _ => c,
    }
}

fn token_overlap(text: &str, target: &str) -> f64 {
    let source: Vec<String> = text
        .split_whitespace()
        .map(normalize)
        .filter(|word| word.len() > 1)
        .collect();
    let wanted: Vec<String> = target
        .split_whitespace()
        .map(normalize)
        .filter(|word| word.len() > 1)
        .collect();
    if source.is_empty() || wanted.is_empty() {
        return 0.0;
    }
    let matched = wanted
        .iter()
        .filter(|word| {
            source.iter().any(|candidate| {
                candidate == *word || strsim::jaro_winkler(candidate, word) >= 0.82
            })
        })
        .count();
    matched as f64 / wanted.len() as f64
}

fn normalize(value: &str) -> String {
    value
        .chars()
        .flat_map(|c| c.to_lowercase())
        .map(deaccent)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Match OCR lines against the catalog. Only title-sized words are considered
/// so item/ability descriptions cannot masquerade as a card title.
pub fn detect(lines: &[OcrLine], catalog: &[Augment], width: u32, height: u32) -> Vec<Hit> {
    let mut best: Vec<Hit> = Vec::new();
    /* Scale the title/slot thresholds with the captured frame. The live
    1366x768 card titles measured ~14-15 px, so 2.1% was too strict and
    dropped two of three cards. 1.8% gives ~14 px at 768p, ~19 px at 1080p
    and ~26 px at 1440p; the clamp keeps low-res and 4K sane. */
    let title_min = (height as f32 * 0.018).clamp(11.0, 36.0);
    let slot_dx = (60.0 * width as f32 / 1920.0).clamp(30.0, 120.0);
    let slot_dy = (80.0 * height as f32 / 1080.0).clamp(40.0, 160.0);

    for line in lines {
        let title_words: Vec<&OcrWord> = line
            .words
            .iter()
            .filter(|w| w.height >= title_min)
            .collect();
        if title_words.is_empty() {
            continue;
        }
        /* OCR often merges two adjacent card titles into one line. Check every
        window of 1..5 title words instead of only the whole line, so a
        merged "Détermination Super-inventeur" still yields both names. */
        for start in 0..title_words.len() {
            let max_take = 5.min(title_words.len() - start);
            for take in 1..=max_take {
                let window = &title_words[start..start + take];
                let text = window
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                let normalized = normalize(&text);
                if normalized.len() < 4 {
                    continue;
                }

                let x = window.iter().map(|w| w.x).fold(f32::MAX, f32::min);
                let y = window.iter().map(|w| w.y).fold(f32::MAX, f32::min);
                let right = window.iter().map(|w| w.x + w.width).fold(0.0, f32::max);
                let bottom = window.iter().map(|w| w.y + w.height).fold(0.0, f32::max);

                for augment in catalog {
                    let target = normalize(&augment.name);
                    if target.is_empty() {
                        continue;
                    }
                    let mut score = if normalized == target {
                        1.0
                    } else if normalized.len() >= 6 && normalized.contains(&target) {
                        0.96
                    } else if normalized.len() >= 6
                        && target.contains(&normalized)
                        && normalized.len() * 4 >= target.len() * 3
                    {
                        0.9
                    } else {
                        0.0
                    };
                    if score < 0.88 && normalized.len() >= 6 {
                        let jaro = strsim::jaro_winkler(&normalized, &target);
                        if jaro > score {
                            score = jaro;
                        }
                    }
                    if score < 0.88 && normalized.len() >= 8 {
                        if token_overlap(&text, &augment.name) >= 0.75 {
                            score = 0.9;
                        }
                    }
                    if score < 0.88 {
                        continue;
                    }
                    let hit = Hit {
                        id: augment.id,
                        key: augment.key.clone(),
                        name: augment.name.clone(),
                        recognized_text: text.clone(),
                        score,
                        x,
                        y,
                        width: right - x,
                        height: bottom - y,
                    };
                    if let Some(existing) = best.iter_mut().find(|h| h.id == hit.id) {
                        if hit.score > existing.score {
                            *existing = hit;
                        }
                    } else {
                        best.push(hit);
                    }
                }
            }
        }
    }

    /* Two catalog entries can match the same painted card (for example
    "Détermination du titan" and "Détermination du héraut de l'aube", or
    "Infernal Soul" / "Infernal Conduit"). Select the best hit per card slot,
    but reject the slot when a second catalog entry is within 0.03 at the same
    x/y position. A missing card is safer than a confident wrong one. */
    best.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut selected: Vec<Hit> = Vec::new();
    let mut blocked_slots: Vec<f32> = Vec::new();
    for hit in &best {
        if blocked_slots
            .iter()
            .any(|blocked| (blocked - hit.x).abs() <= slot_dx)
        {
            continue;
        }
        let ambiguous = best.iter().any(|other| {
            other.id != hit.id
                && (other.x - hit.x).abs() <= slot_dx
                && (other.y - hit.y).abs() <= slot_dy
                && other.score >= hit.score - 0.03
        });
        if ambiguous {
            blocked_slots.push(hit.x);
            continue;
        }
        if selected
            .iter()
            .all(|existing| (existing.x - hit.x).abs() > slot_dx)
        {
            selected.push(hit.clone());
        }
        if selected.len() == 3 {
            break;
        }
    }
    selected.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    selected
}

/// Shape consumed by the official overlay's `lol:mayhem.gepEvent` store key.
pub fn event(hits: &[Hit], locale: &str) -> Value {
    let matches: Vec<Value> = hits
        .iter()
        .map(|hit| {
            json!({
                "id": hit.id,
                "key": hit.key,
                "name": hit.name,
                "recognizedText": hit.recognized_text,
                "score": hit.score,
                "rect": {
                    "x": hit.x,
                    "y": hit.y,
                    "width": hit.width,
                    "height": hit.height
                }
            })
        })
        .collect();
    json!({
        "locale": locale,
        "source": "ocr",
        "candidateCount": hits.len(),
        "recognizedCount": hits.len(),
        "complete": hits.len() >= 3,
        "matches": matches
    })
}

/// Crop a BGRA frame. A real game screenshot can contain large card art that
/// makes the OCR engine return no text at all; the title/description band is
/// the part that matters.
pub fn crop(frame: &Frame, x: u32, y: u32, width: u32, height: u32) -> Frame {
    let x = x.min(frame.width.saturating_sub(1));
    let y = y.min(frame.height.saturating_sub(1));
    let width = width.min(frame.width - x).max(1);
    let height = height.min(frame.height - y).max(1);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let start = (((y + row) * frame.width + x) * 4) as usize;
        let end = start + (width * 4) as usize;
        pixels.extend_from_slice(&frame.pixels[start..end]);
    }
    Frame {
        width,
        height,
        pixels,
    }
}

/// Save a frame (or crop) as PNG for diagnostics. Local only.
pub fn save_png(frame: &Frame, path: &str) -> Result<(), String> {
    let mut rgba = Vec::with_capacity(frame.pixels.len());
    for pixel in frame.pixels.chunks_exact(4) {
        rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
    }
    let image = image::RgbaImage::from_raw(frame.width, frame.height, rgba)
        .ok_or_else(|| "diagnostics: bad frame size".to_string())?;
    image.save(path).map_err(|error| error.to_string())
}

/// The middle band that carries the augment card titles and descriptions.
pub fn center_crop(frame: &Frame) -> Frame {
    let x = frame.width * 5 / 100;
    let y = frame.height * 20 / 100;
    let width = frame.width * 90 / 100;
    let height = frame.height * 60 / 100;
    crop(frame, x, y, width, height)
}

/// OCR a PNG/JPEG file. Used by `mayhem:ocr-image` and the smoke test.
pub fn load_image(path: &str) -> Result<Frame, String> {
    let image = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    let (width, height) = image.dimensions();
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    for pixel in image.pixels() {
        bgra.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
    }
    Ok(Frame {
        width,
        height,
        pixels: bgra,
    })
}

pub fn recognize_image(path: &str, locale: &str) -> Result<Vec<OcrLine>, String> {
    recognize(&load_image(path)?, locale)
}

/// BitBlt a rectangle of the desktop into a top-down BGRA frame.
pub fn capture_rect(x: i32, y: i32, width: i32, height: i32) -> Result<Frame, String> {
    if width <= 0 || height <= 0 {
        return Err("capture: empty rectangle".to_string());
    }
    unsafe {
        let screen = GetDC(HWND(null_mut()));
        if screen.is_invalid() {
            return Err("capture: GetDC failed".to_string());
        }
        let memory = CreateCompatibleDC(screen);
        if memory.is_invalid() {
            ReleaseDC(HWND(null_mut()), screen);
            return Err("capture: CreateCompatibleDC failed".to_string());
        }

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = null_mut();
        let bitmap =
            CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut bits, None, 0).map_err(win_err)?;
        if bitmap.is_invalid() || bits.is_null() {
            DeleteDC(memory);
            ReleaseDC(HWND(null_mut()), screen);
            return Err("capture: CreateDIBSection failed".to_string());
        }
        let previous = SelectObject(memory, HGDIOBJ(bitmap.0));
        let copied = BitBlt(memory, 0, 0, width, height, screen, x, y, SRCCOPY);
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        std::ptr::copy_nonoverlapping(bits as *const u8, pixels.as_mut_ptr(), pixels.len());
        for pixel in pixels.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
        SelectObject(memory, previous);
        DeleteObject(HGDIOBJ(bitmap.0));
        DeleteDC(memory);
        ReleaseDC(HWND(null_mut()), screen);
        copied.map_err(win_err)?;
        Ok(Frame {
            width: width as u32,
            height: height as u32,
            pixels,
        })
    }
}

/// Raw HWND for a top-level window title. Used by the WGC test path.
pub fn window_hwnd(title: &str) -> Option<isize> {
    let hwnd = unsafe { FindWindowW(None, &HSTRING::from(title)) }.ok()?;
    if hwnd.0.is_null() {
        None
    } else {
        Some(hwnd.0 as isize)
    }
}

/// Screen rectangle of a top-level window (outer frame). Used by the blind
/// capture test so the OCR watcher can run without League.
pub fn window_screen_rect(title: &str) -> Result<(i32, i32, i32, i32), String> {
    let hwnd = unsafe { FindWindowW(None, &HSTRING::from(title)) }.map_err(|e| e.to_string())?;
    if hwnd.0.is_null() {
        return Err(format!("window not found: {title}"));
    }
    let mut rect = windows::Win32::Foundation::RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect).map_err(|e| e.to_string())? };
    Ok((
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    ))
}

/// Capture the primary monitor. The production watcher uses the League client
/// rectangle instead; this entry point is what the blind smoke test drives.
pub fn capture_primary() -> Result<Frame, String> {
    let width = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_CXSCREEN,
        )
    };
    let height = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_CYSCREEN,
        )
    };
    capture_rect(0, 0, width, height)
}

// ---------------------------------------------------------------------------
// Windows Graphics Capture fallback
// ---------------------------------------------------------------------------

use std::sync::mpsc::{self, Sender};
use std::time::Duration as StdDuration;

use windows_capture::capture::{Context as WgcContext, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame as WgcFrame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings as WgcSettings,
};
use windows_capture::window::Window as WgcWindow;

struct WgcOneShot {
    sender: Sender<(u32, u32, Vec<u8>)>,
}

impl GraphicsCaptureApiHandler for WgcOneShot {
    type Flags = Sender<(u32, u32, Vec<u8>)>;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn new(ctx: WgcContext<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self { sender: ctx.flags })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut WgcFrame,
        _control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let mut buffer = frame.buffer()?;
        let width = buffer.width();
        let height = buffer.height();
        let mut scratch = Vec::new();
        let packed = buffer.as_nopadding_buffer(&mut scratch).to_vec();
        let _ = self.sender.send((width, height, packed));
        Ok(())
    }
}

/// Capture a window with Windows Graphics Capture. Unlike BitBlt of the
/// desktop DC, WGC reads the composed DirectX surface, so it keeps working
/// when the League window is exclusive-fullscreen. The overlay is hidden by
/// the caller, and WGC captures only the game window.
pub fn capture_wgc(hwnd: isize) -> Result<Frame, String> {
    if hwnd == 0 {
        return Err("wgc: empty hwnd".to_string());
    }
    let (sender, receiver) = mpsc::channel();
    let window = WgcWindow::from_raw_hwnd(hwnd as *mut c_void);
    let settings = WgcSettings::new(
        window,
        CursorCaptureSettings::WithoutCursor,
        DrawBorderSettings::WithoutBorder,
        SecondaryWindowSettings::Exclude,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        sender,
    );
    let control =
        WgcOneShot::start_free_threaded(settings).map_err(|error| format!("wgc start: {error}"))?;
    let received = receiver.recv_timeout(StdDuration::from_secs(3));
    let _ = control.stop();
    let (width, height, mut pixels) = received.map_err(|error| format!("wgc frame: {error}"))?;
    let expected = (width as usize) * (height as usize) * 4;
    if pixels.len() < expected {
        return Err(format!("wgc: short frame {} < {}", pixels.len(), expected));
    }
    pixels.truncate(expected);
    for pixel in pixels.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    Ok(Frame {
        width,
        height,
        pixels,
    })
}

/// True when BitBlt produced a black frame (the classic exclusive-fullscreen
/// failure). A sample of the pixels is used so the check is cheap.
pub fn is_mostly_black(frame: &Frame) -> bool {
    let mut total = 0u64;
    let mut count = 0u64;
    for pixel in frame.pixels.chunks_exact(4).step_by(97) {
        total += pixel[0] as u64 + pixel[1] as u64 + pixel[2] as u64;
        count += 3;
    }
    count > 0 && total / count < 8
}
