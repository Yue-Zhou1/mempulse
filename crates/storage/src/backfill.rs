//! Backfill helpers for replaying historical events into storage.

use crate::{EventStore, InMemoryStorage};
use event_log::{EventEnvelope, sort_deterministic};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Retention settings applied while backfilling historical events.
pub struct BackfillConfig {
    pub retention_window_ms: i64,
}

impl Default for BackfillConfig {
    fn default() -> Self {
        Self {
            retention_window_ms: 7 * 24 * 60 * 60 * 1000,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
/// Counts describing one backfill run.
pub struct BackfillSummary {
    pub inserted: u64,
    pub skipped_duplicates: u64,
    pub pruned_by_retention: u64,
}

/// Applies historical events into an in-memory storage instance with deduplication.
pub struct BackfillWriter {
    storage: Arc<RwLock<InMemoryStorage>>,
    config: BackfillConfig,
    seen_seq_ids: std::collections::BTreeSet<u64>,
}

impl BackfillWriter {
    /// Creates a backfill writer with normalized retention settings.
    pub fn new(storage: Arc<RwLock<InMemoryStorage>>, config: BackfillConfig) -> Self {
        Self {
            storage,
            config: BackfillConfig {
                retention_window_ms: config.retention_window_ms.max(1),
            },
            seen_seq_ids: std::collections::BTreeSet::new(),
        }
    }

    /// Applies events in deterministic order and returns insertion/prune counters.
    pub fn apply_events(&mut self, events: &[EventEnvelope], now_unix_ms: i64) -> BackfillSummary {
        let sorted = captured_window_slice(events, self.config.retention_window_ms, now_unix_ms);
        let mut summary = BackfillSummary {
            pruned_by_retention: events.len().saturating_sub(sorted.len()) as u64,
            ..BackfillSummary::default()
        };
        for event in sorted {
            if !self.seen_seq_ids.insert(event.seq_id) {
                summary.skipped_duplicates = summary.skipped_duplicates.saturating_add(1);
                continue;
            }

            self.storage.write().append_event(event);
            summary.inserted = summary.inserted.saturating_add(1);
        }
        summary
    }
}

/// Returns a deterministically sorted captured window filtered by retention settings.
pub fn captured_window_slice(
    events: &[EventEnvelope],
    retention_window_ms: i64,
    now_unix_ms: i64,
) -> Vec<EventEnvelope> {
    let retention_cutoff = now_unix_ms.saturating_sub(retention_window_ms.max(1));
    let mut out = events
        .iter()
        .filter(|event| event.ingest_ts_unix_ms >= retention_cutoff)
        .cloned()
        .collect::<Vec<_>>();
    sort_deterministic(&mut out);
    out
}
