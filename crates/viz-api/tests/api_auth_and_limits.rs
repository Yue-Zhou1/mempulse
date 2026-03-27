use axum::body::Body;
use axum::http::Request;
use builder::{AssemblyMetrics, AssemblySnapshot, RelayDryRunStatus};
use common::{AlertThresholdConfig, MetricSnapshot};
use parking_lot::RwLock;
use scheduler::{SchedulerMetrics, SchedulerSnapshot};
use std::collections::HashSet;
use std::sync::Arc;
use tower::util::ServiceExt;
use viz_api::live_rpc::{
    LiveRpcChainStatus, LiveRpcDropMetricsSnapshot, LiveRpcSearcherMetricsSnapshot,
    LiveRpcSimulationMetricsSnapshot, LiveRpcSimulationStatusSnapshot,
};
use viz_api::{
    AppState, DashboardCacheMetrics, MarketStats, ReplayPoint, TransactionDetail,
    TransactionSummary, VizDataProvider, WalletHealthResponse, build_router,
};

#[derive(Clone)]
struct EmptyProvider;

impl VizDataProvider for EmptyProvider {
    fn events(
        &self,
        _after_seq_id: u64,
        _event_types: &[String],
        _limit: usize,
    ) -> Vec<event_log::EventEnvelope> {
        Vec::new()
    }

    fn replay_points(&self) -> Vec<ReplayPoint> {
        Vec::new()
    }

    fn latest_seq_id(&self) -> Option<u64> {
        None
    }

    fn propagation_edges(&self) -> Vec<viz_api::PropagationEdge> {
        Vec::new()
    }

    fn feature_summary(&self) -> Vec<viz_api::FeatureSummary> {
        Vec::new()
    }

    fn feature_details(&self, _limit: usize) -> Vec<viz_api::FeatureDetail> {
        Vec::new()
    }

    fn opportunities(&self, _limit: usize, _min_score: u32) -> Vec<viz_api::OpportunityDetail> {
        Vec::new()
    }

    fn recent_transactions(&self, _limit: usize) -> Vec<TransactionSummary> {
        Vec::new()
    }

    fn transaction_details(&self, _limit: usize) -> Vec<TransactionDetail> {
        Vec::new()
    }

    fn transaction_detail_by_hash(&self, _hash: &str) -> Option<TransactionDetail> {
        None
    }

    fn latest_inclusion_state(&self) -> Option<storage::InclusionState> {
        None
    }

    fn wallet_health(&self) -> Vec<WalletHealthResponse> {
        Vec::new()
    }

    fn paper_trading_report(&self) -> storage::PaperTradingReport {
        storage::PaperTradingReport::default()
    }

    fn reconciliation_report(&self) -> storage::ReconciliationReport {
        storage::ReconciliationReport::default()
    }

    fn market_stats(&self) -> MarketStats {
        MarketStats {
            total_signal_volume: 0,
            total_tx_count: 0,
            low_risk_count: 0,
            medium_risk_count: 0,
            high_risk_count: 0,
            success_rate_bps: 10_000,
        }
    }

    fn dashboard_cache_metrics(&self) -> DashboardCacheMetrics {
        DashboardCacheMetrics::default()
    }

    fn metric_snapshot(&self) -> MetricSnapshot {
        MetricSnapshot {
            peer_disconnects_total: 0,
            ingest_lag_ms: 0,
            tx_decode_fail_total: 0,
            tx_decode_total: 1,
            tx_per_sec_current: 0,
            tx_per_sec_baseline: 1,
            storage_write_latency_ms: 0,
            clock_skew_ms: 0,
            queue_depth_current: 0,
            queue_depth_capacity: 1,
        }
    }
}

fn auth_state() -> AppState {
    let mut keys = HashSet::new();
    keys.insert("test-key".to_owned());
    let api_auth = viz_api::auth::ApiAuthConfig {
        enabled: true,
        api_keys: keys,
        requests_per_minute: 60,
    };
    AppState {
        provider: Arc::new(EmptyProvider),
        dashboard_stream_broadcaster: Arc::new(
            viz_api::stream_broadcast::DashboardStreamBroadcaster::new(256, 256),
        ),
        downsample_limit: 100,
        relay_dry_run_status: Arc::new(RwLock::new(RelayDryRunStatus::default())),
        alert_thresholds: AlertThresholdConfig::default(),
        api_rate_limiter: viz_api::auth::ApiRateLimiter::new(api_auth.requests_per_minute),
        api_auth,
        live_rpc_chain_status_provider: Arc::new(Vec::<LiveRpcChainStatus>::new),
        live_rpc_drop_metrics_provider: Arc::new(LiveRpcDropMetricsSnapshot::default),
        live_rpc_searcher_metrics_provider: Arc::new(LiveRpcSearcherMetricsSnapshot::default),
        live_rpc_simulation_metrics_provider: Arc::new(LiveRpcSimulationMetricsSnapshot::default),
        replay_runtime_metrics_provider: Arc::new(viz_api::ReplayRuntimeMetricsSnapshot::default),
        clickhouse_metrics_provider: Arc::new(storage::ClickHouseMetricsSnapshot::default),
        live_rpc_simulation_status_provider: Arc::new(|_: &str| {
            Option::<LiveRpcSimulationStatusSnapshot>::None
        }),
        scheduler_snapshot_provider: Arc::new(SchedulerSnapshot::default),
        scheduler_metrics_provider: Arc::new(SchedulerMetrics::default),
        builder_snapshot_provider: Arc::new(AssemblySnapshot::default),
        builder_metrics_provider: Arc::new(AssemblyMetrics::default),
    }
}

#[tokio::test]
async fn protected_routes_require_valid_api_key() {
    let app = build_router(auth_state());

    let response = app
        .oneshot(
            Request::builder()
                .uri("/transactions")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), axum::http::StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn protected_routes_allow_valid_api_key() {
    let app = build_router(auth_state());

    let response = app
        .oneshot(
            Request::builder()
                .uri("/transactions")
                .header("x-api-key", "test-key")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), axum::http::StatusCode::OK);
}
