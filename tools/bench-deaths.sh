#!/usr/bin/env bash
set -euo pipefail

side=${1:?usage: bench-deaths.sh vanilla|ours [port]}
source "$(dirname "$0")/bench-common.sh"
port=${2:-$(free_port)}
dir=$scratch

write_config "$dir" "server-port=$port" max-players=10 white-list=false level-type=minecraft:normal level-seed=12345 generate-structures=true
start_server "$side" "$dir" server console
wait_for "$dir/log" 'Done (' 180 "$server"
"$root/target/dist/swarm" "127.0.0.1:$port" 2 200 50 > "$dir/swarm" 2> "$dir/swarm-errors" &
swarm=$!
sleep 30
echo "tp @a 3000 200 3000" >&"$console"
sleep 40
for round in 1 2 3; do
  echo "tick query" >&"$console"
  sleep 1
  echo "say round $round" >&"$console"
  echo "kill @a" >&"$console"
  sleep 3
  echo "tick query" >&"$console"
  sleep 1
  echo "tp @a 3000 200 3000" >&"$console"
  sleep 40
done
echo "stop" >&"$console"
exec {console}>&-
wait "$server" || true
kill "$swarm" 2> /dev/null || true
echo "== $side"
grep -E 'round|Percentiles|Average time per tick|keep up' "$dir/log" | sed 's/^\[\([0-9:]*\)\].*INFO\]: /\1 /'
