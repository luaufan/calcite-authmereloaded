#!/usr/bin/env bash
set -euo pipefail

side=${1:?usage: bench-hosting.sh vanilla|ours|<a folder in .rivals> [players per server, like 20,15,10,5,5] [seconds] [first port]}
IFS=, read -r -a sizes <<< "${2:-20,15,10,5,5}"
seconds=${3:-60}
first_port=${4:-25610}
join_gap_ms=50
export BENCH_HEAP=${BENCH_HEAP:-2G}
source "$(dirname "$0")/bench-common.sh"
base=$scratch
servers=()
consoles=()
swarms=()

tick_summary() {
  awk '
    /Average time per tick/ { match($0, /tick: [0-9.]+/); value = substr($0, RSTART + 6, RLENGTH - 6) + 0; sum += value; count++; if (value > worst) worst = value }
    /Percentiles/ { match($0, /P99: [0-9.]+/); value = substr($0, RSTART + 5, RLENGTH - 5) + 0; if (value > p99) p99 = value }
    /Test passed. Count: / { match($0, /Count: [0-9]+/); mobs = substr($0, RSTART + 7, RLENGTH - 7) }
    END { if (count) printf "average tick %.1f ms (worst sample %.1f), worst P99 %.1f ms, %s mobs at the end\n", sum / count, worst, p99, mobs; else print "no tick query answered" }
  ' "$1"
}

largest=0
for index in "${!sizes[@]}"; do
  dir=$base/$index
  mkdir "$dir"
  write_config "$dir" "server-port=$((first_port + index))" "max-players=$((sizes[index] + 10))" white-list=false
  start_server "$side" "$dir" server_pid server_console
  servers+=("$server_pid")
  consoles+=("$server_console")
  if (( sizes[index] > largest )); then
    largest=${sizes[index]}
  fi
done
for index in "${!sizes[@]}"; do
  wait_for "$base/$index/log" 'Done (' 300 "${servers[index]}"
done
for index in "${!sizes[@]}"; do
  "$root/target/dist/swarm" "127.0.0.1:$((first_port + index))" "${sizes[index]}" $((seconds + 40)) "$join_gap_ms" > "$base/$index/swarm" 2> "$base/$index/swarm-errors" &
  swarms+=("$!")
done
sleep $(( largest * join_gap_ms / 1000 + 30 ))
before=()
bots_before=0
for index in "${!sizes[@]}"; do
  before+=("$(cpu_ticks "${servers[index]}")")
  bots_before=$((bots_before + $(cpu_ticks "${swarms[index]}")))
done
read -r busy_before idle_before < <(machine_ticks)
if [[ -n ${BENCH_PERF:-} ]]; then
  perf record -F 499 -g -p "${servers[0]}" -o "$BENCH_PERF" -- sleep 20 > /dev/null 2>&1 &
fi
for (( sample = 0; sample < seconds; sample += 5 )); do
  sleep 5
  for console in "${consoles[@]}"; do
    echo "tick query" >&"$console"
    echo "execute if entity @e[type=!player]" >&"$console"
  done
done
read -r busy_after idle_after < <(machine_ticks)
bots_after=0
total_rss=0
for index in "${!sizes[@]}"; do
  bots_after=$((bots_after + $(cpu_ticks "${swarms[index]}")))
  used=$(( $(cpu_ticks "${servers[index]}") - before[index] ))
  resources "${servers[index]}" "$used" "$seconds" > "$base/$index/resources"
  total_rss=$((total_rss + $(memory_kb "${servers[index]}" VmRSS)))
done
total_settled=0
for index in "${!sizes[@]}"; do
  settled_memory "$side" "${servers[index]}" > "$base/$index/settled"
  total_settled=$((total_settled + $(memory_kb "${servers[index]}" VmRSS)))
done
for index in "${!sizes[@]}"; do
  wait "${swarms[index]}" || true
  echo "stop" >&"${consoles[index]}"
done
for index in "${!sizes[@]}"; do
  wait "${servers[index]}" || true
done
echo "== $side, ${#sizes[@]} servers at once ($(IFS=,; echo "${sizes[*]}") players), vanilla heap up to ${BENCH_HEAP} each"
for index in "${!sizes[@]}"; do
  echo "-- server $((index + 1)), ${sizes[index]} players"
  cat "$base/$index/resources"
  echo
  cat "$base/$index/settled"
  tick_summary "$base/$index/log"
  cat "$base/$index/swarm"
  sort "$base/$index/swarm-errors" | sed 's/^Bot[0-9]* //' | uniq -c | sort -rn | head -3
done
awk -v rss="$total_rss" -v settled="$total_settled" -v bots=$((bots_after - bots_before)) -v busy=$((busy_after - busy_before)) -v idle=$((idle_after - idle_before)) -v hz="$(getconf CLK_TCK)" -v seconds="$seconds" -v cores="$(nproc)" 'BEGIN { printf "all servers: %.0f MB resident, %.0f MB settled; bots used %.0f%% of one core; the machine was %.0f%% busy over %d cores\n", rss / 1024, settled / 1024, 100 * bots / hz / seconds, 100 * busy / (busy + idle), cores }'
