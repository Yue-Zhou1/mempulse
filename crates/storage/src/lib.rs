#![forbid(unsafe_code)]

//! In-memory event storage, derived tables, and async persistence plumbing.

mod backfill;
mod clickhouse_schema;
mod hydration;

use ahash::RandomState;
use anyhow::{Result as AnyResult, anyhow};
use async_trait::async_trait;
use auto_impl::auto_impl;
use common::{Address, PeerId, SourceId, TxHash};
use event_log::{
    AssemblyDecisionApplied, CandidateQueued, EventEnvelope, EventPayload, GlobalSequencer,
    cmp_deterministic,
};
use hashbrown::{HashMap, HashSet};
use parking_lot::RwLock;
use replay::ReplayFrame;
use scheduler::PersistedSchedulerSnapshot;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::error::Error as StdError;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs};
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use tokio::time::MissedTickBehavior;

pub use backfill::{BackfillConfig, BackfillSummary, BackfillWriter};
pub use clickhouse_schema::{
    ClickHouseSchemaConfig, DEFAULT_CLICKHOUSE_TTL_HOURS, clickhouse_event_table_ddl,
    clickhouse_schema_ddl,
};
pub use hydration::HydrationService;

/// Hash map alias used for hot-path in-memory indices.
pub type FastMap<K, V> = HashMap<K, V, RandomState>;
/// Hash set alias used for hot-path in-memory indices.
pub type FastSet<T> = HashSet<T, RandomState>;

type Result<T> = std::result::Result<T, StorageError>;
type SharedError = Arc<dyn StdError + Send + Sync>;

#[derive(Clone, Debug, thiserror::Error)]
/// Errors surfaced by storage, ClickHouse, and export operations.
pub enum StorageError {
    #[error("ClickHouse batch failed: {0}")]
    ClickHouseBatch(SharedError),
    #[error("Parquet export failed: {0}")]
    ParquetExport(SharedError),
    #[error(transparent)]
    Other(SharedError),
}

impl StorageError {
    fn into_shared_error<E>(error: E) -> SharedError
    where
        E: Into<Box<dyn StdError + Send + Sync>>,
    {
        Arc::from(error.into())
    }

    fn clickhouse_batch<E>(error: E) -> Self
    where
        E: Into<Box<dyn StdError + Send + Sync>>,
    {
        Self::ClickHouseBatch(Self::into_shared_error(error))
    }

    fn parquet_export<E>(error: E) -> Self
    where
        E: Into<Box<dyn StdError + Send + Sync>>,
    {
        Self::ParquetExport(Self::into_shared_error(error))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct ClickHouseEventRow {
    seq_id: u64,
    ingest_ts_unix_ms: i64,
    ingest_ts_mono_ns: u64,
    source_id: String,
    payload_json: String,
}

impl ClickHouseEventRow {
    fn from_event(event: &EventEnvelope) -> Result<Self> {
        Ok(Self {
            seq_id: event.seq_id,
            ingest_ts_unix_ms: event.ingest_ts_unix_ms,
            ingest_ts_mono_ns: event.ingest_ts_mono_ns,
            source_id: event.source_id.as_str().to_owned(),
            payload_json: serde_json::to_string(&event.payload).map_err(|err| {
                StorageError::clickhouse_batch(std::io::Error::other(format!(
                    "serialize event payload: {err}"
                )))
            })?,
        })
    }

    pub(crate) fn into_event(self) -> Result<EventEnvelope> {
        let payload = serde_json::from_str(&self.payload_json).map_err(|err| {
            StorageError::clickhouse_batch(std::io::Error::other(format!(
                "deserialize event payload: {err}"
            )))
        })?;
        Ok(EventEnvelope {
            seq_id: self.seq_id,
            ingest_ts_unix_ms: self.ingest_ts_unix_ms,
            ingest_ts_mono_ns: self.ingest_ts_mono_ns,
            source_id: SourceId::new(self.source_id),
            payload,
        })
    }
}

#[derive(Clone, Debug)]
/// Capacity limits for the in-memory storage model.
pub struct StorageConfig {
    pub event_capacity: usize,
    pub recent_tx_capacity: usize,
    pub table_capacity: usize,
    pub write_latency_capacity: usize,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            event_capacity: 250_000,
            recent_tx_capacity: 25_000,
            table_capacity: 250_000,
            write_latency_capacity: 16_384,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Latest `TxSeen` projection for a transaction hash.
pub struct TxSeenRecord {
    pub hash: TxHash,
    pub peer: PeerId,
    pub first_seen_unix_ms: i64,
    pub first_seen_mono_ns: u64,
    pub seen_count: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Full decoded transaction payload stored for query APIs.
pub struct TxFullRecord {
    pub hash: TxHash,
    pub tx_type: u8,
    pub sender: Address,
    pub nonce: u64,
    pub to: Option<Address>,
    pub chain_id: Option<u64>,
    pub value_wei: Option<u128>,
    pub gas_limit: Option<u64>,
    pub gas_price_wei: Option<u128>,
    pub max_fee_per_gas_wei: Option<u128>,
    pub max_priority_fee_per_gas_wei: Option<u128>,
    pub max_fee_per_blob_gas_wei: Option<u128>,
    pub calldata_len: Option<u32>,
    pub raw_tx: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Feature-engine projection stored alongside a transaction.
pub struct TxFeaturesRecord {
    pub hash: TxHash,
    #[serde(default)]
    pub chain_id: Option<u64>,
    pub protocol: String,
    pub category: String,
    pub mev_score: u16,
    pub urgency_score: u16,
    pub method_selector: Option<[u8; 4]>,
    #[serde(default = "default_feature_engine_version")]
    pub feature_engine_version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Searcher opportunity projection derived from candidate queue events.
pub struct OpportunityRecord {
    pub tx_hash: TxHash,
    #[serde(default)]
    pub chain_id: Option<u64>,
    pub strategy: String,
    pub score: u32,
    pub protocol: String,
    pub category: String,
    pub feature_engine_version: String,
    pub scorer_version: String,
    pub strategy_version: String,
    pub reasons: Vec<String>,
    pub detected_unix_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Builder-stage lifecycle projection for one candidate.
pub struct BuilderLifecycleRecord {
    pub candidate_id: String,
    pub tx_hash: TxHash,
    pub decision: String,
    pub replaced_candidate_ids: Vec<String>,
    pub reason: Option<String>,
    pub block_number: u64,
    pub updated_unix_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Execution journal projection derived from execution-intent and submission events.
pub struct ExecutionJournalRecord {
    pub hash: TxHash,
    pub kind: String,
    pub mode: Option<String>,
    pub reason: Option<String>,
    pub relay: Option<String>,
    pub block_number: Option<u64>,
    pub updated_unix_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Latest durable inclusion state projected from inclusion observations.
pub struct InclusionState {
    pub status: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
/// Predicted vs realized paper-trading outcomes used by operator reports.
pub struct PaperTradingReport {
    pub predicted_value_wei: i128,
    pub realized_value_wei: i128,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
/// Realized execution accounting totals exposed through reconciliation views.
pub struct ReconciliationReport {
    pub realized_pnl_wei: i128,
    pub gas_spent_wei: u128,
    pub inventory_delta_wei: i128,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// Recovered nonce frontier keyed by wallet address.
pub struct RecoveredNonceFrontier {
    next_by_wallet: FastMap<Address, u64>,
}

impl RecoveredNonceFrontier {
    fn observe_reserved(&mut self, wallet: Address, nonce: u64) {
        let next = nonce.saturating_add(1);
        self.next_by_wallet
            .entry(wallet)
            .and_modify(|current| *current = (*current).max(next))
            .or_insert(next);
    }

    pub fn next_nonce(&self, wallet: Address) -> u64 {
        self.next_by_wallet.get(&wallet).copied().unwrap_or(0)
    }

    pub fn wallet_entries(&self) -> Vec<(Address, u64)> {
        let mut out = self
            .next_by_wallet
            .iter()
            .map(|(wallet, next_nonce)| (*wallet, *next_nonce))
            .collect::<Vec<_>>();
        out.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        out
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// Recovered execution state used to resume crash-interrupted submissions safely.
pub struct RecoveredExecutionState {
    pub pending_submission_count: usize,
    pub nonce_frontier: RecoveredNonceFrontier,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Wallet-level execution health used by operator control surfaces.
pub struct WalletHealthView {
    pub address: Address,
    pub next_nonce: u64,
    pub kill_switch_active: bool,
    pub balance_wei: Option<u128>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Transaction lifecycle projection derived from event-log status changes.
pub struct TxLifecycleRecord {
    pub hash: TxHash,
    pub status: String,
    pub reason: Option<String>,
    pub updated_unix_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Peer-level throughput and quality statistics.
pub struct PeerStatsRecord {
    pub peer: PeerId,
    pub throughput_tps: u32,
    pub drop_rate_bps: u16,
    pub rtt_ms: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Compact transaction summary used by recent-transaction views.
pub struct RecentTransactionRecord {
    pub hash: TxHash,
    pub sender: Address,
    pub nonce: u64,
    pub tx_type: u8,
    pub seen_unix_ms: i64,
    pub source_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Aggregated feature bucket used by dashboard summary views.
pub struct FeatureSummaryBucket {
    pub protocol: String,
    pub category: String,
    pub count: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
/// Coarse market-level counters derived from stored transaction features.
pub struct MarketStatsSnapshot {
    pub total_signal_volume: u64,
    pub total_tx_count: u64,
    pub low_risk_count: u64,
    pub medium_risk_count: u64,
    pub high_risk_count: u64,
}

fn default_feature_engine_version() -> String {
    feature_engine::version().to_owned()
}

#[auto_impl(&mut, Box)]
/// Minimal append/list/scan interface for ordered event stores.
pub trait EventStore {
    fn append_event(&mut self, event: EventEnvelope);
    #[must_use]
    fn list_events(&self) -> Vec<EventEnvelope>;
    #[must_use]
    fn scan_events(&self, from_seq_id: u64, limit: usize) -> Vec<EventEnvelope>;
    #[must_use = "callers should inspect the latest sequence id when querying event state"]
    fn latest_seq_id(&self) -> Option<u64>;
}

/// Returns the first index containing events strictly after `from_seq_id`.
pub fn scan_events_cursor_start(events: &[EventEnvelope], from_seq_id: u64) -> usize {
    events.partition_point(|event| event.seq_id <= from_seq_id)
}

/// Rebuilds reserved nonce state from execution journal events during restart replay.
pub fn recover_reserved_nonces(
    events: impl IntoIterator<Item = EventEnvelope>,
) -> RecoveredNonceFrontier {
    let mut recovered = RecoveredNonceFrontier::default();
    for event in events {
        if let EventPayload::NonceReserved(reserved) = event.payload {
            recovered.observe_reserved(reserved.wallet, reserved.nonce);
        }
    }
    recovered
}

/// Rebuilds pending execution submissions and reserved nonces from restart journals.
pub fn recover_execution_state(
    events: impl IntoIterator<Item = EventEnvelope>,
) -> AnyResult<RecoveredExecutionState> {
    let mut pending_hashes = FastSet::default();
    let mut nonce_frontier = RecoveredNonceFrontier::default();

    for event in events {
        match event.payload {
            EventPayload::ExecutionSubmitted(submitted) => {
                pending_hashes.insert(submitted.hash);
            }
            EventPayload::InclusionObserved(observed) => {
                if !observed.status.eq_ignore_ascii_case("pending") {
                    pending_hashes.remove(&observed.hash);
                }
            }
            EventPayload::NonceReserved(reserved) => {
                nonce_frontier.observe_reserved(reserved.wallet, reserved.nonce);
            }
            _ => {}
        }
    }

    Ok(RecoveredExecutionState {
        pending_submission_count: pending_hashes.len(),
        nonce_frontier,
    })
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// Restart-time plan describing whether scheduler state can be rehydrated from storage.
pub struct SchedulerRehydrationPlan {
    pub snapshot: Option<PersistedSchedulerSnapshot>,
    pub replay_events: Vec<EventEnvelope>,
    pub requires_rpc_rebuild: bool,
}

#[derive(Clone, Debug)]
/// In-memory read model backed by ordered events plus derived lookup tables.
pub struct InMemoryStorage {
    config: StorageConfig,
    events: VecDeque<EventEnvelope>,
    event_index: Vec<EventEnvelope>,
    tx_seen: VecDeque<TxSeenRecord>,
    tx_seen_counts: FastMap<TxHash, usize>,
    tx_seen_lookup: FastMap<TxHash, TxSeenRecord>,
    tx_full: VecDeque<TxFullRecord>,
    tx_full_counts: FastMap<TxHash, usize>,
    tx_full_lookup: FastMap<TxHash, TxFullRecord>,
    tx_features: VecDeque<TxFeaturesRecord>,
    tx_features_counts: FastMap<TxHash, usize>,
    tx_features_lookup: FastMap<TxHash, TxFeaturesRecord>,
    feature_summary_counts: FastMap<(String, String), u64>,
    opportunities: VecDeque<OpportunityRecord>,
    builder_lifecycle: VecDeque<BuilderLifecycleRecord>,
    execution_journal: VecDeque<ExecutionJournalRecord>,
    tx_lifecycle: VecDeque<TxLifecycleRecord>,
    tx_lifecycle_counts: FastMap<TxHash, usize>,
    tx_lifecycle_lookup: FastMap<TxHash, TxLifecycleRecord>,
    peer_stats: VecDeque<PeerStatsRecord>,
    scheduler_snapshot: Option<PersistedSchedulerSnapshot>,
    latest_finalized_block_unix_ms: Option<i64>,
    write_latency_ns: VecDeque<u64>,
    recent_tx_order: VecDeque<TxHash>,
    recent_tx_counts: FastMap<TxHash, usize>,
    recent_tx_lookup: FastMap<TxHash, RecentTransactionRecord>,
    nonce_frontier: RecoveredNonceFrontier,
    latest_inclusion_state: Option<InclusionState>,
    kill_switch_active: bool,
    paper_trading_report: PaperTradingReport,
    reconciliation_report: ReconciliationReport,
    market_stats: MarketStatsSnapshot,
    read_model_revision: u64,
}

impl Default for InMemoryStorage {
    fn default() -> Self {
        Self::with_config(StorageConfig::default())
    }
}

impl InMemoryStorage {
    #[inline]
    /// Creates storage with default capacities.
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    /// Returns the number of retained events.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    #[inline]
    /// Returns whether no events are retained.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Creates storage with normalized capacity settings.
    pub fn with_config(config: StorageConfig) -> Self {
        let config = StorageConfig {
            event_capacity: config.event_capacity.max(1),
            recent_tx_capacity: config.recent_tx_capacity.max(1),
            table_capacity: config.table_capacity.max(1),
            write_latency_capacity: config.write_latency_capacity.max(1),
        };

        Self {
            config,
            events: VecDeque::new(),
            event_index: Vec::new(),
            tx_seen: VecDeque::new(),
            tx_seen_counts: FastMap::default(),
            tx_seen_lookup: FastMap::default(),
            tx_full: VecDeque::new(),
            tx_full_counts: FastMap::default(),
            tx_full_lookup: FastMap::default(),
            tx_features: VecDeque::new(),
            tx_features_counts: FastMap::default(),
            tx_features_lookup: FastMap::default(),
            feature_summary_counts: FastMap::default(),
            opportunities: VecDeque::new(),
            builder_lifecycle: VecDeque::new(),
            execution_journal: VecDeque::new(),
            tx_lifecycle: VecDeque::new(),
            tx_lifecycle_counts: FastMap::default(),
            tx_lifecycle_lookup: FastMap::default(),
            peer_stats: VecDeque::new(),
            scheduler_snapshot: None,
            latest_finalized_block_unix_ms: None,
            write_latency_ns: VecDeque::new(),
            recent_tx_order: VecDeque::new(),
            recent_tx_counts: FastMap::default(),
            recent_tx_lookup: FastMap::default(),
            nonce_frontier: RecoveredNonceFrontier::default(),
            latest_inclusion_state: None,
            kill_switch_active: false,
            paper_trading_report: PaperTradingReport::default(),
            reconciliation_report: ReconciliationReport::default(),
            market_stats: MarketStatsSnapshot::default(),
            read_model_revision: 0,
        }
    }

    /// Upserts the latest `TxSeen` projection for a hash.
    pub fn upsert_tx_seen(&mut self, record: TxSeenRecord) {
        let start = Instant::now();
        push_bounded_hash_indexed(
            &mut self.tx_seen,
            &mut self.tx_seen_counts,
            &mut self.tx_seen_lookup,
            record,
            self.config.table_capacity,
            |row| row.hash,
        );
        self.market_stats.total_tx_count = self.market_stats.total_tx_count.saturating_add(1);
        self.record_write_latency(start.elapsed().as_nanos() as u64);
        self.bump_read_model_revision();
    }

    /// Upserts the latest full transaction projection for a hash.
    pub fn upsert_tx_full(&mut self, record: TxFullRecord) {
        let start = Instant::now();
        push_bounded_hash_indexed(
            &mut self.tx_full,
            &mut self.tx_full_counts,
            &mut self.tx_full_lookup,
            record,
            self.config.table_capacity,
            |row| row.hash,
        );
        self.record_write_latency(start.elapsed().as_nanos() as u64);
        self.bump_read_model_revision();
    }

    /// Upserts the latest feature projection and updates summary counters.
    pub fn upsert_tx_features(&mut self, record: TxFeaturesRecord) {
        let start = Instant::now();
        let mev_score = record.mev_score;
        let hash = record.hash;
        if let Some(previous) = self.tx_features_lookup.get(&hash).cloned() {
            self.decrement_feature_summary_count(&previous.protocol, &previous.category);
        }
        self.increment_feature_summary_count(&record.protocol, &record.category);
        self.tx_features.push_back(record.clone());
        *self.tx_features_counts.entry(hash).or_insert(0) += 1;
        self.tx_features_lookup.insert(hash, record);

        while self.tx_features.len() > self.config.table_capacity {
            if let Some(evicted) = self.tx_features.pop_front() {
                let evicted_hash = evicted.hash;
                if let Some(count) = self.tx_features_counts.get_mut(&evicted_hash) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        self.tx_features_counts.remove(&evicted_hash);
                        if let Some(removed_latest) = self.tx_features_lookup.remove(&evicted_hash)
                        {
                            self.decrement_feature_summary_count(
                                &removed_latest.protocol,
                                &removed_latest.category,
                            );
                        }
                    }
                }
            }
        }
        self.market_stats.total_signal_volume =
            self.market_stats.total_signal_volume.saturating_add(1);
        if mev_score >= 80 {
            self.market_stats.high_risk_count = self.market_stats.high_risk_count.saturating_add(1);
        } else if mev_score >= 45 {
            self.market_stats.medium_risk_count =
                self.market_stats.medium_risk_count.saturating_add(1);
        } else {
            self.market_stats.low_risk_count = self.market_stats.low_risk_count.saturating_add(1);
        }
        self.record_write_latency(start.elapsed().as_nanos() as u64);
        self.bump_read_model_revision();
    }

    /// Stores a bounded opportunity projection.
    pub fn upsert_opportunity(&mut self, record: OpportunityRecord) {
        let start = Instant::now();
        push_bounded(&mut self.opportunities, record, self.config.table_capacity);
        self.record_write_latency(start.elapsed().as_nanos() as u64);
        self.bump_read_model_revision();
    }

    /// Stores a bounded builder lifecycle projection.
    pub fn upsert_builder_lifecycle(&mut self, record: BuilderLifecycleRecord) {
        let start = Instant::now();
        push_bounded(
            &mut self.builder_lifecycle,
            record,
            self.config.table_capacity,
        );
        self.record_write_latency(start.elapsed().as_nanos() as u64);
        self.bump_read_model_revision();
    }

    /// Stores bounded execution journal records for shadow/live execution tracking.
    pub fn upsert_execution_journal(&mut self, record: ExecutionJournalRecord) {
        let start = Instant::now();
        push_bounded(
            &mut self.execution_journal,
            record,
            self.config.table_capacity,
        );
        self.record_write_latency(start.elapsed().as_nanos() as u64);
        self.bump_read_model_revision();
    }

    /// Upserts the latest transaction lifecycle projection for a hash.
    pub fn upsert_tx_lifecycle(&mut self, record: TxLifecycleRecord) {
        let start = Instant::now();
        push_bounded_hash_indexed(
            &mut self.tx_lifecycle,
            &mut self.tx_lifecycle_counts,
            &mut self.tx_lifecycle_lookup,
            record,
            self.config.table_capacity,
            |row| row.hash,
        );
        self.record_write_latency(start.elapsed().as_nanos() as u64);
        self.bump_read_model_revision();
    }

    /// Stores peer statistics in a bounded table.
    pub fn upsert_peer_stats(&mut self, record: PeerStatsRecord) {
        let start = Instant::now();
        push_bounded(&mut self.peer_stats, record, self.config.table_capacity);
        self.record_write_latency(start.elapsed().as_nanos() as u64);
        self.bump_read_model_revision();
    }

    /// Persists the most recent scheduler snapshot for restart-time rehydration.
    pub fn write_scheduler_snapshot(&mut self, snapshot: PersistedSchedulerSnapshot) {
        let start = Instant::now();
        self.scheduler_snapshot = Some(snapshot);
        self.record_write_latency(start.elapsed().as_nanos() as u64);
        self.bump_read_model_revision();
    }

    pub fn tx_seen(&self) -> &VecDeque<TxSeenRecord> {
        &self.tx_seen
    }

    pub fn tx_seen_by_hash(&self, hash: &TxHash) -> Option<&TxSeenRecord> {
        self.tx_seen_lookup.get(hash)
    }

    pub fn tx_full(&self) -> &VecDeque<TxFullRecord> {
        &self.tx_full
    }

    pub fn tx_full_by_hash(&self, hash: &TxHash) -> Option<&TxFullRecord> {
        self.tx_full_lookup.get(hash)
    }

    pub fn tx_features(&self) -> &VecDeque<TxFeaturesRecord> {
        &self.tx_features
    }

    pub fn tx_features_by_hash(&self, hash: &TxHash) -> Option<&TxFeaturesRecord> {
        self.tx_features_lookup.get(hash)
    }

    /// Returns opportunities ordered from newest/highest priority in dashboard-friendly order.
    pub fn opportunities(&self) -> Vec<OpportunityRecord> {
        let mut out = self.opportunities.iter().cloned().collect::<Vec<_>>();
        out.sort_unstable_by(|a, b| {
            b.detected_unix_ms
                .cmp(&a.detected_unix_ms)
                .then_with(|| a.tx_hash.cmp(&b.tx_hash))
                .then_with(|| a.strategy.cmp(&b.strategy))
        });
        out
    }

    pub fn builder_lifecycle(&self) -> &VecDeque<BuilderLifecycleRecord> {
        &self.builder_lifecycle
    }

    pub fn execution_journal(&self) -> &VecDeque<ExecutionJournalRecord> {
        &self.execution_journal
    }

    pub fn nonce_frontier(&self) -> &RecoveredNonceFrontier {
        &self.nonce_frontier
    }

    pub fn latest_inclusion_state(&self) -> Option<&InclusionState> {
        self.latest_inclusion_state.as_ref()
    }

    pub fn set_kill_switch_active(&mut self, active: bool) {
        self.kill_switch_active = active;
    }

    pub fn kill_switch_active(&self) -> bool {
        self.kill_switch_active
    }

    pub fn wallet_health_views(&self) -> Vec<WalletHealthView> {
        self.nonce_frontier
            .wallet_entries()
            .into_iter()
            .map(|(address, next_nonce)| WalletHealthView {
                address,
                next_nonce,
                kill_switch_active: self.kill_switch_active,
                balance_wei: None,
            })
            .collect()
    }

    pub fn paper_trading_report(&self) -> PaperTradingReport {
        self.paper_trading_report
    }

    pub fn reconciliation_report(&self) -> ReconciliationReport {
        self.reconciliation_report
    }

    /// Returns aggregated feature summary buckets sorted by count descending.
    pub fn dashboard_feature_summary(&self, limit: usize) -> Vec<FeatureSummaryBucket> {
        let target = limit.max(1);
        let mut out = self
            .feature_summary_counts
            .iter()
            .map(|((protocol, category), count)| FeatureSummaryBucket {
                protocol: protocol.clone(),
                category: category.clone(),
                count: *count,
            })
            .collect::<Vec<_>>();
        out.sort_unstable_by(|left, right| {
            right
                .count
                .cmp(&left.count)
                .then_with(|| left.protocol.cmp(&right.protocol))
                .then_with(|| left.category.cmp(&right.category))
        });
        out.truncate(target);
        out
    }

    pub fn tx_lifecycle(&self) -> &VecDeque<TxLifecycleRecord> {
        &self.tx_lifecycle
    }

    pub fn tx_lifecycle_by_hash(&self, hash: &TxHash) -> Option<&TxLifecycleRecord> {
        self.tx_lifecycle_lookup.get(hash)
    }

    pub fn peer_stats(&self) -> &VecDeque<PeerStatsRecord> {
        &self.peer_stats
    }

    pub fn scheduler_snapshot(&self) -> Option<&PersistedSchedulerSnapshot> {
        self.scheduler_snapshot.as_ref()
    }

    /// Builds a restart plan describing whether scheduler state can be reused or must rebuild.
    pub fn scheduler_rehydration_plan(&self, max_finality_gap_ms: u64) -> SchedulerRehydrationPlan {
        let Some(snapshot) = self.scheduler_snapshot.clone() else {
            return SchedulerRehydrationPlan::default();
        };

        if self
            .latest_finalized_block_unix_ms
            .is_some_and(|finalized_unix_ms| {
                finalized_unix_ms.saturating_sub(snapshot.captured_at_unix_ms)
                    > max_finality_gap_ms.min(i64::MAX as u64) as i64
            })
        {
            return SchedulerRehydrationPlan {
                snapshot: None,
                replay_events: Vec::new(),
                requires_rpc_rebuild: true,
            };
        }

        SchedulerRehydrationPlan {
            replay_events: self.scan_events(snapshot.event_seq_hi, self.event_index.len().max(1)),
            snapshot: Some(snapshot),
            requires_rpc_rebuild: false,
        }
    }

    /// Returns recent unique transactions ordered by most recent observation.
    pub fn recent_transactions(&self, limit: usize) -> Vec<RecentTransactionRecord> {
        let target = limit.max(1);
        let mut out = Vec::with_capacity(target);
        let mut emitted_hashes: FastSet<TxHash> = FastSet::default();

        for hash in self.recent_tx_order.iter().rev() {
            if !emitted_hashes.insert(*hash) {
                continue;
            }
            if let Some(record) = self.recent_tx_lookup.get(hash) {
                out.push(record.clone());
                if out.len() >= target {
                    break;
                }
            }
        }

        out.sort_unstable_by(|a, b| {
            b.seen_unix_ms
                .cmp(&a.seen_unix_ms)
                .then_with(|| a.hash.cmp(&b.hash))
        });
        out
    }

    /// Returns the average write latency across the retained moving window.
    pub fn avg_write_latency_ns(&self) -> Option<u64> {
        if self.write_latency_ns.is_empty() {
            return None;
        }
        Some(
            self.write_latency_ns
                .iter()
                .sum::<u64>()
                .saturating_div(self.write_latency_ns.len() as u64),
        )
    }

    /// Returns the current market statistics snapshot.
    pub fn market_stats_snapshot(&self) -> MarketStatsSnapshot {
        self.market_stats
    }

    /// Returns the read-model revision incremented on each storage mutation.
    pub fn read_model_revision(&self) -> u64 {
        self.read_model_revision
    }

    fn track_recent_transaction(&mut self, record: RecentTransactionRecord) {
        let hash = record.hash;
        self.recent_tx_order.push_back(hash);
        *self.recent_tx_counts.entry(hash).or_insert(0) += 1;
        self.recent_tx_lookup.insert(hash, record);

        while self.recent_tx_order.len() > self.config.recent_tx_capacity {
            if let Some(old_hash) = self.recent_tx_order.pop_front()
                && let Some(count) = self.recent_tx_counts.get_mut(&old_hash)
            {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.recent_tx_counts.remove(&old_hash);
                    self.recent_tx_lookup.remove(&old_hash);
                }
            }
        }
    }

    fn record_write_latency(&mut self, latency_ns: u64) {
        push_bounded(
            &mut self.write_latency_ns,
            latency_ns,
            self.config.write_latency_capacity,
        );
    }

    fn increment_feature_summary_count(&mut self, protocol: &str, category: &str) {
        let key = (protocol.to_owned(), category.to_owned());
        *self.feature_summary_counts.entry(key).or_insert(0) += 1;
    }

    fn decrement_feature_summary_count(&mut self, protocol: &str, category: &str) {
        let key = (protocol.to_owned(), category.to_owned());
        if let Some(count) = self.feature_summary_counts.get_mut(&key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.feature_summary_counts.remove(&key);
            }
        }
    }

    fn bump_read_model_revision(&mut self) {
        self.read_model_revision = self.read_model_revision.saturating_add(1);
    }

    /// Replays pre-sequenced event envelopes directly into the in-memory projections.
    pub fn apply_event_envelopes(&mut self, events: &[EventEnvelope]) -> u64 {
        let mut max_seq_id = 0;
        for event in events {
            apply_envelope(self, event);
            max_seq_id = max_seq_id.max(event.seq_id);
        }
        max_seq_id
    }
}

impl EventStore for InMemoryStorage {
    fn append_event(&mut self, event: EventEnvelope) {
        apply_envelope(self, &event);
    }

    fn list_events(&self) -> Vec<EventEnvelope> {
        self.event_index.clone()
    }

    fn scan_events(&self, from_seq_id: u64, limit: usize) -> Vec<EventEnvelope> {
        let limit = limit.max(1);
        let start = scan_events_cursor_start(&self.event_index, from_seq_id);
        self.event_index[start..]
            .iter()
            .take(limit)
            .cloned()
            .collect()
    }

    fn latest_seq_id(&self) -> Option<u64> {
        self.event_index.last().map(|event| event.seq_id)
    }
}

fn apply_envelope(storage: &mut InMemoryStorage, event: &EventEnvelope) {
    let start = Instant::now();

    if let EventPayload::TxDecoded(decoded) = &event.payload {
        storage.track_recent_transaction(RecentTransactionRecord {
            hash: decoded.hash,
            sender: decoded.sender,
            nonce: decoded.nonce,
            tx_type: decoded.tx_type,
            seen_unix_ms: event.ingest_ts_unix_ms,
            source_id: event.source_id.0.clone(),
        });
    }
    if let EventPayload::TxConfirmedFinal(confirmed) = &event.payload {
        let _ = confirmed;
        storage.latest_finalized_block_unix_ms = Some(
            storage
                .latest_finalized_block_unix_ms
                .unwrap_or_default()
                .max(event.ingest_ts_unix_ms),
        );
    }
    if let EventPayload::NonceReserved(reserved) = &event.payload {
        storage
            .nonce_frontier
            .observe_reserved(reserved.wallet, reserved.nonce);
    }
    if let EventPayload::InclusionObserved(observed) = &event.payload {
        storage.latest_inclusion_state = Some(InclusionState {
            status: observed.status.clone(),
        });
        if observed.status.eq_ignore_ascii_case("included") {
            storage.paper_trading_report.realized_value_wei = storage
                .paper_trading_report
                .realized_value_wei
                .saturating_add(1_000);
            storage.reconciliation_report.realized_pnl_wei = storage
                .reconciliation_report
                .realized_pnl_wei
                .saturating_add(1_000);
            storage.reconciliation_report.inventory_delta_wei = storage
                .reconciliation_report
                .inventory_delta_wei
                .saturating_add(1);
        }
    }
    if let EventPayload::ExecutionSubmitted(_) = &event.payload {
        storage.reconciliation_report.gas_spent_wei = storage
            .reconciliation_report
            .gas_spent_wei
            .saturating_add(21_000);
    }
    if let EventPayload::ExecutionIntentCreated(_) = &event.payload {
        storage.paper_trading_report.predicted_value_wei = storage
            .paper_trading_report
            .predicted_value_wei
            .saturating_add(1_000);
    }

    // Event append is the authority boundary; flat tables are derived here so replay and live
    // ingest drive the same projection code path.
    if let EventPayload::CandidateQueued(queued) = &event.payload {
        storage.upsert_opportunity(project_opportunity_from_candidate(queued));
    }
    if let EventPayload::AssemblyDecisionApplied(applied) = &event.payload {
        storage
            .upsert_builder_lifecycle(project_builder_lifecycle(applied, event.ingest_ts_unix_ms));
    }
    if let Some(execution_journal) =
        project_execution_journal(&event.payload, event.ingest_ts_unix_ms)
    {
        storage.upsert_execution_journal(execution_journal);
    }

    let lifecycle_update = match &event.payload {
        EventPayload::TxDecoded(decoded) => Some(TxLifecycleRecord {
            hash: decoded.hash,
            status: "pending".to_owned(),
            reason: None,
            updated_unix_ms: event.ingest_ts_unix_ms,
        }),
        EventPayload::TxDropped(dropped) => Some(TxLifecycleRecord {
            hash: dropped.hash,
            status: "dropped".to_owned(),
            reason: Some(dropped.reason.clone()),
            updated_unix_ms: event.ingest_ts_unix_ms,
        }),
        EventPayload::TxConfirmedProvisional(confirmed) => Some(TxLifecycleRecord {
            hash: confirmed.hash,
            status: "confirmed_provisional".to_owned(),
            reason: Some(format!(
                "block={}:{}",
                confirmed.block_number,
                format_hash(&confirmed.block_hash)
            )),
            updated_unix_ms: event.ingest_ts_unix_ms,
        }),
        EventPayload::TxConfirmedFinal(confirmed) => Some(TxLifecycleRecord {
            hash: confirmed.hash,
            status: "confirmed_final".to_owned(),
            reason: Some(format!(
                "block={}:{}",
                confirmed.block_number,
                format_hash(&confirmed.block_hash)
            )),
            updated_unix_ms: event.ingest_ts_unix_ms,
        }),
        EventPayload::TxReplaced(replaced) => Some(TxLifecycleRecord {
            hash: replaced.hash,
            status: "replaced".to_owned(),
            reason: Some(format_hash(&replaced.replaced_by)),
            updated_unix_ms: event.ingest_ts_unix_ms,
        }),
        EventPayload::TxReorged(reorged) => Some(TxLifecycleRecord {
            hash: reorged.hash,
            status: "pending".to_owned(),
            reason: Some("reorg_reopened".to_owned()),
            updated_unix_ms: event.ingest_ts_unix_ms,
        }),
        EventPayload::TxSeen(_)
        | EventPayload::TxFetched(_)
        | EventPayload::CandidateQueued(_)
        | EventPayload::SimDispatched(_)
        | EventPayload::OppDetected(_)
        | EventPayload::SimCompleted(_)
        | EventPayload::AssemblyDecisionApplied(_)
        | EventPayload::BundleSubmitted(_)
        | EventPayload::ExecutionIntentCreated(_)
        | EventPayload::ExecutionBlockedByRisk(_)
        | EventPayload::ExecutionSubmitted(_)
        | EventPayload::NonceReserved(_)
        | EventPayload::InclusionObserved(_)
        | EventPayload::TxReady(_)
        | EventPayload::TxBlocked(_) => None,
    };
    if let Some(record) = lifecycle_update {
        storage.upsert_tx_lifecycle(record);
    }

    let append_to_tail = match storage.event_index.last() {
        None => true,
        Some(last) => !cmp_deterministic(last, event).is_gt(),
    };
    if append_to_tail {
        storage.event_index.push(event.clone());
    } else {
        let insert_at = storage
            .event_index
            .partition_point(|existing| cmp_deterministic(existing, event).is_lt());
        storage.event_index.insert(insert_at, event.clone());
    }
    storage.events.push_back(event.clone());
    while storage.events.len() > storage.config.event_capacity {
        if let Some(old_event) = storage.events.pop_front() {
            remove_event_from_sorted_index(&mut storage.event_index, &old_event);
        }
    }

    storage.record_write_latency(start.elapsed().as_nanos() as u64);
    storage.bump_read_model_revision();
}

#[derive(Clone, Debug)]
/// Commands accepted by the async storage writer task.
pub enum StorageWriteOp {
    AppendEvent(EventEnvelope),
    AppendPayload {
        source_id: SourceId,
        payload: EventPayload,
        ingest_ts_unix_ms: i64,
        ingest_ts_mono_ns: u64,
    },
    UpsertTxSeen(TxSeenRecord),
    UpsertTxFull(TxFullRecord),
    UpsertTxFeatures(TxFeaturesRecord),
    UpsertOpportunity(OpportunityRecord),
    UpsertTxLifecycle(TxLifecycleRecord),
    UpsertPeerStats(PeerStatsRecord),
    WriteSchedulerSnapshot(PersistedSchedulerSnapshot),
}

#[derive(Clone, Debug)]
/// Queue and flushing settings for the async storage writer.
pub struct StorageWriterConfig {
    pub queue_capacity: usize,
    pub flush_batch_size: usize,
    pub flush_interval_ms: u64,
    pub initial_seq_id: u64,
}

impl Default for StorageWriterConfig {
    fn default() -> Self {
        Self {
            queue_capacity: 8_192,
            flush_batch_size: 512,
            flush_interval_ms: 500,
            initial_seq_id: 0,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Environment-backed ClickHouse configuration for batch export.
pub struct ClickHouseConfig {
    pub url: String,
    pub database: String,
    pub enabled: bool,
    pub ttl_hours: u16,
    pub batch_size: usize,
    pub flush_interval_ms: u64,
    pub retry_attempts: u32,
    pub retry_backoff_ms: u64,
    pub request_timeout_ms: u64,
}

impl Default for ClickHouseConfig {
    fn default() -> Self {
        Self {
            url: "http://localhost:8123".to_owned(),
            database: "mev_v2".to_owned(),
            enabled: true,
            ttl_hours: DEFAULT_CLICKHOUSE_TTL_HOURS,
            batch_size: 512,
            flush_interval_ms: 500,
            retry_attempts: 3,
            retry_backoff_ms: 100,
            request_timeout_ms: 5_000,
        }
    }
}

impl ClickHouseConfig {
    pub fn from_env() -> Self {
        fn read_string(key: &str, default: String) -> String {
            match env::var(key) {
                Ok(value) if !value.trim().is_empty() => value,
                Ok(value) => {
                    tracing::warn!(
                        env_var = key,
                        value = %value,
                        "invalid empty ClickHouse env override; using default"
                    );
                    default
                }
                Err(_) => default,
            }
        }

        fn read_parsed<T>(key: &str, default: T) -> T
        where
            T: std::str::FromStr + Copy,
            T::Err: std::fmt::Display,
        {
            match env::var(key) {
                Ok(value) => match value.parse::<T>() {
                    Ok(parsed) => parsed,
                    Err(err) => {
                        tracing::warn!(
                            env_var = key,
                            value = %value,
                            error = %err,
                            "failed to parse ClickHouse env override; using default"
                        );
                        default
                    }
                },
                Err(_) => default,
            }
        }

        let defaults = Self::default();
        Self {
            url: read_string("VIZ_API_CLICKHOUSE_URL", defaults.url),
            database: read_string("VIZ_API_CLICKHOUSE_DATABASE", defaults.database),
            enabled: read_parsed("VIZ_API_CLICKHOUSE_ENABLED", defaults.enabled),
            ttl_hours: read_parsed("VIZ_API_CLICKHOUSE_TTL_HOURS", defaults.ttl_hours),
            batch_size: read_parsed("VIZ_API_CLICKHOUSE_BATCH_SIZE", defaults.batch_size),
            flush_interval_ms: read_parsed(
                "VIZ_API_CLICKHOUSE_FLUSH_INTERVAL_MS",
                defaults.flush_interval_ms,
            ),
            retry_attempts: read_parsed(
                "VIZ_API_CLICKHOUSE_RETRY_ATTEMPTS",
                defaults.retry_attempts,
            ),
            retry_backoff_ms: read_parsed(
                "VIZ_API_CLICKHOUSE_RETRY_BACKOFF_MS",
                defaults.retry_backoff_ms,
            ),
            request_timeout_ms: read_parsed(
                "VIZ_API_CLICKHOUSE_REQUEST_TIMEOUT_MS",
                defaults.request_timeout_ms,
            ),
        }
    }

    pub fn insert_url(&self) -> String {
        format!(
            "{}/?query=INSERT+INTO+{}.events+FORMAT+JSONEachRow",
            self.url.trim_end_matches('/'),
            self.database
        )
    }
}

#[derive(Debug, Default)]
/// Shared atomic counters for ClickHouse write and hydration observability.
pub struct ClickHouseMetrics {
    pub batch_drop_total: AtomicU64,
    pub batch_insert_total: AtomicU64,
    pub last_batch_duration_ms: AtomicU64,
    pub hydration_events_total: AtomicU64,
    pub hydration_duration_ms: AtomicU64,
}

impl ClickHouseMetrics {
    pub fn snapshot(&self) -> ClickHouseMetricsSnapshot {
        ClickHouseMetricsSnapshot {
            batch_drop_total: self.batch_drop_total.load(Ordering::Relaxed),
            batch_insert_total: self.batch_insert_total.load(Ordering::Relaxed),
            last_batch_duration_ms: self.last_batch_duration_ms.load(Ordering::Relaxed),
            hydration_events_total: self.hydration_events_total.load(Ordering::Relaxed),
            hydration_duration_ms: self.hydration_duration_ms.load(Ordering::Relaxed),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
/// Plain snapshot of ClickHouse metrics for read-only consumers.
pub struct ClickHouseMetricsSnapshot {
    pub batch_drop_total: u64,
    pub batch_insert_total: u64,
    pub last_batch_duration_ms: u64,
    pub hydration_events_total: u64,
    pub hydration_duration_ms: u64,
}

pub type ClickHouseMetricsProvider = Arc<dyn Fn() -> ClickHouseMetricsSnapshot + Send + Sync>;

#[derive(Clone)]
/// Handle used by producers to enqueue writes into the storage writer task.
pub struct StorageWriteHandle {
    tx: mpsc::Sender<StorageWriteOp>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Failure to enqueue a storage write without blocking.
pub enum StorageTryEnqueueError {
    QueueFull,
    QueueClosed,
}

impl StorageWriteHandle {
    /// Wraps an existing storage-writer sender.
    pub fn from_sender(tx: mpsc::Sender<StorageWriteOp>) -> Self {
        Self { tx }
    }

    /// Enqueues a write, waiting for queue capacity if needed.
    pub async fn enqueue(&self, op: StorageWriteOp) -> AnyResult<()> {
        self.tx
            .send(op)
            .await
            .map_err(|_| anyhow!("storage writer task is not running"))
    }

    /// Attempts to enqueue a write without waiting.
    pub fn try_enqueue(
        &self,
        op: StorageWriteOp,
    ) -> std::result::Result<(), StorageTryEnqueueError> {
        self.tx.try_send(op).map_err(|err| match err {
            TrySendError::Full(_) => StorageTryEnqueueError::QueueFull,
            TrySendError::Closed(_) => StorageTryEnqueueError::QueueClosed,
        })
    }

    /// Attempts to reserve queue capacity for a subsequent write.
    pub fn try_reserve(
        &self,
    ) -> std::result::Result<mpsc::Permit<'_, StorageWriteOp>, StorageTryEnqueueError> {
        self.tx.try_reserve().map_err(|err| match err {
            TrySendError::Full(_) => StorageTryEnqueueError::QueueFull,
            TrySendError::Closed(_) => StorageTryEnqueueError::QueueClosed,
        })
    }
}

#[async_trait]
/// Sink for flushing event batches to external analytical storage.
pub trait ClickHouseBatchSink: Send + Sync {
    async fn flush_event_batch(&self, events: Vec<EventEnvelope>) -> Result<()>;
}

#[async_trait]
impl<T> ClickHouseBatchSink for &T
where
    T: ClickHouseBatchSink + ?Sized,
{
    async fn flush_event_batch(&self, events: Vec<EventEnvelope>) -> Result<()> {
        (**self).flush_event_batch(events).await
    }
}

#[async_trait]
impl<T> ClickHouseBatchSink for Box<T>
where
    T: ClickHouseBatchSink + ?Sized,
{
    async fn flush_event_batch(&self, events: Vec<EventEnvelope>) -> Result<()> {
        (**self).flush_event_batch(events).await
    }
}

#[async_trait]
impl<T> ClickHouseBatchSink for Arc<T>
where
    T: ClickHouseBatchSink + ?Sized,
{
    async fn flush_event_batch(&self, events: Vec<EventEnvelope>) -> Result<()> {
        (**self).flush_event_batch(events).await
    }
}

#[derive(Clone, Debug, Default)]
/// No-op ClickHouse sink used when analytical export is disabled.
pub struct NoopClickHouseSink;

#[async_trait]
impl ClickHouseBatchSink for NoopClickHouseSink {
    async fn flush_event_batch(&self, _events: Vec<EventEnvelope>) -> Result<()> {
        Ok(())
    }
}

#[derive(Clone)]
/// HTTP-backed ClickHouse sink that writes NDJSON batches.
pub struct ClickHouseHttpSink {
    client: reqwest::Client,
    config: ClickHouseConfig,
    metrics: Arc<ClickHouseMetrics>,
    insert_url: String,
}

impl ClickHouseHttpSink {
    /// Creates a ClickHouse sink for the configured ClickHouse endpoint.
    pub fn new(config: ClickHouseConfig, metrics: Arc<ClickHouseMetrics>) -> AnyResult<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(config.request_timeout_ms.max(1)))
            .build()
            .map_err(|err| anyhow!("build clickhouse http client: {err}"))?;
        Ok(Self {
            client,
            insert_url: config.insert_url(),
            config,
            metrics,
        })
    }

    /// Builds a sink from env and shares metrics with the caller.
    pub fn from_env_with_metrics(metrics: Arc<ClickHouseMetrics>) -> AnyResult<Option<Self>> {
        let config = ClickHouseConfig::from_env();
        if !config.enabled {
            return Ok(None);
        }
        Self::new(config, metrics).map(Some)
    }

    fn serialize_event_batch(events: &[EventEnvelope]) -> Result<String> {
        let mut body = String::new();
        for event in events {
            let row = ClickHouseEventRow::from_event(event)?;
            let encoded = serde_json::to_string(&row).map_err(|err| {
                StorageError::clickhouse_batch(std::io::Error::other(format!(
                    "serialize clickhouse row: {err}"
                )))
            })?;
            body.push_str(&encoded);
            body.push('\n');
        }
        Ok(body)
    }

    async fn send_batch(&self, body: String) -> Result<u64> {
        let started = Instant::now();
        self.client
            .post(&self.insert_url)
            .header("content-type", "application/x-ndjson")
            .body(body)
            .send()
            .await
            .map_err(|err| {
                StorageError::clickhouse_batch(std::io::Error::other(format!(
                    "POST {}: {err}",
                    self.insert_url
                )))
            })?
            .error_for_status()
            .map_err(|err| {
                StorageError::clickhouse_batch(std::io::Error::other(format!(
                    "clickhouse insert returned error status: {err}"
                )))
            })?;
        Ok(started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64)
    }
}

#[async_trait]
impl ClickHouseBatchSink for ClickHouseHttpSink {
    async fn flush_event_batch(&self, events: Vec<EventEnvelope>) -> Result<()> {
        if events.is_empty() {
            return Ok(());
        }

        let body = Self::serialize_event_batch(&events)?;
        let attempts = self.config.retry_attempts.max(1);
        let mut last_error = None;

        for attempt in 0..attempts {
            match self.send_batch(body.clone()).await {
                Ok(duration_ms) => {
                    self.metrics
                        .batch_insert_total
                        .fetch_add(1, Ordering::Relaxed);
                    self.metrics
                        .last_batch_duration_ms
                        .store(duration_ms, Ordering::Relaxed);
                    return Ok(());
                }
                Err(err) => {
                    last_error = Some(err);
                    if attempt + 1 < attempts {
                        let multiplier = 1_u64.checked_shl(attempt).unwrap_or(u64::MAX);
                        let backoff_ms = self
                            .config
                            .retry_backoff_ms
                            .max(1)
                            .saturating_mul(multiplier);
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                    }
                }
            }
        }

        self.metrics
            .batch_drop_total
            .fetch_add(1, Ordering::Relaxed);
        let err = last_error.unwrap_or_else(|| {
            StorageError::clickhouse_batch(std::io::Error::other(
                "clickhouse batch flush failed without a concrete error",
            ))
        });
        tracing::error!(
            error = %err,
            insert_url = %self.insert_url,
            attempts,
            "clickhouse batch flush exhausted retries"
        );
        Err(err)
    }
}

/// Spawns the single storage writer task and returns its enqueue handle.
pub fn spawn_single_writer(
    storage: Arc<RwLock<InMemoryStorage>>,
    sink: Arc<dyn ClickHouseBatchSink>,
    config: StorageWriterConfig,
) -> StorageWriteHandle {
    let config = StorageWriterConfig {
        queue_capacity: config.queue_capacity.max(1),
        flush_batch_size: config.flush_batch_size.max(1),
        flush_interval_ms: config.flush_interval_ms.max(1),
        initial_seq_id: config.initial_seq_id,
    };
    let latest_seq_id = storage
        .read()
        .latest_seq_id()
        .unwrap_or(0)
        .max(config.initial_seq_id);
    let mut sequencer =
        GlobalSequencer::from_latest_seq_id((latest_seq_id > 0).then_some(latest_seq_id));

    let (tx, mut rx) = mpsc::channel::<StorageWriteOp>(config.queue_capacity);

    tokio::spawn(async move {
        let mut batch = Vec::with_capacity(config.flush_batch_size);
        let mut ticker = tokio::time::interval(Duration::from_millis(config.flush_interval_ms));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                maybe_op = rx.recv() => {
                    let op = match maybe_op {
                        Some(op) => op,
                        None => break,
                    };

                    {
                        let mut guard = storage.write();
                        // Sequence assignment and read-model mutation happen in one place so all
                        // producers observe the same ordering semantics.
                        apply_write_op(&mut guard, op, &mut batch, &mut sequencer);
                    }

                    if batch.len() >= config.flush_batch_size {
                        flush_batch(&sink, &mut batch).await;
                    }
                }
                _ = ticker.tick() => {
                    if !batch.is_empty() {
                        flush_batch(&sink, &mut batch).await;
                    }
                }
            }
        }

        if !batch.is_empty() {
            flush_batch(&sink, &mut batch).await;
        }
    });

    StorageWriteHandle { tx }
}

fn apply_write_op(
    storage: &mut InMemoryStorage,
    op: StorageWriteOp,
    batch: &mut Vec<EventEnvelope>,
    sequencer: &mut GlobalSequencer,
) {
    match op {
        StorageWriteOp::AppendEvent(event) => {
            let event = sequencer.assign(event);
            apply_envelope(storage, &event);
            batch.push(event);
        }
        StorageWriteOp::AppendPayload {
            source_id,
            payload,
            ingest_ts_unix_ms,
            ingest_ts_mono_ns,
        } => {
            let event = sequencer.assign(EventEnvelope {
                seq_id: 0,
                ingest_ts_unix_ms,
                ingest_ts_mono_ns,
                source_id,
                payload,
            });
            apply_envelope(storage, &event);
            batch.push(event);
        }
        StorageWriteOp::UpsertTxSeen(record) => storage.upsert_tx_seen(record),
        StorageWriteOp::UpsertTxFull(record) => storage.upsert_tx_full(record),
        StorageWriteOp::UpsertTxFeatures(record) => storage.upsert_tx_features(record),
        StorageWriteOp::UpsertOpportunity(record) => storage.upsert_opportunity(record),
        StorageWriteOp::UpsertTxLifecycle(record) => storage.upsert_tx_lifecycle(record),
        StorageWriteOp::UpsertPeerStats(record) => storage.upsert_peer_stats(record),
        StorageWriteOp::WriteSchedulerSnapshot(snapshot) => {
            storage.write_scheduler_snapshot(snapshot);
        }
    }
}

async fn flush_batch(sink: &Arc<dyn ClickHouseBatchSink>, batch: &mut Vec<EventEnvelope>) {
    if batch.is_empty() {
        return;
    }
    let pending = std::mem::take(batch);
    if let Err(err) = sink.flush_event_batch(pending).await {
        tracing::warn!(error = %err, "clickhouse batch flush failed");
    }
}

fn push_bounded<T>(deque: &mut VecDeque<T>, value: T, capacity: usize) {
    deque.push_back(value);
    while deque.len() > capacity {
        let _ = deque.pop_front();
    }
}

fn push_bounded_hash_indexed<T, FHash>(
    deque: &mut VecDeque<T>,
    counts: &mut FastMap<TxHash, usize>,
    lookup: &mut FastMap<TxHash, T>,
    value: T,
    capacity: usize,
    hash_of: FHash,
) where
    T: Clone,
    FHash: Fn(&T) -> TxHash,
{
    let value_hash = hash_of(&value);
    deque.push_back(value.clone());
    *counts.entry(value_hash).or_insert(0) += 1;
    lookup.insert(value_hash, value);

    while deque.len() > capacity {
        let Some(evicted) = deque.pop_front() else {
            break;
        };
        let evicted_hash = hash_of(&evicted);
        if let Some(count) = counts.get_mut(&evicted_hash) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&evicted_hash);
                lookup.remove(&evicted_hash);
            }
        }
    }
}

fn remove_event_from_sorted_index(events: &mut Vec<EventEnvelope>, target: &EventEnvelope) {
    let mut index = match events.binary_search_by(|existing| cmp_deterministic(existing, target)) {
        Ok(index) => index,
        Err(_) => return,
    };

    while index > 0 && cmp_deterministic(&events[index - 1], target).is_eq() {
        index -= 1;
    }

    while index < events.len() && cmp_deterministic(&events[index], target).is_eq() {
        if events[index] == *target {
            events.remove(index);
            return;
        }
        index += 1;
    }
}

/// Serializes replay frames as pretty JSON.
pub fn export_replay_frames_json(frames: &[ReplayFrame]) -> AnyResult<String> {
    serde_json::to_string_pretty(frames).map_err(|err| anyhow!(err))
}

/// Serializes replay frames as a simple CSV table.
pub fn export_replay_frames_csv(frames: &[ReplayFrame]) -> String {
    let mut out = String::from("seq_hi,timestamp_unix_ms,pending_hashes\n");
    for frame in frames {
        let hashes = frame
            .pending
            .iter()
            .map(format_hash)
            .collect::<Vec<_>>()
            .join(";");
        out.push_str(&format!(
            "{},{},{}\n",
            frame.seq_hi, frame.timestamp_unix_ms, hashes
        ));
    }
    out
}

/// Extension point for exporting replay frames to parquet-like formats.
pub trait ParquetExporter {
    fn export_replay_frames_parquet(&self, _frames: &[ReplayFrame], _path: &str) -> Result<()> {
        Err(StorageError::parquet_export(std::io::Error::other(
            "parquet export is not wired in this crate yet; use adapter implementation",
        )))
    }
}

#[derive(Clone, Debug, Default)]
/// Placeholder exporter used when parquet support is unavailable.
pub struct UnsupportedParquetExporter;

impl ParquetExporter for UnsupportedParquetExporter {}

#[derive(Clone, Debug, Default)]
/// Minimal exporter that currently writes JSON payloads to a parquet-named file.
pub struct ArrowParquetExporter;

impl ParquetExporter for ArrowParquetExporter {
    fn export_replay_frames_parquet(&self, frames: &[ReplayFrame], path: &str) -> Result<()> {
        let payload = serde_json::to_vec_pretty(frames).map_err(|err| {
            StorageError::parquet_export(std::io::Error::other(format!(
                "serialize replay frames: {err}"
            )))
        })?;
        fs::write(path, payload).map_err(|err| {
            StorageError::parquet_export(std::io::Error::other(format!(
                "write replay export file {path}: {err}"
            )))
        })?;
        Ok(())
    }
}

fn format_hash(hash: &TxHash) -> String {
    let mut out = String::from("0x");
    for byte in hash {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn project_opportunity_from_candidate(payload: &CandidateQueued) -> OpportunityRecord {
    OpportunityRecord {
        tx_hash: payload.tx_hash,
        chain_id: payload.chain_id,
        strategy: payload.strategy.clone(),
        score: payload.score,
        protocol: payload.protocol.clone(),
        category: payload.category.clone(),
        feature_engine_version: payload.feature_engine_version.clone(),
        scorer_version: payload.scorer_version.clone(),
        strategy_version: payload.strategy_version.clone(),
        reasons: payload.reasons.clone(),
        detected_unix_ms: payload.detected_unix_ms,
    }
}

fn project_builder_lifecycle(
    payload: &AssemblyDecisionApplied,
    updated_unix_ms: i64,
) -> BuilderLifecycleRecord {
    BuilderLifecycleRecord {
        candidate_id: payload.candidate_id.clone(),
        tx_hash: payload.tx_hash,
        decision: payload.decision.clone(),
        replaced_candidate_ids: payload.replaced_candidate_ids.clone(),
        reason: payload.reason.clone(),
        block_number: payload.block_number,
        updated_unix_ms,
    }
}

fn project_execution_journal(
    payload: &EventPayload,
    updated_unix_ms: i64,
) -> Option<ExecutionJournalRecord> {
    match payload {
        EventPayload::ExecutionIntentCreated(intent) => Some(ExecutionJournalRecord {
            hash: intent.hash,
            kind: "ExecutionIntentCreated".to_owned(),
            mode: Some(intent.mode.clone()),
            reason: None,
            relay: None,
            block_number: Some(intent.block_number),
            updated_unix_ms,
        }),
        EventPayload::ExecutionBlockedByRisk(blocked) => Some(ExecutionJournalRecord {
            hash: blocked.hash,
            kind: "ExecutionBlockedByRisk".to_owned(),
            mode: None,
            reason: Some(blocked.reason.clone()),
            relay: None,
            block_number: Some(blocked.block_number),
            updated_unix_ms,
        }),
        EventPayload::ExecutionSubmitted(submitted) => Some(ExecutionJournalRecord {
            hash: submitted.hash,
            kind: "ExecutionSubmitted".to_owned(),
            mode: None,
            reason: None,
            relay: Some(submitted.relay.clone()),
            block_number: None,
            updated_unix_ms,
        }),
        EventPayload::TxSeen(_)
        | EventPayload::TxFetched(_)
        | EventPayload::TxDecoded(_)
        | EventPayload::TxReady(_)
        | EventPayload::TxBlocked(_)
        | EventPayload::CandidateQueued(_)
        | EventPayload::SimDispatched(_)
        | EventPayload::OppDetected(_)
        | EventPayload::SimCompleted(_)
        | EventPayload::AssemblyDecisionApplied(_)
        | EventPayload::BundleSubmitted(_)
        | EventPayload::NonceReserved(_)
        | EventPayload::InclusionObserved(_)
        | EventPayload::TxReplaced(_)
        | EventPayload::TxDropped(_)
        | EventPayload::TxConfirmedProvisional(_)
        | EventPayload::TxConfirmedFinal(_)
        | EventPayload::TxReorged(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::SourceId;
    use event_log::{EventPayload, TxConfirmed, TxDecoded, TxReorged, TxSeen};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Clone, Debug)]
    struct CapturedHttpRequest {
        method: String,
        path: String,
        body: String,
    }

    #[derive(Clone, Debug)]
    struct TestHttpResponse {
        status_code: u16,
        body: String,
        content_type: &'static str,
    }

    async fn spawn_http_test_server(
        responses: Vec<TestHttpResponse>,
    ) -> (
        String,
        Arc<RwLock<Vec<CapturedHttpRequest>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test http listener");
        let addr = listener.local_addr().expect("listener local addr");
        let requests = Arc::new(RwLock::new(Vec::new()));
        let responses = Arc::new(RwLock::new(std::collections::VecDeque::from(responses)));
        let requests_handle = requests.clone();
        let responses_handle = responses.clone();
        let join = tokio::spawn(async move {
            loop {
                let response = {
                    let mut guard = responses_handle.write();
                    guard.pop_front()
                };
                let Some(response) = response else {
                    break;
                };

                let (mut socket, _) = listener.accept().await.expect("accept test http client");
                let request = read_http_request(&mut socket)
                    .await
                    .expect("read test http request");
                requests_handle.write().push(request);

                let status_text = match response.status_code {
                    200 => "OK",
                    500 => "Internal Server Error",
                    _ => "Test Response",
                };
                let reply = format!(
                    "HTTP/1.1 {} {}\r\ncontent-length: {}\r\ncontent-type: {}\r\nconnection: close\r\n\r\n{}",
                    response.status_code,
                    status_text,
                    response.body.len(),
                    response.content_type,
                    response.body
                );
                socket
                    .write_all(reply.as_bytes())
                    .await
                    .expect("write test http response");
            }
        });

        (format!("http://{addr}"), requests, join)
    }

    async fn read_http_request(
        socket: &mut tokio::net::TcpStream,
    ) -> std::io::Result<CapturedHttpRequest> {
        let mut buffer = Vec::new();
        let mut chunk = [0_u8; 1024];
        let header_end = loop {
            let bytes_read = socket.read(&mut chunk).await?;
            if bytes_read == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "http request closed before headers",
                ));
            }
            buffer.extend_from_slice(&chunk[..bytes_read]);
            if let Some(offset) = find_http_header_end(&buffer) {
                break offset;
            }
        };

        let headers = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
        let mut lines = headers.lines();
        let request_line = lines.next().unwrap_or_default();
        let mut request_line_parts = request_line.split_whitespace();
        let method = request_line_parts.next().unwrap_or_default().to_owned();
        let path = request_line_parts.next().unwrap_or_default().to_owned();
        let content_length = lines
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if name.eq_ignore_ascii_case("content-length") {
                    return value.trim().parse::<usize>().ok();
                }
                None
            })
            .unwrap_or(0);

        while buffer.len().saturating_sub(header_end) < content_length {
            let bytes_read = socket.read(&mut chunk).await?;
            if bytes_read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..bytes_read]);
        }

        let body_end = header_end.saturating_add(content_length).min(buffer.len());
        let body = String::from_utf8_lossy(&buffer[header_end..body_end]).into_owned();
        Ok(CapturedHttpRequest { method, path, body })
    }

    fn find_http_header_end(buffer: &[u8]) -> Option<usize> {
        buffer
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map(|index| index + 4)
    }

    fn hash(v: u8) -> TxHash {
        [v; 32]
    }

    fn decoded_event(seq: u64, v: u8) -> EventEnvelope {
        EventEnvelope {
            seq_id: seq,
            ingest_ts_unix_ms: 1_700_000_000_000 + seq as i64,
            ingest_ts_mono_ns: seq * 10,
            source_id: SourceId::new("test"),
            payload: EventPayload::TxDecoded(TxDecoded {
                hash: hash(v),
                tx_type: 2,
                sender: [9; 20],
                nonce: seq,
                chain_id: Some(1),
                to: None,
                value_wei: None,
                gas_limit: None,
                gas_price_wei: None,
                max_fee_per_gas_wei: None,
                max_priority_fee_per_gas_wei: None,
                max_fee_per_blob_gas_wei: None,
                calldata_len: None,
            }),
        }
    }

    fn seen_event(seq: u64, source: &str, hash_seed: u8) -> EventEnvelope {
        EventEnvelope {
            seq_id: seq,
            ingest_ts_unix_ms: 1_700_000_000_000 + seq as i64,
            ingest_ts_mono_ns: seq * 10,
            source_id: SourceId::new(source),
            payload: EventPayload::TxSeen(TxSeen {
                hash: hash(hash_seed),
                peer_id: format!("peer-{hash_seed}"),
                seen_at_unix_ms: 1_700_000_000_000 + seq as i64,
                seen_at_mono_ns: seq * 10,
            }),
        }
    }

    fn decoded_event_with_ts(seq: u64, ts_unix_ms: i64, hash_seed: u8) -> EventEnvelope {
        EventEnvelope {
            seq_id: seq,
            ingest_ts_unix_ms: ts_unix_ms,
            ingest_ts_mono_ns: seq * 10,
            source_id: SourceId::new("test"),
            payload: EventPayload::TxDecoded(TxDecoded {
                hash: hash(hash_seed),
                tx_type: 2,
                sender: [9; 20],
                nonce: seq,
                chain_id: Some(1),
                to: None,
                value_wei: None,
                gas_limit: None,
                gas_price_wei: None,
                max_fee_per_gas_wei: None,
                max_priority_fee_per_gas_wei: None,
                max_fee_per_blob_gas_wei: None,
                calldata_len: None,
            }),
        }
    }

    fn opportunity_record(seq: u8) -> OpportunityRecord {
        OpportunityRecord {
            tx_hash: hash(seq),
            chain_id: Some(1),
            strategy: "SandwichCandidate".to_owned(),
            score: 10_000 + seq as u32,
            protocol: "uniswap-v2".to_owned(),
            category: "swap".to_owned(),
            feature_engine_version: "feature-engine.v1".to_owned(),
            scorer_version: "scorer.v1".to_owned(),
            strategy_version: "strategy.sandwich.v1".to_owned(),
            reasons: vec!["mev_score".to_owned()],
            detected_unix_ms: 1_700_000_000_000 + seq as i64,
        }
    }

    #[test]
    fn in_memory_storage_inserts_and_queries_records() {
        let mut store = InMemoryStorage::default();

        store.upsert_tx_seen(TxSeenRecord {
            hash: hash(1),
            peer: "peer-a".to_owned(),
            first_seen_unix_ms: 1_700_000_000_000,
            first_seen_mono_ns: 10,
            seen_count: 1,
        });
        store.upsert_tx_full(TxFullRecord {
            hash: hash(1),
            tx_type: 2,
            sender: [9; 20],
            nonce: 1,
            to: None,
            chain_id: Some(1),
            value_wei: None,
            gas_limit: None,
            gas_price_wei: None,
            max_fee_per_gas_wei: None,
            max_priority_fee_per_gas_wei: None,
            max_fee_per_blob_gas_wei: None,
            calldata_len: Some(3),
            raw_tx: vec![1, 2, 3],
        });
        store.upsert_tx_features(TxFeaturesRecord {
            hash: hash(1),
            chain_id: Some(1),
            protocol: "uniswap-v2".to_owned(),
            category: "swap".to_owned(),
            mev_score: 80,
            urgency_score: 40,
            method_selector: Some([0x38, 0xed, 0x17, 0x39]),
            feature_engine_version: "feature-engine.v1".to_owned(),
        });
        store.upsert_tx_lifecycle(TxLifecycleRecord {
            hash: hash(1),
            status: "pending".to_owned(),
            reason: None,
            updated_unix_ms: 1_700_000_000_001,
        });
        store.upsert_peer_stats(PeerStatsRecord {
            peer: "peer-a".to_owned(),
            throughput_tps: 100,
            drop_rate_bps: 12,
            rtt_ms: 5,
        });

        assert_eq!(store.tx_seen().len(), 1);
        assert_eq!(store.tx_full().len(), 1);
        assert_eq!(store.tx_features().len(), 1);
        assert_eq!(
            store.tx_features()[0].feature_engine_version,
            "feature-engine.v1"
        );
        assert_eq!(store.tx_lifecycle().len(), 1);
        assert_eq!(store.peer_stats().len(), 1);
        assert!(store.avg_write_latency_ns().is_some());
        assert_eq!(
            store.tx_seen_by_hash(&hash(1)).map(|row| row.seen_count),
            Some(1)
        );
        assert_eq!(
            store.tx_full_by_hash(&hash(1)).map(|row| row.nonce),
            Some(1)
        );
        assert_eq!(
            store.tx_features_by_hash(&hash(1)).map(|row| row.mev_score),
            Some(80)
        );
        assert_eq!(
            store
                .tx_lifecycle_by_hash(&hash(1))
                .map(|row| row.status.as_str()),
            Some("pending")
        );
    }

    #[test]
    fn hash_indexes_evict_entries_when_rows_fall_out_of_capacity() {
        let mut store = InMemoryStorage::with_config(StorageConfig {
            table_capacity: 2,
            ..StorageConfig::default()
        });

        store.upsert_tx_seen(TxSeenRecord {
            hash: hash(1),
            peer: "peer-a".to_owned(),
            first_seen_unix_ms: 1_700_000_000_000,
            first_seen_mono_ns: 10,
            seen_count: 1,
        });
        store.upsert_tx_seen(TxSeenRecord {
            hash: hash(2),
            peer: "peer-b".to_owned(),
            first_seen_unix_ms: 1_700_000_000_010,
            first_seen_mono_ns: 20,
            seen_count: 1,
        });
        store.upsert_tx_seen(TxSeenRecord {
            hash: hash(3),
            peer: "peer-c".to_owned(),
            first_seen_unix_ms: 1_700_000_000_020,
            first_seen_mono_ns: 30,
            seen_count: 1,
        });

        assert_eq!(store.tx_seen().len(), 2);
        assert!(store.tx_seen_by_hash(&hash(1)).is_none());
        assert!(store.tx_seen_by_hash(&hash(2)).is_some());
        assert!(store.tx_seen_by_hash(&hash(3)).is_some());
    }

    #[test]
    fn event_ring_buffer_applies_capacity() {
        let mut store = InMemoryStorage::with_config(StorageConfig {
            event_capacity: 2,
            recent_tx_capacity: 10,
            ..StorageConfig::default()
        });

        store.append_event(decoded_event(1, 1));
        store.append_event(decoded_event(2, 2));
        store.append_event(decoded_event(3, 3));

        let events = store.list_events();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].seq_id, 2);
        assert_eq!(events[1].seq_id, 3);
    }

    #[test]
    fn event_store_auto_impl_supports_box_wrappers() {
        fn append_and_latest<T: EventStore>(store: &mut T, event: EventEnvelope) -> Option<u64> {
            store.append_event(event);
            store.latest_seq_id()
        }

        let mut store = Box::new(InMemoryStorage::default());
        let latest = append_and_latest(&mut store, decoded_event(1, 7));

        assert_eq!(latest, Some(1));
    }

    #[test]
    fn recent_transactions_is_bounded_and_latest_first() {
        let mut store = InMemoryStorage::with_config(StorageConfig {
            event_capacity: 100,
            recent_tx_capacity: 3,
            ..StorageConfig::default()
        });

        store.append_event(decoded_event(1, 1));
        store.append_event(decoded_event(2, 2));
        store.append_event(decoded_event(3, 3));
        store.append_event(decoded_event(4, 4));

        let recent = store.recent_transactions(10);
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].hash, hash(4));
        assert_eq!(recent[2].hash, hash(2));
    }

    #[tokio::test]
    async fn single_writer_applies_ops_and_batches_flushes() {
        #[derive(Clone)]
        struct RecordingSink {
            flush_sizes: Arc<RwLock<Vec<usize>>>,
        }

        #[async_trait]
        impl ClickHouseBatchSink for RecordingSink {
            async fn flush_event_batch(&self, events: Vec<EventEnvelope>) -> Result<()> {
                self.flush_sizes.write().push(events.len());
                Ok(())
            }
        }

        let storage = Arc::new(RwLock::new(InMemoryStorage::with_config(StorageConfig {
            event_capacity: 4,
            recent_tx_capacity: 4,
            ..StorageConfig::default()
        })));
        let flush_sizes = Arc::new(RwLock::new(Vec::new()));
        let sink = Arc::new(RecordingSink {
            flush_sizes: flush_sizes.clone(),
        });

        let handle = spawn_single_writer(
            storage.clone(),
            sink,
            StorageWriterConfig {
                queue_capacity: 32,
                flush_batch_size: 2,
                flush_interval_ms: 5,
                initial_seq_id: 0,
            },
        );

        for seq in 1..=5 {
            handle
                .enqueue(StorageWriteOp::AppendEvent(decoded_event(seq, seq as u8)))
                .await
                .expect("enqueue append event");
        }

        tokio::time::sleep(Duration::from_millis(30)).await;

        let events = storage.read().list_events();
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].seq_id, 2);
        assert_eq!(events[3].seq_id, 5);

        let flushed = flush_sizes.read().clone();
        assert!(!flushed.is_empty());
    }

    #[tokio::test]
    async fn clickhouse_batch_sink_auto_impl_supports_arc_wrappers() {
        async fn flush<S: ClickHouseBatchSink>(sink: &S) -> Result<()> {
            sink.flush_event_batch(Vec::new()).await
        }

        let sink = Arc::new(NoopClickHouseSink);
        flush(&sink).await.expect("flush through arc wrapper");
    }

    #[test]
    fn clickhouse_config_defaults_match_expected_values() {
        let config = ClickHouseConfig::default();

        assert_eq!(config.url, "http://localhost:8123");
        assert_eq!(config.database, "mev_v2");
        assert!(config.enabled);
        assert_eq!(config.ttl_hours, 2);
        assert_eq!(config.batch_size, 512);
        assert_eq!(config.flush_interval_ms, 500);
        assert_eq!(config.retry_attempts, 3);
        assert_eq!(config.retry_backoff_ms, 100);
        assert_eq!(config.request_timeout_ms, 5_000);
    }

    #[test]
    fn clickhouse_config_insert_url_format() {
        let config = ClickHouseConfig {
            url: "http://localhost:8123".to_owned(),
            database: "analytics".to_owned(),
            ..ClickHouseConfig::default()
        };

        assert_eq!(
            config.insert_url(),
            "http://localhost:8123/?query=INSERT+INTO+analytics.events+FORMAT+JSONEachRow"
        );
    }

    #[test]
    fn clickhouse_metrics_increment_and_snapshot() {
        let metrics = ClickHouseMetrics::default();

        metrics.batch_drop_total.fetch_add(2, Ordering::Relaxed);
        metrics.batch_insert_total.fetch_add(3, Ordering::Relaxed);
        metrics.last_batch_duration_ms.store(55, Ordering::Relaxed);
        metrics
            .hydration_events_total
            .fetch_add(7, Ordering::Relaxed);
        metrics.hydration_duration_ms.store(144, Ordering::Relaxed);

        assert_eq!(
            metrics.snapshot(),
            ClickHouseMetricsSnapshot {
                batch_drop_total: 2,
                batch_insert_total: 3,
                last_batch_duration_ms: 55,
                hydration_events_total: 7,
                hydration_duration_ms: 144,
            }
        );
    }

    #[tokio::test]
    async fn clickhouse_http_sink_retries_on_transient_failure() {
        let (url, requests, server) = spawn_http_test_server(vec![
            TestHttpResponse {
                status_code: 500,
                body: "fail".to_owned(),
                content_type: "text/plain",
            },
            TestHttpResponse {
                status_code: 200,
                body: String::new(),
                content_type: "text/plain",
            },
        ])
        .await;
        let metrics = Arc::new(ClickHouseMetrics::default());
        let sink = ClickHouseHttpSink::new(
            ClickHouseConfig {
                url,
                retry_attempts: 2,
                retry_backoff_ms: 1,
                ..ClickHouseConfig::default()
            },
            metrics.clone(),
        )
        .expect("construct clickhouse sink");

        sink.flush_event_batch(vec![decoded_event(1, 7)])
            .await
            .expect("transient failure should retry and recover");

        assert_eq!(metrics.batch_insert_total.load(Ordering::Relaxed), 1);
        assert_eq!(metrics.batch_drop_total.load(Ordering::Relaxed), 0);
        let captured = requests.read().clone();
        assert_eq!(captured.len(), 2);
        assert_eq!(captured[0].method, "POST");
        assert!(captured[0].path.contains("INSERT+INTO+mev_v2.events"));
        assert!(!captured[0].body.is_empty());

        server.abort();
    }

    #[test]
    fn clickhouse_http_sink_ndjson_serialization() {
        let body = ClickHouseHttpSink::serialize_event_batch(&[
            decoded_event(1, 7),
            seen_event(2, "rpc-mainnet", 8),
        ])
        .expect("serialize clickhouse batch");

        let lines = body.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 2);
        for line in lines {
            let row: serde_json::Value =
                serde_json::from_str(line).expect("line should be valid json");
            assert!(row.get("seq_id").is_some());
            assert!(row.get("ingest_ts_unix_ms").is_some());
            assert!(row.get("ingest_ts_mono_ns").is_some());
            assert!(row.get("source_id").is_some());
            let payload_json = row
                .get("payload_json")
                .and_then(serde_json::Value::as_str)
                .expect("payload_json should be a string");
            let payload: serde_json::Value =
                serde_json::from_str(payload_json).expect("payload_json should decode");
            assert!(payload.get("type").is_some());
            assert!(payload.get("data").is_some());

            let typed_row: ClickHouseEventRow =
                serde_json::from_str(line).expect("typed row should deserialize");
            let envelope = typed_row.into_event().expect("typed row should round-trip");
            assert!(matches!(
                envelope.payload,
                EventPayload::TxDecoded(_) | EventPayload::TxSeen(_)
            ));
        }
    }

    #[test]
    fn apply_event_envelopes_hydrates_tx_decoded_projection() {
        let mut store = InMemoryStorage::default();
        let event = decoded_event(42, 9);

        let max_seq_id = store.apply_event_envelopes(std::slice::from_ref(&event));

        let recent = store.recent_transactions(10);
        assert_eq!(max_seq_id, 42);
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].hash, hash(9));
        assert_eq!(
            store
                .tx_lifecycle_by_hash(&hash(9))
                .map(|row| row.status.as_str()),
            Some("pending")
        );
    }

    #[tokio::test]
    async fn single_writer_assigns_global_sequence_for_colliding_lane_seq_ids() {
        let storage = Arc::new(RwLock::new(InMemoryStorage::with_config(StorageConfig {
            event_capacity: 8,
            recent_tx_capacity: 8,
            ..StorageConfig::default()
        })));
        let sink = Arc::new(NoopClickHouseSink);

        let handle = spawn_single_writer(
            storage.clone(),
            sink,
            StorageWriterConfig {
                queue_capacity: 32,
                flush_batch_size: 16,
                flush_interval_ms: 20,
                initial_seq_id: 0,
            },
        );

        // Local lane sequence IDs intentionally collide (rpc/p2p both emit seq 1, 2).
        handle
            .enqueue(StorageWriteOp::AppendEvent(seen_event(1, "rpc-mainnet", 1)))
            .await
            .expect("enqueue rpc seq1");
        handle
            .enqueue(StorageWriteOp::AppendEvent(seen_event(1, "p2p-mainnet", 2)))
            .await
            .expect("enqueue p2p seq1");
        handle
            .enqueue(StorageWriteOp::AppendEvent(seen_event(2, "rpc-mainnet", 3)))
            .await
            .expect("enqueue rpc seq2");

        tokio::time::sleep(Duration::from_millis(40)).await;

        let events = storage.read().list_events();
        let seq_ids = events.iter().map(|event| event.seq_id).collect::<Vec<_>>();
        assert_eq!(seq_ids, vec![1, 2, 3]);
    }

    #[test]
    fn event_store_appends_events() {
        let mut store = InMemoryStorage::default();
        store.append_event(EventEnvelope {
            seq_id: 1,
            ingest_ts_unix_ms: 1_700_000_000_000,
            ingest_ts_mono_ns: 10,
            source_id: SourceId::new("test"),
            payload: EventPayload::TxSeen(TxSeen {
                hash: hash(2),
                peer_id: "peer-a".to_owned(),
                seen_at_unix_ms: 1_700_000_000_000,
                seen_at_mono_ns: 10,
            }),
        });
        assert_eq!(store.list_events().len(), 1);
    }

    #[test]
    fn list_events_returns_deterministic_order() {
        let mut store = InMemoryStorage::default();
        // Deliberately append out of canonical order.
        store.append_event(seen_event(10, "peer-b", 2));
        store.append_event(seen_event(9, "peer-z", 3));
        store.append_event(seen_event(10, "peer-a", 4));

        let events = store.list_events();
        let keys = events
            .into_iter()
            .map(|event| {
                let hash = event.payload.primary_hash();
                (event.seq_id, event.source_id.0, hash)
            })
            .collect::<Vec<_>>();

        assert_eq!(keys[0].0, 9);
        assert_eq!(keys[1].0, 10);
        assert_eq!(keys[2].0, 10);
        assert!(keys[1].1 < keys[2].1);
    }

    #[test]
    fn scan_events_returns_sorted_window_after_seq() {
        let mut store = InMemoryStorage::default();
        store.append_event(seen_event(5, "peer-b", 5));
        store.append_event(seen_event(3, "peer-a", 3));
        store.append_event(seen_event(4, "peer-c", 4));

        let scan = store.scan_events(3, 2);
        let seqs = scan
            .into_iter()
            .map(|event| event.seq_id)
            .collect::<Vec<_>>();
        assert_eq!(seqs, vec![4, 5]);
    }

    #[test]
    fn recent_transactions_are_sorted_by_seen_time_desc_then_hash() {
        let mut store = InMemoryStorage::with_config(StorageConfig {
            event_capacity: 100,
            recent_tx_capacity: 10,
            ..StorageConfig::default()
        });

        store.append_event(decoded_event_with_ts(1, 1_700_000_000_100, 1));
        store.append_event(decoded_event_with_ts(2, 1_700_000_000_300, 2));
        store.append_event(decoded_event_with_ts(3, 1_700_000_000_200, 3));

        let recent = store.recent_transactions(10);
        let order = recent.into_iter().map(|row| row.hash).collect::<Vec<_>>();
        assert_eq!(order, vec![hash(2), hash(3), hash(1)]);
    }

    #[test]
    fn replay_export_outputs_are_deterministic() {
        let frames = vec![
            ReplayFrame {
                seq_hi: 1,
                timestamp_unix_ms: 1_700_000_000_000,
                pending: vec![hash(3)],
                sender_queues: Vec::new(),
            },
            ReplayFrame {
                seq_hi: 2,
                timestamp_unix_ms: 1_700_000_000_100,
                pending: vec![hash(3), hash(4)],
                sender_queues: Vec::new(),
            },
        ];
        let json_a = export_replay_frames_json(&frames).expect("json");
        let json_b = export_replay_frames_json(&frames).expect("json");
        assert_eq!(json_a, json_b);

        let csv = export_replay_frames_csv(&frames);
        assert!(csv.contains("seq_hi,timestamp_unix_ms,pending_hashes"));
        assert!(csv.contains("0x03030303"));
    }

    #[test]
    fn unsupported_parquet_adapter_returns_error() {
        let exporter = UnsupportedParquetExporter;
        let frames = vec![ReplayFrame {
            seq_hi: 1,
            timestamp_unix_ms: 1_700_000_000_000,
            pending: vec![hash(9)],
            sender_queues: Vec::new(),
        }];
        let err = exporter
            .export_replay_frames_parquet(&frames, "/tmp/replay.parquet")
            .expect_err("should return adapter error");
        let message = err.to_string();
        assert!(message.contains("Parquet export failed:"));
        assert!(message.contains("parquet export is not wired in this crate yet"));
    }

    #[tokio::test]
    async fn clickhouse_flush_errors_are_labeled_as_batch_failures() {
        let sink = ClickHouseHttpSink::new(
            ClickHouseConfig {
                url: "relative-url".to_owned(),
                retry_attempts: 1,
                ..ClickHouseConfig::default()
            },
            Arc::new(ClickHouseMetrics::default()),
        )
        .expect("construct clickhouse sink");

        let err = sink
            .flush_event_batch(vec![decoded_event(1, 7)])
            .await
            .expect_err("flush should fail for invalid url");

        let message = err.to_string();
        assert!(message.contains("ClickHouse batch failed:"));
    }

    #[test]
    fn side_tables_apply_configured_capacity() {
        let mut store = InMemoryStorage::with_config(StorageConfig {
            event_capacity: 100,
            recent_tx_capacity: 100,
            table_capacity: 2,
            write_latency_capacity: 100,
        });

        for idx in 0..4_u8 {
            let hash = hash(idx + 1);
            store.upsert_tx_seen(TxSeenRecord {
                hash,
                peer: "peer-a".to_owned(),
                first_seen_unix_ms: 1_700_000_000_000 + idx as i64,
                first_seen_mono_ns: idx as u64,
                seen_count: 1,
            });
            store.upsert_tx_full(TxFullRecord {
                hash,
                tx_type: 2,
                sender: [9; 20],
                nonce: idx as u64,
                to: None,
                chain_id: Some(1),
                value_wei: None,
                gas_limit: None,
                gas_price_wei: None,
                max_fee_per_gas_wei: None,
                max_priority_fee_per_gas_wei: None,
                max_fee_per_blob_gas_wei: None,
                calldata_len: Some(1),
                raw_tx: vec![idx],
            });
            store.upsert_tx_features(TxFeaturesRecord {
                hash,
                chain_id: Some(1),
                protocol: "uniswap-v2".to_owned(),
                category: "swap".to_owned(),
                mev_score: 80,
                urgency_score: 40,
                method_selector: Some([0x38, 0xed, 0x17, 0x39]),
                feature_engine_version: "feature-engine.v1".to_owned(),
            });
            store.upsert_tx_lifecycle(TxLifecycleRecord {
                hash,
                status: "pending".to_owned(),
                reason: None,
                updated_unix_ms: 1_700_000_000_000 + idx as i64,
            });
            store.upsert_peer_stats(PeerStatsRecord {
                peer: "peer-a".to_owned(),
                throughput_tps: 100,
                drop_rate_bps: 10,
                rtt_ms: 5,
            });
        }

        assert_eq!(store.tx_seen().len(), 2);
        assert_eq!(store.tx_full().len(), 2);
        assert_eq!(store.tx_features().len(), 2);
        assert_eq!(store.tx_lifecycle().len(), 2);
        assert_eq!(store.peer_stats().len(), 2);
        let market_stats = store.market_stats_snapshot();
        assert_eq!(market_stats.total_tx_count, 4);
        assert_eq!(market_stats.total_signal_volume, 4);
        assert_eq!(market_stats.low_risk_count, 0);
        assert_eq!(market_stats.medium_risk_count, 0);
        assert_eq!(market_stats.high_risk_count, 4);
    }

    #[test]
    fn market_stats_counters_are_cumulative_even_when_tables_are_bounded() {
        let mut store = InMemoryStorage::with_config(StorageConfig {
            event_capacity: 100,
            recent_tx_capacity: 100,
            table_capacity: 1,
            write_latency_capacity: 100,
        });

        for (idx, mev_score) in [10_u16, 45, 80].into_iter().enumerate() {
            let hash = hash((idx + 1) as u8);
            store.upsert_tx_seen(TxSeenRecord {
                hash,
                peer: "peer-a".to_owned(),
                first_seen_unix_ms: 1_700_000_000_000 + idx as i64,
                first_seen_mono_ns: idx as u64,
                seen_count: 1,
            });
            store.upsert_tx_features(TxFeaturesRecord {
                hash,
                chain_id: Some(1),
                protocol: "erc20".to_owned(),
                category: "transfer".to_owned(),
                mev_score,
                urgency_score: 1,
                method_selector: None,
                feature_engine_version: "feature-engine.v1".to_owned(),
            });
        }

        assert_eq!(store.tx_seen().len(), 1);
        assert_eq!(store.tx_features().len(), 1);
        let market_stats = store.market_stats_snapshot();
        assert_eq!(market_stats.total_tx_count, 3);
        assert_eq!(market_stats.total_signal_volume, 3);
        assert_eq!(market_stats.low_risk_count, 1);
        assert_eq!(market_stats.medium_risk_count, 1);
        assert_eq!(market_stats.high_risk_count, 1);
    }

    #[test]
    fn opportunities_table_is_bounded_and_latest_first() {
        let mut store = InMemoryStorage::with_config(StorageConfig {
            event_capacity: 100,
            recent_tx_capacity: 100,
            table_capacity: 2,
            write_latency_capacity: 100,
        });

        store.upsert_opportunity(opportunity_record(1));
        store.upsert_opportunity(opportunity_record(2));
        store.upsert_opportunity(opportunity_record(3));

        let rows = store.opportunities();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].tx_hash, hash(3));
        assert_eq!(rows[1].tx_hash, hash(2));
    }

    #[test]
    fn dashboard_feature_summary_tracks_latest_feature_by_hash_and_eviction() {
        let mut store = InMemoryStorage::with_config(StorageConfig {
            event_capacity: 100,
            recent_tx_capacity: 100,
            table_capacity: 2,
            write_latency_capacity: 100,
        });

        store.upsert_tx_features(TxFeaturesRecord {
            hash: hash(1),
            chain_id: Some(1),
            protocol: "uniswap-v2".to_owned(),
            category: "swap".to_owned(),
            mev_score: 80,
            urgency_score: 10,
            method_selector: None,
            feature_engine_version: "feature-engine.v1".to_owned(),
        });
        store.upsert_tx_features(TxFeaturesRecord {
            hash: hash(1),
            chain_id: Some(1),
            protocol: "curve".to_owned(),
            category: "swap".to_owned(),
            mev_score: 70,
            urgency_score: 10,
            method_selector: None,
            feature_engine_version: "feature-engine.v1".to_owned(),
        });
        store.upsert_tx_features(TxFeaturesRecord {
            hash: hash(2),
            chain_id: Some(1),
            protocol: "curve".to_owned(),
            category: "swap".to_owned(),
            mev_score: 65,
            urgency_score: 10,
            method_selector: None,
            feature_engine_version: "feature-engine.v1".to_owned(),
        });

        let summary = store.dashboard_feature_summary(10);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].protocol, "curve");
        assert_eq!(summary[0].category, "swap");
        assert_eq!(summary[0].count, 2);

        store.upsert_tx_features(TxFeaturesRecord {
            hash: hash(3),
            chain_id: Some(1),
            protocol: "balancer".to_owned(),
            category: "swap".to_owned(),
            mev_score: 60,
            urgency_score: 10,
            method_selector: None,
            feature_engine_version: "feature-engine.v1".to_owned(),
        });

        let summary = store.dashboard_feature_summary(10);
        assert_eq!(summary.len(), 2);
        assert_eq!(summary[0].protocol, "balancer");
        assert_eq!(summary[0].count, 1);
        assert_eq!(summary[1].protocol, "curve");
        assert_eq!(summary[1].count, 1);
    }

    #[test]
    fn write_latency_window_is_bounded() {
        let mut store = InMemoryStorage::with_config(StorageConfig {
            event_capacity: 100,
            recent_tx_capacity: 100,
            table_capacity: 100,
            write_latency_capacity: 4,
        });

        for seq in 1..=32 {
            store.append_event(decoded_event(seq, seq as u8));
        }

        assert_eq!(store.write_latency_ns.len(), 4);
        assert!(store.avg_write_latency_ns().is_some());
    }

    #[test]
    fn append_event_derives_lifecycle_rows_including_reorg_reopen() {
        let mut store = InMemoryStorage::default();
        let tx_hash = hash(42);

        store.append_event(EventEnvelope {
            seq_id: 1,
            ingest_ts_unix_ms: 1_700_000_000_001,
            ingest_ts_mono_ns: 1,
            source_id: SourceId::new("test"),
            payload: EventPayload::TxDecoded(TxDecoded {
                hash: tx_hash,
                tx_type: 2,
                sender: [9; 20],
                nonce: 1,
                chain_id: Some(1),
                to: None,
                value_wei: None,
                gas_limit: None,
                gas_price_wei: None,
                max_fee_per_gas_wei: None,
                max_priority_fee_per_gas_wei: None,
                max_fee_per_blob_gas_wei: None,
                calldata_len: None,
            }),
        });
        store.append_event(EventEnvelope {
            seq_id: 2,
            ingest_ts_unix_ms: 1_700_000_000_002,
            ingest_ts_mono_ns: 2,
            source_id: SourceId::new("test"),
            payload: EventPayload::TxConfirmedProvisional(TxConfirmed {
                hash: tx_hash,
                block_number: 1_234_567,
                block_hash: [7; 32],
            }),
        });
        store.append_event(EventEnvelope {
            seq_id: 3,
            ingest_ts_unix_ms: 1_700_000_000_003,
            ingest_ts_mono_ns: 3,
            source_id: SourceId::new("test"),
            payload: EventPayload::TxReorged(TxReorged {
                hash: tx_hash,
                old_block_hash: [7; 32],
                new_block_hash: [8; 32],
            }),
        });

        let lifecycle = store
            .tx_lifecycle()
            .iter()
            .rev()
            .find(|row| row.hash == tx_hash);
        let lifecycle = lifecycle.expect("lifecycle row");
        assert_eq!(lifecycle.status, "pending");
        assert_eq!(lifecycle.reason.as_deref(), Some("reorg_reopened"));
        assert_eq!(lifecycle.updated_unix_ms, 1_700_000_000_003);
    }
}
