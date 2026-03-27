# Execution Change Management

## Environments

1. `dev`: Local and integration validation only. No protected execution routes.
2. `shadow`: Live signal path with no live capital submission.
3. `canary`: Limited live capital with strict strategy allowlists and kill-switch enforcement.
4. `prod`: Full production rollout only after canary stability gates pass.

## Promotion Rules

1. `dev -> shadow`
   - `cargo test -p viz-api execution_readiness_contract -- --nocapture` passes.
   - `cargo test -p storage execution_journal_recovery -- --nocapture` passes.
   - signer mode is non-empty and auditable.

2. `shadow -> canary`
   - `bash scripts/verify_execution_readiness.sh` passes.
   - inclusion, relay, and kill-switch alerts are clear for 24h.
   - rollback owner and incident commander are assigned.

3. `canary -> prod`
   - no unresolved critical alerts for 7 days.
   - reconciliation and paper-trading reports are reviewed and signed off.
   - remote signer (`kms`/`hsm`) mode is enabled; local key mode is prohibited.

## Rollback Rules

1. Any readiness contract regression triggers immediate rollback to prior environment.
2. Any `ExecutionReadinessViolation` alert blocks further promotion.
3. Kill switch activation during rollout requires incident review before retry.

## Evidence Checklist

1. Release SHA and deploy timestamp.
2. Readiness endpoint output (`/execution/readiness`).
3. Verification script output.
4. Alert dashboard screenshot (`ops/grafana/dashboards/v2_overview.json`).
