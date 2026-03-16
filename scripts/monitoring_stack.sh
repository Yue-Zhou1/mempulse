#!/usr/bin/env bash
set -euo pipefail

ACTION="${1:-start}"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMPOSE_FILE="${MONITORING_COMPOSE_FILE:-$ROOT_DIR/ops/compose.monitoring.yml}"
PROJECT_NAME="${MONITORING_COMPOSE_PROJECT:-mempulse-monitoring}"

usage() {
  cat <<'EOF'
usage: bash scripts/monitoring_stack.sh [start|stop|restart|status|logs] [service]

commands:
  start    start Prometheus + Grafana (default)
  stop     stop and remove monitoring containers
  restart  restart monitoring containers
  status   show container status
  logs     stream logs (optionally pass a service name)
EOF
}

require_tools() {
  if ! command -v docker >/dev/null 2>&1; then
    echo "docker is required but not found in PATH"
    exit 1
  fi
  if ! command -v curl >/dev/null 2>&1; then
    echo "curl is required but not found in PATH"
    exit 1
  fi
  if ! docker compose version >/dev/null 2>&1; then
    echo "docker compose is required but unavailable"
    exit 1
  fi
}

compose() {
  docker compose -p "$PROJECT_NAME" -f "$COMPOSE_FILE" "$@"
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

wait_for_services() {
  if ! wait_for_http "http://127.0.0.1:9090/-/ready" 60; then
    echo "Prometheus did not become ready within 60s"
    exit 1
  fi
  if ! wait_for_http "http://127.0.0.1:3001/api/health" 90; then
    echo "Grafana did not become ready within 90s"
    exit 1
  fi
}

print_access_info() {
  cat <<'EOF'
Monitoring stack started.
Grafana UI (public for local UI use): http://127.0.0.1:3001
Prometheus UI (private/loopback only): http://127.0.0.1:9090
Grafana login: admin / admin
EOF
}

require_tools

case "$ACTION" in
  start)
    compose up -d
    wait_for_services
    print_access_info
    ;;
  stop)
    compose down
    ;;
  restart)
    compose down
    compose up -d
    wait_for_services
    compose ps
    print_access_info
    ;;
  status)
    compose ps
    ;;
  logs)
    shift || true
    compose logs -f "$@"
    ;;
  *)
    usage
    exit 2
    ;;
esac
