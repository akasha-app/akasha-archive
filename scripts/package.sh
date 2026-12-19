#!/usr/bin/env bash
set -euo pipefail
umask 022
tag=${1:?expected a vX.Y.Z tag}
[[ $tag == v* ]] || { echo "Expected a v-prefixed tag" >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -R Cargo.toml Cargo.lock rust-toolchain.toml src tests skills "$work/"
perl scripts/stamp-version.pl "${tag#v}" "$work"

target=$(rustc -vV | awk '/^host:/ {print $2}')
name=akasha-archive-$tag-$target
cargo build --release --locked --bin akasha-archive \
  --manifest-path "$work/Cargo.toml" --target-dir "$PWD/target"
dir=$work/$name
mkdir -p "$dir" dist
cp target/release/akasha-archive LICENSE README.md "$dir/"
cp -R skills docs "$dir/"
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
