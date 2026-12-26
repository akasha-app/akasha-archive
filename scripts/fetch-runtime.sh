#!/usr/bin/env bash
# Fetch the same static archive as ort-sys and the corresponding notices.
set -euo pipefail
target=${1:-$(rustc -vV | awk '/^host:/ {print $2}')}
dir=$PWD/target/onnxruntime/$target
mkdir -p "$dir"
fetch() {
  local url hash
  url=$(jq -er --arg k "$1" '.[$k].url' scripts/runtime.json)
  hash=$(jq -er --arg k "$1" '.[$k].sha256' scripts/runtime.json)
  if [[ ! -f "$dir/$2" ]]; then
    curl -fsSL --proto '=https' "$url" -o "$dir/$2"
  fi
  (cd "$dir" && echo "$hash  $2" | shasum -a 256 -c - >&2)
}
fetch "$target" runtime.tar.lzma2
fetch LICENSE LICENSE
fetch ThirdPartyNotices.txt ThirdPartyNotices.txt
xz -dc --format=raw --lzma2=dict=64MiB "$dir/runtime.tar.lzma2" | tar -xf - -C "$dir" libonnxruntime.a
echo "$dir"
