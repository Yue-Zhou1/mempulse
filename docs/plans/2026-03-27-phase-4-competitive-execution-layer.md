# Phase 4 Competitive Execution Layer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Upgrade the canary execution system into a policy-driven execution layer that can compete on routing quality, latency, and wallet orchestration.

**Architecture:** Keep the Phase 2 and Phase 3 safety layers, but add execution policy intelligence on top: orderflow source selection, builder/relay selection, rebid logic, multi-wallet orchestration, and hot-path performance tuning. The key design goal is to improve execution quality without leaking unsafe policy into unrelated crates.

**Tech Stack:** Rust, Tokio, reqwest, existing executor/risk/searcher crates, Prometheus, bench harnesses, config-driven routing metadata.

---

## Scope Assumptions

- Phases 1 through 3 are already complete and stable.
- This phase is not allowed to weaken kill switches or risk caps for speed.
- Competitive features must remain explainable and measurable through APIs and metrics.

### Task 1: Add Orderflow Source Abstractions and Builder Selection

**Files:**
- Modify: `crates/executor/src/submission_router.rs`
- Create: `crates/executor/src/orderflow_sources.rs`
- Create: `crates/executor/src/builder_selection.rs`
- Create: `crates/executor/tests/builder_selection.rs`
- Modify: `configs/chain_config.json`

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn builder_selection_prefers_healthy_low_latency_target() {
    let selected = select_builder(sample_builder_set()).unwrap();
    assert_eq!(selected.name, "builder-a");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p executor builder_selection -- --nocapture`  
Expected: FAIL because builder selection logic does not exist yet.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct BuilderHealth {
    pub name: String,
    pub success_rate: f64,
    pub median_latency_ms: u64,
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p executor builder_selection -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/executor/src/submission_router.rs crates/executor/src/orderflow_sources.rs crates/executor/src/builder_selection.rs crates/executor/tests/builder_selection.rs configs/chain_config.json
git commit -m "feat: add orderflow source abstraction and builder selection"
```

### Task 2: Add Routing Policy and Rebid Engine

**Files:**
- Modify: `crates/executor/src/submission_router.rs`
- Modify: `crates/risk-engine/src/policy.rs`
- Create: `crates/executor/src/rebid_policy.rs`
- Create: `crates/executor/tests/rebid_policy.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn rebid_policy_replaces_submission_when_head_advance_reduces_inclusion_odds() {
    let decision = test_rebid_policy().evaluate(sample_execution_state()).await.unwrap();
    assert_eq!(decision.action, "replace");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p executor rebid_policy -- --nocapture`  
Expected: FAIL because there is no rebid engine yet.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct RebidDecision {
    pub action: String,
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p executor rebid_policy -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/executor/src/submission_router.rs crates/risk-engine/src/policy.rs crates/executor/src/rebid_policy.rs crates/executor/tests/rebid_policy.rs
git commit -m "feat: add routing policy and rebid engine"
```

### Task 3: Add Multi-Wallet Orchestration and Capital Pools

**Files:**
- Modify: `crates/executor/src/lib.rs`
- Modify: `crates/executor/src/nonce_manager.rs`
- Modify: `crates/risk-engine/src/policy.rs`
- Create: `crates/executor/src/wallet_allocator.rs`
- Create: `crates/executor/tests/wallet_allocator.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn wallet_allocator_separates_nonce_domains_by_strategy_pool() {
    let assignment = wallet_allocator().assign("canary-backrun").unwrap();
    assert_eq!(assignment.pool, "pool-a");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p executor wallet_allocator -- --nocapture`  
Expected: FAIL because wallet orchestration is single-domain today.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct WalletAssignment {
    pub address: String,
    pub pool: String,
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p executor wallet_allocator -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/executor/src/lib.rs crates/executor/src/nonce_manager.rs crates/risk-engine/src/policy.rs crates/executor/src/wallet_allocator.rs crates/executor/tests/wallet_allocator.rs
git commit -m "feat: add multi-wallet orchestration and capital pools"
```

### Task 4: Add Execution Hot-Path Benchmarking and Adverse-Selection Controls

**Files:**
- Modify: `crates/searcher/src/profit_model.rs`
- Modify: `crates/runtime-core/src/live_rpc.rs`
- Modify: `crates/bench/Cargo.toml`
- Create: `crates/bench/benches/execution_latency.rs`
- Create: `crates/executor/src/toxicity_filter.rs`
- Create: `crates/executor/tests/toxicity_filter.rs`
- Create: `scripts/profile_execution_hot_path.sh`

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn toxicity_filter_rejects_stale_or_toxic_candidates() {
    let verdict = toxicity_filter().evaluate(sample_candidate());
    assert_eq!(verdict.status, "blocked");
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p executor toxicity_filter -- --nocapture`  
Expected: FAIL because there is no toxicity filter yet.

Run: `cargo bench -p bench --no-run`  
Expected: FAIL or omit execution hot-path benchmark because it does not exist yet.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct ToxicityVerdict {
    pub status: String,
}
```

```bash
#!/usr/bin/env bash
set -euo pipefail
cargo bench -p bench --bench execution_latency --no-run
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p executor toxicity_filter -- --nocapture`  
Expected: PASS.

Run: `bash scripts/profile_execution_hot_path.sh`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/searcher/src/profit_model.rs crates/runtime-core/src/live_rpc.rs crates/bench/Cargo.toml crates/bench/benches/execution_latency.rs crates/executor/src/toxicity_filter.rs crates/executor/tests/toxicity_filter.rs scripts/profile_execution_hot_path.sh
git commit -m "feat: add execution hot-path benchmark and toxicity controls"
```
