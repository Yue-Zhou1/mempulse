# Phase 3 Strategy Quality and Real Evaluation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace demo-grade heuristic ranking with state-aware strategy logic and real captured-window evaluation.

**Architecture:** Keep the current `feature-engine -> searcher -> sim-engine -> replay` flow, but make it strategy-configurable, state-aware, and evaluable on captured windows. This phase should make Mempulse capable of proving or disproving strategy quality without risking large amounts of live capital.

**Tech Stack:** Rust, serde/JSON config, revm, existing replay and storage crates, bash scripts, ClickHouse-backed captured event windows.

---

## Scope Assumptions

- The canary strategy from Phase 2 already exists and can be shadowed or paper-traded.
- This phase is allowed to add config files and artifacts for evaluation.
- Synthetic backtests are no longer enough by the end of this phase.

### Task 1: Expand Protocol Registry and Feature Extraction Coverage

**Files:**
- Modify: `configs/protocol_registry.mainnet.json`
- Modify: `crates/feature-engine/src/lib.rs`
- Modify: `crates/feature-engine/src/registry.rs`
- Create: `crates/feature-engine/tests/registry_coverage.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn registry_covers_target_execution_protocols() {
    let registry = ProtocolRegistry::default_mainnet();
    assert_eq!(registry.classify(Some(address("uniswap-v3")), None), "uniswap-v3");
    assert_eq!(registry.classify(Some(address("curve-router")), None), "curve");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p feature-engine registry_coverage -- --nocapture`  
Expected: FAIL because the registry does not cover the target execution venues yet.

- [ ] **Step 3: Write minimal implementation**

```json
{
  "protocols": [
    { "name": "curve", "addresses": ["0x..."] },
    { "name": "balancer", "addresses": ["0x..."] }
  ]
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p feature-engine registry_coverage -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add configs/protocol_registry.mainnet.json crates/feature-engine/src/lib.rs crates/feature-engine/src/registry.rs crates/feature-engine/tests/registry_coverage.rs
git commit -m "feat: expand protocol coverage for execution-target venues"
```

### Task 2: Add State-Aware Profit Model and Strategy Configuration

**Files:**
- Modify: `crates/searcher/src/lib.rs`
- Modify: `crates/searcher/src/strategies.rs`
- Modify: `crates/searcher/src/scoring.rs`
- Create: `crates/searcher/src/profit_model.rs`
- Create: `crates/searcher/src/strategy_config.rs`
- Create: `crates/searcher/tests/profit_model.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn profit_model_ranks_candidates_by_expected_value_after_gas() {
    let top = rank_with_profit_model(sample_batch()).remove(0);
    assert!(top.breakdown.strategy_bonus > 0);
    assert!(top.expected_value_wei > 0);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p searcher profit_model -- --nocapture`  
Expected: FAIL because there is no explicit profit model or strategy config layer.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct ProfitEstimate {
    pub gross_value_wei: u128,
    pub gas_cost_wei: u128,
    pub expected_value_wei: i128,
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p searcher profit_model opportunity_scoring -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/searcher/src/lib.rs crates/searcher/src/strategies.rs crates/searcher/src/scoring.rs crates/searcher/src/profit_model.rs crates/searcher/src/strategy_config.rs crates/searcher/tests/profit_model.rs
git commit -m "feat: add state-aware profit model and strategy configuration"
```

### Task 3: Add Captured-Window Backtesting Pipeline

**Files:**
- Modify: `crates/replay/src/lib.rs`
- Modify: `crates/storage/src/backfill.rs`
- Create: `crates/searcher/tests/captured_window_backtest.rs`
- Create: `crates/replay/examples/captured_window_backtest.rs`
- Create: `scripts/backtest_captured_windows.sh`
- Create: `artifacts/searcher/captured_window_summary.json`

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn captured_window_backtest_emits_realized_outcome_summary() {
    let report = run_captured_window_backtest(sample_window()).unwrap();
    assert!(report.realized_outcomes > 0);
    assert!(report.simulation_parity_ratio > 0.0);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p searcher captured_window_backtest -- --nocapture`  
Expected: FAIL because captured-window evaluation does not exist yet.

- [ ] **Step 3: Write minimal implementation**

```bash
#!/usr/bin/env bash
set -euo pipefail
cargo run -p replay --example captured_window_backtest
cat artifacts/searcher/captured_window_summary.json
```

- [ ] **Step 4: Run test to verify it passes**

Run: `bash scripts/backtest_captured_windows.sh`  
Expected: PASS and emit `artifacts/searcher/captured_window_summary.json`.

- [ ] **Step 5: Commit**

```bash
git add crates/replay/src/lib.rs crates/storage/src/backfill.rs crates/searcher/tests/captured_window_backtest.rs crates/replay/examples/captured_window_backtest.rs scripts/backtest_captured_windows.sh artifacts/searcher/captured_window_summary.json
git commit -m "feat: add captured-window backtesting pipeline"
```

### Task 4: Add Paper Trading and Realized Outcome Reporting

**Files:**
- Modify: `crates/executor/src/lib.rs`
- Modify: `crates/storage/src/lib.rs`
- Modify: `crates/viz-api/src/lib.rs`
- Create: `crates/executor/src/paper_trading.rs`
- Create: `crates/viz-api/tests/paper_trading_report.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn paper_trading_report_exposes_realized_vs_predicted_outcomes() {
    let body = get_json("/execution/paper-trading/report").await;
    assert!(body.contains("predicted_value_wei"));
    assert!(body.contains("realized_value_wei"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p viz-api paper_trading_report -- --nocapture`  
Expected: FAIL because paper-trading state is not exposed.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct PaperTradingReport {
    pub predicted_value_wei: i128,
    pub realized_value_wei: i128,
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p viz-api paper_trading_report -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/executor/src/lib.rs crates/storage/src/lib.rs crates/viz-api/src/lib.rs crates/executor/src/paper_trading.rs crates/viz-api/tests/paper_trading_report.rs
git commit -m "feat: add paper trading and realized outcome reporting"
```
