# Run `nix develop` (or use direnv) first so every tool is on PATH.

set shell := ["bash", "-euo", "pipefail", "-c"]

# List the recipes.
default:
    @just --list

# Format every source.
fmt:
    cargo fmt --all
    nix fmt flake.nix

# Check formatting without changing files.
fmt-check:
    cargo fmt --all --check

# Lint with every warning as an error. Local embeddings are not built on
# Windows, for which no runtime is pinned.
lint:
    cargo clippy --all-targets -- -D warnings
    {{ if os() == "windows" { "" } else { "cargo clippy --all-targets --all-features -- -D warnings" } }}

# Run the tests.
test:
    cargo test --workspace
    {{ if os() == "windows" { "" } else { "cargo test --workspace --all-features" } }}

# Check the hook that the plugin runs in Claude Code.
[unix]
plugin-check:
    shellcheck hooks/*.sh tests/plugin/*.sh
    bash tests/plugin/remind-save.test.sh

[windows]
plugin-check:
    @echo "The hook is not tested on Windows; skipping."

# Stamp a copy of the manifests the way a release does, so a placeholder the
# release workflow would no longer find fails here, on every OS.
stamp-check:
    tmp=$(mktemp -d) && cp Cargo.toml Cargo.lock "$tmp" && perl scripts/stamp-version.pl 0.0.0-ci "$tmp"

# Build a release archive the way a release does, and try it.
[unix]
package:
    bash scripts/package.sh v0.0.0-ci

[windows]
package:
    @echo "No release archive is built for Windows; skipping."

# Build everything for macOS and pack its release archive without a Mac. Run it
# in `nix develop .#cross`. It starts nothing: the tests for macOS are run by
# `just ci` on a Mac.
darwin:
    cargo zigbuild --locked --all-targets --all-features --target aarch64-apple-darwin
    bash scripts/package.sh v0.0.0-ci aarch64-apple-darwin

# Everything CI runs.
ci: fmt-check lint test plugin-check stamp-check package
