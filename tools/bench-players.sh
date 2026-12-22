#!/usr/bin/env bash
set -euo pipefail

side=${1:?usage: [BENCH_EXPLORE=1] [BENCH_LOG=<file>] bench-players.sh vanilla|ours|<a folder in .rivals> [players] [seconds] [port]}
players=${2:-50}
seconds=${3:-60}
join_gap_ms=50
source "$(dirname "$0")/bench-common.sh"
port=${4:-$(free_port)}
dir=$scratch

world=()
if [[ -n ${BENCH_EXPLORE:-} ]]; then
  world=(level-type=minecraft:normal level-seed=10 generate-structures=true)
fi
write_config "$dir" "server-port=$port" "max-players=$((players + 10))" white-list=false "${world[@]}"
start_server "$side" "$dir" server console
wait_for "$dir/log" 'Done (' 180 "$server"
"$root/target/dist/swarm" "127.0.0.1:$port" "$players" $((seconds + 40)) "$join_gap_ms" > "$dir/swarm" 2> "$dir/swarm-errors" &
swarm=$!
sleep $(( players * join_gap_ms / 1000 + 30 ))
cpu_before=$(cpu_ticks "$server")
swarm_before=$(cpu_ticks "$swarm")
read -r busy_before idle_before < <(machine_ticks)
top -H -b -n 2 -d 10 -p "$server" > "$dir/threads" &
if [[ -n ${BENCH_PERF:-} ]]; then
  perf record -F 499 -g -p "$server" -o "$BENCH_PERF" -- sleep 20 > /dev/null 2>&1 &
fi
for (( sample = 0; sample < seconds; sample += 5 )); do
  sleep 5
  echo "tick query" >&"$console"
  echo "execute if entity @e[type=!player]" >&"$console"
done
cpu_after=$(cpu_ticks "$server")
swarm_after=$(cpu_ticks "$swarm")
read -r busy_after idle_after < <(machine_ticks)
resources=$(resources "$server" $((cpu_after - cpu_before)) "$seconds")
settled=$(settled_memory "$side" "$server")
load=$(awk -v bots=$((swarm_after - swarm_before)) -v busy=$((busy_after - busy_before)) -v idle=$((idle_after - idle_before)) -v hz="$(getconf CLK_TCK)" -v seconds="$seconds" -v cores="$(nproc)" 'BEGIN { printf "bots used %.0f%% of one core, the machine was %.0f%% busy over %d cores", 100 * bots / hz / seconds, 100 * busy / (busy + idle), cores }')
echo "list" >&"$console"
sleep 2
wait "$swarm" || true
echo "stop" >&"$console"
exec {console}>&-
wait "$server" || true
echo "== $side, $players players"
echo "$resources"
echo "$settled"
echo "$load"
awk '/^top -/ { block++ } block == 2 && $1 ~ /^[0-9]+$/ { cpu = $9; for (i = 1; i <= 11; i++) $i = ""; sub(/^ +/, ""); printf "  %s %s%%\n", $0, cpu }' "$dir/threads" | head -8
cat "$dir/swarm"
sort "$dir/swarm-errors" | sed 's/^Bot[0-9]* //' | uniq -c | sort -rn | head -5
grep -E 'Average time per tick|Test passed|There are [0-9]+ of' "$dir/log" | sed 's/^\[\([0-9:]*\)\].*INFO\]: /\1 /' | paste -d' ' - -
if [[ -n ${BENCH_LOG:-} ]]; then
  cp "$dir/log" "$BENCH_LOG"
fi
