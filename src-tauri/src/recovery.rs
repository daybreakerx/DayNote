use std::backtrace::Backtrace;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::window::Color;
use tauri::{AppHandle, WebviewUrl};

pub const RECOVERY_WINDOW_LABEL: &str = "recovery";
pub const CRASH_LOOP_THRESHOLD: u32 = 2;
pub const MAX_CONSECUTIVE_CRASHES: u32 = 99;
pub const MAX_CRASH_LOG_BYTES: usize = 256 * 1024;
pub const HEALTHY_UPTIME_SECS: u64 = 15;

const APP_IDENTIFIER: &str = "com.daybreaker.daynote";
const BOOT_GUARD_FILE: &str = "boot-guard.json";
const LOGS_DIR_NAME: &str = "logs";
const CRASH_LOG_FILE: &str = "crash.log";
const CRASH_ENTRY_MARKER: &str = "=== DayNote ";
const MAX_CRASH_MESSAGE_CHARS: usize = 500;
const MAX_EXCERPT_CHARS: usize = 2400;
const RECOVERY_WINDOW_WIDTH: f64 = 480.0;
const RECOVERY_WINDOW_HEIGHT: f64 = 560.0;

static CRASH_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static BOOT_GUARD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static OBSERVED_PANIC_THIS_PROCESS: AtomicBool = AtomicBool::new(false);

fn crash_log_lock() -> &'static Mutex<()> {
    CRASH_LOG_LOCK.get_or_init(|| Mutex::new(()))
}

fn boot_guard_lock() -> &'static Mutex<()> {
    BOOT_GUARD_LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecoveryReason {
    CrashLoop,
    CliFlag,
    ShiftKey,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BootGuardState {
    pub boot_id: String,
    pub version: String,
    pub consecutive_crashes: u32,
    pub last_start_epoch_secs: u64,
    pub last_crash_message: Option<String>,
    pub last_clean_exit: bool,
    pub observed_panic: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousBootSnapshot {
    pub boot_id: String,
    pub version: String,
    pub had_unclean_exit: bool,
    pub had_panic: bool,
    pub consecutive_crashes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryBootDecision {
    pub safe_mode: bool,
    pub reason: Option<RecoveryReason>,
    pub consecutive_crashes: u32,
    pub last_crash_message: Option<String>,
    pub previous_boot: Option<PreviousBootSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverySnapshot {
    pub active: bool,
    pub reason: Option<RecoveryReason>,
    pub consecutive_crashes: u32,
    pub current_version: String,
    pub crash_log_path: String,
    pub last_crash_excerpt: Option<String>,
    pub notes_dir: String,
    pub config_dir: String,
    pub is_msix: bool,
}

pub struct RecoveryState {
    active: bool,
    reason: Option<RecoveryReason>,
    consecutive_crashes: u32,
    current_version: String,
    config_dir: PathBuf,
    notes_dir: PathBuf,
    last_crash_message: Option<String>,
    is_msix: bool,
}

impl RecoveryState {
    pub fn new(
        decision: &RecoveryBootDecision,
        current_version: String,
        config_dir: PathBuf,
        notes_dir: PathBuf,
        is_msix: bool,
    ) -> Self {
        Self {
            active: decision.safe_mode,
            reason: decision.reason,
            consecutive_crashes: decision.consecutive_crashes,
            current_version,
            config_dir,
            notes_dir,
            last_crash_message: decision.last_crash_message.clone(),
            is_msix,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn reason(&self) -> Option<RecoveryReason> {
        self.reason
    }

    pub fn consecutive_crashes(&self) -> u32 {
        self.consecutive_crashes
    }

    pub fn current_version(&self) -> &str {
        &self.current_version
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn notes_dir(&self) -> &Path {
        &self.notes_dir
    }

    pub fn logs_dir(&self) -> PathBuf {
        logs_dir_for(&self.config_dir)
    }

    pub fn snapshot(&self) -> RecoverySnapshot {
        let log_path = crash_log_path_for(&self.config_dir);
        let excerpt = extract_recent_crash_excerpt(
            &self.config_dir,
            self.last_crash_message.as_deref(),
        );
        RecoverySnapshot {
            active: self.active,
            reason: self.reason,
            consecutive_crashes: self.consecutive_crashes,
            current_version: self.current_version.clone(),
            crash_log_path: log_path.to_string_lossy().to_string(),
            last_crash_excerpt: excerpt,
            notes_dir: self.notes_dir.to_string_lossy().to_string(),
            config_dir: self.config_dir.to_string_lossy().to_string(),
            is_msix: self.is_msix,
        }
    }
}

pub fn logs_dir_for(config_dir: &Path) -> PathBuf {
    config_dir.join(LOGS_DIR_NAME)
}

pub fn crash_log_path_for(config_dir: &Path) -> PathBuf {
    logs_dir_for(config_dir).join(CRASH_LOG_FILE)
}

pub fn boot_guard_path_for(config_dir: &Path) -> PathBuf {
    config_dir.join(BOOT_GUARD_FILE)
}

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_dev_isolated_mode() -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    !matches!(
        std::env::var("DAYNOTE_USE_PROD_DATA").ok().as_deref(),
        Some("1" | "true" | "TRUE")
    )
}

fn env_profile_dir() -> Option<PathBuf> {
    std::env::var("DAYNOTE_PROFILE_DIR")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn os_standard_config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join(APP_IDENTIFIER);
            }
        }
        if let Some(userprofile) = std::env::var_os("USERPROFILE") {
            if !userprofile.is_empty() {
                return PathBuf::from(userprofile)
                    .join("AppData")
                    .join("Roaming")
                    .join(APP_IDENTIFIER);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join(APP_IDENTIFIER);
            }
        }
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join(APP_IDENTIFIER);
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home).join(".config").join(APP_IDENTIFIER);
            }
        }
    }
    std::env::temp_dir().join(APP_IDENTIFIER)
}

/// Resolves the profile config directory BEFORE Tauri `AppHandle` exists, mirroring
/// `settings.rs` profile isolation (`DAYNOTE_PROFILE_DIR` -> `<repo>/.daynote-dev` in debug
/// builds unless `DAYNOTE_USE_PROD_DATA=1` -> OS standard config dir).
pub fn resolve_early_config_dir() -> PathBuf {
    if let Some(profile_dir) = env_profile_dir() {
        return profile_dir;
    }

    if is_dev_isolated_mode() {
        if let Some(repo_root) = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .filter(|dir| dir.is_dir())
        {
            return repo_root.join(".daynote-dev");
        }
        return os_standard_config_dir().join("dev");
    }

    os_standard_config_dir()
}

pub fn has_safe_mode_flag<I>(args: I) -> bool
where
    I: IntoIterator<Item = OsString>,
{
    args.into_iter().skip(1).any(|arg| {
        arg.to_str()
            .map(|s| s.eq_ignore_ascii_case("--safe-mode"))
            .unwrap_or(false)
    })
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub(crate) fn atomic_write_json(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_path = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp_path).map_err(|e| e.to_string())?;
        file.write_all(contents.as_bytes())
            .map_err(|e| e.to_string())?;
        let _ = file.sync_all();
    }
    if crate::platform::atomic_replace_file(&tmp_path, path).is_ok() {
        return Ok(());
    }
    match fs::rename(&tmp_path, path) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            Err(err.to_string())
        }
    }
}

pub fn load_boot_guard(config_dir: &Path) -> Option<BootGuardState> {
    let path = boot_guard_path_for(config_dir);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<BootGuardState>(&raw).ok()
}

fn save_boot_guard_locked(config_dir: &Path, state: &BootGuardState) -> Result<(), String> {
    let path = boot_guard_path_for(config_dir);
    let json = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    atomic_write_json(&path, &json)
}

/// Evaluates startup boot-loop protection and writes updated `boot-guard.json` with
/// `last_clean_exit: false` before continuing boot.
pub fn evaluate_startup_boot_guard(
    config_dir: &Path,
    current_version: &str,
    cli_safe_mode: bool,
    shift_held: bool,
) -> RecoveryBootDecision {
    let _guard = boot_guard_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let stored = load_boot_guard(config_dir);
    let previous_boot = stored.as_ref().map(|prev| {
        let had_unclean_exit = !prev.last_clean_exit;
        let had_panic = prev.observed_panic;
        let boot_id = if !prev.boot_id.trim().is_empty() {
            prev.boot_id.clone()
        } else {
            format!("legacy-{}-{}", prev.version, prev.last_start_epoch_secs)
        };
        let crashes = if had_unclean_exit {
            prev.consecutive_crashes
                .saturating_add(1)
                .min(MAX_CONSECUTIVE_CRASHES)
        } else {
            prev.consecutive_crashes
        };
        PreviousBootSnapshot {
            boot_id,
            version: prev.version.clone(),
            had_unclean_exit,
            had_panic,
            consecutive_crashes: crashes,
        }
    });

    let (consecutive_crashes, last_crash_message) = match stored {
        Some(prev) => {
            if prev.version != current_version {
                (0, None)
            } else if !prev.last_clean_exit {
                (
                    prev.consecutive_crashes
                        .saturating_add(1)
                        .min(MAX_CONSECUTIVE_CRASHES),
                    prev.last_crash_message,
                )
            } else {
                (prev.consecutive_crashes, prev.last_crash_message)
            }
        }
        None => (0, None),
    };

    let reason = if cli_safe_mode {
        Some(RecoveryReason::CliFlag)
    } else if shift_held {
        Some(RecoveryReason::ShiftKey)
    } else if consecutive_crashes >= CRASH_LOOP_THRESHOLD {
        Some(RecoveryReason::CrashLoop)
    } else {
        None
    };
    let safe_mode = reason.is_some();

    let updated = BootGuardState {
        boot_id: uuid::Uuid::new_v4().to_string(),
        version: current_version.to_string(),
        consecutive_crashes,
        last_start_epoch_secs: current_epoch_secs(),
        last_crash_message: last_crash_message.clone(),
        last_clean_exit: false,
        observed_panic: false,
    };
    let _ = save_boot_guard_locked(config_dir, &updated);

    RecoveryBootDecision {
        safe_mode,
        reason,
        consecutive_crashes,
        last_crash_message,
        previous_boot,
    }
}

/// Marks the current boot as healthy (called after 15s of stable uptime), resetting
/// `consecutive_crashes = 0` and `last_clean_exit = true`.
pub fn mark_boot_healthy(config_dir: &Path, current_version: &str) {
    let _guard = boot_guard_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let prev = load_boot_guard(config_dir);
    let (boot_id, last_start_epoch_secs, prev_panic) = match prev {
        Some(p) => (
            if p.boot_id.trim().is_empty() {
                uuid::Uuid::new_v4().to_string()
            } else {
                p.boot_id
            },
            if p.last_start_epoch_secs > 0 {
                p.last_start_epoch_secs
            } else {
                current_epoch_secs()
            },
            p.observed_panic,
        ),
        None => (uuid::Uuid::new_v4().to_string(), current_epoch_secs(), false),
    };
    let next = BootGuardState {
        boot_id,
        version: current_version.to_string(),
        consecutive_crashes: 0,
        last_start_epoch_secs,
        last_crash_message: None,
        last_clean_exit: true,
        observed_panic: prev_panic || OBSERVED_PANIC_THIS_PROCESS.load(Ordering::Acquire),
    };
    let _ = save_boot_guard_locked(config_dir, &next);
}

/// Marks a normal clean shutdown (or explicit Safe Mode normal relaunch) so short runs and
/// `.md` double-click launches never falsely accumulate crash counts.
pub fn mark_clean_exit(config_dir: &Path, current_version: &str) {
    let _guard = boot_guard_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let prev = load_boot_guard(config_dir);
    let (boot_id, last_start_epoch_secs, prev_panic) = match prev {
        Some(p) => (
            if p.boot_id.trim().is_empty() {
                uuid::Uuid::new_v4().to_string()
            } else {
                p.boot_id
            },
            if p.last_start_epoch_secs > 0 {
                p.last_start_epoch_secs
            } else {
                current_epoch_secs()
            },
            p.observed_panic,
        ),
        None => (uuid::Uuid::new_v4().to_string(), current_epoch_secs(), false),
    };
    let next = BootGuardState {
        boot_id,
        version: current_version.to_string(),
        consecutive_crashes: 0,
        last_start_epoch_secs,
        last_crash_message: None,
        last_clean_exit: true,
        observed_panic: prev_panic || OBSERVED_PANIC_THIS_PROCESS.load(Ordering::Acquire),
    };
    let _ = save_boot_guard_locked(config_dir, &next);
}

/// Records `last_crash_message` into `boot-guard.json` (and ensures `last_clean_exit = false`)
/// so the next launch's Safe Mode UI can surface the failure cause.
pub fn record_last_crash_message(config_dir: &Path, current_version: &str, message: &str) {
    record_crash_state_locked(config_dir, current_version, message, false);
}

/// Atomically marks that a Rust panic was observed in the current process and persists
/// `observed_panic = true` into `boot-guard.json` without transmitting stack traces to telemetry.
pub fn record_panic_observed(config_dir: &Path, current_version: &str, message: &str) {
    OBSERVED_PANIC_THIS_PROCESS.store(true, Ordering::Release);
    record_crash_state_locked(config_dir, current_version, message, true);
}

fn record_crash_state_locked(
    config_dir: &Path,
    current_version: &str,
    message: &str,
    mark_panic: bool,
) {
    let _guard = boot_guard_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let prev = load_boot_guard(config_dir).unwrap_or_else(|| BootGuardState {
        boot_id: uuid::Uuid::new_v4().to_string(),
        version: current_version.to_string(),
        consecutive_crashes: 0,
        last_start_epoch_secs: current_epoch_secs(),
        last_crash_message: None,
        last_clean_exit: false,
        observed_panic: false,
    });
    let next = BootGuardState {
        boot_id: if prev.boot_id.trim().is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            prev.boot_id
        },
        version: if prev.version.is_empty() {
            current_version.to_string()
        } else {
            prev.version
        },
        consecutive_crashes: prev.consecutive_crashes,
        last_start_epoch_secs: prev.last_start_epoch_secs,
        last_crash_message: Some(truncate_chars(message.trim(), MAX_CRASH_MESSAGE_CHARS)),
        last_clean_exit: false,
        observed_panic: prev.observed_panic || mark_panic,
    };
    let _ = save_boot_guard_locked(config_dir, &next);
}

fn trim_log_bytes_to_limit(bytes: &[u8], max_bytes: usize) -> Vec<u8> {
    if bytes.len() <= max_bytes {
        return bytes.to_vec();
    }
    let mut start = bytes.len() - max_bytes;
    // Advance to a UTF-8 character boundary (avoid splitting multi-byte code points).
    while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
        start += 1;
    }
    // Prefer starting on a fresh line boundary when a newline is nearby.
    if let Some(rel_nl) = bytes[start..].iter().position(|&b| b == b'\n') {
        if rel_nl < 512 && start + rel_nl + 1 < bytes.len() {
            start += rel_nl + 1;
        }
    }
    bytes[start..].to_vec()
}

/// Appends a formatted entry to `<config_dir>/logs/crash.log`, rolling/trimming from the front
/// whenever the file exceeds `MAX_CRASH_LOG_BYTES` (256 KB).
pub fn append_crash_log_entry(config_dir: &Path, entry: &str) -> Result<PathBuf, String> {
    let _guard = crash_log_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let logs_dir = logs_dir_for(config_dir);
    fs::create_dir_all(&logs_dir).map_err(|e| e.to_string())?;
    let log_path = crash_log_path_for(config_dir);

    let existing_len = fs::metadata(&log_path).map(|m| m.len() as usize).unwrap_or(0);
    let entry_bytes = entry.as_bytes();

    if existing_len + entry_bytes.len() <= MAX_CRASH_LOG_BYTES {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| e.to_string())?;
        file.write_all(entry_bytes).map_err(|e| e.to_string())?;
        let _ = file.flush();
    } else {
        let mut combined = fs::read(&log_path).unwrap_or_default();
        combined.extend_from_slice(entry_bytes);
        let trimmed = trim_log_bytes_to_limit(&combined, MAX_CRASH_LOG_BYTES);
        fs::write(&log_path, trimmed).map_err(|e| e.to_string())?;
    }

    Ok(log_path)
}

pub fn append_frontend_crash_log(
    config_dir: &Path,
    source: &str,
    message: &str,
    stack: Option<&str>,
) -> Result<(), String> {
    let timestamp = chrono::Utc::now().to_rfc3339();
    let safe_source = truncate_chars(source.trim(), 80);
    let safe_message = truncate_chars(message.trim(), 1200);
    let mut entry = format!(
        "{CRASH_ENTRY_MARKER}Frontend Error | {timestamp} | source={safe_source} ===\nMessage: {safe_message}\n"
    );
    if let Some(raw_stack) = stack.map(str::trim).filter(|s| !s.is_empty()) {
        let safe_stack = truncate_chars(raw_stack, 4000);
        entry.push_str("Stack:\n");
        entry.push_str(&safe_stack);
        entry.push('\n');
    }
    entry.push('\n');
    append_crash_log_entry(config_dir, &entry)?;
    Ok(())
}

pub fn record_fatal_error(
    config_dir: &Path,
    version: &str,
    context: &str,
    error: &str,
) -> PathBuf {
    let timestamp = chrono::Utc::now().to_rfc3339();
    let entry = format!(
        "{CRASH_ENTRY_MARKER}Fatal Error | {timestamp} | v{version} | context={context} ===\nError: {error}\n\n"
    );
    let _ = append_crash_log_entry(config_dir, &entry);
    record_last_crash_message(config_dir, version, &format!("[{context}] {error}"));
    crash_log_path_for(config_dir)
}

pub fn format_fatal_build_error_dialog(
    is_chinese: bool,
    error: &str,
    crash_log_path: &Path,
) -> (String, String) {
    let log_display = crash_log_path.to_string_lossy();
    let lower = error.to_ascii_lowercase();
    let webview_hint = lower.contains("webview") || lower.contains("edge") || lower.contains("wry");

    if is_chinese {
        let title = "DayNote 无法启动".to_string();
        let hint = if webview_hint {
            "请确认系统已安装 Microsoft Edge WebView2 Runtime 后重试。\n\n"
        } else {
            ""
        };
        let message = format!(
            "DayNote 在初始化窗口运行时遇到严重错误：\n\n{error}\n\n{hint}你的本地 Markdown 便签文件不受影响。\n崩溃日志已保存至：\n{log_display}"
        );
        (title, message)
    } else {
        let title = "DayNote Failed to Start".to_string();
        let hint = if webview_hint {
            "Please verify Microsoft Edge WebView2 Runtime is installed and try again.\n\n"
        } else {
            ""
        };
        let message = format!(
            "DayNote encountered a fatal error while starting:\n\n{error}\n\n{hint}Your local Markdown notes are untouched.\nCrash log saved to:\n{log_display}"
        );
        (title, message)
    }
}

fn extract_recent_crash_excerpt(config_dir: &Path, fallback_message: Option<&str>) -> Option<String> {
    let log_path = crash_log_path_for(config_dir);
    if let Ok(raw) = fs::read_to_string(&log_path) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let slice = match trimmed.rfind(CRASH_ENTRY_MARKER) {
                Some(idx) => &trimmed[idx..],
                None => trimmed,
            };
            return Some(truncate_chars(slice.trim(), MAX_EXCERPT_CHARS));
        }
    }
    fallback_message
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(s, MAX_EXCERPT_CHARS))
}

fn panic_payload_to_string(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}

/// Installs the global panic hook at startup. Logs panic details + backtrace to
/// `<config_dir>/logs/crash.log`, records `last_crash_message` in `boot-guard.json`,
/// and chains to the previous panic hook.
pub fn install_panic_hook(config_dir: PathBuf, version: String) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let timestamp = chrono::Utc::now().to_rfc3339();
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("unnamed");
        let payload = panic_payload_to_string(info.payload());
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "<unknown location>".to_string());
        let backtrace = Backtrace::force_capture();

        let summary = format!("[panic] {payload} at {location} (thread: {thread_name})");
        let entry = format!(
            "{CRASH_ENTRY_MARKER}Panic | {timestamp} | v{version} | thread={thread_name} ===\nPayload: {payload}\nLocation: {location}\nBacktrace:\n{backtrace}\n\n"
        );

        let _ = append_crash_log_entry(&config_dir, &entry);
        record_panic_observed(&config_dir, &version, &summary);

        previous(info);
    }));
}

fn unique_backup_path(dir: &Path, base_name: &str, ts: i64) -> (String, PathBuf) {
    let primary = format!("{base_name}.backup-{ts}");
    let primary_path = dir.join(&primary);
    if !primary_path.exists() {
        return (primary, primary_path);
    }
    for suffix in 1..1000 {
        let candidate = format!("{base_name}.backup-{ts}-{suffix}");
        let candidate_path = dir.join(&candidate);
        if !candidate_path.exists() {
            return (candidate, candidate_path);
        }
    }
    let fallback = format!("{base_name}.backup-{ts}-{}", uuid::Uuid::new_v4().simple());
    let fallback_path = dir.join(&fallback);
    (fallback, fallback_path)
}

fn backup_and_remove_file(path: &Path, base_name: &str) -> Result<Option<String>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let parent = path
        .parent()
        .ok_or_else(|| "Target file has no parent directory".to_string())?;
    let ts = chrono::Utc::now().timestamp();
    let (backup_name, backup_path) = unique_backup_path(parent, base_name, ts);

    if fs::rename(path, &backup_path).is_err() {
        fs::copy(path, &backup_path).map_err(|e| e.to_string())?;
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(Some(backup_name))
}

/// Backs up `<notes_dir>/.daynote/meta.json` to `meta.json.backup-<ts>` and removes `meta.json`.
/// Never touches any `.md` files in `notes_dir`.
pub fn reset_layout(notes_dir: &Path) -> Result<Option<String>, String> {
    let meta_path = notes_dir.join(".daynote").join("meta.json");
    backup_and_remove_file(&meta_path, "meta.json")
}

/// Backs up `<config_dir>/settings.json` to `settings.json.backup-<ts>` and removes `settings.json`.
pub fn reset_settings(config_dir: &Path) -> Result<Option<String>, String> {
    let settings_path = config_dir.join("settings.json");
    backup_and_remove_file(&settings_path, "settings.json")
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn open_recovery_window(app: &AppHandle) -> Result<(), String> {
    use tauri::Manager;

    if let Some(window) = app.get_webview_window(RECOVERY_WINDOW_LABEL) {
        crate::utility_reveal::focus_existing_utility_window(&window);
        return Ok(());
    }
    crate::utility_reveal::clear_pending(RECOVERY_WINDOW_LABEL);

    let win10_frame = crate::platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        crate::platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let url = if win10_frame {
        "index.html?view=recovery&frame=win10"
    } else {
        "index.html?view=recovery"
    };

    let pending_gen = crate::utility_reveal::mark_pending(RECOVERY_WINDOW_LABEL);
    let mut builder = crate::windows::webview_window_builder(
        app,
        RECOVERY_WINDOW_LABEL,
        WebviewUrl::App(url.into()),
    )
    .title(crate::i18n::recovery_window_title(
        crate::i18n::current_language(),
    ))
    .visible(false)
    .inner_size(
        RECOVERY_WINDOW_WIDTH + 2.0 * pad,
        RECOVERY_WINDOW_HEIGHT + 2.0 * pad,
    )
    .decorations(false)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .center();

    builder = if win10_frame {
        builder
            .transparent(true)
            .shadow(false)
            .background_color(Color(0, 0, 0, 0))
    } else {
        builder
            .shadow(true)
            .background_color(Color(0xFC, 0xF6, 0xCE, 0xFF))
    };

    let window = match builder.build() {
        Ok(win) => win,
        Err(error) => {
            crate::utility_reveal::clear_pending(RECOVERY_WINDOW_LABEL);
            return Err(error.to_string());
        }
    };

    if !win10_frame {
        crate::platform::apply_rounded_window_corners(&window);
    }
    crate::utility_reveal::attach_and_schedule_fallback(app, &window, pending_gen);
    Ok(())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn open_recovery_window(_app: &AppHandle) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn boot_guard_increments_on_unclean_exit_and_triggers_crash_loop_at_threshold() {
        let dir = temp_dir("daynote-boot-guard-loop");

        // Launch 1: fresh install -> no safe mode, writes last_clean_exit = false
        let d1 = evaluate_startup_boot_guard(&dir, "0.2.2", false, false);
        assert!(!d1.safe_mode);
        assert_eq!(d1.reason, None);
        assert_eq!(d1.consecutive_crashes, 0);
        let state1 = load_boot_guard(&dir).expect("boot-guard written");
        assert!(!state1.last_clean_exit);
        assert_eq!(state1.consecutive_crashes, 0);

        // Launch 2 after unclean crash #1 -> consecutive_crashes = 1 (< 2), still normal boot
        record_last_crash_message(&dir, "0.2.2", "[panic] boom 1");
        let d2 = evaluate_startup_boot_guard(&dir, "0.2.2", false, false);
        assert!(!d2.safe_mode);
        assert_eq!(d2.reason, None);
        assert_eq!(d2.consecutive_crashes, 1);
        assert_eq!(d2.last_crash_message.as_deref(), Some("[panic] boom 1"));

        // Launch 3 after unclean crash #2 -> consecutive_crashes = 2 (>= 2) -> CrashLoop!
        record_last_crash_message(&dir, "0.2.2", "[panic] boom 2");
        let d3 = evaluate_startup_boot_guard(&dir, "0.2.2", false, false);
        assert!(d3.safe_mode);
        assert_eq!(d3.reason, Some(RecoveryReason::CrashLoop));
        assert_eq!(d3.consecutive_crashes, 2);
        assert_eq!(d3.last_crash_message.as_deref(), Some("[panic] boom 2"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn boot_guard_resets_counter_on_version_change_healthy_uptime_and_clean_exit() {
        let dir = temp_dir("daynote-boot-guard-reset");

        // Simulate 2 crashes on 0.2.2
        evaluate_startup_boot_guard(&dir, "0.2.2", false, false);
        evaluate_startup_boot_guard(&dir, "0.2.2", false, false);
        let crash_decision = evaluate_startup_boot_guard(&dir, "0.2.2", false, false);
        assert!(crash_decision.safe_mode);
        assert_eq!(crash_decision.consecutive_crashes, 2);

        // Upgrading to 0.2.3 resets counter to 0 (clean slate)
        let upgraded = evaluate_startup_boot_guard(&dir, "0.2.3", false, false);
        assert!(!upgraded.safe_mode);
        assert_eq!(upgraded.reason, None);
        assert_eq!(upgraded.consecutive_crashes, 0);

        // Unclean crash -> counter = 1, then healthy uptime resets to 0 + clean
        let after_one_crash = evaluate_startup_boot_guard(&dir, "0.2.3", false, false);
        assert_eq!(after_one_crash.consecutive_crashes, 1);
        mark_boot_healthy(&dir, "0.2.3");
        let stored_healthy = load_boot_guard(&dir).unwrap();
        assert_eq!(stored_healthy.consecutive_crashes, 0);
        assert!(stored_healthy.last_clean_exit);

        let after_healthy = evaluate_startup_boot_guard(&dir, "0.2.3", false, false);
        assert!(!after_healthy.safe_mode);
        assert_eq!(after_healthy.consecutive_crashes, 0);

        // Clean exit (e.g. quick .md document open & close) keeps next launch at 0
        mark_clean_exit(&dir, "0.2.3");
        let stored_clean = load_boot_guard(&dir).unwrap();
        assert!(stored_clean.last_clean_exit);
        assert_eq!(stored_clean.consecutive_crashes, 0);

        let after_clean = evaluate_startup_boot_guard(&dir, "0.2.3", false, false);
        assert!(!after_clean.safe_mode);
        assert_eq!(after_clean.consecutive_crashes, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn boot_guard_triggers_on_cli_flag_and_shift_key_with_camel_case_serialization() {
        let dir = temp_dir("daynote-boot-guard-triggers");

        let cli = evaluate_startup_boot_guard(&dir, "0.2.2", true, false);
        assert!(cli.safe_mode);
        assert_eq!(cli.reason, Some(RecoveryReason::CliFlag));

        mark_clean_exit(&dir, "0.2.2");
        let shift = evaluate_startup_boot_guard(&dir, "0.2.2", false, true);
        assert!(shift.safe_mode);
        assert_eq!(shift.reason, Some(RecoveryReason::ShiftKey));

        assert_eq!(
            serde_json::to_value(RecoveryReason::CrashLoop).unwrap(),
            serde_json::json!("crashLoop")
        );
        assert_eq!(
            serde_json::to_value(RecoveryReason::CliFlag).unwrap(),
            serde_json::json!("cliFlag")
        );
        assert_eq!(
            serde_json::to_value(RecoveryReason::ShiftKey).unwrap(),
            serde_json::json!("shiftKey")
        );

        assert!(has_safe_mode_flag([
            OsString::from("daynote-desktop.exe"),
            OsString::from("--safe-mode"),
        ]));
        assert!(!has_safe_mode_flag([
            OsString::from("daynote-desktop.exe"),
            OsString::from("note.md"),
        ]));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_log_writes_entries_and_trims_when_exceeding_256kb() {
        let dir = temp_dir("daynote-crash-log-trim");

        append_frontend_crash_log(&dir, "window.onerror", "boom", Some("at App.tsx:10")).unwrap();
        let log_path = crash_log_path_for(&dir);
        let content = fs::read_to_string(&log_path).unwrap();
        assert!(content.contains("window.onerror"));
        assert!(content.contains("boom"));
        assert!(content.contains("at App.tsx:10"));

        // Write > 300 KB of entries and verify file stays bounded <= 256 KB and valid UTF-8.
        let chunk = format!(
            "{CRASH_ENTRY_MARKER}Bulk | 2026-01-01T00:00:00Z ===\n{}\n\n",
            "测试日志-".repeat(1200)
        );
        for _ in 0..40 {
            append_crash_log_entry(&dir, &chunk).unwrap();
        }
        append_crash_log_entry(&dir, "=== DayNote Sentinel | FINAL_MARKER ===\n").unwrap();

        let meta = fs::metadata(&log_path).unwrap();
        assert!(
            meta.len() as usize <= MAX_CRASH_LOG_BYTES,
            "crash.log len {} exceeded {}",
            meta.len(),
            MAX_CRASH_LOG_BYTES
        );
        let final_text = fs::read_to_string(&log_path).expect("crash.log must remain valid UTF-8");
        assert!(final_text.contains("FINAL_MARKER"));

        let excerpt = extract_recent_crash_excerpt(&dir, None).unwrap();
        assert!(excerpt.contains("FINAL_MARKER"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_layout_and_reset_settings_backup_files_without_touching_markdown_notes() {
        let config_dir = temp_dir("daynote-reset-config");
        let notes_dir = temp_dir("daynote-reset-notes");
        let dot_daynote = notes_dir.join(".daynote");
        fs::create_dir_all(&dot_daynote).unwrap();

        let md_path = notes_dir.join("Important Note.md");
        fs::write(&md_path, "# Keep me safe\n\nNever delete!").unwrap();
        let meta_path = dot_daynote.join("meta.json");
        fs::write(&meta_path, r#"{"notes":[]}"#).unwrap();
        let settings_path = config_dir.join("settings.json");
        fs::write(&settings_path, r#"{"language":"zh-CN"}"#).unwrap();

        let layout_backup = reset_layout(&notes_dir)
            .unwrap()
            .expect("meta.json backup filename");
        assert!(layout_backup.starts_with("meta.json.backup-"));
        assert!(!meta_path.exists());
        assert!(dot_daynote.join(&layout_backup).is_file());
        assert_eq!(
            fs::read_to_string(&md_path).unwrap(),
            "# Keep me safe\n\nNever delete!"
        );
        // Calling again when meta.json is already absent returns None cleanly
        assert_eq!(reset_layout(&notes_dir).unwrap(), None);

        let settings_backup = reset_settings(&config_dir)
            .unwrap()
            .expect("settings.json backup filename");
        assert!(settings_backup.starts_with("settings.json.backup-"));
        assert!(!settings_path.exists());
        assert!(config_dir.join(&settings_backup).is_file());
        assert_eq!(reset_settings(&config_dir).unwrap(), None);

        let _ = fs::remove_dir_all(&config_dir);
        let _ = fs::remove_dir_all(&notes_dir);
    }

    #[test]
    fn boot_guard_preserves_previous_boot_snapshot_across_upgrade_and_panic_flag() {
        let dir = temp_dir("daynote-boot-guard-previous-boot");

        // Legacy boot-guard.json without bootId / observedPanic deserializes cleanly
        let legacy_json = r#"{"version":"0.2.4","consecutiveCrashes":1,"lastStartEpochSecs":1700000000,"lastCrashMessage":null,"lastCleanExit":false}"#;
        fs::write(boot_guard_path_for(&dir), legacy_json).unwrap();
        let legacy_loaded = load_boot_guard(&dir).expect("legacy boot guard parses");
        assert_eq!(legacy_loaded.boot_id, "");
        assert!(!legacy_loaded.observed_panic);

        let d_legacy = evaluate_startup_boot_guard(&dir, "0.2.5", false, false);
        assert!(!d_legacy.safe_mode);
        let prev_legacy = d_legacy.previous_boot.expect("previous_boot captured");
        assert_eq!(prev_legacy.version, "0.2.4");
        assert!(prev_legacy.had_unclean_exit);
        assert!(!prev_legacy.had_panic);
        assert_eq!(prev_legacy.consecutive_crashes, 2);
        assert!(!prev_legacy.boot_id.is_empty());

        // Current boot has a freshly generated UUID boot_id
        let state_025 = load_boot_guard(&dir).unwrap();
        assert!(uuid::Uuid::parse_str(&state_025.boot_id).is_ok());
        assert!(!state_025.observed_panic);

        // Simulate panic during 0.2.5 then upgrade to 0.2.6
        record_crash_state_locked(&dir, "0.2.5", "[panic] simulated", true);
        let after_panic = load_boot_guard(&dir).unwrap();
        assert_eq!(after_panic.boot_id, state_025.boot_id);
        assert!(after_panic.observed_panic);
        assert!(!after_panic.last_clean_exit);

        let d_upgrade = evaluate_startup_boot_guard(&dir, "0.2.6", false, false);
        assert!(!d_upgrade.safe_mode);
        assert_eq!(d_upgrade.consecutive_crashes, 0);
        let prev_upgrade = d_upgrade.previous_boot.expect("previous_boot across upgrade");
        assert_eq!(prev_upgrade.boot_id, state_025.boot_id);
        assert_eq!(prev_upgrade.version, "0.2.5");
        assert!(prev_upgrade.had_unclean_exit);
        assert!(prev_upgrade.had_panic);
        assert_eq!(prev_upgrade.consecutive_crashes, 1);

        let state_026 = load_boot_guard(&dir).unwrap();
        assert_ne!(state_026.boot_id, state_025.boot_id);
        assert!(!state_026.observed_panic);

        // Clean exit followed by manual CLI Safe Mode produces no crash evidence
        mark_clean_exit(&dir, "0.2.6");
        let d_cli = evaluate_startup_boot_guard(&dir, "0.2.6", true, false);
        assert!(d_cli.safe_mode);
        assert_eq!(d_cli.reason, Some(RecoveryReason::CliFlag));
        let prev_clean = d_cli.previous_boot.expect("clean previous_boot");
        assert!(!prev_clean.had_unclean_exit);
        assert!(!prev_clean.had_panic);

        let _ = fs::remove_dir_all(&dir);
    }
}
