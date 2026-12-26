#!/usr/bin/env bash
set -euo pipefail
umask 022
tag=${1:?expected a vX.Y.Z tag}
host=$(rustc -vV | awk '/^host:/ {print $2}')
target=${2:-$host}
[[ $tag == v* ]] || { echo "Expected a v-prefixed tag" >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -R Cargo.toml Cargo.lock rust-toolchain.toml src tests examples evaluation skills "$work/"
perl scripts/stamp-version.pl "${tag#v}" "$work"

name=akasha-archive-$tag-$target
if [[ -z ${ORT_LIB_PATH:-} ]]; then
  ORT_LIB_PATH=$(bash scripts/fetch-runtime.sh "$target")
fi
export ORT_LIB_PATH ORT_PREFER_DYNAMIC_LINK=0
build=(build)
otool=otool
out=target/release
if [[ $target != "$host" ]]; then
  otool=llvm-otool
  build=(zigbuild --target "$target")
  out=target/$target/release
fi
cargo "${build[@]}" --release --locked --features local-search --bin akasha-archive \
  --manifest-path "$work/Cargo.toml" --target-dir "$PWD/target"
dir=$work/$name
mkdir -p "$dir/onnxruntime" dist
cp notices/* "$ORT_LIB_PATH"/{LICENSE,ThirdPartyNotices.txt} "$dir/onnxruntime/"
cp "$out/akasha-archive" LICENSE README.md "$dir/"
cp -R skills docs "$dir/"
case "$target" in
  *-apple-darwin) deps=$("$otool" -L "$dir/akasha-archive") ;;
  *-linux-gnu) deps=$(readelf -d "$dir/akasha-archive") ;;
  *) exit 1 ;;
esac
if grep -qi 'libonnxruntime' <<<"$deps"; then
  echo "Unexpected shared ONNX Runtime dependency" >&2
  exit 1
fi
# Nothing starts a cross-built binary here, so see at least that it links only
# what every Mac has, not a library of the shell it was built in, and that it
# starts on every version of macOS a natively built one does: cargo-zigbuild
# before 0.24 ignores MACOSX_DEPLOYMENT_TARGET.
if [[ $target != "$host" ]]; then
  if tail -n +2 <<<"$deps" | grep -Ev '^[[:space:]]+(/usr/lib|/System/Library)/'; then
    echo "Unexpected library outside macOS" >&2
    exit 1
  fi
  minos=$(llvm-otool -l "$dir/akasha-archive" | awk '$1 == "minos" {print $2}')
  if [[ $minos != "$MACOSX_DEPLOYMENT_TARGET" ]]; then
    echo "Expected macOS $MACOSX_DEPLOYMENT_TARGET as the oldest, not $minos" >&2
    exit 1
  fi
fi
archive=dist/$name.tar.gz
COPYFILE_DISABLE=1 tar -czf "$archive" -C "$work" "$name"

# A machine of another kind cannot start it: scripts/check-package.sh has to run
# on one that can before the archive is published.
if [[ $target == "$host" ]]; then
  bash scripts/check-package.sh "$archive" "$tag"
fi
