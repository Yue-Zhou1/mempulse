#!/usr/bin/env bash
set -euo pipefail

cargo test -p storage execution_journal -- --nocapture
cargo test -p viz-api execution_shadow_mode -- --nocapture
