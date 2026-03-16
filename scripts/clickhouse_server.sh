#!/usr/bin/env bash
set -euo pipefail

ACTION="${1:-start}"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CLICKHOUSE_HOME="${CLICKHOUSE_HOME:-$ROOT_DIR/.clickhouse}"
CLICKHOUSE_BIN_DIR="$CLICKHOUSE_HOME/bin"
CLICKHOUSE_BIN="${CLICKHOUSE_BIN:-$CLICKHOUSE_BIN_DIR/clickhouse}"
CLICKHOUSE_STORE_DIR="${CLICKHOUSE_STORE_DIR:-$ROOT_DIR/clickhouse_store}"
CLICKHOUSE_CONFIG_FILE="$CLICKHOUSE_STORE_DIR/config.xml"
CLICKHOUSE_USERS_FILE="$CLICKHOUSE_STORE_DIR/users.xml"
CLICKHOUSE_PID_FILE="${CLICKHOUSE_PID_FILE:-$CLICKHOUSE_STORE_DIR/clickhouse-server.pid}"
CLICKHOUSE_LOG_FILE="${CLICKHOUSE_LOG_FILE:-$ROOT_DIR/clickhouse-server.log}"
CLICKHOUSE_ERROR_LOG_FILE="${CLICKHOUSE_ERROR_LOG_FILE:-$ROOT_DIR/clickhouse-server.err.log}"
CLICKHOUSE_HTTP_URL="${CLICKHOUSE_HTTP_URL:-http://127.0.0.1:8123}"
CLICKHOUSE_DATABASE="${VIZ_API_CLICKHOUSE_DATABASE:-mev_v2}"
CLICKHOUSE_TTL_HOURS="${VIZ_API_CLICKHOUSE_TTL_HOURS:-2}"

usage() {
  cat <<'EOF'
usage: bash scripts/clickhouse_server.sh [start|stop|status|logs]

commands:
  start   install ClickHouse if needed, start the local server, and apply schema
  stop    stop the local ClickHouse server
  status  show whether the local ClickHouse server is responding
  logs    tail the ClickHouse log file
EOF
}

require_tools() {
  if ! command -v curl >/dev/null 2>&1; then
    echo "curl is required but not found in PATH"
    exit 1
  fi
}

ensure_layout() {
  mkdir -p \
    "$CLICKHOUSE_BIN_DIR" \
    "$CLICKHOUSE_STORE_DIR/tmp" \
    "$CLICKHOUSE_STORE_DIR/user_files" \
    "$CLICKHOUSE_STORE_DIR/format_schemas"
}

write_users_config() {
  cat >"$CLICKHOUSE_USERS_FILE" <<EOF
<clickhouse>
  <profiles>
    <default>
      <max_memory_usage>10000000000</max_memory_usage>
      <use_uncompressed_cache>0</use_uncompressed_cache>
      <load_balancing>random</load_balancing>
    </default>
  </profiles>
  <users>
    <default>
      <password></password>
      <networks>
        <ip>::/0</ip>
      </networks>
      <profile>default</profile>
      <quota>default</quota>
      <access_management>1</access_management>
    </default>
  </users>
  <quotas>
    <default>
      <interval>
        <duration>3600</duration>
        <queries>0</queries>
        <errors>0</errors>
        <result_rows>0</result_rows>
        <read_rows>0</read_rows>
        <execution_time>0</execution_time>
      </interval>
    </default>
  </quotas>
</clickhouse>
EOF
}

write_server_config() {
  cat >"$CLICKHOUSE_CONFIG_FILE" <<EOF
<clickhouse>
  <logger>
    <level>information</level>
    <log>$CLICKHOUSE_LOG_FILE</log>
    <errorlog>$CLICKHOUSE_ERROR_LOG_FILE</errorlog>
    <size>100M</size>
    <count>3</count>
  </logger>
  <http_port>8123</http_port>
  <tcp_port>9000</tcp_port>
  <listen_host>127.0.0.1</listen_host>
  <pid>$CLICKHOUSE_PID_FILE</pid>
  <path>$CLICKHOUSE_STORE_DIR/</path>
  <tmp_path>$CLICKHOUSE_STORE_DIR/tmp/</tmp_path>
  <user_files_path>$CLICKHOUSE_STORE_DIR/user_files/</user_files_path>
  <format_schema_path>$CLICKHOUSE_STORE_DIR/format_schemas/</format_schema_path>
  <users_config>$CLICKHOUSE_USERS_FILE</users_config>
</clickhouse>
EOF
}

install_clickhouse() {
  if command -v clickhouse >/dev/null 2>&1; then
    CLICKHOUSE_BIN="$(command -v clickhouse)"
    return 0
  fi

  if [ -x "$CLICKHOUSE_BIN" ]; then
    return 0
  fi

  ensure_layout
  local temp_dir
  temp_dir="$(mktemp -d)"
  (
    cd "$temp_dir"
    curl -fsSL https://clickhouse.com/ | sh
    install -m 0755 clickhouse "$CLICKHOUSE_BIN"
  )
  rm -rf "$temp_dir"
  echo "Installed ClickHouse to $CLICKHOUSE_BIN"
}

wait_for_http() {
  local url="$1"
  local timeout_seconds="$2"
  local elapsed=0
  while (( elapsed < timeout_seconds )); do
    if curl -fsS "$url" >/dev/null 2>&1; then
      return 0
    fi
    sleep 1
    elapsed=$((elapsed + 1))
  done
  return 1
}

apply_schema() {
  local ddl
  for ddl in \
    "CREATE DATABASE IF NOT EXISTS $CLICKHOUSE_DATABASE" \
    "CREATE TABLE IF NOT EXISTS $CLICKHOUSE_DATABASE.events (
      seq_id UInt64,
      ingest_ts_unix_ms Int64,
      ingest_ts_mono_ns UInt64,
      source_id String,
      payload_json String
    ) ENGINE = MergeTree()
    PARTITION BY toStartOfHour(toDateTime(ingest_ts_unix_ms / 1000))
    ORDER BY (seq_id, ingest_ts_mono_ns)
    TTL toDateTime(ingest_ts_unix_ms / 1000) + INTERVAL $CLICKHOUSE_TTL_HOURS HOUR
    SETTINGS merge_with_ttl_timeout = 300"; do
    curl -fsS "$CLICKHOUSE_HTTP_URL/" \
      --data-binary "$ddl" \
      >/dev/null
  done
}

start_server() {
  require_tools
  ensure_layout
  install_clickhouse
  write_users_config
  write_server_config

  if curl -fsS "$CLICKHOUSE_HTTP_URL/ping" >/dev/null 2>&1; then
    apply_schema
    echo "ClickHouse already listening on $CLICKHOUSE_HTTP_URL"
    return 0
  fi

  "$CLICKHOUSE_BIN" server --daemon --config-file "$CLICKHOUSE_CONFIG_FILE"

  if ! wait_for_http "$CLICKHOUSE_HTTP_URL/ping" 30; then
    echo "ClickHouse did not become ready within 30s"
    exit 1
  fi

  apply_schema
  echo "ClickHouse listening on $CLICKHOUSE_HTTP_URL"
}

stop_server() {
  if [ -f "$CLICKHOUSE_PID_FILE" ]; then
    local pid
    pid="$(cat "$CLICKHOUSE_PID_FILE")"
    if [ -n "$pid" ] && kill -0 "$pid" >/dev/null 2>&1; then
      kill "$pid" >/dev/null 2>&1 || true
      for _ in $(seq 1 15); do
        if ! kill -0 "$pid" >/dev/null 2>&1; then
          rm -f "$CLICKHOUSE_PID_FILE"
          echo "Stopped ClickHouse"
          return 0
        fi
        sleep 1
      done
      echo "ClickHouse did not stop within 15s"
      exit 1
    fi
    rm -f "$CLICKHOUSE_PID_FILE"
  fi

  local pattern
  pattern="$CLICKHOUSE_BIN server --config-file $CLICKHOUSE_CONFIG_FILE"
  if pkill -f "$pattern" >/dev/null 2>&1; then
    echo "Stopped ClickHouse"
    return 0
  fi

  echo "ClickHouse is not running"
}

show_status() {
  require_tools
  if curl -fsS "$CLICKHOUSE_HTTP_URL/ping" >/dev/null 2>&1; then
    echo "ClickHouse is running at $CLICKHOUSE_HTTP_URL"
  else
    echo "ClickHouse is stopped"
  fi
}

stream_logs() {
  if [ ! -f "$CLICKHOUSE_LOG_FILE" ]; then
    echo "Log file not found: $CLICKHOUSE_LOG_FILE"
    exit 1
  fi
  tail -f "$CLICKHOUSE_LOG_FILE"
}

case "$ACTION" in
  start)
    start_server
    ;;
  stop)
    stop_server
    ;;
  status)
    show_status
    ;;
  logs)
    stream_logs
    ;;
  *)
    usage
    exit 2
    ;;
esac
