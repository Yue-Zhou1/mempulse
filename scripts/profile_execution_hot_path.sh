#!/usr/bin/env bash
set -euo pipefail

cargo bench -p bench --bench execution_latency --no-run
