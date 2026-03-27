# Phase 1 Execution Safety Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the minimum safe execution boundary for Mempulse before any live capital is allowed to leave the system.

**Architecture:** Keep the current ingest, scheduler, searcher, simulation, storage, and API stack intact, but introduce two new layers around it: an `executor` crate that owns signing and submission preparation, and a `risk-engine` crate that centrally decides whether execution is allowed. At the same time, upgrade the runtime to track canonical head context and upgrade simulation from sender-seeded execution to block-pinned full-state execution.

**Tech Stack:** Rust, Tokio, revm, Axum, reqwest, serde, existing `event-log` and `storage` crates, bash verification scripts.

---

## Scope Assumptions

- Live execution stays disabled by default at the end of this phase.
- This phase is allowed to create new crates and extend the workspace.
- Existing replay and dashboard behavior should remain backward-compatible.

### Task 1: Add `executor` and `risk-engine` Workspace Foundations

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/executor/Cargo.toml`
- Create: `crates/executor/src/lib.rs`
- Create: `crates/executor/src/config.rs`
- Create: `crates/executor/src/signer.rs`
- Create: `crates/executor/src/nonce_manager.rs`
- Create: `crates/executor/src/submission_router.rs`
- Create: `crates/executor/tests/executor_smoke.rs`
- Create: `crates/risk-engine/Cargo.toml`
- Create: `crates/risk-engine/src/lib.rs`
- Create: `crates/risk-engine/src/policy.rs`
- Create: `crates/risk-engine/src/kill_switch.rs`
- Create: `crates/risk-engine/tests/policy_smoke.rs`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn executor_defaults_to_disabled_mode() {
    let config = executor::ExecutionConfig::default();
    assert_eq!(config.mode, executor::ExecutionMode::Disabled);
}

#[test]
fn risk_policy_denies_live_execution_by_default() {
    let verdict = risk_engine::RiskPolicy::default().allows_live_execution();
    assert!(!verdict);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p executor executor_smoke -- --nocapture`  
Expected: FAIL because `executor` crate does not exist yet.

Run: `cargo test -p risk-engine policy_smoke -- --nocapture`  
Expected: FAIL because `risk-engine` crate does not exist yet.

- [ ] **Step 3: Write minimal implementation**

```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionMode {
    Disabled,
    Shadow,
    Live,
}

#[derive(Clone, Debug)]
pub struct ExecutionConfig {
    pub mode: ExecutionMode,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self { mode: ExecutionMode::Disabled }
    }
}
```

```rust
#[derive(Clone, Debug, Default)]
pub struct RiskPolicy;

impl RiskPolicy {
    pub fn allows_live_execution(&self) -> bool {
        false
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p executor executor_smoke -- --nocapture`  
Expected: PASS.

Run: `cargo test -p risk-engine policy_smoke -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml crates/executor crates/risk-engine
git commit -m "feat: add executor and risk-engine workspace foundations"
```

### Task 2: Add Canonical Head Tracking and Block Context Propagation

**Files:**
- Modify: `crates/runtime-core/src/live_rpc.rs`
- Modify: `crates/runtime-core/src/lib.rs`
- Modify: `crates/scheduler/src/lib.rs`
- Modify: `crates/builder/src/assembly.rs`
- Modify: `crates/event-log/src/lib.rs`
- Create: `crates/runtime-core/tests/head_context.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn new_head_updates_runtime_context_and_invalidates_stale_builder_state() {
    let handle = test_runtime_core();
    handle.observe_head(101, [1; 32]).await.unwrap();
    handle.observe_head(102, [2; 32]).await.unwrap();

    let snapshot = handle.current_block_context();
    assert_eq!(snapshot.block_number, 102);
    assert!(snapshot.parent_hash.is_some());
    assert_eq!(handle.builder_snapshot().candidates.len(), 0);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p runtime-core new_head_updates_runtime_context_and_invalidates_stale_builder_state -- --nocapture`  
Expected: FAIL because there is no canonical head context API yet.

- [ ] **Step 3: Write minimal implementation**

```rust
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlockContext {
    pub block_number: u64,
    pub parent_hash: Option<[u8; 32]>,
}

impl RuntimeCoreHandle {
    pub async fn observe_head(&self, block_number: u64, parent_hash: [u8; 32]) -> Result<()> {
        self.scheduler().advance_head(block_number).await?;
        self.with_builder_engine_mut(|engine| engine.clear_for_new_head(block_number));
        Ok(())
    }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p runtime-core head_context -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/runtime-core/src/live_rpc.rs crates/runtime-core/src/lib.rs crates/scheduler/src/lib.rs crates/builder/src/assembly.rs crates/event-log/src/lib.rs crates/runtime-core/tests/head_context.rs
git commit -m "feat: add canonical head tracking and block context propagation"
```

### Task 3: Upgrade Simulation to Block-Pinned Full-State Mode

**Files:**
- Modify: `crates/sim-engine/src/lib.rs`
- Modify: `crates/sim-engine/src/state_provider.rs`
- Create: `crates/sim-engine/src/fork_state.rs`
- Create: `crates/sim-engine/tests/full_state_fork.rs`
- Modify: `crates/runtime-core/src/live_rpc.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn rpc_backed_full_state_mode_fetches_code_and_storage_for_touched_accounts() {
    let provider = MockFullStateProvider::default();
    let result = simulate_with_mode(
        &context(),
        &[swap_input()],
        SimulationMode::RpcBackedFullState(&provider),
    ).unwrap();

    assert_eq!(result.tx_results.len(), 1);
    assert!(provider.code_requests() > 0);
    assert!(provider.storage_requests() > 0);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p sim-engine rpc_backed_full_state_mode_fetches_code_and_storage_for_touched_accounts -- --nocapture`  
Expected: FAIL because the current provider only seeds sender balance and nonce.

- [ ] **Step 3: Write minimal implementation**

```rust
pub trait StateProvider: Send + Sync {
    fn account_seed(&self, address: Address) -> Result<Option<AccountSeed>>;
    fn account_code(&self, address: Address) -> Result<Option<Vec<u8>>>;
    fn storage_slot(&self, address: Address, slot: [u8; 32]) -> Result<Option<[u8; 32]>>;
}

pub enum SimulationMode<'a> {
    SyntheticDeterministic,
    RpcBackedFullState(&'a dyn StateProvider),
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p sim-engine full_state_fork rpc_backed_mode -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/sim-engine/src/lib.rs crates/sim-engine/src/state_provider.rs crates/sim-engine/src/fork_state.rs crates/sim-engine/tests/full_state_fork.rs crates/runtime-core/src/live_rpc.rs
git commit -m "feat: add block-pinned full-state simulation mode"
```

### Task 4: Add Execution Journal Events and Shadow-Mode Verification

**Files:**
- Modify: `crates/event-log/src/lib.rs`
- Modify: `crates/storage/src/lib.rs`
- Modify: `crates/viz-api/src/lib.rs`
- Modify: `crates/runtime-core/src/live_rpc.rs`
- Create: `crates/storage/tests/execution_journal.rs`
- Create: `crates/viz-api/tests/execution_shadow_mode.rs`
- Create: `scripts/verify_execution_shadow_mode.sh`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn shadow_mode_records_execution_intents_without_submission() {
    let rows = run_shadow_mode_once();
    assert!(rows.iter().any(|row| row.kind == "ExecutionIntentCreated"));
    assert!(rows.iter().all(|row| row.kind != "ExecutionSubmitted"));
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p storage execution_journal -- --nocapture`  
Expected: FAIL because no execution journal projection exists.

Run: `cargo test -p viz-api execution_shadow_mode -- --nocapture`  
Expected: FAIL because there is no shadow-mode surface yet.

- [ ] **Step 3: Write minimal implementation**

```rust
pub enum EventPayload {
    ExecutionIntentCreated(ExecutionIntentCreated),
    ExecutionBlockedByRisk(ExecutionBlockedByRisk),
    ExecutionSubmitted(ExecutionSubmitted),
    // existing variants...
}
```

```bash
#!/usr/bin/env bash
set -euo pipefail
cargo test -p storage execution_journal -- --nocapture
cargo test -p viz-api execution_shadow_mode -- --nocapture
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `bash scripts/verify_execution_shadow_mode.sh`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/event-log/src/lib.rs crates/storage/src/lib.rs crates/viz-api/src/lib.rs crates/runtime-core/src/live_rpc.rs crates/storage/tests/execution_journal.rs crates/viz-api/tests/execution_shadow_mode.rs scripts/verify_execution_shadow_mode.sh
git commit -m "feat: add execution journal events and shadow-mode verification"
```
