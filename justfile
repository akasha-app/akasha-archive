set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

fmt:
    cargo fmt --all
    nixfmt flake.nix

fmt-check:
    cargo fmt --all -- --check
    nixfmt --check flake.nix

lint:
    cargo clippy --locked --all-targets -- -D warnings

test:
    cargo test --locked

ci: fmt-check lint test
