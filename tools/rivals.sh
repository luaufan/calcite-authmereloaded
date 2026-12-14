#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
rivals=$root/.rivals
java=$root/.vanilla/jdk-25/bin/java
version=$(awk -F'"' '/^version =/ { print $2; exit }' "$root/vanilla.toml")

fetch() {
  local dest
  local checksum
  local url
  dest=$1
  checksum=$2
  url=$3
  if [[ -f $dest ]]; then
    return
  fi
  mkdir -p "$(dirname "$dest")"
  echo "Downloading $url"
  curl -fsSL "$url" -o "$dest.part"
  if [[ $checksum != - ]]; then
    echo "${checksum#*:}  $dest.part" | "${checksum%%:*}sum" --check --quiet
  fi
  mv "$dest.part" "$dest"
}

grep -v '^#' "$root/tools/rivals.txt" | while read -r side file checksum url; do
  [[ -n $side ]] || continue
  fetch "$rivals/$side/$file" "$checksum" "$url"
  if [[ $file == *.tar.gz && ! -f $rivals/$side/calcite ]]; then
    tar xzf "$rivals/$side/$file" --strip-components=1 -C "$rivals/$side"
  fi
done
for dir in "$rivals"/*/; do
  dir=${dir%/}
  if [[ -x $dir/calcite && ! -d $dir/cache ]]; then
    printf 'eula=true\n' > "$dir/eula.txt"
    printf 'server-ip=127.0.0.1\nserver-port=%s\n' "$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')" > "$dir/server.properties"
    (cd "$dir" && printf 'stop\n' | ./calcite nogui > prepare.log 2>&1) || true
    rm -rf "$dir/eula.txt" "$dir/server.properties" "$dir/calcite.properties" "$dir/logs" "$dir/world" "$dir/rescue" "$dir"/*.json
  fi
done
if [[ ! -d $rivals/paper/versions ]]; then
  (cd "$rivals/paper" && "$java" -Dpaperclip.patchonly=true -jar paper.jar > prepare.log 2>&1)
fi
for dir in "$rivals"/*/; do
  dir=${dir%/}
  if [[ -f $dir/fabric-server-launch.jar && ! -d $dir/.fabric ]]; then
    cp "$root/.vanilla/$version/server.jar" "$dir/server.jar"
    printf 'eula=false\n' > "$dir/eula.txt"
    (cd "$dir" && "$java" -jar fabric-server-launch.jar nogui > prepare.log 2>&1) || true
    rm -rf "$dir/eula.txt" "$dir/server.properties" "$dir/logs" "$dir/world"
  fi
done
ls "$rivals"/*/mods "$rivals/paper/versions"
