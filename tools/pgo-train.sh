#!/usr/bin/env bash
set -euo pipefail

tools=$(cd "$(dirname "$0")" && pwd)
: "${BENCH_BIN:?usage: BENCH_BIN=<instrumented calcite-server> pgo-train.sh}"
(cd "$tools/.." && env -u RUSTFLAGS -u TARGET_CPU -u CFLAGS_x86_64_unknown_linux_gnu cargo build -q --profile dist -p calcite-bot --bin swarm)
BENCH_EXPLORE=1 bash "$tools/bench-players.sh" ours 50 60 > /dev/null
bash "$tools/bench-mobs.sh" ours 2000 30 > /dev/null
bash "$tools/bench-chunks.sh" ours 32 > /dev/null
bash "$tools/bench-commands.sh" ours 6 > /dev/null
