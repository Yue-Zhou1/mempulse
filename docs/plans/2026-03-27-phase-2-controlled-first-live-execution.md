# Phase 2 Controlled First Live Execution Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn on the first tightly constrained live execution loop with one canary strategy, strict caps, and durable outcome tracking.

**Architecture:** Reuse the Phase 1 execution boundary and enable real sending only through explicit canary gating. `executor` owns submission and inclusion tracking, `risk-engine` owns live caps and circuit breakers, and `viz-api` plus `ops/` become the operational control surface.

**Tech Stack:** Rust, Tokio, reqwest, Axum, existing storage/event-log stack, Prometheus/Grafana, bash verification scripts.

---

## Scope Assumptions

- Only one canary strategy is allowed in this phase.
- Capital is intentionally tiny and capped in policy, not only by operator convention.
- Restart safety and durable nonce recovery are required before any live sending.

### Task 1: Add Canary Strategy Gating and Execution Mode Controls

**Files:**
- Modify: `crates/executor/src/config.rs`
- Modify: `crates/executor/src/lib.rs`
- Modify: `crates/risk-engine/src/policy.rs`
- Modify: `crates/runtime-core/src/live_rpc.rs`
- Create: `crates/executor/src/canary.rs`
- Create: `crates/executor/tests/canary_execution.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn canary_mode_rejects_non_allowlisted_strategies() {
    let policy = executor::CanaryPolicy::new(["backrun".to_owned()]);
    assert!(policy.allows("backrun"));
    assert!(!policy.allows("sandwich"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p executor canary_execution -- --nocapture`  
Expected: FAIL because there is no canary policy yet.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct CanaryPolicy {
    allowed: std::collections::HashSet<String>,
}

impl CanaryPolicy {
    pub fn allows(&self, strategy: &str) -> bool {
        self.allowed.contains(strategy)
    }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p executor canary_execution -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/executor/src/config.rs crates/executor/src/lib.rs crates/risk-engine/src/policy.rs crates/runtime-core/src/live_rpc.rs crates/executor/src/canary.rs crates/executor/tests/canary_execution.rs
git commit -m "feat: add canary execution gating and mode controls"
```

### Task 2: Add Authenticated Public and Private Submission Transports

**Files:**
- Modify: `crates/executor/src/submission_router.rs`
- Modify: `crates/executor/src/signer.rs`
- Create: `crates/executor/src/public_tx.rs`
- Create: `crates/executor/src/private_bundle.rs`
- Create: `crates/executor/src/relay_auth.rs`
- Create: `crates/executor/tests/submission_routing.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn routing_policy_sends_private_bundle_when_private_route_is_selected() {
    let router = test_router();
    let outcome = router.submit(test_execution(), RouteKind::PrivateBundle).await.unwrap();
    assert_eq!(outcome.route, "private_bundle");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p executor submission_routing -- --nocapture`  
Expected: FAIL because the executor cannot route to distinct submission transports yet.

- [ ] **Step 3: Write minimal implementation**

```rust
pub enum RouteKind {
    PublicTx,
    PrivateBundle,
}

pub struct SubmissionOutcome {
    pub route: String,
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p executor submission_routing -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/executor/src/submission_router.rs crates/executor/src/signer.rs crates/executor/src/public_tx.rs crates/executor/src/private_bundle.rs crates/executor/src/relay_auth.rs crates/executor/tests/submission_routing.rs
git commit -m "feat: add authenticated public and private submission transports"
```

### Task 3: Add Durable Nonce Reservation and Inclusion Tracking

**Files:**
- Modify: `crates/executor/src/nonce_manager.rs`
- Modify: `crates/event-log/src/lib.rs`
- Modify: `crates/storage/src/lib.rs`
- Modify: `crates/viz-api/src/lib.rs`
- Create: `crates/executor/src/inclusion_tracker.rs`
- Create: `crates/storage/tests/nonce_recovery.rs`
- Create: `crates/viz-api/tests/inclusion_status.rs`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn nonce_reservation_survives_restart_replay() {
    let recovered = recover_reserved_nonces(sample_execution_journal());
    assert_eq!(recovered.next_nonce(wallet()), 42);
}
```

```rust
#[tokio::test]
async fn inclusion_endpoint_returns_latest_submission_state() {
    let body = get_json("/execution/inclusions/latest").await;
    assert!(body.contains("included"));
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p storage nonce_recovery -- --nocapture`  
Expected: FAIL because reserved nonces are not journaled yet.

Run: `cargo test -p viz-api inclusion_status -- --nocapture`  
Expected: FAIL because there is no inclusion status endpoint yet.

- [ ] **Step 3: Write minimal implementation**

```rust
pub enum EventPayload {
    NonceReserved(NonceReserved),
    InclusionObserved(InclusionObserved),
    // existing variants...
}
```

```rust
pub struct InclusionState {
    pub status: String,
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p storage nonce_recovery -- --nocapture`  
Expected: PASS.

Run: `cargo test -p viz-api inclusion_status -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/executor/src/nonce_manager.rs crates/event-log/src/lib.rs crates/storage/src/lib.rs crates/viz-api/src/lib.rs crates/executor/src/inclusion_tracker.rs crates/storage/tests/nonce_recovery.rs crates/viz-api/tests/inclusion_status.rs
git commit -m "feat: add durable nonce reservation and inclusion tracking"
```

### Task 4: Add Wallet State Projections, Alerts, and Operator Controls

**Files:**
- Modify: `crates/storage/src/lib.rs`
- Modify: `crates/viz-api/src/lib.rs`
- Modify: `ops/prometheus/alerts.yml`
- Modify: `docs/runbooks/incident_response.md`
- Create: `crates/executor/src/wallet_state.rs`
- Create: `crates/viz-api/tests/wallet_health.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn wallet_health_endpoint_exposes_balance_nonce_and_kill_switch_state() {
    let body = get_json("/execution/wallets/health").await;
    assert!(body.contains("kill_switch"));
    assert!(body.contains("nonce"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p viz-api wallet_health -- --nocapture`  
Expected: FAIL because wallet health projections and API routes do not exist.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct WalletHealthView {
    pub address: String,
    pub next_nonce: u64,
    pub kill_switch_active: bool,
}
```

Add alert rules for stuck pending txs, relay failure spikes, and kill-switch activation.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p viz-api wallet_health -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/storage/src/lib.rs crates/viz-api/src/lib.rs ops/prometheus/alerts.yml docs/runbooks/incident_response.md crates/executor/src/wallet_state.rs crates/viz-api/tests/wallet_health.rs
git commit -m "feat: add wallet health projections and canary execution controls"
```
