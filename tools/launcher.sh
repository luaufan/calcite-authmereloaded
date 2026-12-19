#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
classes="$root/target/launcher"
jar="$root/target/ship/calcite-launcher.jar"

rm -rf "$classes"
mkdir -p "$classes/base" "$classes/22" "$(dirname "$jar")"
javac --release 8 -Xlint:all -Xlint:-options -Werror -d "$classes/base" "$root/launcher/calcite/Launcher.java" "$root/launcher/calcite/Swap.java"
javac --release 22 -Xlint:all,-restricted -Werror -cp "$classes/base" -d "$classes/22" "$root/launcher/java22/calcite/Swap.java"
printf 'Enable-Native-Access: ALL-UNNAMED\n' > "$classes/manifest"
rm -f "$jar"
jar --create --file "$jar" --main-class calcite.Launcher --manifest "$classes/manifest" --date 2026-01-01T00:00:00Z -C "$classes/base" . --release 22 -C "$classes/22" .
rm -rf "$classes"
echo "$jar"
