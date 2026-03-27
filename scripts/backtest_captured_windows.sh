#!/usr/bin/env bash
set -euo pipefail

cargo run -p replay --example captured_window_backtest
cat artifacts/searcher/captured_window_summary.json
