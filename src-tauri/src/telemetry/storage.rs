use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::sync::state::CloudRegion;

use super::schema::{
    OnboardingEntry, TelemetryContext, TelemetryErrorCode, TelemetryEvent, TELEMETRY_MAX_BUCKETS,
    TELEMETRY_MAX_EVENT_COUNT,
};

const TELEMETRY_FILE_NAME: &str = "telemetry.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PersistedPendingBucket {
    pub(super) context: TelemetryContext,
    pub(super) event: TelemetryEvent,
    pub(super) count: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct PersistedTelemetryState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) install_id_cn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) install_id_global: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) last_reported_boot_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) last_heartbeat_date_cn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) last_heartbeat_date_global: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) pending_events: Vec<PersistedPendingBucket>,
}

impl PersistedTelemetryState {
    pub(super) fn path_for(config_dir: &Path) -> PathBuf {
        config_dir.join(TELEMETRY_FILE_NAME)
    }

    pub(super) fn load(config_dir: &Path) -> Self {
        let path = Self::path_for(config_dir);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        if raw.trim().is_empty() {
            return Self::default();
        }
        serde_json::from_str::<Self>(&raw).unwrap_or_default()
    }

    pub(super) fn save(&self, config_dir: &Path) -> Result<(), String> {
        let path = Self::path_for(config_dir);
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::runtime_env::atomic_write_text(&path, &json)
    }

    pub(super) fn ensure_install_id(&mut self, edition: CloudRegion) -> (String, bool) {
        let slot = match edition {
            CloudRegion::Cn => &mut self.install_id_cn,
            CloudRegion::Global => &mut self.install_id_global,
        };
        if let Some(existing) = slot.as_deref().filter(|id| Uuid::parse_str(id).is_ok()) {
            return (existing.to_string(), false);
        }
        let fresh = Uuid::new_v4().to_string();
        *slot = Some(fresh.clone());
        (fresh, true)
    }

    pub(super) fn last_heartbeat_date(&self, edition: CloudRegion) -> Option<&str> {
        match edition {
            CloudRegion::Cn => self.last_heartbeat_date_cn.as_deref(),
            CloudRegion::Global => self.last_heartbeat_date_global.as_deref(),
        }
    }

    pub(super) fn set_last_heartbeat_date(&mut self, edition: CloudRegion, date: String) {
        match edition {
            CloudRegion::Cn => self.last_heartbeat_date_cn = Some(date),
            CloudRegion::Global => self.last_heartbeat_date_global = Some(date),
        }
    }
}


#[derive(Debug, Clone)]
pub(super) struct BucketEntry {
    pub(super) count: u32,
    pub(super) first_seq: u64,
}

pub(super) struct TelemetryInner {
    pub(super) persisted: PersistedTelemetryState,
    pub(super) buckets: HashMap<(TelemetryContext, TelemetryEvent), BucketEntry>,
    pub(super) next_seq: u64,
    pub(super) onboarding_seen: HashSet<OnboardingEntry>,
    pub(super) frontend_error_counts: HashMap<TelemetryErrorCode, usize>,
}

impl TelemetryInner {
    pub(super) fn insert_bucket(&mut self, ctx: TelemetryContext, event: TelemetryEvent, add_count: u32) -> usize {
        let add = add_count.clamp(1, TELEMETRY_MAX_EVENT_COUNT);
        let key = (ctx.clone(), event);
        if let Some(entry) = self.buckets.get_mut(&key) {
            entry.count = entry.count.saturating_add(add).min(TELEMETRY_MAX_EVENT_COUNT);
        } else {
            if self.buckets.len() >= TELEMETRY_MAX_BUCKETS {
                if let Some(oldest_key) = self
                    .buckets
                    .iter()
                    .min_by_key(|(_, v)| v.first_seq)
                    .map(|(k, _)| k.clone())
                {
                    self.buckets.remove(&oldest_key);
                }
            }
            let seq = self.next_seq;
            self.next_seq = self.next_seq.wrapping_add(1);
            self.buckets.insert(key, BucketEntry { count: add, first_seq: seq });
        }

        // Return current count of distinct buckets in this context partition.
        self.buckets
            .keys()
            .filter(|(c, _)| c == &ctx)
            .count()
    }

    pub(super) fn export_pending(&self) -> Vec<PersistedPendingBucket> {
        let mut items: Vec<_> = self.buckets.iter().collect();
        items.sort_by_key(|(_, v)| v.first_seq);
        items
            .into_iter()
            .map(|((ctx, ev), entry)| PersistedPendingBucket {
                context: ctx.clone(),
                event: ev.clone(),
                count: entry.count,
            })
            .collect()
    }
}
