#!/usr/bin/env bash
set -euo pipefail
umask 022
tag=${1:?expected a vX.Y.Z tag}
[[ $tag == v* ]] || { echo "Expected a v-prefixed tag" >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -R Cargo.toml Cargo.lock rust-toolchain.toml src tests examples evaluation skills "$work/"
perl scripts/stamp-version.pl "${tag#v}" "$work"

target=$(rustc -vV | awk '/^host:/ {print $2}')
name=akasha-archive-$tag-$target
if [[ -z ${ORT_LIB_PATH:-} ]]; then
  ORT_LIB_PATH=$(bash scripts/fetch-runtime.sh)
fi
export ORT_LIB_PATH ORT_PREFER_DYNAMIC_LINK=0
cargo build --release --locked --features local-search --bin akasha-archive \
  --manifest-path "$work/Cargo.toml" --target-dir "$PWD/target"
dir=$work/$name
mkdir -p "$dir/onnxruntime" dist
cp notices/* "$ORT_LIB_PATH"/{LICENSE,ThirdPartyNotices.txt} "$dir/onnxruntime/"
cp target/release/akasha-archive LICENSE README.md "$dir/"
cp -R skills docs "$dir/"
case "$target" in
  *-apple-darwin) deps=$(otool -L "$dir/akasha-archive") ;;
  *-linux-gnu) deps=$(readelf -d "$dir/akasha-archive") ;;
  *) exit 1 ;;
esac
if grep -qi 'libonnxruntime' <<<"$deps"; then
  echo "Unexpected shared ONNX Runtime dependency" >&2
  exit 1
fi
archive=dist/$name.tar.gz
COPYFILE_DISABLE=1 tar -czf "$archive" -C "$work" "$name"

mkdir "$work/check"
tar -xzf "$archive" -C "$work/check"
cd "$work/check/$name"
export AKASHA_DATA="$work/data"
unset AKASHA_ARCHIVE
test "$(./akasha-archive --version)" = "akasha-archive ${tag#v}"
./akasha-archive install skills "$work/skills-check"
cmp skills/akasha-archive/SKILL.md "$work/skills-check/akasha-archive/SKILL.md"
printf '%s\n' '{"key":"frost","text":"# First frost\n\nWe wrapped the eyepiece in a scarf.\n"}' | ./akasha-archive save
echo '{"query":"scarf"}' | ./akasha-archive search | grep -F 'First frost'
