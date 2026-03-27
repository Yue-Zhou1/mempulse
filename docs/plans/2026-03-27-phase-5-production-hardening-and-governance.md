# Phase 5 Production Hardening and Governance Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the execution system durable, governable, auditable, and safe for continuous operation.

**Architecture:** Preserve the execution engine from earlier phases, but move critical concerns out of local process assumptions and into production-safe control planes: KMS-backed signing, crash-safe replay, accounting and reconciliation, environment separation, rollout governance, and readiness verification. This phase should make the system operable by a team rather than only by the engineer who wrote it.

**Tech Stack:** Rust, KMS/HSM or remote signer APIs, existing storage and viz-api crates, Prometheus/Grafana, bash verification scripts, runbooks and process docs.

---

## Scope Assumptions

- Earlier phases already provide live execution, inclusion tracking, and captured-window evaluation.
- This phase is allowed to add operator docs, dashboards, and verification gates.
- Signing must become abstracted before wider production rollout.

### Task 1: Add KMS/HSM Signer Abstraction

**Files:**
- Modify: `crates/executor/src/signer.rs`
- Modify: `crates/executor/src/lib.rs`
- Create: `crates/executor/src/kms_signer.rs`
- Create: `crates/executor/tests/kms_signer.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn signer_trait_supports_remote_signing_without_local_private_key_access() {
    let signature = kms_test_signer().sign(sample_digest()).await.unwrap();
    assert!(!signature.is_empty());
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p executor kms_signer -- --nocapture`  
Expected: FAIL because signer abstraction is still local-only.

- [ ] **Step 3: Write minimal implementation**

```rust
#[async_trait::async_trait]
pub trait Signer: Send + Sync {
    async fn sign(&self, digest: [u8; 32]) -> anyhow::Result<Vec<u8>>;
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p executor kms_signer -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/executor/src/signer.rs crates/executor/src/lib.rs crates/executor/src/kms_signer.rs crates/executor/tests/kms_signer.rs
git commit -m "feat: add kms and remote signer abstraction"
```

### Task 2: Add Execution Journal Recovery and Crash-Safe Replay

**Files:**
- Modify: `crates/storage/src/lib.rs`
- Modify: `crates/replay/src/lib.rs`
- Create: `crates/storage/tests/execution_journal_recovery.rs`
- Create: `crates/replay/tests/execution_recovery.rs`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn execution_journal_recovery_restores_pending_submissions_and_reserved_nonces() {
    let recovered = recover_execution_state(sample_crash_journal()).unwrap();
    assert_eq!(recovered.pending_submission_count, 1);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p storage execution_journal_recovery -- --nocapture`  
Expected: FAIL because execution journal recovery is not implemented.

Run: `cargo test -p replay execution_recovery -- --nocapture`  
Expected: FAIL because replay does not understand execution recovery state yet.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct RecoveredExecutionState {
    pub pending_submission_count: usize,
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p storage execution_journal_recovery -- --nocapture`  
Expected: PASS.

Run: `cargo test -p replay execution_recovery -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/storage/src/lib.rs crates/replay/src/lib.rs crates/storage/tests/execution_journal_recovery.rs crates/replay/tests/execution_recovery.rs
git commit -m "feat: add execution journal recovery and crash-safe replay"
```

### Task 3: Add Accounting and Reconciliation

**Files:**
- Modify: `crates/storage/src/lib.rs`
- Modify: `crates/viz-api/src/lib.rs`
- Create: `crates/executor/src/accounting.rs`
- Create: `crates/executor/src/reconciliation.rs`
- Create: `crates/viz-api/tests/reconciliation_report.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn reconciliation_report_exposes_realized_pnl_gas_and_inventory_delta() {
    let body = get_json("/execution/reconciliation/report").await;
    assert!(body.contains("realized_pnl_wei"));
    assert!(body.contains("gas_spent_wei"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p viz-api reconciliation_report -- --nocapture`  
Expected: FAIL because reconciliation views do not exist.

- [ ] **Step 3: Write minimal implementation**

```rust
pub struct ReconciliationReport {
    pub realized_pnl_wei: i128,
    pub gas_spent_wei: u128,
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p viz-api reconciliation_report -- --nocapture`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/storage/src/lib.rs crates/viz-api/src/lib.rs crates/executor/src/accounting.rs crates/executor/src/reconciliation.rs crates/viz-api/tests/reconciliation_report.rs
git commit -m "feat: add accounting and reconciliation reporting"
```

### Task 4: Add Environment Separation, Change Governance, and Readiness Verification

**Files:**
- Modify: `crates/viz-api/src/auth.rs`
- Modify: `ops/prometheus/alerts.yml`
- Modify: `ops/grafana/dashboards/v2_overview.json`
- Modify: `docs/runbooks/incident_response.md`
- Create: `scripts/verify_execution_readiness.sh`
- Create: `docs/runbooks/execution_change_management.md`
- Create: `crates/viz-api/tests/execution_readiness_contract.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn readiness_contract_requires_shadow_or_canary_mode_for_protected_execution_routes() {
    let body = get_json("/execution/readiness").await;
    assert!(body.contains("environment"));
    assert!(body.contains("signer_mode"));
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p viz-api execution_readiness_contract -- --nocapture`  
Expected: FAIL because there is no readiness contract endpoint.

Run: `bash scripts/verify_execution_readiness.sh`  
Expected: FAIL because the script does not exist yet.

- [ ] **Step 3: Write minimal implementation**

```bash
#!/usr/bin/env bash
set -euo pipefail
cargo test -p viz-api execution_readiness_contract -- --nocapture
cargo test -p storage execution_journal_recovery -- --nocapture
```

Add docs that define promotion rules for `dev`, `shadow`, `canary`, and `prod`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p viz-api execution_readiness_contract -- --nocapture`  
Expected: PASS.

Run: `bash scripts/verify_execution_readiness.sh`  
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/viz-api/src/auth.rs ops/prometheus/alerts.yml ops/grafana/dashboards/v2_overview.json docs/runbooks/incident_response.md scripts/verify_execution_readiness.sh docs/runbooks/execution_change_management.md crates/viz-api/tests/execution_readiness_contract.rs
git commit -m "feat: add execution readiness verification and governance controls"
```
