#!/usr/bin/env bash
set -euo pipefail

side=${1:?usage: bench-chunks.sh vanilla|ours|<a folder in .rivals> [chunks per side] [port]}
chunks=${2:-32}
source "$(dirname "$0")/bench-common.sh"
port=${3:-$(free_port)}
dir=$scratch

write_config "$dir" "server-port=$port" level-type=minecraft:normal level-seed=12345 generate-structures=true
start_server "$side" "$dir" server console
wait_for "$dir/log" 'Done (' 300 "$server"
sleep 5
hz=$(getconf CLK_TCK)
edge=$((chunks * 16 - 1))
cpu_before=$(cpu_ticks "$server")
started=$(date +%s%N)
for (( x = 0; x <= edge; x += 256 )); do
  for (( z = 0; z <= edge; z += 256 )); do
    echo "forceload add $x $z $(( x + 255 < edge ? x + 255 : edge )) $(( z + 255 < edge ? z + 255 : edge ))" >&"$console"
  done
done
pending=()
for (( x = 0; x < chunks; x++ )); do
  for (( z = 0; z < chunks; z++ )); do
    pending+=("$((x * 16 + 8)) $((z * 16 + 8))")
  done
done
while (( ${#pending[@]} > 0 )); do
  sleep 0.25
  seen=$(wc -l < "$dir/log")
  for chunk in "${pending[@]}"; do
    echo "execute if loaded ${chunk% *} 64 ${chunk#* }" >&"$console"
  done
  waited=0
  until (( $(tail -n +$((seen + 1)) "$dir/log" | grep -cE 'Test (passed|failed)') >= ${#pending[@]} )); do
    sleep 0.05
    waited=$((waited + 1))
    if (( waited > 6000 )); then
      echo "the server stopped answering execute if loaded" >&2
      exit 1
    fi
  done
  mapfile -t answers < <(tail -n +$((seen + 1)) "$dir/log" | grep -oE 'Test (passed|failed)' | head -n ${#pending[@]})
  still=()
  for i in "${!pending[@]}"; do
    [[ ${answers[i]} == "Test passed" ]] || still+=("${pending[i]}")
  done
  pending=("${still[@]}")
done
finished=$(date +%s%N)
last=$(cpu_ticks "$server")
peak=$(( $(memory_kb "$server" VmHWM) / 1024 ))
echo "stop" >&"$console"
exec {console}>&-
wait "$server" || true
awk -v nanos=$((finished - started)) -v used=$((last - cpu_before)) -v hz="$hz" -v peak="$peak" -v chunks="$chunks" -v side="$side" 'BEGIN { printf "== %s, %d by %d chunks\n%.1f s until every chunk passed execute if loaded, %.1f s of CPU, %s MB at the peak\n", side, chunks, chunks, nanos / 1e9, used / hz, peak }'
