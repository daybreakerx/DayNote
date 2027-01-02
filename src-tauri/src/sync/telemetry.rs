use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;

pub const TELEMETRY_BATCH_SIZE: usize = 10;
pub const TELEMETRY_FLUSH_INTERVAL_SECS: u64 = 300;
pub const TELEMETRY_SLOW_SYNC_MS: u64 = 3000;
const TELEMETRY_MAX_BUFFERED: usize = 50;
const TELEMETRY_POST_TIMEOUT_SECS: u64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncTelemetryTrigger {
    Startup,
    Manual,
    Debounce,
    Sse,
    Poll,
    Focus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncTelemetryOutcome {
    Ok,
    Error,
    Timeout,
}

impl SyncTelemetryOutcome {
    pub fn is_error_like(self) -> bool {
        matches!(self, Self::Error | Self::Timeout)
    }
}

/// Sanitized sync performance telemetry sample.
/// Never contains note titles, markdown content, filenames, paths, or user emails.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTelemetrySample {
    pub trigger: SyncTelemetryTrigger,
    pub outcome: SyncTelemetryOutcome,
    pub total_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_ms: Option<u64>,
    pub ops_count: usize,
    pub pulled_count: usize,
    pub pushed_count: usize,
    pub asset_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub platform: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    pub recorded_at: String,
}

pub fn current_telemetry_platform() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "windows"
    }
    #[cfg(target_os = "macos")]
    {
        "macos"
    }
    #[cfg(target_os = "linux")]
    {
        "linux"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "windows"
    }
}

/// Maps raw internal/network error text into a bounded, privacy-safe error code bucket
/// (strips file paths, URLs, and arbitrary messages).
pub fn classify_telemetry_error_code(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if raw.starts_with("REAUTH_REQUIRED:") || lower.contains("session_revoked") {
        return "AUTH_EXPIRED".to_string();
    }
    if lower.contains("account_deletion_pending") {
        return "DELETION_PENDING".to_string();
    }
    if raw.starts_with("HTTP_401:") || lower.contains("401 unauthorized") {
        return "HTTP_401".to_string();
    }
    if raw.starts_with("HTTP_403:") || lower.contains("403 forbidden") {
        return "HTTP_403".to_string();
    }
    if raw.starts_with("HTTP_429:") || lower.contains("429") {
        return "HTTP_429".to_string();
    }
    if lower.contains("500") || lower.contains("502") || lower.contains("503") || lower.contains("504") {
        return "HTTP_5XX".to_string();
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return "TIMEOUT".to_string();
    }
    if lower.contains("dns") || lower.contains("connect") || lower.contains("network") {
        return "NETWORK".to_string();
    }
    if lower.contains("locked") || lower.contains("占用") {
        return "LOCAL_FILE_LOCKED".to_string();
    }
    "SYNC_ERROR".to_string()
}

pub struct SyncTelemetryBuffer {
    samples: Vec<SyncTelemetrySample>,
    last_flushed_at: Option<Instant>,
}

impl SyncTelemetryBuffer {
    pub fn new() -> Self {
        Self {
            samples: Vec::new(),
            last_flushed_at: None,
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
        self.last_flushed_at = None;
    }

    /// Records a sample and returns a drained batch when any flush threshold is met:
    /// - buffered count >= `TELEMETRY_BATCH_SIZE` (10)
    /// - elapsed since last flush >= `TELEMETRY_FLUSH_INTERVAL_SECS` (5 min)
    /// - error-like outcome or slow sync (`total_ms > 3000`)
    pub fn record_at(
        &mut self,
        sample: SyncTelemetrySample,
        now: Instant,
    ) -> Option<Vec<SyncTelemetrySample>> {
        let urgent = sample.outcome.is_error_like() || sample.total_ms > TELEMETRY_SLOW_SYNC_MS;
        if self.samples.len() >= TELEMETRY_MAX_BUFFERED {
            self.samples.remove(0);
        }
        self.samples.push(sample);

        let interval_due = self
            .last_flushed_at
            .is_some_and(|last| now.saturating_duration_since(last) >= Duration::from_secs(TELEMETRY_FLUSH_INTERVAL_SECS));
        if self.last_flushed_at.is_none() {
            self.last_flushed_at = Some(now);
        }

        if urgent || self.samples.len() >= TELEMETRY_BATCH_SIZE || interval_due {
            self.last_flushed_at = Some(now);
            return Some(std::mem::take(&mut self.samples));
        }
        None
    }

    pub fn record(&mut self, sample: SyncTelemetrySample) -> Option<Vec<SyncTelemetrySample>> {
        self.record_at(sample, Instant::now())
    }
}

/// Best-effort silent telemetry upload. Never retries and never propagates errors.
/// Checks `enabled` immediately before sending so opt-out stops transmission immediately.
pub async fn send_telemetry_batch(
    client: reqwest::Client,
    origin: String,
    access_token: String,
    samples: Vec<SyncTelemetrySample>,
    enabled: Arc<AtomicBool>,
) {
    if !enabled.load(Ordering::Acquire) || samples.is_empty() || access_token.trim().is_empty() {
        return;
    }
    let url = format!("{}/v1/telemetry/sync", origin.trim_end_matches('/'));
    let _ = client
        .post(&url)
        .bearer_auth(&access_token)
        .timeout(Duration::from_secs(TELEMETRY_POST_TIMEOUT_SECS))
        .json(&serde_json::json!({ "samples": samples }))
        .send()
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(total_ms: u64, outcome: SyncTelemetryOutcome) -> SyncTelemetrySample {
        SyncTelemetrySample {
            trigger: SyncTelemetryTrigger::Debounce,
            outcome,
            total_ms,
            pull_ms: Some(120),
            push_ms: Some(80),
            asset_ms: Some(0),
            ops_count: 1,
            pulled_count: 0,
            pushed_count: 1,
            asset_count: 0,
            error_code: None,
            platform: "windows",
            app_version: Some("0.2.3".to_string()),
            recorded_at: "2026-12-28T05:00:00Z".to_string(),
        }
    }

    #[test]
    fn flushes_at_batch_size_threshold() {
        let mut buf = SyncTelemetryBuffer::new();
        let t0 = Instant::now();
        for i in 0..(TELEMETRY_BATCH_SIZE - 1) {
            assert!(
                buf.record_at(sample(150, SyncTelemetryOutcome::Ok), t0 + Duration::from_secs(i as u64))
                    .is_none()
            );
        }
        let batch = buf
            .record_at(sample(150, SyncTelemetryOutcome::Ok), t0 + Duration::from_secs(10))
            .expect("should flush at batch size 10");
        assert_eq!(batch.len(), TELEMETRY_BATCH_SIZE);
    }

    #[test]
    fn flushes_immediately_on_error_or_slow_sync_or_interval() {
        let mut buf = SyncTelemetryBuffer::new();
        let t0 = Instant::now();
        assert!(buf.record_at(sample(200, SyncTelemetryOutcome::Ok), t0).is_none());

        // Slow sync (> 3000ms) triggers immediate flush with prior queued item
        let slow_batch = buf
            .record_at(sample(3500, SyncTelemetryOutcome::Ok), t0 + Duration::from_secs(5))
            .expect("slow sync should flush");
        assert_eq!(slow_batch.len(), 2);

        // Error outcome triggers immediate flush
        let err_batch = buf
            .record_at(sample(400, SyncTelemetryOutcome::Error), t0 + Duration::from_secs(10))
            .expect("error should flush");
        assert_eq!(err_batch.len(), 1);

        // 5-minute interval triggers flush on next normal sample
        assert!(buf
            .record_at(sample(180, SyncTelemetryOutcome::Ok), t0 + Duration::from_secs(20))
            .is_none());
        let time_batch = buf
            .record_at(
                sample(180, SyncTelemetryOutcome::Ok),
                t0 + Duration::from_secs(10 + TELEMETRY_FLUSH_INTERVAL_SECS),
            )
            .expect("interval elapsed should flush");
        assert_eq!(time_batch.len(), 2);
    }

    #[test]
    fn error_code_classifier_strips_sensitive_details() {
        assert_eq!(
            classify_telemetry_error_code("REAUTH_REQUIRED:C:\\Users\\secret\\notes.md"),
            "AUTH_EXPIRED"
        );
        assert_eq!(
            classify_telemetry_error_code("HTTP_429:rate limited"),
            "HTTP_429"
        );
        assert_eq!(
            classify_telemetry_error_code("request timed out connecting to api"),
            "TIMEOUT"
        );
        assert_eq!(
            classify_telemetry_error_code("some private path /home/alice/secret.md failed"),
            "SYNC_ERROR"
        );
    }

    #[test]
    fn clear_empties_buffered_samples_on_opt_out() {
        let mut buf = SyncTelemetryBuffer::new();
        let t0 = Instant::now();
        assert!(buf.record_at(sample(100, SyncTelemetryOutcome::Ok), t0).is_none());
        assert!(buf.record_at(sample(120, SyncTelemetryOutcome::Ok), t0 + Duration::from_secs(1)).is_none());
        buf.clear();
        // After clear, recording a slow sample should only return that single new sample (no stale ones).
        let batch = buf
            .record_at(sample(3500, SyncTelemetryOutcome::Ok), t0 + Duration::from_secs(2))
            .expect("slow sample flushes");
        assert_eq!(batch.len(), 1);
    }

    #[tokio::test]
    async fn send_telemetry_batch_skips_network_when_disabled() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hit = Arc::new(AtomicBool::new(false));
        let hit_clone = Arc::clone(&hit);
        let server = tokio::spawn(async move {
            if let Ok((_stream, _)) = listener.accept().await {
                hit_clone.store(true, Ordering::Release);
            }
        });

        let enabled = Arc::new(AtomicBool::new(false));
        send_telemetry_batch(
            reqwest::Client::new(),
            format!("http://127.0.0.1:{port}"),
            "dummy-token".to_string(),
            vec![sample(200, SyncTelemetryOutcome::Ok)],
            enabled,
        )
        .await;

        tokio::time::sleep(Duration::from_millis(50)).await;
        server.abort();
        assert!(
            !hit.load(Ordering::Acquire),
            "sync telemetry must not send any HTTP request when disabled"
        );
    }
}
