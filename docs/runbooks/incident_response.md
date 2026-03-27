# MEV V2 Incident Response Runbook

## Scope

This runbook covers ingest/decoding/coverage incidents plus canary execution incidents surfaced by
the V2 alert pack.

## Alert Classes

1. `MempoolQueueSaturation` (critical)
2. `MempoolIngestLagHigh` (warning)
3. `DecodeFailureRateHigh` (warning)
4. `CoverageCollapse` (warning)
5. `ExecutionPendingTxStuck` (critical)
6. `ExecutionRelayFailureSpike` (warning)
7. `ExecutionKillSwitchActive` (warning)
8. `ExecutionReadinessViolation` (critical)

## Initial Triage (first 5 minutes)

1. Confirm active alerts in Prometheus and Grafana (`ops/grafana/dashboards/v2_overview.json`).
2. Query API snapshots:
   - `GET /metrics` (Prometheus exposition)
   - `GET /metrics/snapshot`
   - `GET /alerts/evaluate`
   - `GET /execution/readiness`
3. Capture current deploy + runtime state:
   - git SHA
   - `VIZ_API_INGEST_MODE`
   - `VIZ_API_AUTH_ENABLED` + key rotation status
   - upstream RPC/WS endpoint status

## Playbooks

### Queue Saturation

1. Check ingest source mode and event burst rates.
2. Reduce pressure:
   - temporarily switch to `rpc` mode if `hybrid`/`p2p` is unstable.
   - lower worker fan-in or drop low-value tx categories.
3. Validate queue recovery:
   - `mempulse_ingest_queue_depth / mempulse_ingest_queue_capacity` below 0.7 for 10 minutes.

### Ingest Lag

1. Inspect upstream WS health and reconnect churn.
2. Verify local resource pressure (CPU throttling, memory contention).
3. Restart ingest component only after collecting baseline metrics.

### Decode Failure Rate

1. Sample failing tx hashes from ingest logs.
2. Confirm schema parity and tx-type handling changes.
3. Roll forward decoder patch or roll back incompatible deploy.

### Coverage Collapse

1. Compare current tx/sec against baseline and upstream mempool view.
2. Check for RPC provider degradation or regional network partition.
3. Switch to fallback endpoint and track ratio recovery over 2 blocks.

### API Auth / Quota Errors

1. Verify caller key is present in `VIZ_API_API_KEYS`.
2. Check rate-limit budget (`VIZ_API_RATE_LIMIT_PER_MINUTE`) against observed request volume.
3. Confirm failures are `401` (auth) vs `429` (quota) and communicate mitigation.

### Pending Execution Stuck

1. Check `/execution/inclusions/latest` and `/execution/wallets/health` for nonce drift.
2. Compare pending nonce against on-chain account nonce; identify replacement vs dropped path.
3. If stuck beyond safety threshold, activate kill switch and stop new live submissions.

### Relay Failure Spike

1. Verify relay auth/signing configuration and upstream relay health.
2. Compare public vs private route outcomes for the same canary strategy window.
3. If failures persist, route canary to shadow-only mode until relay stability recovers.

### Kill Switch Active

1. Confirm whether activation was manual or automatic from policy guardrails.
2. Ensure canary capital limits are intact and no new live submissions are emitted.
3. Gather execution journal + inclusion evidence, then clear kill switch only after root cause is addressed.

### Readiness Contract Violation

1. Check `GET /execution/readiness` and verify `environment` and `signer_mode` are promotion-safe.
2. Freeze production promotions and follow `docs/runbooks/execution_change_management.md`.
3. Run `bash scripts/verify_execution_readiness.sh` before clearing the incident.

## Exit Criteria

Incident is resolved when:

1. All active alerts are clear for 15 minutes.
2. `GET /alerts/evaluate` returns no active warning/critical flags.
3. Postmortem notes include timeline, root cause, and prevention action items.
4. Readiness verification script passes in the target environment.
