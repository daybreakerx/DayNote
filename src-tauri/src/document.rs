use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use chrono::Local;
use daynote_core::{content_hash, is_supported_image_extension};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WindowEvent};
use uuid::Uuid;

use crate::platform;

pub const DOCUMENT_EXTERNAL_CHANGED_EVENT: &str = "daynote://document-external-changed";
pub const DOCUMENT_CLOSE_REQUESTED_EVENT: &str = "daynote://document-close-requested";
pub const DOCUMENT_FLUSH_AND_CLOSE_EVENT: &str = "daynote://document-flush-and-close";

const DOC_REVEAL_FALLBACK_MS: u64 = 1200;
const INTERNAL_WRITE_GRACE_MS: u64 = 1500;
const MAX_DOC_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const DOC_DEFAULT_WIDTH: f64 = 880.0;
const DOC_DEFAULT_HEIGHT: f64 = 720.0;
const DOC_MIN_WIDTH: f64 = 520.0;
const DOC_MIN_HEIGHT: f64 = 380.0;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSnapshot {
    pub window_label: String,
    pub file_path: String,
    pub file_name: String,
    pub parent_dir: String,
    pub content: String,
    pub read_only: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSaveResult {
    pub saved_at: String,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentExternalChangePayload {
    pub window_label: String,
    pub content: Option<String>,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSaveImageResult {
    pub rel_path: String,
    pub file_name: String,
}

struct DocumentSession {
    canonical_path: PathBuf,
    last_saved_hash: String,
    last_internal_write: Option<Instant>,
    allow_close: bool,
    reveal_gen: u64,
    pending_reveal: bool,
    _watcher: Option<RecommendedWatcher>,
}

#[derive(Default)]
struct DocumentManagerInner {
    sessions: HashMap<String, DocumentSession>,
    path_to_label: HashMap<String, String>,
    cascade_index: usize,
}

#[derive(Clone, Default)]
pub struct DocumentManager {
    inner: Arc<Mutex<DocumentManagerInner>>,
    next_reveal_gen: Arc<AtomicU64>,
}

impl DocumentManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_open_windows(&self) -> bool {
        self.inner
            .lock()
            .map(|guard| !guard.sessions.is_empty())
            .unwrap_or(false)
    }

    fn find_label_by_path_key(&self, path_key: &str) -> Option<String> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.path_to_label.get(path_key).cloned())
    }

    fn remove_session(&self, label: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(session) = guard.sessions.remove(label) {
                let key = normalized_path_key(&session.canonical_path);
                if guard.path_to_label.get(&key).map(String::as_str) == Some(label) {
                    guard.path_to_label.remove(&key);
                }
            }
        }
    }

    fn mark_allow_close(&self, label: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(session) = guard.sessions.get_mut(label) {
                session.allow_close = true;
            }
        }
    }

    fn should_allow_close(&self, label: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.sessions.get(label).map(|s| s.allow_close))
            .unwrap_or(true)
    }

    fn clear_pending_reveal(&self, label: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|mut guard| {
                guard.sessions.get_mut(label).map(|s| {
                    let was = s.pending_reveal;
                    s.pending_reveal = false;
                    was
                })
            })
            .unwrap_or(false)
    }

    fn take_pending_reveal_if_gen(&self, label: &str, expected_gen: u64) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|mut guard| {
                guard.sessions.get_mut(label).map(|s| {
                    if s.pending_reveal && s.reveal_gen == expected_gen {
                        s.pending_reveal = false;
                        true
                    } else {
                        false
                    }
                })
            })
            .unwrap_or(false)
    }
}

pub fn strip_windows_verbatim_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

fn normalized_path_key(path: &Path) -> String {
    let display = strip_windows_verbatim_prefix(path);
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        display.to_ascii_lowercase()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        display
    }
}

pub fn is_markdown_file_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown"))
        .unwrap_or(false)
}

/// Extracts existing `.md` / `.markdown` file paths from process arguments (skipping argv[0]
/// and CLI flags), resolving relative paths against `cwd`.
pub fn extract_markdown_file_args<I, S>(args: I, cwd: Option<&Path>) -> Vec<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut results = Vec::new();
    let mut seen_keys = HashSet::new();

    for raw in args.into_iter().skip(1) {
        let s = raw.as_ref().to_string_lossy();
        let trimmed = s.trim().trim_matches('"');
        if trimmed.is_empty() || trimmed.starts_with('-') {
            continue;
        }
        let candidate = PathBuf::from(trimmed);
        let resolved = if candidate.is_absolute() {
            candidate
        } else if let Some(base) = cwd {
            base.join(candidate)
        } else {
            candidate
        };
        if !is_markdown_file_path(&resolved) || !resolved.is_file() {
            continue;
        }
        let canonical = fs::canonicalize(&resolved).unwrap_or(resolved);
        let key = normalized_path_key(&canonical);
        if seen_keys.insert(key) {
            results.push(canonical);
        }
    }

    results
}

fn build_snapshot(label: &str, canonical_path: &Path) -> Result<DocumentSnapshot, String> {
    let content = fs::read_to_string(canonical_path)
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("无法读取 Markdown 文件", "Failed to read Markdown file")))?;
    let display_path = strip_windows_verbatim_prefix(canonical_path);
    let clean_path = Path::new(&display_path);
    let file_name = clean_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Untitled.md")
        .to_string();
    let parent_dir = clean_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let read_only = fs::metadata(canonical_path)
        .map(|m| m.permissions().readonly())
        .unwrap_or(false);

    Ok(DocumentSnapshot {
        window_label: label.to_string(),
        file_path: display_path,
        file_name,
        parent_dir,
        content,
        read_only,
    })
}

fn spawn_file_watcher(
    app: &AppHandle,
    label: String,
    canonical_path: PathBuf,
) -> Option<RecommendedWatcher> {
    let parent_dir = canonical_path.parent()?.to_path_buf();
    let target_name = canonical_path.file_name()?.to_os_string();
    let app_handle = app.clone();
    let watch_path = canonical_path.clone();

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let Ok(event) = res else {
            return;
        };
        let relevant_kind = matches!(
            event.kind,
            EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
        );
        if !relevant_kind {
            return;
        }
        let hits_target = event.paths.iter().any(|p| {
            p.file_name()
                .map(|n| n.eq_ignore_ascii_case(&target_name))
                .unwrap_or(false)
        });
        if !hits_target {
            return;
        }

        let manager = app_handle.state::<DocumentManager>();
        let (is_internal, prev_hash) = {
            let Ok(guard) = manager.inner.lock() else {
                return;
            };
            let Some(session) = guard.sessions.get(&label) else {
                return;
            };
            let internal = session
                .last_internal_write
                .map(|t| t.elapsed() < Duration::from_millis(INTERNAL_WRITE_GRACE_MS))
                .unwrap_or(false);
            (internal, session.last_saved_hash.clone())
        };
        if is_internal {
            return;
        }

        // Brief debounce so atomic rewrites by external editors finish flushing.
        thread::sleep(Duration::from_millis(80));
        match fs::read_to_string(&watch_path) {
            Ok(next_content) => {
                let next_hash = content_hash(&next_content);
                if next_hash == prev_hash {
                    return;
                }
                if let Ok(mut guard) = manager.inner.lock() {
                    if let Some(session) = guard.sessions.get_mut(&label) {
                        session.last_saved_hash = next_hash;
                    }
                }
                let _ = app_handle.emit_to(
                    &label,
                    DOCUMENT_EXTERNAL_CHANGED_EVENT,
                    DocumentExternalChangePayload {
                        window_label: label.clone(),
                        content: Some(next_content),
                        deleted: false,
                    },
                );
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {
                let _ = app_handle.emit_to(
                    &label,
                    DOCUMENT_EXTERNAL_CHANGED_EVENT,
                    DocumentExternalChangePayload {
                        window_label: label.clone(),
                        content: None,
                        deleted: true,
                    },
                );
            }
            Err(_) => {}
        }
    })
    .ok()?;

    watcher.watch(&parent_dir, RecursiveMode::NonRecursive).ok()?;
    Some(watcher)
}

pub fn open_document_window(
    app: &AppHandle,
    raw_path: PathBuf,
    source: crate::telemetry::DocumentOpenSource,
) -> Result<String, String> {
    if !raw_path.is_file() {
        return Err(crate::i18n::pick("找不到指定的 Markdown 文件", "Markdown file not found").to_string());
    }
    let canonical = fs::canonicalize(&raw_path).unwrap_or(raw_path);
    let path_key = normalized_path_key(&canonical);
    let manager = app.state::<DocumentManager>();

    // Focus existing window if this file is already open.
    if let Some(existing_label) = manager.find_label_by_path_key(&path_key) {
        if let Some(win) = app.get_webview_window(&existing_label) {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
            return Ok(existing_label);
        }
        manager.remove_session(&existing_label);
    }

    let label = format!("doc-{}", &Uuid::new_v4().simple().to_string()[..8]);
    let snapshot = build_snapshot(&label, &canonical)?;
    let initial_hash = content_hash(&snapshot.content);
    let reveal_gen = manager.next_reveal_gen.fetch_add(1, Ordering::AcqRel) + 1;
    let watcher = spawn_file_watcher(app, label.clone(), canonical.clone());

    let cascade = {
        let mut guard = manager.inner.lock().map_err(|e| e.to_string())?;
        let idx = guard.cascade_index % 6;
        guard.cascade_index = guard.cascade_index.wrapping_add(1);
        guard.path_to_label.insert(path_key, label.clone());
        guard.sessions.insert(
            label.clone(),
            DocumentSession {
                canonical_path: canonical.clone(),
                last_saved_hash: initial_hash,
                last_internal_write: None,
                allow_close: false,
                reveal_gen,
                pending_reveal: true,
                _watcher: watcher,
            },
        );
        idx
    };

    let win10_frame = platform::uses_css_rounded_frame();
    let bootstrap_json = serde_json::to_string(&snapshot)
        .map_err(|e| e.to_string())?
        .replace('<', "\\u003c");
    let doc_content_width = crate::settings::current_document_content_width(app);
    let doc_font_size = crate::settings::current_document_font_size(app);
    let bootstrap_bg = if win10_frame { "transparent" } else { "#FDFCF8" };
    let doc_bootstrap_script = format!(
        "window.__DAYNOTE_DOC_BOOTSTRAP__ = {bootstrap_json};\
         window.__DAYNOTE_DOC_PREFS__ = {{\"contentWidth\":{doc_content_width},\"fontSize\":{doc_font_size}}};\
         (function(){{\
           var applyBg = function(){{ if (document.documentElement) {{ document.documentElement.style.backgroundColor = '{bootstrap_bg}'; }} }};\
           applyBg();\
           document.addEventListener('DOMContentLoaded', applyBg, {{ once: true }});\
         }})();"
    );
    let url = if win10_frame {
        format!("index.html?view=document&docWindowLabel={label}&frame=win10")
    } else {
        format!("index.html?view=document&docWindowLabel={label}")
    };
    let title = format!("{} — DayNote", snapshot.file_name);

    let mut builder = crate::windows::webview_window_builder(app, &label, WebviewUrl::App(url.into()))
        .title(&title)
        .inner_size(DOC_DEFAULT_WIDTH, DOC_DEFAULT_HEIGHT)
        .min_inner_size(DOC_MIN_WIDTH, DOC_MIN_HEIGHT)
        .resizable(true)
        .maximizable(true)
        .minimizable(true)
        .decorations(false)
        .visible(false)
        .focused(true)
        .skip_taskbar(false)
        .initialization_script(&doc_bootstrap_script);

    if win10_frame {
        builder = builder
            .transparent(true)
            .shadow(false)
            .background_color(Color(0, 0, 0, 0));
    } else {
        builder = builder
            .transparent(false)
            .shadow(true)
            .background_color(Color(0xFD, 0xFC, 0xF8, 0xFF));
    }

    if cascade == 0 {
        builder = builder.center();
    } else {
        let offset = (cascade as f64) * 28.0;
        builder = builder.position(120.0 + offset, 80.0 + offset);
    }

    let window = match builder.build() {
        Ok(w) => w,
        Err(err) => {
            manager.remove_session(&label);
            crate::telemetry::record_error(
                app,
                crate::telemetry::ErrorDomain::Window,
                crate::telemetry::TelemetryErrorCode::WindowCreateFailed,
            );
            return Err(err.to_string());
        }
    };

    crate::telemetry::record_event(
        app,
        crate::telemetry::TelemetryEvent::DocumentOpened(
            crate::telemetry::DocumentOpenedProps { source },
        ),
    );

    if !win10_frame {
        platform::apply_rounded_window_corners(&window);
    }

    let app_for_event = app.clone();
    let label_for_event = label.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            let mgr = app_for_event.state::<DocumentManager>();
            if !mgr.should_allow_close(&label_for_event) {
                api.prevent_close();
                let _ = app_for_event.emit_to(
                    &label_for_event,
                    DOCUMENT_CLOSE_REQUESTED_EVENT,
                    &label_for_event,
                );
            }
        }
        WindowEvent::Destroyed => {
            let mgr = app_for_event.state::<DocumentManager>();
            mgr.remove_session(&label_for_event);
        }
        _ => {}
    });

    // Fallback reveal in case WebView fails to call reveal_document_window promptly.
    let app_fallback = app.clone();
    let label_fallback = label.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(DOC_REVEAL_FALLBACK_MS));
        let mgr = app_fallback.state::<DocumentManager>();
        if mgr.take_pending_reveal_if_gen(&label_fallback, reveal_gen) {
            if let Some(win) = app_fallback.get_webview_window(&label_fallback) {
                let _ = win.show();
                let _ = win.set_focus();
            }
        }
    });

    Ok(label)
}

pub fn reveal_document_window(app: &AppHandle, window: &WebviewWindow) -> Result<(), String> {
    let mgr = app.state::<DocumentManager>();
    let _ = mgr.clear_pending_reveal(window.label());
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    Ok(())
}

pub fn force_close_document_window(app: &AppHandle, window: &WebviewWindow) -> Result<(), String> {
    let mgr = app.state::<DocumentManager>();
    mgr.mark_allow_close(window.label());
    let _ = window.destroy();
    Ok(())
}

/// Emits `DOCUMENT_FLUSH_AND_CLOSE_EVENT` to every open standalone document window so each
/// WebView can durably save dirty buffers and close cleanly before an app update / restart.
pub fn request_flush_and_close_all_document_windows(app: &AppHandle) -> Vec<String> {
    let labels: Vec<String> = app
        .webview_windows()
        .keys()
        .filter(|label| label.starts_with("doc-"))
        .cloned()
        .collect();
    for label in &labels {
        let _ = app.emit_to(label, DOCUMENT_FLUSH_AND_CLOSE_EVENT, label);
    }
    labels
}

/// Waits up to `timeout` for the given standalone document windows to finish flushing and close,
/// then forcibly destroys any still-open document windows.
pub fn wait_and_force_close_document_windows(
    app: &AppHandle,
    labels: &[String],
    timeout: Duration,
) {
    if labels.is_empty() {
        return;
    }
    let deadline = Instant::now() + timeout;
    loop {
        let remaining: Vec<&String> = labels
            .iter()
            .filter(|label| app.get_webview_window(label.as_str()).is_some())
            .collect();
        if remaining.is_empty() {
            break;
        }
        if Instant::now() >= deadline {
            if let Some(mgr) = app.try_state::<DocumentManager>() {
                for label in remaining {
                    mgr.mark_allow_close(label);
                    if let Some(win) = app.get_webview_window(label.as_str()) {
                        let _ = win.destroy();
                    }
                }
            }
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub fn get_document_state(app: &AppHandle, window_label: &str) -> Result<DocumentSnapshot, String> {
    let canonical = {
        let mgr = app.state::<DocumentManager>();
        let guard = mgr.inner.lock().map_err(|e| e.to_string())?;
        guard
            .sessions
            .get(window_label)
            .map(|s| s.canonical_path.clone())
            .ok_or_else(|| format!("document session not found: {window_label}"))?
    };
    build_snapshot(window_label, &canonical)
}

/// Atomically writes `bytes` to `target` via a same-directory hidden temp file
/// (`.daynote-tmp-<uuid>`), `sync_all()`, and atomic replace (`ReplaceFileW` / `MoveFileExW` on
/// Windows, `rename` on Unix) without ever leaving a `.bak` file.
/// Falls back to direct write only if creating/replacing the temp file hits `PermissionDenied`.
fn atomic_write_document_file(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = target.parent().ok_or_else(|| {
        std::io::Error::new(ErrorKind::InvalidInput, "target path has no parent")
    })?;
    let tmp_path = parent.join(format!(".daynote-tmp-{}", Uuid::new_v4().simple()));

    let write_tmp = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        platform::set_hidden_file_attribute(&tmp_path);
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_tmp {
        let _ = fs::remove_file(&tmp_path);
        if err.kind() == ErrorKind::PermissionDenied {
            let mut file = File::create(target)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            return Ok(());
        }
        return Err(err);
    }

    let mut last_err = None;
    for attempt in 0..3 {
        match platform::atomic_replace_file(&tmp_path, target) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == ErrorKind::PermissionDenied && attempt < 2 => {
                last_err = Some(err);
                thread::sleep(Duration::from_millis(20));
            }
            Err(err) => {
                last_err = Some(err);
                break;
            }
        }
    }

    let _ = fs::remove_file(&tmp_path);
    if last_err
        .as_ref()
        .is_some_and(|e| e.kind() == ErrorKind::PermissionDenied)
    {
        let mut file = File::create(target)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        return Ok(());
    }

    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(ErrorKind::Other, "failed to replace document file")
    }))
}

pub fn save_document_file(
    app: &AppHandle,
    window_label: &str,
    content: String,
) -> Result<DocumentSaveResult, String> {
    let canonical = {
        let mgr = app.state::<DocumentManager>();
        let guard = mgr.inner.lock().map_err(|e| e.to_string())?;
        guard
            .sessions
            .get(window_label)
            .map(|s| s.canonical_path.clone())
            .ok_or_else(|| format!("document session not found: {window_label}"))?
    };

    let hash = content_hash(&content);
    {
        let mgr = app.state::<DocumentManager>();
        if let Ok(mut guard) = mgr.inner.lock() {
            if let Some(session) = guard.sessions.get_mut(window_label) {
                session.last_internal_write = Some(Instant::now());
            }
        };
    }

    atomic_write_document_file(&canonical, content.as_bytes()).map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("保存文件失败", "Failed to save file")
        )
    })?;

    // Only update `last_saved_hash` after the write has durably succeeded.
    {
        let mgr = app.state::<DocumentManager>();
        if let Ok(mut guard) = mgr.inner.lock() {
            if let Some(session) = guard.sessions.get_mut(window_label) {
                session.last_internal_write = Some(Instant::now());
                session.last_saved_hash = hash.clone();
            }
        };
    }

    Ok(DocumentSaveResult {
        saved_at: chrono::Utc::now().to_rfc3339(),
        content_hash: hash,
    })
}

pub fn reload_document_file(
    app: &AppHandle,
    window_label: &str,
) -> Result<DocumentSnapshot, String> {
    let snapshot = get_document_state(app, window_label)?;
    let hash = content_hash(&snapshot.content);
    let mgr = app.state::<DocumentManager>();
    if let Ok(mut guard) = mgr.inner.lock() {
        if let Some(session) = guard.sessions.get_mut(window_label) {
            session.last_saved_hash = hash;
        }
    }
    Ok(snapshot)
}

fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        "svg" => Some("image/svg+xml"),
        "ico" => Some("image/x-icon"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}

fn ext_for_mime(mime: &str) -> Option<&'static str> {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/bmp" => Some("bmp"),
        _ => None,
    }
}

fn resolve_relative_image_candidates(doc_dir: &Path, raw_src: &str) -> Vec<PathBuf> {
    let trimmed = raw_src.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let without_pipe = trimmed.split('|').next().unwrap_or(trimmed).trim();
    let without_angle = without_pipe
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(without_pipe);
    let end_qf = without_angle
        .find(|c| c == '?' || c == '#')
        .unwrap_or(without_angle.len());
    let base_str = &without_angle[..end_qf];
    if base_str.is_empty() {
        return Vec::new();
    }

    let variants = [
        percent_decode_lossy(base_str),
        base_str.to_string(),
    ];
    let mut candidates = Vec::new();
    for v in variants {
        let cleaned = v.replace('\\', "/");
        if cleaned.contains('\0') {
            continue;
        }
        let p = Path::new(&cleaned);
        if p.is_absolute() {
            candidates.push(p.to_path_buf());
        } else {
            let normalized_parts = p.components().all(|c| !matches!(c, Component::Prefix(_)));
            if normalized_parts {
                candidates.push(doc_dir.join(p));
                if !cleaned.contains('/') {
                    candidates.push(doc_dir.join("assets").join(p));
                }
            }
        }
    }
    candidates
}

pub fn read_document_image(
    app: &AppHandle,
    window_label: &str,
    raw_src: String,
) -> Result<String, String> {
    let doc_dir = {
        let mgr = app.state::<DocumentManager>();
        let guard = mgr.inner.lock().map_err(|e| e.to_string())?;
        guard
            .sessions
            .get(window_label)
            .and_then(|s| s.canonical_path.parent().map(Path::to_path_buf))
            .ok_or_else(|| format!("document session not found: {window_label}"))?
    };

    let candidates = resolve_relative_image_candidates(&doc_dir, &raw_src);
    let target = candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| "image not found".to_string())?;

    let ext = target
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    if !is_supported_image_extension(ext) {
        return Err("unsupported image file type".to_string());
    }
    let mime = mime_for_ext(ext).ok_or_else(|| "unsupported image mime type".to_string())?;
    let meta = fs::metadata(&target).map_err(|e| e.to_string())?;
    if meta.len() as usize > MAX_DOC_IMAGE_BYTES {
        return Err("image too large".to_string());
    }
    let bytes = fs::read(&target).map_err(|e| e.to_string())?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{b64}"))
}

/// Saves a pasted image directly into the same directory as the currently open Markdown file.
pub fn save_document_pasted_image(
    app: &AppHandle,
    window_label: &str,
    mime_type: &str,
    bytes: &[u8],
) -> Result<DocumentSaveImageResult, String> {
    if bytes.is_empty() {
        return Err(crate::i18n::pick("图片内容为空", "Image data is empty").to_string());
    }
    if bytes.len() > MAX_DOC_IMAGE_BYTES {
        return Err(crate::i18n::pick("图片超过 20MB 限制", "Image exceeds 20 MB limit").to_string());
    }
    let ext = ext_for_mime(mime_type).ok_or_else(|| {
        crate::i18n::pick("不支持的图片格式", "Unsupported image format").to_string()
    })?;

    let doc_dir = {
        let mgr = app.state::<DocumentManager>();
        let guard = mgr.inner.lock().map_err(|e| e.to_string())?;
        guard
            .sessions
            .get(window_label)
            .and_then(|s| s.canonical_path.parent().map(Path::to_path_buf))
            .ok_or_else(|| format!("document session not found: {window_label}"))?
    };

    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let mut file_name = format!("image-{stamp}.{ext}");
    let mut target = doc_dir.join(&file_name);
    let mut suffix = 2usize;
    while target.exists() {
        file_name = format!("image-{stamp}-{suffix}.{ext}");
        target = doc_dir.join(&file_name);
        suffix += 1;
    }

    fs::write(&target, bytes).map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("保存粘贴图片失败（目录可能只读）", "Failed to save pasted image (folder may be read-only)")
        )
    })?;

    Ok(DocumentSaveImageResult {
        rel_path: file_name.clone(),
        file_name,
    })
}

pub fn reveal_document_in_folder(app: &AppHandle, window_label: &str) -> Result<(), String> {
    let canonical = {
        let mgr = app.state::<DocumentManager>();
        let guard = mgr.inner.lock().map_err(|e| e.to_string())?;
        guard
            .sessions
            .get(window_label)
            .map(|s| s.canonical_path.clone())
            .ok_or_else(|| format!("document session not found: {window_label}"))?
    };
    platform::reveal_file_in_folder(&canonical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn extract_markdown_file_args_filters_flags_and_dedups() {
        let dir = std::env::temp_dir().join(format!("daynote-doc-test-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        let md1 = dir.join("readme.md");
        let md2 = dir.join("notes.MARKDOWN");
        let txt = dir.join("plain.txt");
        fs::write(&md1, "# hi").unwrap();
        fs::write(&md2, "# two").unwrap();
        fs::write(&txt, "ignore").unwrap();

        let args = vec![
            OsString::from("daynote-desktop.exe"),
            OsString::from("--flag"),
            OsString::from("readme.md"),
            OsString::from(md1.to_string_lossy().to_string()),
            OsString::from(md2.to_string_lossy().to_string()),
            OsString::from(txt.to_string_lossy().to_string()),
            OsString::from("missing.md"),
        ];

        let found = extract_markdown_file_args(args, Some(&dir));
        assert_eq!(found.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_document_file_replaces_content_without_bak_or_tmp_leftovers() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-doc-atomic-test-{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("sample.md");
        fs::write(&target, "old content").unwrap();

        atomic_write_document_file(&target, b"new atomic content").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "new atomic content");

        // Verify strictly zero .bak or .daynote-tmp-* files left in the user directory
        let entries: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries, vec!["sample.md".to_string()]);

        // Also test MoveFileExW path when target does not yet exist: file must NOT become hidden
        let fresh_target = dir.join("fresh.md");
        atomic_write_document_file(&fresh_target, b"fresh content").unwrap();
        assert_eq!(fs::read_to_string(&fresh_target).unwrap(), "fresh content");

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
            assert_eq!(
                fs::metadata(&target).unwrap().file_attributes() & FILE_ATTRIBUTE_HIDDEN,
                0,
                "replaced document must not inherit hidden attribute"
            );
            assert_eq!(
                fs::metadata(&fresh_target).unwrap().file_attributes() & FILE_ATTRIBUTE_HIDDEN,
                0,
                "newly written document via MoveFileExW must not inherit hidden attribute"
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
