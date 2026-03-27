#!/usr/bin/env bash
set -euo pipefail

cargo test -p viz-api execution_readiness_contract -- --nocapture
cargo test -p storage execution_journal_recovery -- --nocapture
