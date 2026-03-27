# Production Execution System Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Evolve Mempulse from a mempool intelligence and relay dry-run platform into a safe, measurable, production-capable Ethereum execution system.

**Architecture:** Keep the existing event-driven pipeline (`ingest -> scheduler -> searcher -> sim -> builder -> storage/viz-api`) as the backbone, but add a real execution boundary around it: block-pinned full-state simulation, head-aware lifecycle control, signed submission, private/public routing, and hard risk controls. New execution-specific responsibilities should live in focused crates where possible, while `event-log`, `storage`, `replay`, and `viz-api` remain the audit and operations surface.

**Tech Stack:** Rust (Tokio, Axum, reqwest, tokio-tungstenite), revm, ClickHouse, Prometheus/Grafana, EVM signing libraries, KMS/HSM integration in later phases, bash verification scripts.

---

## Scope Shape

This is an umbrella implementation plan, not a single merge-sized execution checklist. It spans several independent but ordered subsystems:

- simulation fidelity
- head and lifecycle control
- signed execution and routing
- risk management
- strategy quality and evaluation
- competitive execution connectivity
- production operations and key custody

Each phase below should later be expanded into its own task-level implementation plan before coding begins. The phase boundaries here are the main planning artifact.

## Planned Component Boundaries

The current repo already has strong foundations. The execution roadmap should preserve those boundaries and add only the missing layers:

- Extend `crates/sim-engine/`
  Purpose: move from sender-seeded simulation to block-pinned, full-state, execution-grade simulation.
- Extend `crates/runtime-core/src/live_rpc.rs`
  Purpose: add canonical head tracking, stale-candidate eviction, block-context propagation, and execution orchestration.
- Extend `crates/scheduler/`
  Purpose: keep candidate generations, invalidation, and head-aware admission deterministic under live block turnover.
- Extend `crates/builder/`
  Purpose: evolve from relay dry-run packaging into block/bundle/public submission preparation.
- Create `crates/executor/`
  Purpose: own signer abstraction, wallet state, nonce management, submission routing, replacement/cancel loops, and inclusion tracking.
- Create `crates/risk-engine/`
  Purpose: own strategy caps, gas budgets, slippage/revert guards, kill switches, and policy decisions.
- Extend `crates/event-log/`
  Purpose: record head changes, execution intents, execution attempts, inclusion outcomes, failures, risk rejections, and reorg impacts.
- Extend `crates/storage/`
  Purpose: persist execution-specific projections, journals, parity diagnostics, wallet state views, and realized outcome data.
- Extend `crates/viz-api/`
  Purpose: expose execution status, wallet health, risk posture, routing quality, sim-vs-chain parity, and realized PnL views.
- Extend `ops/`, `scripts/`, and `docs/runbooks/`
  Purpose: add alerts, dashboards, runbooks, and verification gates for live execution.

## Global Design Rules

- Do not route real capital until simulation is block-pinned and head-aware.
- Do not mix risk policy into `runtime-core`; keep policy decisions explicit and inspectable.
- Do not couple execution state to transient in-memory state alone; journal it durably.
- Keep every live action auditable through `event-log` and queryable through `storage` and `viz-api`.
- Prefer additive schema evolution over breaking changes to existing replay and dashboard flows.

## Phase 1

### Phase 1: Execution Safety Foundation

**Objective:** Build the minimum technical foundation required before a single dollar of live capital is ever sent.

**Primary crates/files:**

- Modify: `crates/sim-engine/src/lib.rs`
- Modify: `crates/sim-engine/src/state_provider.rs`
- Modify: `crates/runtime-core/src/live_rpc.rs`
- Modify: `crates/scheduler/src/lib.rs`
- Modify: `crates/builder/src/assembly.rs`
- Modify: `crates/event-log/src/lib.rs`
- Modify: `crates/storage/src/lib.rs`
- Modify: `crates/viz-api/src/lib.rs`
- Create: `crates/executor/src/lib.rs`
- Create: `crates/executor/src/signer.rs`
- Create: `crates/executor/src/nonce_manager.rs`
- Create: `crates/executor/src/submission_router.rs`
- Create: `crates/risk-engine/src/lib.rs`
- Create: `crates/risk-engine/src/policy.rs`
- Create: `crates/risk-engine/src/kill_switch.rs`

- [ ] Replace sender-only RPC-backed simulation with block-pinned state hydration for contract code, storage, token balances, allowances, and pool reserves.
- [ ] Add a deterministic block-context model that is propagated from runtime head tracking into scheduler, simulation, builder, and execution.
- [ ] Subscribe to `newHeads` or equivalent canonical head updates and make head changes first-class runtime events.
- [ ] Make scheduler generations and builder candidates automatically stale when head context changes or reorgs are observed.
- [ ] Create an `executor` crate responsible for signer abstraction, wallet metadata, nonce reservation, replacement, and cancel flows.
- [ ] Create a `risk-engine` crate responsible for per-strategy caps, per-wallet caps, max gas spend, slippage thresholds, revert guards, and a global kill switch.
- [ ] Extend `event-log` with execution-oriented event types for head updates, execution intent created, execution blocked by risk, submission attempted, submission accepted, inclusion observed, execution failed, and execution reorged.
- [ ] Extend `storage` projections so execution attempts and wallet state survive restart and can be inspected later.
- [ ] Extend `viz-api` with execution health and sim-vs-chain parity endpoints.
- [ ] Add a shadow mode that runs the full decision and submission preparation pipeline without sending transactions.
- [ ] Add verification scripts that fail if sim-vs-chain parity, stale-candidate invalidation, or journal recovery are broken.

**Phase 1 exit gate:**

- Block-pinned full-state simulation exists and is the default for execution decisions.
- Head changes invalidate stale scheduler and builder state automatically.
- The executor can build and sign transactions or bundles, but live sending remains disabled by default.
- Shadow mode produces durable parity artifacts comparing predicted outcomes with observed chain outcomes.
- Risk policies and kill switches can block execution centrally and are exposed through API and metrics.

## Phase 2

### Phase 2: Controlled First Live Execution

**Objective:** Enable tightly constrained live execution with minimal surface area and strong observability.

**Primary crates/files:**

- Modify: `crates/executor/src/lib.rs`
- Modify: `crates/executor/src/submission_router.rs`
- Modify: `crates/executor/src/nonce_manager.rs`
- Modify: `crates/risk-engine/src/policy.rs`
- Modify: `crates/runtime-core/src/live_rpc.rs`
- Modify: `crates/storage/src/lib.rs`
- Modify: `crates/viz-api/src/lib.rs`
- Modify: `ops/prometheus/alerts.yml`
- Modify: `docs/runbooks/incident_response.md`
- Create: `crates/executor/src/inclusion_tracker.rs`
- Create: `crates/executor/src/public_tx.rs`
- Create: `crates/executor/src/private_bundle.rs`
- Create: `crates/executor/tests/canary_execution.rs`

- [ ] Turn on a single canary strategy only, with hardcoded low-capital limits and explicit allowlist routing.
- [ ] Add authenticated private relay/builder submission support and public mempool fallback routing.
- [ ] Add inclusion tracking that records whether a submission landed, missed, was replaced, was filtered, or was reorged out.
- [ ] Add durable nonce reservation and recovery so restart does not cause accidental nonce reuse.
- [ ] Add wallet state tracking for balances, allowances, approval freshness, and capital allocation.
- [ ] Extend risk policy to include per-strategy notional caps, per-block gas budget caps, and consecutive-failure circuit breakers.
- [ ] Add execution-specific alerts for nonce drift, failed inclusion, relay degradation, stuck pending txs, and repeated parity misses.
- [ ] Add operator-facing runbook steps for pausing the canary strategy, draining pending state, and recovering after failed execution.
- [ ] Add dashboard and API views for live canary execution health, wallet posture, and realized execution outcomes.

**Phase 2 exit gate:**

- One canary strategy can send live transactions under strict caps.
- Submission, inclusion, and failure outcomes are durably tracked.
- Restart recovery is safe for wallets and nonces.
- Operators can disable execution instantly and understand why any submission failed.

## Phase 3

### Phase 3: Strategy Quality and Real Evaluation

**Objective:** Replace heuristic demo-grade ranking with strategy logic that is state-aware, measurable, and grounded in captured market data.

**Primary crates/files:**

- Modify: `crates/feature-engine/src/lib.rs`
- Modify: `crates/feature-engine/src/registry.rs`
- Modify: `configs/protocol_registry.mainnet.json`
- Modify: `crates/searcher/src/lib.rs`
- Modify: `crates/searcher/src/strategies.rs`
- Modify: `crates/searcher/src/scoring.rs`
- Modify: `crates/replay/src/lib.rs`
- Modify: `crates/storage/src/backfill.rs`
- Modify: `artifacts/searcher/backtest_summary.json`
- Create: `crates/searcher/src/profit_model.rs`
- Create: `crates/searcher/src/strategy_config.rs`
- Create: `crates/searcher/tests/captured_window_backtest.rs`
- Create: `scripts/backtest_captured_windows.sh`

- [ ] Expand protocol coverage beyond the current small router registry to the actual venues and contract patterns targeted for execution.
- [ ] Replace selector-heavy ranking with state-aware expected-value logic that includes gas, fees, route quality, and execution probability.
- [ ] Build captured-window backtesting from stored events and compare predicted value against realized onchain outcomes.
- [ ] Add paper-trading and replay-driven evaluation modes that use the same execution pipeline without live capital.
- [ ] Make strategy configuration explicit and versioned so changes can be compared across replays and live runs.
- [ ] Add per-strategy score breakdowns that explain why a candidate was selected or rejected.
- [ ] Track realized PnL, missed opportunity rate, sim-vs-chain divergence, and route quality over time.

**Phase 3 exit gate:**

- At least one strategy shows stable edge on captured windows and paper-trading results.
- Strategy selection is explainable and versioned.
- Backtests rely on real captured windows and realized outcomes, not only synthetic labels.

## Phase 4

### Phase 4: Competitive Execution Layer

**Objective:** Improve execution quality enough to compete beyond the simplest canary deployment.

**Primary crates/files:**

- Modify: `crates/executor/src/submission_router.rs`
- Modify: `crates/executor/src/private_bundle.rs`
- Modify: `crates/runtime-core/src/live_rpc.rs`
- Modify: `crates/searcher/src/profit_model.rs`
- Modify: `crates/risk-engine/src/policy.rs`
- Modify: `configs/chain_config.json`
- Create: `crates/executor/src/builder_selection.rs`
- Create: `crates/executor/src/rebid_policy.rs`
- Create: `crates/executor/src/orderflow_sources.rs`
- Create: `crates/executor/tests/private_orderflow_routing.rs`

- [ ] Add stronger private orderflow and builder/relay ecosystem connectivity.
- [ ] Add routing policy that decides when to send publicly, privately, or as a bundle.
- [ ] Add builder and relay selection logic based on observed quality, latency, and inclusion history.
- [ ] Add rebid, replace, and abandon policies as head conditions, gas conditions, or inclusion odds change.
- [ ] Add multi-wallet orchestration to isolate nonce domains, strategy domains, and capital pools.
- [ ] Add adverse-selection controls that dynamically suppress stale or toxic opportunities.
- [ ] Tune runtime latency around state fetch, head propagation, signing, and submission so the system does not lose edge in its own hot path.

**Phase 4 exit gate:**

- Execution routing is policy-driven rather than static.
- Multi-wallet and multi-route execution are stable.
- The system can respond to changing block conditions quickly without breaking safety rules.

## Phase 5

### Phase 5: Production Hardening and Governance

**Objective:** Make the execution system durable, governable, and auditable enough for continuous operation.

**Primary crates/files:**

- Modify: `crates/executor/src/signer.rs`
- Modify: `crates/executor/src/lib.rs`
- Modify: `crates/storage/src/lib.rs`
- Modify: `crates/viz-api/src/auth.rs`
- Modify: `ops/prometheus/alerts.yml`
- Modify: `ops/grafana/dashboards/v2_overview.json`
- Modify: `docs/runbooks/incident_response.md`
- Create: `crates/executor/src/kms_signer.rs`
- Create: `crates/storage/tests/execution_journal_recovery.rs`
- Create: `scripts/verify_execution_readiness.sh`
- Create: `docs/runbooks/execution_change_management.md`

- [ ] Move from raw local key usage to KMS, HSM, or remote signing abstraction.
- [ ] Add execution journal recovery tests that prove in-flight state can be reconstructed safely after crashes.
- [ ] Add full accounting and reconciliation for trades, gas spend, balances, approvals, and realized PnL.
- [ ] Add environment separation for dev, shadow, canary, and production execution modes.
- [ ] Add deployment gates and operator approval flows for strategy configuration changes.
- [ ] Add audit trails for key use, strategy changes, kill-switch activation, and operator interventions.
- [ ] Add verification scripts and dashboards that make execution readiness measurable before every rollout.

**Phase 5 exit gate:**

- Key custody is abstracted behind production-safe signer interfaces.
- Crash recovery, accounting, and reconciliation are routine and test-covered.
- Operators have clear change-management and rollback processes.

## Recommended Sequence

Implement phases strictly in order:

1. Phase 1
2. Phase 2
3. Phase 3
4. Phase 4
5. Phase 5

Do not skip directly to private orderflow or strategy expansion before finishing the Phase 1 and Phase 2 safety boundaries.

## Detailed Phase Plans

- [Phase 1 Execution Safety Foundation](/home/zhouy/personal_projects/mempulse/docs/plans/2026-03-27-phase-1-execution-safety-foundation.md)
- [Phase 2 Controlled First Live Execution](/home/zhouy/personal_projects/mempulse/docs/plans/2026-03-27-phase-2-controlled-first-live-execution.md)
- [Phase 3 Strategy Quality and Real Evaluation](/home/zhouy/personal_projects/mempulse/docs/plans/2026-03-27-phase-3-strategy-quality-and-real-evaluation.md)
- [Phase 4 Competitive Execution Layer](/home/zhouy/personal_projects/mempulse/docs/plans/2026-03-27-phase-4-competitive-execution-layer.md)
- [Phase 5 Production Hardening and Governance](/home/zhouy/personal_projects/mempulse/docs/plans/2026-03-27-phase-5-production-hardening-and-governance.md)

## Out of Scope for This Plan

The following are intentionally not part of the immediate phased roadmap:

- cross-chain production execution beyond the current chain support model
- large-scale market making or inventory-heavy strategies
- generalized DeFi productization for external customers
- non-EVM chain execution support

## Follow-On Planning

The task-level phase plans now exist. Before code starts on any one phase, do one more narrow planning pass if the phase needs to be split into multiple parallel workstreams, for example:

- Phase 1 split into `simulation`, `head-tracking`, and `execution-journal`
- Phase 2 split into `submission routing`, `nonce recovery`, and `ops controls`
- Phase 3 split into `profit model` and `captured-window evaluation`
