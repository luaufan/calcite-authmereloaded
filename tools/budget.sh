#!/usr/bin/env bash
set -euo pipefail

tools=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$tools/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
read -r players seconds runs quiet_load quiet_minutes < <(python3 "$tools/budget.py" load)
cd "$root"
wait_for_quiet() {
  local waited
  waited=0
  until awk -v limit="$quiet_load" '{ exit !($1 < limit) }' /proc/loadavg; do
    if (( waited >= quiet_minutes * 60 )); then
      echo "budget: the machine stayed busy for $quiet_minutes minutes, so this run may read slow"
      break
    fi
    sleep 30
    waited=$((waited + 30))
  done
}
wait_for_quiet
cargo build -q --profile dist -p calcite-server -p calcite-bot --bin calcite-server --bin swarm
wait_for_quiet
measured=()
for (( run = 1; run <= runs; run++ )); do
  CALCITE_FIXED_SEEDS=1 BENCH_EXPLORE=1 BENCH_LOG=$work/log-$run bash "$tools/bench-players.sh" ours "$players" "$seconds" > "$work/report-$run"
  measured+=("$work/log-$run" "$work/report-$run")
done
python3 "$tools/budget.py" check "${measured[@]}"
